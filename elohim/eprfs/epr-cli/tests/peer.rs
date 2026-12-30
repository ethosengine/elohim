//! `epr peer` and `epr flow fold`: a device folds another device's channel root from that
//! device's running peer, once, and reads what it folded back through `epr peer status`.
//!
//! Every key is a temp file: each child gets its own `ELOHIM_DEVICE_KEY_FILE` and
//! `XDG_CONFIG_HOME`, so no test touches this workspace's real device or peer key.
#![cfg(feature = "peer")]

use std::io::{BufRead, BufReader};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use elohim_epr_cli::actor::{
    device_authorize, device_bind, device_endpoint, device_enroll, witness,
};
use elohim_epr_cli::device_key::{self, DeviceKey};
use elohim_epr_rea::{
    atom_cid, AgentRef, FlowEvent, FlowRecord, FlowStore, Intent, Magnitude, ParticipantRow,
    ReaVerb, ResourceSpec, SidecarFlowStore, SidecarRoster,
};
use eprfs_peer::{
    fold_events, project_channel, via_device, ChannelEvent, CrossingAllowList, DeviceHead,
    DeviceRecoveryStatus, FoldCoverage, HeadTable, PeerConfig, PeerDaemon, PeerKey,
    PeerRecoveryStatus, ProbeStatus, Rules, RulesState, StorePlace, RECOVERY_STATUS_FILE,
};
use tempfile::TempDir;

const HANDLE: &str = "matthew";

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

fn git_stdout(root: &Path, args: &[&str]) -> String {
    let out = elohim_epr_cli::process::build_command("git", args, root, &[])
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .expect("git stdout is UTF-8")
        .trim()
        .to_string()
}

fn checkout() -> TempDir {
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

/// One device: its device key file, its config home (where its peer key lives) and checkout.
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
        Device {
            key_file,
            key,
            config: TempDir::new().unwrap(),
            checkout: checkout(),
        }
    }

    fn command(&self) -> Command {
        command_for(
            &self.key_file,
            self.config.path(),
            &self.config.path().join("epr-store"),
        )
    }

    fn epr(&self, args: &[&str]) -> Output {
        self.command().args(args).output().expect("epr runs")
    }

    fn root(&self) -> &str {
        self.checkout.path().to_str().unwrap()
    }

    fn peer_dir(&self) -> PathBuf {
        self.config.path().join("epr").join("peer")
    }

    fn node_id(&self) -> String {
        let out = self.epr(&["peer", "id"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }
}

fn command_for(key_file: &Path, config: &Path, store: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_epr"));
    command
        .env(device_key::DEVICE_KEY_ENV, key_file)
        .env("XDG_CONFIG_HOME", config)
        .env("XDG_CACHE_HOME", config.join("cache"))
        .env("EPR_STORE", store)
        // `epr peer serve` mounts a payload store; never the account's own.
        .env("EPR_PAYLOAD_STORE", config.join("payload"))
        .env("EPR_BIN", env!("CARGO_BIN_EXE_epr"))
        .env_remove("EPR_PEER_RELAY_URL")
        .env_remove("EPR_PEER_RELAYS")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("CLAUDE_SESSION_ID")
        .env_remove("ELOHIM_SESSION_ID");
    command
}

fn policy(dir: &Path) -> PathBuf {
    let path = dir.join("pool-policy.json");
    std::fs::write(
        &path,
        r#"{"berth": {"channel": {"crosses": {"dev-berth-events@1": ["claim", "release"]}}}}"#,
    )
    .unwrap();
    path
}

fn claim(session: &str) -> FlowEvent {
    FlowEvent {
        action: ReaVerb::Cite,
        provider: AgentRef("human:matthew".into()),
        receiver: AgentRef("repo:ethosengine/elohim".into()),
        resource: atom_cid(&"berth".to_string()).unwrap(),
        quantity: Magnitude::Count {
            value: 1.0,
            unit: "run-note".into(),
        },
        process: None,
        in_scope_of: atom_cid(&"repo-scope".to_string()).unwrap(),
        fulfills: Vec::new(),
        satisfies: Vec::new(),
        occurred_at: "2026-10-23T15:28:09Z".into(),
        classified_as: vec![
            "run:observation".into(),
            ".".into(),
            "reason:claim".into(),
            "measure:dev-berth-events@1".into(),
            "env:kind=claim".into(),
            "env:resource=dev-integration".into(),
            format!("env:session={session}"),
        ],
    }
}

fn free_port() -> u16 {
    UdpSocket::bind("127.0.0.1:0")
        .and_then(|s| s.local_addr())
        .map(|a| a.port())
        .unwrap()
}

/// Devices A (the chain root) and B (bound), each with an endpoint row naming its peer key, and
/// the roster carried to B's checkout as git would carry it.
fn household() -> (TempDir, Device, Device) {
    let keys = TempDir::new().unwrap();
    let a = Device::new(&keys, "a");
    let b = Device::new(&keys, "b");
    let root = a.checkout.path();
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
    std::fs::create_dir_all(b.checkout.path().join(".eprfs/status/participants")).unwrap();
    std::fs::copy(root.join(&rel), b.checkout.path().join(&rel)).unwrap();
    (keys, a, b)
}

#[tokio::test(flavor = "multi_thread")]
async fn flow_fold_folds_a_devices_channel_root_once_and_status_reads_it() {
    let (keys, a, b) = household();
    let policy = policy(keys.path());
    let allow = CrossingAllowList::from_policy_file(
        &policy,
        &elohim_epr_cli::flow::station_crossing::shape_registry(),
    )
    .unwrap();
    let rules = eprfs_peer::Rules::from_policy_file(
        &policy,
        &elohim_epr_cli::flow::station_crossing::shape_registry(),
    )
    .unwrap();

    // B's own claim, and B's peer serving it.
    let mut b_store = SidecarFlowStore::open(b.checkout.path()).unwrap();
    let claim_cid = b_store.append(FlowRecord::Event(claim("sb"))).unwrap();
    let b_root = project_channel(&b_store, &allow).unwrap().root().clone();
    let port = free_port();
    let b_did = b.key.did_key();
    let b_signer = DeviceKey::load(&b.key_file).unwrap();
    let daemon = PeerDaemon::start(PeerConfig {
        key: PeerKey::load_or_generate(&b.peer_dir()).unwrap(),
        device: b_did.clone(),
        chain_root: a.key.did_key(),
        flow_root: b.checkout.path().to_path_buf(),
        roster: b
            .checkout
            .path()
            .join(format!(".eprfs/status/participants/{HANDLE}.jsonl")),
        state_dir: b.peer_dir(),
        rules,
        policy: Some(policy.clone()),
        relay: None,
        listen: Some(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)),
        peers: Vec::new(),
        signer: Arc::new(move |m: &[u8]| b_signer.sign(m)),
        verifier: Arc::new(|d: &str, m: &[u8], s: &[u8]| device_key::verify(d, m, s)),
        log: Arc::new(|_: &str| {}),
        payload_store: None,
        install: Default::default(),
        shapes: elohim_epr_cli::flow::station_crossing::shape_registry(),
        binding: Default::default(),
    })
    .await
    .unwrap();
    // The daemon projects on its first tick.
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;

    let peer = format!("{}@127.0.0.1:{port}", b.node_id());
    let root = b_root.to_string();
    let fold = |a: &Device| {
        a.epr(&[
            "flow",
            "fold",
            "--from",
            &b_did,
            "--root",
            &root,
            "--repo",
            a.root(),
            "--peer",
            &peer,
            "--policy",
            policy.to_str().unwrap(),
        ])
    };
    let out = fold(&a);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("1 appended"),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let folded: Vec<FlowEvent> = SidecarFlowStore::open(a.checkout.path())
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| via_device(e) == Some(b_did.as_str()))
        .collect();
    assert_eq!(folded.len(), 1);
    assert!(
        eprfs_peer::folded_from(&SidecarFlowStore::open(a.checkout.path()).unwrap(), &b_did)
            .unwrap()
            .contains(&claim_cid)
    );

    // Folding the same root again reads nothing it already holds and appends nothing.
    let again = fold(&a);
    let stdout = String::from_utf8_lossy(&again.stdout).to_string();
    assert!(again.status.success(), "{stdout}");
    assert!(stdout.contains("0 appended"), "{stdout}");
    assert_eq!(
        SidecarFlowStore::open(a.checkout.path())
            .unwrap()
            .events()
            .unwrap()
            .len(),
        1
    );

    daemon.shutdown().await;

    // A folded head in A's table is what status lists for B.
    let mut table = HeadTable::default();
    table.devices.insert(
        b_did.clone(),
        DeviceHead {
            seq: 4,
            root: b_root.clone(),
            at: 1,
            highest_at: None,
            folded: Default::default(),
            folded_at: 1,
            events_folded: 1,
            nack: Default::default(),
            coverage: None,
        },
    );
    // Connections A refused: three of B's (say after a Contest), and strangers' in one total.
    table.channel.refused_connections.insert(b.node_id(), 3);
    table.channel.refused_strangers = 2;
    // B's event list as A verified it, over half full.
    table.channel.event_lists.insert(
        b_did.clone(),
        eprfs_peer::EventList {
            events: 17_310,
            bytes: 2_371_491,
            limit: 4_194_304,
            at: 1,
            pace: Default::default(),
            parts: 2,
        },
    );
    // The store the daemon served from: status reads the artifact gate's counts from it.
    table.store = Some(StorePlace {
        root: a.checkout.path().to_path_buf(),
        log: a.checkout.path().join(".eprfs/status/flows.jsonl"),
    });
    let status_rules = Rules::from_policy_file(
        &policy,
        &elohim_epr_cli::flow::station_crossing::shape_registry(),
    )
    .unwrap();
    let status_digest = status_rules.digest();
    table.rules = Some(RulesState {
        digest: status_digest.clone(),
        policy: policy.clone(),
        loaded_at: 1,
        pending: None,
    });
    for index in 0..eprfs_peer::MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP + 2 {
        table.record_crossing_drop(
            status_digest.as_str(),
            &b_did,
            "dev-landing@1",
            &format!("kind-{index:02}"),
            100 + u64::try_from(index).unwrap(),
        );
    }
    table.record_crossing_drop("rules-old-a", &b_did, "measure", "kind", 10);
    table.record_crossing_drop("rules-old-a", &b_did, "measure", "kind", 11);
    table.record_crossing_drop("rules-old-b", "device-b", "measure", "kind", 20);
    table.record_crossing_drop("rules-old-c", "device-c", "measure", "kind", 30);
    table.save(&a.peer_dir()).unwrap();
    let mut recovery = PeerRecoveryStatus::default();
    recovery.devices.insert(
        b_did.clone(),
        DeviceRecoveryStatus {
            last_heard_at: Some(2_000),
            rejoins_since_head: 3,
            neighbor_up_after_last_join: false,
            last_probe: Some(ProbeStatus {
                ok: true,
                unsupported: true,
                at: 3_000,
            }),
            resubscriptions: 2,
            connection_resets: 1,
        },
    );
    std::fs::write(
        a.peer_dir().join(RECOVERY_STATUS_FILE),
        serde_json::to_vec_pretty(&recovery).unwrap(),
    )
    .unwrap();
    let status = a.epr(&["peer", "status", "--root", a.root(), "--json"]);
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    let devices = json["devices"].as_array().unwrap();
    assert_eq!(devices.len(), 1, "{json}");
    assert_eq!(devices[0]["device"], b_did);
    assert!(!json.to_string().contains("17310"), "{json}");
    assert_eq!(devices[0]["seq"], 4);
    assert_eq!(devices[0]["eventsFolded"], 1);
    assert_eq!(devices[0]["probeOk"], true);
    assert_eq!(devices[0]["probeUnsupported"], true);
    assert!(devices[0]["heardAgeS"].is_u64(), "{json}");
    assert!(devices[0]["foldedAgeS"].is_u64(), "{json}");
    assert_eq!(devices[0]["resubscriptions"], 2);
    assert_eq!(devices[0]["connectionResets"], 1);
    // Refused connections, by the device the roster names for the node id; strangers in a total.
    assert_eq!(
        json["refusedConnections"],
        serde_json::json!([{"nodeId": b.node_id(), "device": b_did, "count": 3}]),
        "{json}"
    );
    assert_eq!(json["refusedStrangers"], 2, "{json}");
    assert_eq!(json["crossingDrops"]["overflow"]["count"], 2, "{json}");
    assert_eq!(
        json["crossingDrops"]["evicted"],
        serde_json::json!([{"device": b_did, "count": 2, "lastSeen": 11}]),
        "{json}"
    );
    // No artifact was served or put in custody here (K12 design §4 exit counts).
    let gate = &json["artifactGate"];
    assert_eq!(gate["reachDraws"], 0, "{json}");
    assert_eq!(gate["rowDraws"], 0, "{json}");
    assert_eq!(gate["slotlessDesignated"], 0, "{json}");
    assert!(gate["since"].is_string(), "{json}");
    let text = a.epr(&["peer", "status", "--root", a.root()]);
    let text = String::from_utf8_lossy(&text.stdout).to_string();
    assert!(text.contains("artifact gate since"), "{text}");
    assert!(text.contains("head seq 4"), "{text}");
    assert!(
        text.contains(
            "event list 56% full: 2,371,491 of 4,194,304 bytes, 17,310 events (the fullest read \
             of its main list and 2 parts);"
        ),
        "{text}"
    );
    // A list that is split warns later than one that is not, so nothing is advised yet.
    assert!(!text.contains("Send fewer `berth say` notes"), "{text}");
    // A's own daemon has not measured A's list.
    assert!(text.contains("event list not measured yet"), "{text}");
    assert!(text.contains("HEARD "), "{text}");
    assert!(text.contains("FOLDED "), "{text}");
    assert!(text.contains("probe unsupported (older peer)"), "{text}");
    assert!(text.contains("resubscribes 2  reset attempts 1"), "{text}");
    assert!(
        text.contains("fold coverage unavailable; sibling events use legacy unbounded replay"),
        "{text}"
    );
    assert!(text.contains("refused connections"), "{text}");
    assert!(text.contains(": 3"), "{text}");
    assert!(text.contains("strangers: 2"), "{text}");
    assert!(
        text.contains("2 additional events beyond the 32 persisted crossing-drop rows"),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "2 earlier events from {}…{} under evicted rules",
            &b_did[..16],
            &b_did[b_did.len() - 4..]
        )),
        "{text}"
    );

    // The one B event starts at offset 0. A valid zero-length completed prefix leaves it beyond
    // head 4, and status names that incomplete fold instead of counting the event in readers.
    table.devices.get_mut(&b_did).unwrap().coverage = Some(FoldCoverage {
        events: 0,
        log_offset: 0,
    });
    table.save(&a.peer_dir()).unwrap();
    let incomplete = a.epr(&["peer", "status", "--root", a.root()]);
    let incomplete = String::from_utf8_lossy(&incomplete.stdout);
    assert!(
        incomplete.contains("events beyond head 4 not counted: fold incomplete"),
        "{incomplete}"
    );

    // A signed refusal joins only to our own events, even when a subject looks like provenance.
    let mut local = claim("sent");
    local.classified_as[1] = "via:subject".into();
    append(a.checkout.path(), [local]);
    let events = SidecarFlowStore::open(a.checkout.path())
        .unwrap()
        .events()
        .unwrap();
    let head = table.devices.get_mut(&b_did).unwrap();
    head.nack.refused = events.iter().map(|(cid, _)| cid.to_string()).collect();
    head.nack.refused_total = 3;
    table.save(&a.peer_dir()).unwrap();
    let status_json = || {
        let out = a.epr(&["peer", "status", "--root", a.root(), "--json"]);
        assert!(out.status.success());
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    assert_eq!(
        status_json()["devices"][0]["sentDrops"],
        serde_json::json!({
            "kinds": [{"measure":"dev-berth-events@1","kind":"claim","events":1}],
            "unmatched":1,"truncated":true
        })
    );
    let sent = a.epr(&["peer", "status", "--root", a.root()]);
    assert!(String::from_utf8_lossy(&sent.stdout)
        .contains("dropped 1 events of kind dev-berth-events@1/claim from this device"));
    table.devices.get_mut(&b_did).unwrap().nack = Default::default();
    table.save(&a.peer_dir()).unwrap();
    assert!(status_json()["devices"][0].get("sentDrops").is_none());

    // Nothing printed carries the peer key.
    let secret = std::fs::read(a.peer_dir().join(PeerKey::FILE_NAME)).unwrap();
    let hex: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    assert!(!text.contains(&hex) && !String::from_utf8_lossy(&status.stdout).contains(&hex));
}

#[test]
fn peer_status_names_duplicate_sender_records_that_disable_coverage() {
    let (_keys, a, b) = household();
    let b_did = b.key.did_key();
    let mut duplicate = claim("sb");
    duplicate
        .classified_as
        .push(format!("{}{}", eprfs_peer::VIA_SLOT, b_did));
    let mut store = SidecarFlowStore::open(a.checkout.path()).unwrap();
    store.append(FlowRecord::Event(duplicate.clone())).unwrap();
    store.append(FlowRecord::Event(duplicate)).unwrap();
    let log = a.checkout.path().join(".eprfs/status/flows.jsonl");

    let mut table = HeadTable::default();
    table.devices.insert(
        b_did.clone(),
        DeviceHead {
            seq: 1,
            root: eprfs_core::BlobCid::compute(b"duplicate-covered-root"),
            at: 1,
            highest_at: None,
            folded: Default::default(),
            folded_at: 1,
            events_folded: 1,
            nack: Default::default(),
            coverage: Some(FoldCoverage {
                events: 1,
                log_offset: std::fs::metadata(&log).unwrap().len(),
            }),
        },
    );
    table.store = Some(StorePlace {
        root: a.checkout.path().to_path_buf(),
        log,
    });
    table.save(&a.peer_dir()).unwrap();

    let status = a.epr(&["peer", "status", "--root", a.root()]);
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(
        text.contains(
            "coverage does not apply (record count 2 != covered 1 below offset; duplicate or \
             rewritten records): full replay"
        ),
        "{text}"
    );
    assert!(
        !text.contains("fold coverage unavailable; sibling events use legacy unbounded replay"),
        "{text}"
    );
}

#[test]
fn flow_fold_refuses_without_its_arguments_or_from_a_stranger() {
    let (keys, a, _b) = household();
    let out = a.epr(&[
        "flow",
        "fold",
        "--root",
        "bafyreiexample",
        "--repo",
        a.root(),
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--from"));

    let stranger = Device::new(&keys, "stranger");
    let out = a.epr(&[
        "flow",
        "fold",
        "--from",
        &stranger.key.did_key(),
        "--root",
        "bafyreigh2akiscaildcqabsyg3dfr6chu3fgpregiymsck7e7aqa4s52zy",
        "--repo",
        a.root(),
        "--policy",
        policy(keys.path()).to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not an admitted device"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn peer_answers_help_and_refuses_an_unknown_verb() {
    let out = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["peer", "--help"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("usage: epr peer"));
    let out = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["peer", "srve"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn flow_fold_refuses_while_this_devices_peer_serves() {
    let (keys, a, b) = household();
    // `epr peer serve` holds this lock for its lifetime; a fold dialling on the same node id
    // would confuse the other device's path to it.
    let _serving = elohim_epr_cli::peer::ServeLock::acquire(&a.peer_dir()).expect("lock");
    let out = a.epr(&[
        "flow",
        "fold",
        "--from",
        &b.key.did_key(),
        "--root",
        "bafyreigh2akiscaildcqabsyg3dfr6chu3fgpregiymsck7e7aqa4s52zy",
        "--repo",
        a.root(),
        "--peer",
        &format!("{}@127.0.0.1:9", b.node_id()),
        "--policy",
        policy(keys.path()).to_str().unwrap(),
    ]);
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    assert!(
        stderr.contains("epr peer serve (or another epr flow fold) is running"),
        "{stderr}"
    );
    assert!(stderr.contains("folds every newer head"), "{stderr}");
    // A second serve is refused the same way.
    assert!(elohim_epr_cli::peer::ServeLock::acquire(&a.peer_dir()).is_err());
}

#[test]
fn serve_check_takes_no_serve_lock_and_writes_nothing() {
    let (keys, a, _b) = household();
    let policy = policy(keys.path());
    let table = HeadTable {
        store: Some(StorePlace {
            root: a.checkout.path().to_path_buf(),
            log: a.checkout.path().join(".eprfs/status/flows.jsonl"),
        }),
        ..HeadTable::default()
    };
    table.save(&a.peer_dir()).unwrap();
    let heads = a.peer_dir().join(HeadTable::FILE_NAME);
    let heads_before = std::fs::read(&heads).unwrap();
    let modified_before = std::fs::metadata(&heads).unwrap().modified().unwrap();
    let key = a.peer_dir().join(PeerKey::FILE_NAME);
    let key_before = std::fs::read(&key).unwrap();
    let flows = a.checkout.path().join(".eprfs/status/flows.jsonl");
    assert!(!flows.exists());

    let _serving = elohim_epr_cli::peer::ServeLock::acquire(&a.peer_dir()).expect("held lock");
    let out = a.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--policy",
        policy.to_str().unwrap(),
        "--json",
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["flows"], "absent", "{result}");
    assert_eq!(std::fs::read(&heads).unwrap(), heads_before);
    assert_eq!(
        std::fs::metadata(&heads).unwrap().modified().unwrap(),
        modified_before
    );
    assert_eq!(std::fs::read(&key).unwrap(), key_before);
    assert!(!flows.exists(), "check never creates flows.jsonl");
    assert!(
        !a.config.path().join("epr-store/sessions").exists(),
        "check never records a daemon lease"
    );
}

/// Final review of 92d865561d: an ordinary serve of another checkout returns before daemon
/// startup opens or creates that checkout's flow log, and records no daemon lease.
#[test]
fn serve_of_another_checkout_returns_before_opening_its_log() {
    let (keys, a, _b) = household();
    let policy = policy(keys.path());
    let flows = a.checkout.path().join(".eprfs/status/flows.jsonl");
    assert!(!flows.exists());
    let out = a
        .command()
        .args([
            "peer",
            "serve",
            "--root",
            a.root(),
            "--policy",
            policy.to_str().unwrap(),
            "--listen",
            "127.0.0.1:0",
        ])
        .current_dir(std::env::temp_dir())
        .output()
        .expect("epr runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{stderr}");
    assert!(stderr.contains("names another checkout"), "{stderr}");
    assert!(!flows.exists(), "a foreign serve never creates the log");
    assert!(
        !a.config.path().join("epr-store/sessions").exists(),
        "a foreign serve records no daemon lease"
    );
}

/// A linked worktree of `main`, created with `git worktree add` under its own temp directory.
/// The roster is committed first, as a device's roster is tracked: a worktree reads it from its
/// own tree (participants/ stays per checkout) and the flow and actor logs from the device store.
fn linked_worktree(main: &Path) -> (TempDir, PathBuf) {
    git(main, &["add", ".eprfs/status/participants"]);
    git(main, &["commit", "-q", "-m", "roster"]);
    let parent = TempDir::new().unwrap();
    let worktree = parent.path().join("wt");
    git(
        main,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            worktree.to_str().unwrap(),
        ],
    );
    (parent, worktree)
}

/// A serve run from a linked worktree hands the daemon the device store (the main checkout's),
/// so the worktree's removable flow log is never created (review 2 of the one-note store,
/// finding 1).
#[test]
fn serve_from_a_linked_worktree_serves_the_device_store() {
    let (keys, a, _b) = household();
    let policy = policy(keys.path());
    let (_parent, worktree) = linked_worktree(a.checkout.path());
    let mut child = a
        .command()
        .args([
            "peer",
            "serve",
            "--root",
            worktree.to_str().unwrap(),
            "--policy",
            policy.to_str().unwrap(),
            "--listen",
            "127.0.0.1:0",
        ])
        .current_dir(&worktree)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("serve starts");
    let line = wait_for_serving(&mut child);
    assert!(
        line.starts_with(elohim_epr_cli::peer::SERVING_LINE),
        "{line:?}"
    );
    let table = HeadTable::load(&a.peer_dir()).unwrap();
    signal_and_wait(&mut child, libc::SIGTERM);
    let place = table.store.expect("the daemon records the store it serves");
    let main = a.checkout.path().canonicalize().unwrap();
    assert_eq!(place.root.canonicalize().unwrap(), main);
    assert!(main.join(".eprfs/status/flows.jsonl").is_file());
    assert!(
        !worktree.join(".eprfs/status/flows.jsonl").exists(),
        "the worktree's own log is never created"
    );
}

#[test]
fn doctor_exercise_answers_in_one_line_from_anywhere() {
    // Outside any checkout, with no device: the exercise needs nothing but the binary.
    let ok = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args(["doctor", "--exercise"])
        .current_dir(std::env::temp_dir())
        .output()
        .expect("epr runs");
    let stdout = String::from_utf8_lossy(&ok.stdout);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    // The line is made of the answers: a 32-byte agreed secret, the RFC 8032 test 1 signature
    // (its first eight bytes) and the three SQLite rows.
    assert!(
        stdout.starts_with(
            "exercise: ok (x25519 32-byte secret, ed25519 signature e5564300c360ac72, sqlite 3 rows)"
        ),
        "{stdout}"
    );
}

#[test]
fn serve_check_refuses_bad_heads_policy_and_an_off_roster_device() {
    let (keys, a, _b) = household();
    let valid_policy = policy(keys.path());
    std::fs::write(a.peer_dir().join(HeadTable::FILE_NAME), "{bad heads").unwrap();
    let bad_heads = a.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--policy",
        valid_policy.to_str().unwrap(),
    ]);
    assert_eq!(bad_heads.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&bad_heads.stderr).contains("heads-invalid"),
        "{}",
        String::from_utf8_lossy(&bad_heads.stderr)
    );

    HeadTable::default().save(&a.peer_dir()).unwrap();
    let bad_policy = keys.path().join("bad-policy.json");
    std::fs::write(&bad_policy, "{bad policy").unwrap();
    let refused = a.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--policy",
        bad_policy.to_str().unwrap(),
    ]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("policy-invalid"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );

    let stranger = Device::new(&keys, "off-roster");
    let off_roster = stranger.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--policy",
        valid_policy.to_str().unwrap(),
    ]);
    assert_eq!(off_roster.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&off_roster.stderr).contains("not-a-device"),
        "{}",
        String::from_utf8_lossy(&off_roster.stderr)
    );
}

#[test]
fn serve_check_blocks_malformed_or_inconsistent_device_state() {
    let (keys, a, b) = household();
    let policy = policy(keys.path());
    let roster = a
        .checkout
        .path()
        .join(format!(".eprfs/status/participants/{HANDLE}.jsonl"));
    let valid_roster = std::fs::read(&roster).unwrap();
    std::fs::write(&roster, "{malformed roster").unwrap();

    let malformed = a.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--handle",
        HANDLE,
        "--policy",
        policy.to_str().unwrap(),
    ]);
    assert_eq!(malformed.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&malformed.stderr).contains("invalid-device-state"),
        "{}",
        String::from_utf8_lossy(&malformed.stderr)
    );
    let malformed_without_handle = a.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--policy",
        policy.to_str().unwrap(),
    ]);
    assert_eq!(malformed_without_handle.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&malformed_without_handle.stderr).contains("invalid-device-state"),
        "{}",
        String::from_utf8_lossy(&malformed_without_handle.stderr)
    );

    let unterminated = valid_roster
        .strip_suffix(b"\n")
        .expect("fixture roster ends with a record terminator");
    std::fs::write(&roster, unterminated).unwrap();
    let unterminated_without_handle = a.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--policy",
        policy.to_str().unwrap(),
    ]);
    assert_eq!(unterminated_without_handle.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&unterminated_without_handle.stderr);
    assert!(stderr.contains("invalid-device-state"), "{stderr}");
    assert!(stderr.contains("unterminated record"), "{stderr}");

    std::fs::write(&roster, valid_roster).unwrap();
    device_key::write_root_pin(&a.key_file, HANDLE, &b.key.did_key()).unwrap();
    let inconsistent = a.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--handle",
        HANDLE,
        "--policy",
        policy.to_str().unwrap(),
    ]);
    assert_eq!(inconsistent.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&inconsistent.stderr).contains("invalid-device-state"),
        "{}",
        String::from_utf8_lossy(&inconsistent.stderr)
    );
}

#[test]
fn serve_check_reports_rules_skew_without_failing() {
    let (keys, a, _b) = household();
    let loaded_policy = policy(keys.path());
    let checked_policy = keys.path().join("checked-policy.json");
    std::fs::write(
        &checked_policy,
        r#"{"berth":{"resources":{"lane:":{"capacity":1,"scope":"steward"}},"channel":{"crosses":{"gate-verdict@1":["verdict"]}}}}"#,
    )
    .unwrap();
    let table = HeadTable {
        rules: Some(RulesState {
            digest: Rules::from_policy_file(
                &loaded_policy,
                &elohim_epr_cli::flow::station_crossing::shape_registry(),
            )
            .unwrap()
            .digest(),
            policy: loaded_policy,
            loaded_at: 1,
            pending: None,
        }),
        ..HeadTable::default()
    };
    table.save(&a.peer_dir()).unwrap();

    let out = a.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--policy",
        checked_policy.to_str().unwrap(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("rules: skew"),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn refused_start_writes_no_daemon_lease_or_stranger_peer_key() {
    let (keys, a, _b) = household();
    let policy = policy(keys.path());
    let empty_config = TempDir::new().unwrap();
    let empty_store = empty_config.path().join("store");
    let checked = command_for(&a.key_file, empty_config.path(), &empty_store)
        .args([
            "peer",
            "serve",
            "--check",
            "--root",
            a.root(),
            "--policy",
            policy.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(checked.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&checked.stderr).contains("peer-key-mismatch"),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    assert!(!empty_config.path().join("epr/peer/iroh.key").exists());
    assert!(!empty_store.join("sessions").exists());

    let out = command_for(&a.key_file, empty_config.path(), &empty_store)
        .args([
            "peer",
            "serve",
            "--root",
            a.root(),
            "--policy",
            policy.to_str().unwrap(),
            "--listen",
            "127.0.0.1:0",
        ])
        // An ordinary serve runs in the checkout it serves.
        .current_dir(a.checkout.path())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("peer-key-mismatch"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !empty_config.path().join("epr/peer/iroh.key").exists(),
        "serve never mints a key behind the roster"
    );
    assert!(
        !empty_store.join("sessions").exists(),
        "the key guard runs before record_running_daemon"
    );
}

#[test]
fn no_handle_refuses_clearly_when_the_device_stands_on_two_rosters() {
    let (keys, a, _b) = household();
    witness(
        a.checkout.path(),
        "human:ronald",
        "agent:orchestrator@claude-opus-5-5",
        "s2",
        "operator of this second fixture roster; present in this session",
        false,
        &a.key,
    )
    .unwrap();
    let policy = policy(keys.path());
    let out = a.epr(&[
        "peer",
        "serve",
        "--check",
        "--root",
        a.root(),
        "--policy",
        policy.to_str().unwrap(),
    ]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("invalid-device-state"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("more than one participant roster"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("--handle"));
}

#[test]
fn both_devices_report_a_refusal_then_recover_the_original_event_after_reload() {
    struct Serving(Child);
    impl Drop for Serving {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    fn start(device: &Device, port: u16, other: &Device, remote: u16) -> Serving {
        let policy = device.config.path().join("pool-policy.json");
        let mut child = Serving(
            device
                .command()
                .args([
                    "peer",
                    "serve",
                    "--root",
                    device.root(),
                    "--policy",
                    policy.to_str().unwrap(),
                    "--listen",
                    &format!("127.0.0.1:{port}"),
                    "--peer",
                    &format!("{}@127.0.0.1:{remote}", other.node_id()),
                ])
                .current_dir(device.checkout.path())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        assert!(!wait_for_serving(&mut child.0).is_empty());
        child
    }
    fn until(device: &Device, ready: impl Fn(&serde_json::Value) -> bool) -> serde_json::Value {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let out = device.epr(&["peer", "status", "--root", device.root(), "--json"]);
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let status = serde_json::from_slice(&out.stdout).unwrap();
            if ready(&status) {
                return status;
            }
            assert!(Instant::now() < deadline, "last status {status}");
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    let (_keys, a, b) = household();
    let narrow = a.config.path().join("pool-policy.json");
    std::fs::write(
        &narrow,
        r#"{"berth":{"channel":{"crosses":{"dev-berth-events@1":["release"]}}}}"#,
    )
    .unwrap();
    let broad = policy(b.config.path());
    let cid = SidecarFlowStore::open(b.checkout.path())
        .unwrap()
        .append(FlowRecord::Event(claim("original")))
        .unwrap();
    let folded = || {
        eprfs_peer::folded_from(
            &SidecarFlowStore::open(a.checkout.path()).unwrap(),
            &b.key.did_key(),
        )
        .unwrap()
        .contains(&cid)
    };
    let pa = free_port();
    let pb = (0..).map(|_| free_port()).find(|port| *port != pa).unwrap();
    let _receiver = start(&a, pa, &b, pb);
    let _sender = start(&b, pb, &a, pa);
    let before = until(&a, |s| s["crossingDrops"]["current"][0]["kind"] == "claim");
    let sent = until(&b, |s| {
        s["devices"][0]["sentDrops"]["kinds"][0]["kind"] == "claim"
    });
    assert_eq!(before["crossingDrops"]["current"][0]["count"], 1);
    assert_eq!(sent["devices"][0]["sentDrops"]["kinds"][0]["events"], 1);
    assert!(!folded());

    std::fs::copy(broad, narrow).unwrap();
    until(&a, |s| s["rules"]["digest"] == sent["rules"]["digest"]);
    // Move the head with a different event. The original must arrive by re-listing.
    append(b.checkout.path(), [claim("next")]);
    until(&b, |s| s["devices"][0]["sentDrops"].is_null() && folded());
    until(&a, |s| s["crossingDrops"]["current"][0].is_null());
}

fn spawn_serve(device: &Device, policy: &Path) -> Child {
    device
        .command()
        .args([
            "peer",
            "serve",
            "--root",
            device.root(),
            "--policy",
            policy.to_str().unwrap(),
            "--listen",
            "127.0.0.1:0",
        ])
        // An ordinary serve runs in the checkout it serves.
        .current_dir(device.checkout.path())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("serve starts")
}

fn wait_for_serving(child: &mut Child) -> String {
    let stdout = child.stdout.take().expect("piped stdout");
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let result = BufReader::new(stdout).read_line(&mut line).map(|_| line);
        let _ = send.send(result);
    });
    receive
        .recv_timeout(Duration::from_secs(10))
        .expect("serving line within 10 seconds")
        .expect("read serving line")
}

fn signal_and_wait(child: &mut Child, signal: i32) {
    // SAFETY: `child.id()` is the live child started by this test, and kill does not retain the pid.
    let sent = unsafe { libc::kill(child.id() as i32, signal) };
    assert_eq!(sent, 0, "send signal {signal}");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().expect("wait for serve") {
            assert!(status.success(), "serve exits cleanly on signal {signal}");
            return;
        }
        if Instant::now() >= deadline {
            child.kill().expect("kill timed-out serve");
            panic!("serve did not stop on signal {signal}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_serving_line_is_on_stdout_and_sigterm_sigint_stop_cleanly() {
    let (keys, a, _b) = household();
    let policy = policy(keys.path());
    for signal in [libc::SIGTERM, libc::SIGINT] {
        let mut child = spawn_serve(&a, &policy);
        let line = wait_for_serving(&mut child);
        assert!(
            line.starts_with(elohim_epr_cli::peer::SERVING_LINE),
            "stdout readiness line: {line:?}"
        );
        signal_and_wait(&mut child, signal);
    }
}

/// Every daemon lease in a device's epr store, with its bytes, in name order.
fn daemon_leases(device: &Device) -> Vec<(PathBuf, Vec<u8>)> {
    let dir = device.config.path().join("epr-store/sessions");
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut leases: Vec<_> = entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("daemon-"))
        })
        .map(|path| {
            let bytes = std::fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    leases.sort();
    leases
}

/// The refusal's stable first line exactly as `epr` prints it.
fn refusal_line() -> String {
    format!("epr peer: {}", elohim_epr_cli::peer::SERVE_LOCK_HELD_LINE)
}

/// One losing serve: exits the lock-held code, announces nothing, and returns its stderr.
fn lose(command: &mut Command) -> String {
    let out = command.output().expect("epr runs");
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert_eq!(
        out.status.code(),
        Some(i32::from(elohim_epr_cli::peer::EXIT_SERVE_LOCK_HELD)),
        "{stderr}"
    );
    assert!(
        out.stdout.is_empty(),
        "a refused serve never announces itself"
    );
    stderr
}

fn serve_command(device: &Device, policy: &Path) -> Command {
    let mut command = device.command();
    command.args([
        "peer",
        "serve",
        "--root",
        device.root(),
        "--policy",
        policy.to_str().unwrap(),
        "--listen",
        "127.0.0.1:0",
    ]);
    // An ordinary serve runs in the checkout it serves.
    command.current_dir(device.checkout.path());
    command
}

#[test]
fn a_second_serve_exits_lock_held_naming_the_holder_and_leaves_its_lease_intact() {
    let (keys, a, _b) = household();
    let policy = policy(keys.path());
    let mut first = spawn_serve(&a, &policy);
    wait_for_serving(&mut first);
    let before = daemon_leases(&a);
    assert_eq!(before.len(), 1, "the holder records one lease: {before:?}");
    let holder_lease = before[0].0.file_name().unwrap().to_string_lossy();
    assert!(
        holder_lease.starts_with(&format!("daemon-{}-", first.id())),
        "{holder_lease}"
    );
    let lock_file = a
        .peer_dir()
        .join(elohim_epr_cli::peer::ServeLock::FILE_NAME);
    let holder_record = std::fs::read(&lock_file).unwrap();
    assert!(
        String::from_utf8_lossy(&holder_record).starts_with(&format!("{} ", first.id())),
        "the holder records itself: {:?}",
        String::from_utf8_lossy(&holder_record)
    );

    for _ in 0..2 {
        let stderr = lose(&mut serve_command(&a, &policy));
        let mut lines = stderr.lines();
        // Line 1 never varies with the holder: it is what a supervisor's same-cause key reads.
        assert_eq!(lines.next(), Some(refusal_line().as_str()), "{stderr}");
        let holder = lines.next().unwrap_or_default();
        assert!(
            holder.contains(&format!("held by pid {}", first.id())),
            "{stderr}"
        );
        assert_eq!(daemon_leases(&a), before, "the loser writes no lease");
        assert_eq!(
            std::fs::read(&lock_file).unwrap(),
            holder_record,
            "the loser never rewrites the holder's record"
        );
    }

    signal_and_wait(&mut first, libc::SIGTERM);
}

#[test]
fn a_serve_against_a_lock_held_without_a_recorded_holder_writes_no_lease() {
    let (keys, a, _b) = household();
    let policy = policy(keys.path());
    let _held = elohim_epr_cli::peer::ServeLock::acquire(&a.peer_dir()).expect("lock");

    let stderr = lose(&mut serve_command(&a, &policy));

    let mut lines = stderr.lines();
    assert_eq!(
        lines.next(),
        Some(refusal_line().as_str()),
        "the same first line as a loss to a recorded holder: {stderr}"
    );
    assert!(
        lines.next().unwrap_or_default().contains("recorded no pid"),
        "{stderr}"
    );
    assert!(
        !a.config.path().join("epr-store/sessions").exists(),
        "a lost lock records no daemon lease"
    );
}

#[test]
fn relay_notices_never_precede_the_lock_refusal() {
    let (keys, a, _b) = household();
    let policy = policy(keys.path());
    let _held = elohim_epr_cli::peer::ServeLock::acquire(&a.peer_dir()).expect("lock");

    // Each relay source prints its own notice when serve reaches it: the THIRD-PARTY n0 line,
    // the legacy-variable deprecation, and (with neither set) the absent-Rulebook default.
    for (key, value) in [
        ("EPR_PEER_RELAYS", Some("n0")),
        ("EPR_PEER_RELAY_URL", Some("https://relay.example.test")),
        ("EPR_PEER_RELAYS", None),
    ] {
        let mut command = serve_command(&a, &policy);
        if let Some(value) = value {
            command.env(key, value);
        }
        let stderr = lose(&mut command);
        assert_eq!(
            stderr.lines().next(),
            Some(refusal_line().as_str()),
            "{key}={value:?}: {stderr}"
        );
        assert!(!stderr.contains("relay"), "{key}={value:?}: {stderr}");
    }
}

/// A berth record as T1 folds it, `via` another device when folded from it.
fn berth_record(
    kind: &str,
    resource: &str,
    session: &str,
    at: &str,
    via: Option<&str>,
) -> FlowEvent {
    let mut event = claim(session);
    event.classified_as = vec![
        "run:observation".into(),
        ".".into(),
        format!("reason:{kind}"),
        "measure:dev-berth-events@1".into(),
        format!("env:at={at}"),
        format!("env:claimed_at={at}"),
        format!("env:kind={kind}"),
        format!("env:resource={resource}"),
        format!("env:session={session}"),
    ];
    if let Some(device) = via {
        event.classified_as.push(format!("via:{device}"));
    }
    event
}

fn gate_verdict_record(
    project: &str,
    closure: &str,
    commit: &str,
    success: bool,
    via: Option<&str>,
) -> FlowEvent {
    let mut event = claim("gate");
    event.classified_as = vec![
        "run:observation".into(),
        ".".into(),
        "reason:verdict".into(),
        "measure:gate-verdict@1".into(),
        format!("env:project={project}"),
        format!("env:closure={closure}"),
        format!("env:commit={commit}"),
        format!("env:success={success}"),
        "env:seconds=12".into(),
        "env:attestationId=bafyattestation".into(),
        "env:agentId=agent-key".into(),
    ];
    if let Some(device) = via {
        event.classified_as.push(format!("via:{device}"));
    }
    event
}

fn attestation_enrichment_record(device: &str) -> FlowEvent {
    let mut event = claim("enrichment");
    event.resource = atom_cid(&"enriched-verdict".to_string()).unwrap();
    event.provider = AgentRef(device.to_string());
    event.classified_as = vec![
        "run:observation".into(),
        ".".into(),
        "reason:re-executed".into(),
        "measure:attestation-enrichment@1".into(),
        "value:1".into(),
        "unit:enrichments".into(),
        "env:closure=closure-a".into(),
        "env:commit=commit-a".into(),
        format!("env:device={device}"),
        "env:kind=re-executed".into(),
        "env:method=gate-v3/judge-v1".into(),
        "env:outcome=green".into(),
        "env:project=eprfs".into(),
        "env:verdict=bafyverdict".into(),
    ];
    event
}

fn landing_record(
    kind: &str,
    intent: &str,
    change: &str,
    env: &[(&str, &str)],
    via: Option<&str>,
) -> FlowEvent {
    let mut event = claim("landing");
    event.action = match kind {
        "landed" => ReaVerb::Produce,
        "dismiss" => ReaVerb::Dismiss,
        _ => ReaVerb::Cite,
    };
    event.resource = intent.parse().unwrap();
    event.quantity = Magnitude::Count {
        value: 1.0,
        unit: "dev-landing".into(),
    };
    event.classified_as = vec![
        format!("dev-landing:{kind}"),
        change.into(),
        format!("reason:{kind}"),
        "measure:dev-landing@1".into(),
        "value:1".into(),
        "unit:landings".into(),
    ];
    event
        .classified_as
        .extend(env.iter().map(|(key, value)| format!("env:{key}={value}")));
    if let Some(device) = via {
        event.classified_as.push(format!("via:{device}"));
    }
    event
}

fn intent_atom(
    root: &Path,
    change: &str,
    tree: &str,
    base: &str,
    closures: &[(&str, &str)],
    class: &str,
    supersedes: Option<&str>,
) -> String {
    let mut slots = vec![
        "dev-landing:intent".into(),
        change.into(),
        format!("tree:{tree}"),
        format!("base:{base}"),
        format!("class:{class}"),
    ];
    slots.extend(
        closures
            .iter()
            .map(|(project, closure)| format!("closure:{project}={closure}")),
    );
    if let Some(prior) = supersedes {
        slots.push(format!("supersedes:{prior}"));
    }
    let atom = FlowRecord::Intent(Intent {
        action: ReaVerb::Produce,
        resource_spec: ResourceSpec {
            classified_as: slots,
            quantity: None,
        },
        in_scope_of: elohim_epr_cli::flow::repository_scope(root).unwrap(),
        raised_by: AgentRef("human:fixture".into()),
    });
    let cid = atom.cid().unwrap();
    let mut store = SidecarFlowStore::open(root).unwrap();
    store.append(atom).unwrap();
    store
        .append(FlowRecord::Event(landing_record(
            "raise",
            &cid.to_string(),
            change,
            &[
                ("at", "1792769289.123"),
                ("chain_len", "0"),
                ("change", change),
                ("dseq", "1"),
                ("predicted_base", "dev"),
                ("tree", tree),
            ],
            None,
        )))
        .unwrap();
    cid.to_string()
}

fn steward_policy(dir: &Path) -> PathBuf {
    let policy = dir.join("steward-policy.json");
    std::fs::write(
        &policy,
        r#"{"berth": {"resources": {"cargo": 2,
              "dev-integration": {"capacity": 1, "scope": "steward"},
              "lane:": {"capacity": 1, "scope": "steward"}},
            "channel": {"confirm_wait_s": 10,
              "crosses": {"dev-berth-events@1": ["claim", "release"],
                "dev-landing@1": ["intent", "landed", "withdraw", "dismiss", "misses", "carry", "grant", "carried"],
                "gate-verdict@1": ["verdict"]}}}}"#,
    )
    .unwrap();
    policy
}

fn leases_json(device: &Device, root: &str, policy: &Path) -> serde_json::Value {
    let out = device.epr(&[
        "peer",
        "leases",
        "--json",
        "--root",
        root,
        "--policy",
        policy.to_str().unwrap(),
    ]);
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(out.status.success(), "{stderr}");
    serde_json::from_slice(&out.stdout).unwrap()
}

fn append(root: &Path, events: impl IntoIterator<Item = FlowEvent>) {
    let mut store = SidecarFlowStore::open(root).unwrap();
    for event in events {
        store.append(FlowRecord::Event(event)).unwrap();
    }
}

#[test]
fn peer_leases_prints_the_steward_view_while_serve_holds_its_lock() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    // B has folded A's claim on dev-integration; its own cargo claim is container-scoped.
    let a_did = a.key.did_key();
    append(
        b.checkout.path(),
        [
            berth_record(
                "claim",
                "dev-integration",
                "claude-1",
                "1792769289.000",
                Some(&a_did),
            ),
            berth_record("claim", "cargo", "codex-1", "1792769290.000", None),
        ],
    );
    // A moored claude-1 (a mooring names no resource), folded into B's store too.
    let mut moored = berth_record("moor", "", "claude-1", "1792769288.000", Some(&a_did));
    moored
        .classified_as
        .retain(|slot| !slot.starts_with("env:resource=") && !slot.starts_with("env:claimed_at="));
    append(b.checkout.path(), [moored]);
    // The view reads the store and the head table only: it answers while serve runs.
    let _serving = elohim_epr_cli::peer::ServeLock::acquire(&b.peer_dir()).expect("lock");
    let view = leases_json(&b, b.root(), &policy);
    // The other devices, read from B's fold: A, with claude-1 moored and no head folded yet.
    assert_eq!(
        view["others"],
        serde_json::json!({
            a_did.clone(): {
                "seq": null,
                "last_seen": null,
                "moorings": {"claude-1": 1_792_769_288_000u64}
            }
        }),
        "{view}"
    );
    assert!(view["now"].as_u64().is_some(), "{view}");
    assert_eq!(view["confirm_wait_s"], 10);
    assert_eq!(view["standing"], "device");
    assert_eq!(view["device"], b.key.did_key());
    // No daemon has served here yet, so the channel store is the checkout's own.
    assert_eq!(
        view["store"],
        b.checkout.path().canonicalize().unwrap().to_str().unwrap()
    );
    assert_eq!(view["seen"], serde_json::json!({}));
    assert_eq!(
        view["dev-integration"],
        serde_json::json!({
            "verdict": "held_by",
            "device": a_did,
            "session": "claude-1",
            "since": 1_792_769_289_000u64,
            "override": false
        })
    );
    assert!(view.get("cargo").is_none(), "container-scoped: {view}");
}

#[test]
fn peer_leases_never_observes_release_without_replacement_claim_batch() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let a_did = a.key.did_key();
    let mut moored = berth_record("moor", "", "claude-1", "1792769288.000", Some(&a_did));
    moored
        .classified_as
        .retain(|slot| !slot.starts_with("env:resource=") && !slot.starts_with("env:claimed_at="));
    append(
        b.checkout.path(),
        [
            moored,
            berth_record(
                "claim",
                "dev-integration",
                "claude-1",
                "1792769289.000",
                Some(&a_did),
            ),
        ],
    );

    let initial = leases_json(&b, b.root(), &policy);
    assert_eq!(initial["dev-integration"]["session"], "claude-1");

    let root = b.checkout.path().to_path_buf();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let (go_tx, go_rx) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        let padding = "x".repeat(8 * 1024 * 1024);
        let mut release = berth_record(
            "release",
            "dev-integration",
            "claude-1",
            "1792769290.000",
            Some(&a_did),
        );
        release
            .classified_as
            .retain(|slot| !slot.starts_with("env:claimed_at="));
        release
            .classified_as
            .push("env:claimed_at=1792769289.000".into());
        release
            .classified_as
            .push(format!("test-padding:{padding}"));
        let mut replacement = berth_record(
            "claim",
            "dev-integration",
            "claude-2",
            "1792769291.000",
            Some(&a_did),
        );
        replacement
            .classified_as
            .push(format!("test-padding:{padding}"));
        ready_tx.send(()).unwrap();
        go_rx.recv().unwrap();
        SidecarFlowStore::open(&root)
            .unwrap()
            .transaction()
            .unwrap()
            .append_batch(vec![
                FlowRecord::Event(release),
                FlowRecord::Event(replacement),
            ])
            .unwrap();
    });
    ready_rx.recv().unwrap();
    go_tx.send(()).unwrap();

    let mut samples = 0;
    while !writer.is_finished() {
        let view = leases_json(&b, b.root(), &policy);
        let session = view["dev-integration"]["session"].as_str();
        assert!(
            matches!(session, Some("claude-1" | "claude-2")),
            "lease reader observed a released-but-not-reclaimed batch prefix: {view}"
        );
        samples += 1;
    }
    writer.join().unwrap();
    assert!(samples > 0, "reader process must overlap the writer");
    let final_view = leases_json(&b, b.root(), &policy);
    assert_eq!(final_view["dev-integration"]["session"], "claude-2");
}

#[test]
fn peer_verdicts_pairs_only_recognized_producer_classes() {
    let (_keys, a, b) = household();
    let records = ["x86-64-v2", "private", ""].map(|class| {
        let mut e = gate_verdict_record("eprfs", "key", LANDING_TREE, true, Some(&a.key.did_key()));
        if !class.is_empty() {
            e.classified_as.push(format!("env:hostClass={class}"));
        }
        e
    });
    append(b.checkout.path(), records);
    let out = b.epr(&[
        "peer",
        "verdicts",
        "--project",
        "eprfs",
        "--closure",
        "key",
        "--json",
        "--root",
        b.root(),
    ]);
    assert!(out.status.success());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["hostClass"], "x86-64-v2");
    assert!(matches!(
        rows[0]["consumerClass"].as_str(),
        None | Some("x86-64-v2" | "x86-64-v2,x86-64-v3")
    ));
    for row in &rows[1..] {
        assert!(row.get("hostClass").is_none() && row.get("consumerClass").is_none());
    }
}

#[test]
fn peer_verdicts_reads_only_matching_folded_admitted_siblings() {
    let (keys, a, b) = household();
    let a_did = a.key.did_key();
    let stranger = Device::new(&keys, "stranger-verdict");
    // A's record naming closure-x and then closure-a: inconsistent with itself, so no verdict
    // (a last-value-wins read would have matched closure-a).
    let mut twice = gate_verdict_record("eprfs", "closure-x", LANDING_TREE, true, Some(&a_did));
    twice.classified_as.push("env:closure=closure-a".into());
    append(b.checkout.path(), [twice]);
    let mut observed = gate_verdict_record(
        "eprfs",
        "closure-a",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        true,
        Some(&a_did),
    );
    observed.classified_as[1] = "via:subject".into();
    observed
        .classified_as
        .push("env:observedAt=2026-10-23T16:30:45Z".into());
    append(
        b.checkout.path(),
        [
            observed,
            gate_verdict_record("eprfs", "closure-a", "HEAD", true, Some(&a_did)),
            gate_verdict_record("eprfs", "closure-a", "--stat", true, Some(&a_did)),
            gate_verdict_record(
                "eprfs",
                "closure-a",
                "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                true,
                Some(&a_did),
            ),
            gate_verdict_record("eprfs", "closure-b", "commit-b", false, Some(&a_did)),
            gate_verdict_record("eprfs", "closure-a", LANDING_TREE, false, None),
            gate_verdict_record(
                "eprfs",
                "closure-a",
                LANDING_TREE,
                false,
                Some(&stranger.key.did_key()),
            ),
        ],
    );
    let out = b.epr(&[
        "peer",
        "verdicts",
        "--project",
        "eprfs",
        "--closure",
        "closure-a",
        "--json",
        "--root",
        b.root(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        rows,
        serde_json::json!([
            {
                "device": a_did.clone(),
                "project": "eprfs",
                "closure": "closure-a",
                "commit": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "success": true,
                "seconds": 12.0,
                "attestationId": "bafyattestation",
                "agentId": "agent-key",
                "at": "2026-10-23T15:28:09Z",
                "observedAt": "2026-10-23T16:30:45Z"
            },
            {
                "device": a_did,
                "project": "eprfs",
                "closure": "closure-a",
                "commit": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
                "success": true,
                "seconds": 12.0,
                "attestationId": "bafyattestation",
                "agentId": "agent-key",
                "at": "2026-10-23T15:28:09Z",
                "observedAt": null
            }
        ])
    );

    let human = b.epr(&[
        "peer",
        "verdicts",
        "--project",
        "eprfs",
        "--closure",
        "closure-a",
        "--root",
        b.root(),
    ]);
    assert!(human.status.success());
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(
        text.contains("judged commit date: 2026-10-23T15:28:09Z"),
        "{text}"
    );
    assert!(text.contains("observed: 2026-10-23T16:30:45Z"), "{text}");
    assert!(text.contains("observed: unknown"), "{text}");

    // A local enrichment is a separate measure and cannot alter the sibling-verdict projection.
    append(
        b.checkout.path(),
        [attestation_enrichment_record(&b.key.did_key())],
    );
    let after = b.epr(&[
        "peer",
        "verdicts",
        "--project",
        "eprfs",
        "--closure",
        "closure-a",
        "--json",
        "--root",
        b.root(),
    ]);
    assert!(
        after.status.success(),
        "{}",
        String::from_utf8_lossy(&after.stderr)
    );
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&after.stdout).unwrap(),
        rows
    );
}

/// The two real folded gate-verdict records, embedded by name: a gate that runs this test keys
/// on these two files and never on the whole fixtures directory.
const REAL_TYPED: &str = include_str!("fixtures/produce-fbac5e8a8.folded.json");
const REAL_LEGACY: &str = include_str!("fixtures/legacy-cite-fbac5e8a8.folded.json");

/// A real folded gate-verdict record (`tests/fixtures/<name>`), re-folded as if from `via`.
fn real_verdict(name: &str, via: &str) -> FlowEvent {
    let folded = match name {
        "produce-fbac5e8a8.folded.json" => REAL_TYPED,
        "legacy-cite-fbac5e8a8.folded.json" => REAL_LEGACY,
        other => panic!("{other} is not an embedded fixture"),
    };
    let value: serde_json::Value = serde_json::from_str(folded).unwrap();
    let FlowRecord::Event(mut event) = serde_json::from_value(value["record"].clone()).unwrap()
    else {
        panic!("{name} is not an event");
    };
    let last = event.classified_as.last_mut().unwrap();
    assert!(last.starts_with("via:"), "{last}");
    *last = format!("via:{via}");
    event
}

fn env_slot<'a>(event: &'a FlowEvent, name: &str) -> &'a str {
    let prefix = format!("env:{name}=");
    event
        .classified_as
        .iter()
        .find_map(|slot| slot.strip_prefix(prefix.as_str()))
        .unwrap()
}

fn set_env_slot(event: &mut FlowEvent, name: &str, value: &str) {
    let prefix = format!("env:{name}=");
    let slot = event
        .classified_as
        .iter_mut()
        .find(|slot| slot.starts_with(&prefix))
        .unwrap();
    *slot = format!("{prefix}{value}");
}

fn position(haystack: &[u8], needle: &[u8]) -> usize {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
        .unwrap()
}

/// The real typed record's brit note re-signed by `key` (its `computedBy` and `env:agentId` now
/// naming `key`), every length unchanged, so the rest of the record still verifies.
fn resigned_by(mut event: FlowEvent, key: &DeviceKey) -> FlowEvent {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let old_agent = env_slot(&event, "agentId").to_string();
    let new_agent: String = key
        .public_key_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut note = b64.decode(env_slot(&event, "derivationBytes")).unwrap();
    let at = position(&note, old_agent.as_bytes());
    note[at..at + 64].copy_from_slice(new_agent.as_bytes());
    let multikey = elohim_epr::signature::Multikey::ed25519(&key.public_key_bytes());
    let at = position(&note, &[0x58, 0x22, 0xed, 0x01]) + 2;
    note[at..at + 34].copy_from_slice(multikey.as_bytes());
    let body_at = position(&note, b"\x64body\x59") + 6;
    let len = usize::from(u16::from_be_bytes([note[body_at], note[body_at + 1]]));
    let body = note[body_at + 2..body_at + 2 + len].to_vec();
    let transcript = elohim_epr::signature::signing_transcript(
        b"brit:derivation@2:",
        2,
        0,
        multikey.as_bytes(),
        &body,
    )
    .unwrap();
    let sig_at = position(&note, b"\x63sig\x58\x40") + 6;
    note[sig_at..sig_at + 64].copy_from_slice(&key.sign(&transcript));
    set_env_slot(&mut event, "derivationBytes", &b64.encode(&note));
    set_env_slot(
        &mut event,
        "derivationNote",
        &elohim_epr::cid::compute_cid(&note).to_string(),
    );
    set_env_slot(&mut event, "agentId", &new_agent);
    event
}

#[test]
fn peer_verdicts_carries_a_typed_produce_derivation_and_leaves_legacy_rows_unchanged() {
    const CLOSURE: &str = "44abca5ba58ab67a8c17453ffd8da44650807bdd895c10d98be8af9d185bd84a";
    const OUTPUT: &str = "bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y";
    let (_keys, a, b) = household();
    let a_did = a.key.did_key();
    let legacy = real_verdict("legacy-cite-fbac5e8a8.folded.json", &a_did);
    let typed = real_verdict("produce-fbac5e8a8.folded.json", &a_did);
    let own_key = resigned_by(typed.clone(), &a.key);
    let mut tampered = typed.clone();
    set_env_slot(&mut tampered, "derivationMethod", OUTPUT);
    let mut without_via = own_key.clone();
    without_via.classified_as.pop();
    let own_key_produce = atom_cid(&without_via).unwrap().to_string();
    append(
        b.checkout.path(),
        [legacy, typed, own_key.clone(), tampered],
    );
    let out = b.epr(&[
        "peer",
        "verdicts",
        "--project",
        "orchestrator",
        "--closure",
        CLOSURE,
        "--json",
        "--root",
        b.root(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let rows: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let rows = rows.as_array().unwrap();
    assert_eq!(rows.len(), 4, "{rows:#?}");
    // The legacy row is exactly what the reader printed before typed records existed.
    assert_eq!(
        rows[0],
        serde_json::json!({
            "device": a_did,
            "project": "orchestrator",
            "closure": CLOSURE,
            "commit": "fbac5e8a8a0f47e61abee09f35d0693c9621cc80",
            "success": true,
            "seconds": 253.0,
            "attestationId": "bafyreift64ech5esit34ayduswsqh3w4wr5lixjiql5irh5zbx7twsk7gy",
            "at": "2026-12-12T05:32:30Z",
            "observedAt": "2026-12-12T05:37:26Z"
        })
    );
    // The real note, signed by its own brit key and claimed by the record's agentId.
    let real = &rows[1]["derivation"];
    assert_eq!(rows[1].get("derivationRefused"), None, "{:#}", rows[1]);
    assert_eq!(
        real["produce"],
        "bafyreibixmazygouqpmcn3fkn7khrfwctcsughr55htaunuecc7j4c22ye"
    );
    assert_eq!(real["output"], OUTPUT);
    assert_eq!(real["signerBinding"], "channel-claim");
    assert_eq!(
        real["signer"],
        "ed011fc315045b0ca83bc916e6d2881838df4d86852607cf6d9ede4f65e778f69077"
    );
    assert_eq!(real["inputForm"], "projected");
    assert_eq!(real["basis"], "computed");
    assert_eq!(real["deterministic"], true);
    assert_eq!(
        real["result"]["commit"],
        "fbac5e8a8a0f47e61abee09f35d0693c9621cc80"
    );
    // Re-signed by the folded-from device's own key.
    let own = &rows[2]["derivation"];
    assert_eq!(own["signerBinding"], "device-key", "{:#}", rows[2]);
    assert_eq!(own["produce"], own_key_produce);
    assert_eq!(own["note"], env_slot(&own_key, "derivationNote"));
    // The roster's own answer, beside `signerBinding` and never in its place: no row names the
    // brit key, and A's device key is A's by its genesis row.
    assert_eq!(
        rows[1]["signerRead"],
        serde_json::json!({"answer": "unbound-signer"})
    );
    let genesis = SidecarRoster::open(b.checkout.path(), HANDLE)
        .unwrap()
        .read()
        .unwrap()
        .rows()[0]
        .0
        .to_string();
    assert_eq!(
        rows[2]["signerRead"],
        serde_json::json!({"answer": "one-device", "device": a_did, "rowCid": genesis})
    );
    assert_eq!(rows[3].get("signerRead"), None, "{:#}", rows[3]);
    // A typed record that does not hold keeps its row and names why, with no derivation.
    assert_eq!(rows[3].get("derivation"), None, "{:#}", rows[3]);
    assert!(
        rows[3]["derivationRefused"]
            .as_str()
            .unwrap()
            .starts_with("method-mismatch"),
        "{:#}",
        rows[3]
    );
    for row in rows {
        assert_eq!(
            row["agentId"].as_str().is_some(),
            row != &rows[0],
            "{row:#}"
        );
    }
}

/// A roster row binding the key `clone` to `device`, signed by both.
fn signer_binding(root: &DeviceKey, device: &DeviceKey, clone: &DeviceKey) -> ParticipantRow {
    let mut row = ParticipantRow::SignerBinding {
        handle: HANDLE.into(),
        chain_root: root.did_key(),
        device: device.did_key(),
        signer: clone.did_key(),
        sig_a: String::new(),
        sig_b: String::new(),
        nonce: "nonce-1".into(),
    };
    let message = row.signing_message().unwrap();
    let sign = |key: &DeviceKey| -> String {
        key.sign(&message)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    };
    if let ParticipantRow::SignerBinding { sig_a, sig_b, .. } = &mut row {
        *sig_a = sign(device);
        *sig_b = sign(clone);
    }
    row
}

/// A clone's own signing key reads as its device's once a roster row binds it, and as contested
/// once a second device claims it. `signerBinding` says `channel-claim` throughout.
#[test]
fn peer_verdicts_says_whose_key_signed_a_derivation() {
    let (keys, a, b) = household();
    let (a_did, b_did) = (a.key.did_key(), b.key.did_key());
    let clone = DeviceKey::load_or_generate(&keys.path().join("clone").join("key.seed")).unwrap();
    let typed = real_verdict("produce-fbac5e8a8.folded.json", &a_did);
    append(b.checkout.path(), [resigned_by(typed, &clone)]);
    let verdicts = |extra: &[&str]| -> String {
        let mut args = vec!["peer", "verdicts", "--project", "orchestrator"];
        args.extend(["--closure", REAL_CLOSURE, "--root", b.root()]);
        args.extend(extra);
        let out = b.epr(&args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };
    let signer_read = || -> serde_json::Value {
        let rows: serde_json::Value = serde_json::from_str(&verdicts(&["--json"])).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 1, "{rows:#}");
        assert_eq!(rows[0]["derivation"]["signerBinding"], "channel-claim");
        rows[0]["signerRead"].clone()
    };
    let roster = SidecarRoster::open(b.checkout.path(), HANDLE).unwrap();

    assert_eq!(
        signer_read(),
        serde_json::json!({"answer": "unbound-signer"})
    );
    assert!(verdicts(&[]).contains("  signer: unbound-signer"));

    let by_a = roster
        .append(signer_binding(&a.key, &a.key, &clone))
        .unwrap()
        .to_string();
    assert_eq!(
        signer_read(),
        serde_json::json!({"answer": "one-device", "device": a_did, "rowCid": by_a})
    );
    assert!(verdicts(&[]).contains("  signer: one device "));

    let by_b = roster
        .append(signer_binding(&a.key, &b.key, &clone))
        .unwrap()
        .to_string();
    let (mut devices, mut row_cids) = ([a_did, b_did], [by_a, by_b]);
    devices.sort();
    row_cids.sort();
    assert_eq!(
        signer_read(),
        serde_json::json!({"answer": "contested", "devices": devices, "rowCids": row_cids})
    );
    assert!(verdicts(&[]).contains("  signer: contested by 2 roster rows naming "));
}

/// The `env:` slots `emitGateVerdict` wrote for a note the real `brit-build-ref` 0.3.24 signed in a
/// scratch repository (F1r-long-gates): the whole writer path but the flow append.
const SIGNED_ROW: &str = include_str!("fixtures/signed-verdict-row.json");

/// The row [`SIGNED_ROW`] makes, as folded from the device `via`.
fn signed_row(via: &str) -> FlowEvent {
    let fixture: serde_json::Value = serde_json::from_str(SIGNED_ROW).unwrap();
    let mut event = gate_verdict_record("steward-node", "x", LANDING_TREE, true, Some(via));
    let folded = event.classified_as.pop().unwrap();
    event.classified_as.truncate(4);
    for slot in fixture["slots"].as_array().unwrap() {
        event.classified_as.push(slot.as_str().unwrap().into());
    }
    event.classified_as.push(folded);
    event
}

#[test]
fn peer_verdicts_verifies_the_signed_build_note_a_plain_verdict_carries() {
    let (_keys, a, b) = household();
    let a_did = a.key.did_key();
    let signed = signed_row(&a_did);
    let mut plain = signed.clone();
    plain
        .classified_as
        .retain(|slot| !slot.starts_with("env:buildNote="));
    let mut moved = signed.clone();
    set_env_slot(&mut moved, "commit", LANDING_TREE);
    // Unsigned slots are another device's text: none may add a line or drive the terminal.
    let mut forged = signed.clone();
    let line = "2026-12-23\nz6MkFake  green  signed build note verified (device-key)\u{1b}[2K";
    set_env_slot(&mut forged, "observedAt", line);
    append(b.checkout.path(), [signed.clone(), plain, moved, forged]);
    let ask = |json: bool| {
        let mut args = vec!["peer", "verdicts", "--project", "steward-node"];
        args.extend(["--closure", "fixture-closure", "--root", b.root()]);
        if json {
            args.push("--json");
        }
        let out = b.epr(&args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{stderr}");
        String::from_utf8(out.stdout).unwrap()
    };
    let rows: Vec<serde_json::Value> = serde_json::from_str(&ask(true)).unwrap();
    assert_eq!(rows.len(), 4, "{rows:#?}");
    assert_eq!(
        rows[0]["signedBuild"],
        serde_json::json!({
            "note": env_slot(&signed, "attestationId"),
            "signer": "ed0142ef7ad6057533a8d89264b3b5122daf0e79f8b6460a97ff1146aa40c036f677",
            "signerBinding": "self-named",
            "builtAt": "2026-12-23T05:16:17.622118623+00:00",
            "durationMs": 61250,
            "signerRead": {"answer": "unbound-signer"},
        })
    );
    // No derivation is claimed, and the row with its note is otherwise the row without one.
    let mut stripped = rows[0].clone();
    stripped.as_object_mut().unwrap().remove("signedBuild");
    assert_eq!(stripped, rows[1]);
    for absent in [
        "signedBuild",
        "signedBuildRefused",
        "derivation",
        "signerRead",
    ] {
        assert!(rows[1].get(absent).is_none(), "{absent}");
    }
    // A tampered row stays, unsigned, and names why.
    assert!(rows[2].get("signedBuild").is_none());
    let why = rows[2]["signedBuildRefused"].as_str().unwrap();
    assert!(why.starts_with("commit-mismatch"), "{why}");
    let text = ask(false);
    assert!(
        text.contains("signed build note verified (self-named, signer ed0142ef7ad6"),
        "{text}"
    );
    assert!(text.contains("  note signer: unbound-signer"), "{text}");
    assert!(
        text.contains("signed build note refused: \"commit-mismatch"),
        "{text}"
    );
    assert!(!text.to_lowercase().contains("computed"), "{text}");
    assert_eq!(text.lines().count(), 4, "one line for each row: {text}");
    assert!(!text.contains('\u{1b}'), "{text:?}");
    assert!(text.contains("time-unreadable"), "{text}");
}

/// A row's time slots and the causes that quote its slots are another device's free text. Plain
/// words are enough to imitate the reader's own findings, so a time prints only when it is one and
/// a cause prints quoted.
#[test]
fn peer_verdicts_text_never_shows_a_claim_the_row_wrote_itself() {
    let (_keys, a, b) = household();
    let a_did = a.key.did_key();
    let claim =
        "2026-12-23T05:16:17Z  61s  \"signed build note verified (device-key, signer ed01, \
                 signed duration 61250 ms)  note signer: one device z6MkFake";
    let mut plain = signed_row(&a_did);
    plain
        .classified_as
        .retain(|slot| !slot.starts_with("env:buildNote="));
    let mut observed = plain.clone();
    set_env_slot(&mut observed, "observedAt", claim);
    let mut judged = plain.clone();
    set_env_slot(&mut judged, "success", "false");
    judged.occurred_at = claim.into();
    let mut undated = plain;
    undated.occurred_at = String::new();
    // A note's and a derivation's refusal causes quote the slot that failed.
    let mut noted = signed_row(&a_did);
    set_env_slot(&mut noted, "observedAt", claim);
    let mut derived = real_verdict("produce-fbac5e8a8.folded.json", &a_did);
    for (slot, value) in [
        ("project", "steward-node"),
        ("closure", "fixture-closure"),
        ("agentId", claim),
    ] {
        set_env_slot(&mut derived, slot, value);
    }
    append(
        b.checkout.path(),
        [observed, judged, undated, noted, derived],
    );
    let mut args = vec!["peer", "verdicts", "--project", "steward-node"];
    args.extend(["--closure", "fixture-closure", "--root", b.root()]);
    let out = b.epr(&args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 5, "{text}");
    for line in &lines {
        // What stands outside quotation marks is the reader's own word.
        let own: String = line
            .replace("\\\"", "")
            .split('"')
            .step_by(2)
            .collect::<Vec<_>>()
            .join("");
        assert!(!own.contains("verified"), "{line}");
        assert!(!own.contains("note signer"), "{line}");
    }
    assert!(lines[0].contains("  observed: unreadable  "), "{text}");
    assert!(
        lines[1].contains("  red  judged commit date: unreadable  "),
        "{text}"
    );
    assert!(
        lines[2].contains("  judged commit date: unknown  "),
        "{text}"
    );
    assert!(
        lines[3].contains("  signed build note refused: \"time-unreadable: "),
        "{text}"
    );
    assert!(
        lines[4].contains("  derivation refused: \"agent-id-not-signer: "),
        "{text}"
    );
}

/// [`signed_row`] with its build note signed by `key` instead.
fn build_noted_by(via: &str, key: &DeviceKey) -> FlowEvent {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let mut event = signed_row(via);
    let stored = b64.decode(env_slot(&event, "buildNote")).unwrap();
    let note = build_note::resigned(serde_json::from_slice(&stored).unwrap(), key);
    set_env_slot(&mut event, "attestationId", &note.cid);
    set_env_slot(&mut event, "buildNote", &note.slot);
    event
}

/// A device's own key reads as that one device for the chain root and for a device bound to it
/// alike, so a rule that asks the roster of a `device-key` note loses no genuine one.
#[test]
fn a_devices_own_key_on_a_build_note_reads_as_that_one_device() {
    let (_keys, a, b) = household();
    for (reader, writer) in [(&b, &a), (&a, &b)] {
        let did = writer.key.did_key();
        append(reader.checkout.path(), [build_noted_by(&did, &writer.key)]);
        let mut args = vec!["peer", "verdicts", "--project", "steward-node"];
        args.extend(["--closure", "fixture-closure", "--json"]);
        args.extend(["--root", reader.root()]);
        let out = reader.epr(&args);
        let rows: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let note = &rows[0]["signedBuild"];
        assert_eq!(note["signerBinding"], "device-key", "{rows:#}");
        assert_eq!(note["signerRead"]["answer"], "one-device", "{rows:#}");
        assert_eq!(note["signerRead"]["device"], did.as_str(), "{rows:#}");
    }
}

/// A row's free text is another device's to write, so none of it can grow the answer past what a
/// reader takes in. The row itself is never dropped for it: a red stays a red.
#[test]
fn peer_verdicts_bounds_every_field_a_sibling_writes_and_keeps_the_red() {
    let (_keys, a, b) = household();
    let a_did = a.key.did_key();
    let long = "\u{e9}".repeat(20_000);
    let mut red = signed_row(&a_did);
    set_env_slot(&mut red, "success", "false");
    for name in ["attestationId", "observedAt"] {
        set_env_slot(&mut red, name, &long);
    }
    let folded = red.classified_as.pop().unwrap();
    red.classified_as.push(format!("env:agentId={long}"));
    red.classified_as.push(folded);
    red.occurred_at = long.clone();
    // Both judges quote what they refuse.
    let mut derived = real_verdict("produce-fbac5e8a8.folded.json", &a_did);
    for (slot, value) in [
        ("project", "steward-node"),
        ("closure", "fixture-closure"),
        ("agentId", &long),
    ] {
        set_env_slot(&mut derived, slot, value);
    }
    let mut noted = signed_row(&a_did);
    set_env_slot(&mut noted, "observedAt", &long);
    append(b.checkout.path(), [red, derived, noted]);
    let mut args = vec!["peer", "verdicts", "--project", "steward-node"];
    args.extend(["--closure", "fixture-closure", "--json"]);
    args.extend(["--root", b.root()]);
    let out = b.epr(&args);
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["success"], false);
    assert!(rows[1]["derivationRefused"].is_string());
    assert!(rows[2]["signedBuildRefused"].is_string());
    for row in &rows {
        for (name, value) in row.as_object().unwrap() {
            let chars = value.as_str().map_or(0, |text| text.chars().count());
            assert!(chars <= 240, "{name} is {chars} characters long");
        }
    }
    // Cut, and said to be: no cut value can pass for the one that was written.
    for name in ["attestationId", "agentId", "observedAt", "at"] {
        assert!(rows[0][name].as_str().unwrap().ends_with("..."), "{name}");
    }
}

/// A build note names its own signer, so only the roster can say whose key that is. The answer is
/// the one a derivation gets: one device, contested or unbound. A key bound to another device than
/// the row's own reads as that other device, and the line says so.
#[test]
fn peer_verdicts_says_whose_key_signed_a_build_note() {
    let (keys, a, b) = household();
    let (a_did, b_did) = (a.key.did_key(), b.key.did_key());
    let load =
        |name: &str| DeviceKey::load_or_generate(&keys.path().join(name).join("key.seed")).unwrap();
    let (clone, own_clone) = (load("clone"), load("own-clone"));
    append(
        b.checkout.path(),
        [
            build_noted_by(&a_did, &clone),
            build_noted_by(&a_did, &a.key),
            build_noted_by(&a_did, &own_clone),
        ],
    );
    let roster = SidecarRoster::open(b.checkout.path(), HANDLE).unwrap();
    let own_row = roster
        .append(signer_binding(&a.key, &a.key, &own_clone))
        .unwrap()
        .to_string();
    let ask = |extra: &[&str]| -> String {
        let mut args = vec!["peer", "verdicts", "--project", "steward-node"];
        args.extend(["--closure", "fixture-closure", "--root", b.root()]);
        args.extend(extra);
        let out = b.epr(&args);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{stderr}");
        String::from_utf8(out.stdout).unwrap()
    };
    // The clone's reading, after checking the two rows nothing below changes.
    let clone_read = || -> serde_json::Value {
        let rows: Vec<serde_json::Value> = serde_json::from_str(&ask(&["--json"])).unwrap();
        assert_eq!(rows.len(), 3, "{rows:#?}");
        let notes: Vec<_> = rows.iter().map(|row| &row["signedBuild"]).collect();
        let bindings: Vec<_> = notes.iter().map(|note| &note["signerBinding"]).collect();
        assert_eq!(bindings, ["self-named", "device-key", "self-named"]);
        assert_eq!(notes[1]["signerRead"]["answer"], "one-device");
        assert_eq!(notes[1]["signerRead"]["device"], a_did.as_str());
        assert_eq!(
            notes[2]["signerRead"],
            serde_json::json!({"answer": "one-device", "device": a_did, "rowCid": own_row})
        );
        // `signerRead` beside the row is a derivation's, and no row here carries one.
        assert!(rows.iter().all(|row| row.get("signerRead").is_none()));
        notes[0]["signerRead"].clone()
    };
    let lines = || -> Vec<String> { ask(&[]).lines().map(str::to_string).collect() };
    let foreign = "(NOT this row's device)";

    assert_eq!(
        clone_read(),
        serde_json::json!({"answer": "unbound-signer"})
    );
    let text = lines();
    assert!(
        text[0].contains("  note signer: unbound-signer"),
        "{text:?}"
    );
    for own in &text[1..] {
        assert!(own.contains("  note signer: one device "), "{own}");
        assert!(!own.contains(foreign), "{own}");
    }

    // Bound to B, under a row folded from A.
    let by_b = roster
        .append(signer_binding(&a.key, &b.key, &clone))
        .unwrap()
        .to_string();
    assert_eq!(
        clone_read(),
        serde_json::json!({"answer": "one-device", "device": b_did, "rowCid": by_b})
    );
    let line = lines().swap_remove(0);
    assert!(line.contains("  note signer: one device "), "{line}");
    assert!(line.contains(foreign), "{line}");

    let by_a = roster
        .append(signer_binding(&a.key, &a.key, &clone))
        .unwrap()
        .to_string();
    let (mut devices, mut row_cids) = ([a_did.clone(), b_did], [by_a, by_b]);
    devices.sort();
    row_cids.sort();
    assert_eq!(
        clone_read(),
        serde_json::json!({"answer": "contested", "devices": devices, "rowCids": row_cids})
    );
    let line = lines().swap_remove(0);
    assert!(
        line.contains("  note signer: contested by 2 roster rows naming "),
        "{line}"
    );
}

const REAL_PRODUCE: &str = "bafyreibixmazygouqpmcn3fkn7khrfwctcsughr55htaunuecc7j4c22ye";
const REAL_OUTPUT: &str = "bafyreiepmk3ibsexkx5fwmbtw5usa2y76olpeddovcdzs742qghc4spy4y";
const REAL_CLOSURE: &str = "44abca5ba58ab67a8c17453ffd8da44650807bdd895c10d98be8af9d185bd84a";
const REAL_COMMIT: &str = "fbac5e8a8a0f47e61abee09f35d0693c9621cc80";

/// `epr flow gate-use --root <device's checkout>` with `body` on stdin.
fn gate_use(device: &Device, body: &str) -> Output {
    use std::io::Write;
    let mut child = device
        .command()
        .args(["flow", "gate-use", "--root", device.root()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("epr runs");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(body.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn draw_request(produce: &str, project: &str, closure: &str, commit: &str) -> String {
    serde_json::json!({
        "produce": produce,
        "project": project,
        "closure": closure,
        "commit": commit,
    })
    .to_string()
}

/// The `gate-use@1` events in `root`'s flow store, with their CIDs.
fn draws(root: &Path) -> Vec<(cid::Cid, FlowEvent)> {
    SidecarFlowStore::open(root)
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .filter(|(_, event)| {
            event
                .classified_as
                .iter()
                .any(|slot| slot == "measure:gate-use@1")
        })
        .collect()
}

fn flow_log(device: &Device) -> Vec<u8> {
    std::fs::read(device.checkout.path().join(".eprfs/status/flows.jsonl")).unwrap_or_default()
}

/// The repository's own crossing allow-list: the one `epr peer serve` loads by default.
fn checked_in_allow_list() -> CrossingAllowList {
    // gate-reads: genesis/agentic/pool-policy.json
    let policy = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|dir| dir.join("genesis/agentic/pool-policy.json"))
        .find(|path| path.is_file())
        .expect("the repository's pool-policy.json");
    CrossingAllowList::from_policy_file(
        &policy,
        &elohim_epr_cli::flow::station_crossing::shape_registry(),
    )
    .unwrap()
}

/// Catches: a writer that trusts or omits any of the fields the brief names (each is asserted),
/// one that dates the draw by the producer's commit or by now, one that takes the quantity from
/// anywhere but the verified record, one that is idempotent (a second draw must be a second
/// record), and a `gate-use@1` record the checked-in allow-list would let cross.
#[test]
fn flow_gate_use_records_one_draw_per_call_on_a_verified_sibling_produce() {
    let (_keys, a, b) = household();
    let a_did = a.key.did_key();
    append(
        b.checkout.path(),
        [
            real_verdict("legacy-cite-fbac5e8a8.folded.json", &a_did),
            real_verdict("produce-fbac5e8a8.folded.json", &a_did),
        ],
    );
    let drawer_commit = git_stdout(b.checkout.path(), &["rev-parse", "HEAD"]);
    assert_ne!(drawer_commit, REAL_COMMIT);
    let request = draw_request(REAL_PRODUCE, "orchestrator", REAL_CLOSURE, &drawer_commit);
    let before = chrono::Utc::now();
    let out = gate_use(&b, &request);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let printed = String::from_utf8(out.stdout).unwrap().trim().to_string();
    let recorded = draws(b.checkout.path());
    assert_eq!(recorded.len(), 1, "{recorded:#?}");
    let (cid, event) = &recorded[0];
    assert_eq!(printed, cid.to_string());
    assert_eq!(*cid, atom_cid(event).unwrap());
    assert_eq!(event.action, ReaVerb::Use);
    assert_eq!(event.provider, AgentRef(format!("human:{HANDLE}")));
    assert_eq!(event.receiver, event.provider);
    assert_eq!(event.resource.to_string(), REAL_OUTPUT);
    assert_eq!(
        event.quantity,
        Magnitude::Count {
            value: 252.564,
            unit: "wall-s".into()
        }
    );
    assert_eq!(
        event.in_scope_of,
        elohim_epr_cli::flow::repository_scope(b.checkout.path()).unwrap()
    );
    let author_date = git_stdout(b.checkout.path(), &["show", "-s", "--format=%aI", "HEAD"]);
    let author_date = chrono::DateTime::parse_from_rfc3339(&author_date)
        .unwrap()
        .with_timezone(&chrono::Utc)
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    assert_eq!(event.occurred_at, author_date);
    let observed = event.classified_as.last().unwrap();
    let observed = observed.strip_prefix("env:observedAt=").unwrap();
    let observed = chrono::DateTime::parse_from_rfc3339(observed).unwrap();
    assert!(observed.offset().local_minus_utc() == 0 && observed >= before);
    assert_eq!(
        event.classified_as[..event.classified_as.len() - 1],
        [
            "run:observation".to_string(),
            ".".into(),
            "reason:use".into(),
            "measure:gate-use@1".into(),
            "value:1".into(),
            "unit:uses".into(),
            "env:project=orchestrator".into(),
            format!("env:commit={drawer_commit}"),
            format!("env:closure={REAL_CLOSURE}"),
            format!("env:produce={REAL_PRODUCE}"),
            format!("env:from={a_did}"),
            format!("env:producedCommit={REAL_COMMIT}"),
        ]
    );

    // The draw stays on this device: the allow-list `epr peer serve` projects the channel with
    // does not admit it, while it does admit the Produce it drew on (as its author wrote it).
    let allow = checked_in_allow_list();
    assert!(!allow.admits(event));
    let mut authored = real_verdict("produce-fbac5e8a8.folded.json", &a_did);
    authored.classified_as.pop();
    assert!(allow.admits(&authored));

    // A second call is a second draw.
    let again = gate_use(&b, &request);
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    let recorded = draws(b.checkout.path());
    assert_eq!(recorded.len(), 2);
    assert_ne!(recorded[0].0, recorded[1].0);
    assert_eq!(
        String::from_utf8(again.stdout).unwrap().trim(),
        recorded[1].0.to_string()
    );
}

/// Each refusal exits non-zero, names its cause and leaves the flow log byte-identical.
/// Catches: matching a Produce by anything but its verified origin CID (wrong CID), ignoring the
/// project or closure, reading a record folded from an unadmitted device or this device's own
/// (both present at once, so dropping either rule lets the draw through), drawing on a record
/// whose derivation is refused, and accepting malformed or widened stdin.
#[test]
fn flow_gate_use_refuses_without_one_admitted_verified_produce_and_appends_nothing() {
    let (keys, a, b) = household();
    let a_did = a.key.did_key();
    let stranger = Device::new(&keys, "stranger-draw");
    let commit = git_stdout(b.checkout.path(), &["rev-parse", "HEAD"]);
    let refuses = |body: &str, cause: &str| {
        let before = flow_log(&b);
        let out = gate_use(&b, body);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{body}: accepted");
        assert!(stderr.contains(cause), "{body}: {stderr}");
        assert!(out.stdout.is_empty(), "{body}");
        assert_eq!(flow_log(&b), before, "{body}: the flow log changed");
        assert!(draws(b.checkout.path()).is_empty());
    };
    let real = |via: &str| real_verdict("produce-fbac5e8a8.folded.json", via);

    // The real record, but folded from a device the roster does not admit and from this device.
    let mut authored_here = real(&b.key.did_key());
    authored_here.classified_as.pop();
    append(
        b.checkout.path(),
        [
            real(&stranger.key.did_key()),
            real(&b.key.did_key()),
            authored_here,
        ],
    );
    let request = draw_request(REAL_PRODUCE, "orchestrator", REAL_CLOSURE, &commit);
    refuses(&request, "no-verified-produce");

    // From the admitted sibling, but its derivation does not hold.
    let mut tampered = real(&a_did);
    set_env_slot(&mut tampered, "derivationMethod", REAL_OUTPUT);
    let mut tampered_authored = tampered.clone();
    tampered_authored.classified_as.pop();
    let tampered_produce = atom_cid(&tampered_authored).unwrap().to_string();
    append(b.checkout.path(), [tampered]);
    refuses(
        &draw_request(&tampered_produce, "orchestrator", REAL_CLOSURE, &commit),
        "method-mismatch",
    );
    refuses(&request, "no-verified-produce");

    // The real record from the admitted sibling: only the exact request draws on it.
    append(b.checkout.path(), [real(&a_did)]);
    for wrong in [
        draw_request(REAL_OUTPUT, "orchestrator", REAL_CLOSURE, &commit),
        draw_request(&tampered_produce, "orchestrator", REAL_CLOSURE, &commit),
        draw_request(REAL_PRODUCE, "eprfs", REAL_CLOSURE, &commit),
        draw_request(REAL_PRODUCE, "orchestrator", &"0".repeat(64), &commit),
    ] {
        refuses(&wrong, "no-verified-produce");
    }
    let mut widened: serde_json::Value = serde_json::from_str(&request).unwrap();
    widened["from"] = serde_json::Value::String(a_did.clone());
    refuses(&widened.to_string(), "unknown field");
    let mut narrowed: serde_json::Value = serde_json::from_str(&request).unwrap();
    narrowed.as_object_mut().unwrap().remove("commit");
    refuses(&narrowed.to_string(), "missing field");
    refuses("{\"produce\":", "EOF");
    refuses(
        &draw_request(REAL_PRODUCE, "orchestrator", REAL_CLOSURE, &commit[..12]),
        "full commit",
    );

    // The same store, the exact request: it draws, so each refusal above was its own cause.
    let out = gate_use(&b, &request);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(draws(b.checkout.path()).len(), 1);
}

#[test]
fn peer_leases_says_whether_this_devices_daemon_is_serving() {
    let (keys, _a, b) = household();
    let policy = steward_policy(keys.path());
    append(
        b.checkout.path(),
        [berth_record(
            "claim",
            "cargo",
            "codex-1",
            "1792769290.000",
            None,
        )],
    );
    // No daemon: an unconfirmed claim's cure is this device's own `epr peer serve`.
    let view = leases_json(&b, b.root(), &policy);
    assert_eq!(view["serving"], false, "{view}");
    // The probe took nothing it kept: a daemon can still take the lock after it.
    let serving = elohim_epr_cli::peer::ServeLock::acquire(&b.peer_dir()).expect("lock");
    let view = leases_json(&b, b.root(), &policy);
    assert_eq!(view["serving"], true, "{view}");
    drop(serving);
    assert_eq!(leases_json(&b, b.root(), &policy)["serving"], false);
}

#[test]
fn peer_leases_reads_the_channel_store_the_daemon_serves_not_the_callers() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let a_did = a.key.did_key();
    // B's daemon serves B's checkout, where A's claim was folded.
    append(
        b.checkout.path(),
        [berth_record(
            "claim",
            "dev-integration",
            "claude-1",
            "1792769289.000",
            Some(&a_did),
        )],
    );
    let served = b.checkout.path().canonicalize().unwrap();
    let mut table = HeadTable {
        store: Some(StorePlace {
            root: served.clone(),
            log: served.join(".eprfs/status/flows.jsonl"),
        }),
        ..HeadTable::default()
    };
    table.save(&b.peer_dir()).unwrap();
    // A worktree of B's with a flow store of its own, holding none of the fold.
    let worktree = checkout();
    append(
        worktree.path(),
        [berth_record(
            "claim",
            "cargo",
            "codex-1",
            "1792769290.000",
            None,
        )],
    );
    let view = leases_json(&b, worktree.path().to_str().unwrap(), &policy);
    assert_eq!(view["store"], served.to_str().unwrap());
    assert_eq!(view["dev-integration"]["verdict"], "held_by", "{view}");
    assert_eq!(view["dev-integration"]["device"], a_did);

    // A recorded channel store that is gone is a refusal, never an empty (free) view, and the
    // view creates nothing in its place.
    let gone = TempDir::new().unwrap();
    table.store = Some(StorePlace {
        root: gone.path().to_path_buf(),
        log: gone.path().join(".eprfs/status/flows.jsonl"),
    });
    table.save(&b.peer_dir()).unwrap();
    let out = b.epr(&[
        "peer",
        "leases",
        "--json",
        "--root",
        b.root(),
        "--policy",
        policy.to_str().unwrap(),
    ]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("channel store"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!gone.path().join(".eprfs").exists());
}

/// From a linked worktree, before any daemon served, the view is read from the device store and
/// advertises it as `store`, which berth remembers as where steward records are written and its
/// inbox is scanned (review 2 of the one-note store, finding 2).
#[test]
fn peer_leases_from_a_linked_worktree_advertises_the_device_store() {
    let (keys, _a, b) = household();
    let policy = steward_policy(keys.path());
    append(
        b.checkout.path(),
        [berth_record(
            "claim",
            "cargo",
            "codex-1",
            "1792769290.000",
            None,
        )],
    );
    let (_parent, worktree) = linked_worktree(b.checkout.path());
    let view = leases_json(&b, worktree.to_str().unwrap(), &policy);
    assert_eq!(
        view["store"],
        b.checkout.path().canonicalize().unwrap().to_str().unwrap(),
        "{view}"
    );
    assert!(!worktree.join(".eprfs/status/flows.jsonl").exists());
}

#[test]
fn peer_leases_names_a_workspace_that_is_not_one_of_its_stewards_devices() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let _ = a;
    // No device key.
    let out = Command::new(env!("CARGO_BIN_EXE_epr"))
        .args([
            "peer",
            "leases",
            "--json",
            "--root",
            b.root(),
            "--policy",
            policy.to_str().unwrap(),
        ])
        .env(
            device_key::DEVICE_KEY_ENV,
            keys.path().join("absent/ed25519.seed"),
        )
        .env("XDG_CONFIG_HOME", b.config.path())
        .env("XDG_CACHE_HOME", b.config.path().join("cache"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let view: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(view["standing"], "not_a_device", "{view}");
    assert!(view["device"].is_null());
    assert!(
        view["why"].as_str().unwrap().contains("no device key"),
        "{view}"
    );
    // A key on no roster in this checkout.
    let stranger = Device::new(&keys, "stranger");
    let view = leases_json(&stranger, b.root(), &policy);
    assert_eq!(view["standing"], "not_a_device", "{view}");
    assert!(view["why"].as_str().unwrap().contains("roster"), "{view}");
}

#[test]
fn peer_leases_reports_a_device_whose_binding_is_contested_as_revoked() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    // A contests B's binding, and the row reaches B's checkout.
    let roster = SidecarRoster::open(b.checkout.path(), HANDLE).unwrap();
    let binding_cid = roster
        .read()
        .unwrap()
        .rows()
        .iter()
        .find_map(|(cid, row)| {
            matches!(row, ParticipantRow::Binding { .. }).then(|| cid.to_string())
        })
        .expect("B's binding");
    let mut row = ParticipantRow::Contest {
        handle: HANDLE.into(),
        target_cid: binding_cid,
        by: a.key.did_key(),
        basis: "that workspace is retired".into(),
        signature: String::new(),
    };
    let signature: String = a
        .key
        .sign(&row.signing_message().unwrap())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if let ParticipantRow::Contest { signature: s, .. } = &mut row {
        *s = signature;
    }
    roster.append(row).unwrap();
    let view = leases_json(&b, b.root(), &policy);
    assert_eq!(view["standing"], "revoked", "{view}");
    assert_eq!(view["device"], b.key.did_key());
    assert_eq!(view["why"], "this device's binding is contested");
}

#[test]
fn peer_leases_is_effective_at_once_for_a_steward_with_one_device() {
    let keys = TempDir::new().unwrap();
    let a = Device::new(&keys, "solo");
    let root = a.checkout.path();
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
    device_endpoint(root, None, &a.node_id(), &a.key).unwrap();
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    append(
        root,
        [berth_record(
            "claim",
            "lane:solo",
            "claude-1",
            &format!("{now_s:.3}"),
            None,
        )],
    );
    let view = leases_json(&a, a.root(), &steward_policy(keys.path()));
    assert_eq!(
        view["lane:solo"],
        serde_json::json!({"verdict": "effective", "session": "claude-1"}),
        "{view}"
    );
}

const LANDING_CHANGE: &str = "I0123456789abcdef0123456789abcdef01234567";
const LANDING_TREE: &str = "0123456789abcdef0123456789abcdef01234567";
const LANDING_BASE: &str = "1123456789abcdef0123456789abcdef01234567";

fn tree_listing(root: &Path) -> Vec<PathBuf> {
    fn visit(root: &Path, at: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(at) else {
            return;
        };
        let mut entries: Vec<_> = entries.map(Result::unwrap).collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            out.push(path.strip_prefix(root).unwrap().to_path_buf());
            if path.is_dir() {
                visit(root, &path, out);
            }
        }
    }
    let mut paths = Vec::new();
    visit(root, root, &mut paths);
    paths
}

fn save_served_table(device: &Device, root: &Path, sibling: Option<(&str, u64)>) {
    let mut table = HeadTable {
        store: Some(StorePlace {
            root: root.canonicalize().unwrap(),
            log: root.join(".eprfs/status/flows.jsonl"),
        }),
        ..HeadTable::default()
    };
    if let Some((did, folded_at)) = sibling {
        table.devices.insert(
            did.to_string(),
            DeviceHead {
                seq: 1,
                root: project_channel(
                    &SidecarFlowStore::open(root).unwrap(),
                    &CrossingAllowList::new(
                        [(
                            "dev-landing@1",
                            [
                                "intent", "landed", "withdraw", "dismiss", "misses", "carry",
                                "grant", "carried",
                            ],
                        )],
                        &elohim_epr_cli::flow::station_crossing::shape_registry(),
                    ),
                )
                .unwrap()
                .root()
                .clone(),
                at: folded_at - 1,
                highest_at: None,
                folded: Default::default(),
                folded_at,
                events_folded: 1,
                nack: Default::default(),
                coverage: None,
            },
        );
    }
    table.save(&device.peer_dir()).unwrap();
}

fn intents_output(device: &Device, root: &Path, policy: &Path, all: bool) -> Output {
    let before = tree_listing(root);
    let mut args = vec![
        "peer",
        "intents",
        "--json",
        "--root",
        root.to_str().unwrap(),
        "--policy",
        policy.to_str().unwrap(),
    ];
    if all {
        args.push("--all");
    }
    let output = device.epr(&args);
    assert_eq!(
        tree_listing(root),
        before,
        "peer intents changed the root tree"
    );
    output
}

fn intents_json(device: &Device, root: &Path, policy: &Path, all: bool) -> serde_json::Value {
    let output = intents_output(device, root, policy, all);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn intents_misses_json(device: &Device, root: &Path, policy: &Path) -> serde_json::Value {
    let before = tree_listing(root);
    let output = device.epr(&[
        "peer",
        "intents",
        "--misses",
        "--json",
        "--root",
        root.to_str().unwrap(),
        "--policy",
        policy.to_str().unwrap(),
    ]);
    assert_eq!(
        tree_listing(root),
        before,
        "peer intents --misses changed the root tree"
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn intents_misses_text(device: &Device, root: &Path, policy: &Path) -> String {
    let before = tree_listing(root);
    let output = device.epr(&[
        "peer",
        "intents",
        "--misses",
        "--root",
        root.to_str().unwrap(),
        "--policy",
        policy.to_str().unwrap(),
    ]);
    assert_eq!(
        tree_listing(root),
        before,
        "peer intents --misses changed the root tree"
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn misses_record(intent: &str, closure: &str, dseq: &str, via: &str) -> FlowEvent {
    let miss = format!("eprfs={closure}");
    landing_record(
        "misses",
        intent,
        LANDING_CHANGE,
        &[
            ("at", "1792769289.123"),
            ("base", LANDING_BASE),
            ("change", LANDING_CHANGE),
            ("commit", LANDING_TREE),
            ("dseq", dseq),
            ("miss", &miss),
            ("p90", "eprfs=42"),
            ("ref", "refs/heads/self/f4-ask"),
            ("tree", LANDING_TREE),
            ("wait_until", "4102444800"),
        ],
        Some(via),
    )
}

fn carry_record(
    intent: &str,
    closure: &str,
    miss: &str,
    valid_until: u64,
    dseq: &str,
    via: &str,
) -> FlowEvent {
    let commitment = atom_cid(&format!("commitment-{closure}-{valid_until}-{dseq}")).unwrap();
    let valid_until = valid_until.to_string();
    landing_record(
        "carry",
        intent,
        LANDING_CHANGE,
        &[
            ("at", "1792769290.123"),
            ("closure", closure),
            ("commitment", &commitment.to_string()),
            ("dseq", dseq),
            ("miss", miss),
            ("project", "eprfs"),
            ("valid_until", &valid_until),
        ],
        Some(via),
    )
}

fn now_unix_s() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn rfc3339(unix_s: u64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp(i64::try_from(unix_s).unwrap(), 0)
        .unwrap()
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn short_device(did: &str) -> String {
    format!("{}…{}", &did[..16], &did[did.len() - 4..])
}

fn announcement(intent: &str, via: Option<&str>, dseq: &str) -> FlowEvent {
    landing_record(
        "intent",
        intent,
        LANDING_CHANGE,
        &[
            ("at", "1792769289.123"),
            ("base", LANDING_BASE),
            ("chain_len", "2"),
            ("change", LANDING_CHANGE),
            ("class", "low"),
            ("closure", "eprfs=abcdef"),
            ("dseq", dseq),
            ("predicted_base", LANDING_BASE),
            ("tree", LANDING_TREE),
            ("verified_at", "1792769290.456"),
        ],
        via,
    )
}

#[test]
fn peer_intents_joins_own_atoms_and_sibling_cites_by_intent_cid() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let own = intent_atom(
        b.checkout.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[("eprfs", "abcdef")],
        "low",
        None,
    );
    let sibling = atom_cid(&"sibling-intent".to_string()).unwrap().to_string();
    let stranger = Device::new(&keys, "stranger-intent");
    let stranger_intent = atom_cid(&"stranger-intent".to_string())
        .unwrap()
        .to_string();
    append(
        b.checkout.path(),
        [
            announcement(&own, None, "1"),
            announcement(&sibling, Some(&a.key.did_key()), "7"),
            announcement(&stranger_intent, Some(&stranger.key.did_key()), "9"),
        ],
    );
    save_served_table(
        &b,
        b.checkout.path(),
        Some((&a.key.did_key(), 1_792_769_291_000)),
    );
    let view = intents_json(&b, b.checkout.path(), &policy, false);
    let rows = view["intents"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "{view}");
    let own_row = rows.iter().find(|row| row["intent"] == own).unwrap();
    assert_eq!(own_row["own"], true);
    assert_eq!(own_row["verified"], true);
    assert_eq!(own_row["raisedAt"], 1_792_769_289_123u64);
    assert_eq!(own_row["verifiedAt"], 1_792_769_290_456u64);
    assert_eq!(own_row["dseq"], 1);
    let sibling_row = rows.iter().find(|row| row["intent"] == sibling).unwrap();
    assert_eq!(sibling_row["own"], false);
    assert_eq!(sibling_row["announcer"], a.key.did_key());
    assert_eq!(sibling_row["deviceFoldedAt"], 1_792_769_291_000u64);
    assert!(!view.to_string().contains(&stranger_intent));
}

#[test]
fn peer_intents_lists_a_crossed_miss_until_a_crossed_verdict_settles_it() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let allow = CrossingAllowList::from_policy_file(
        &policy,
        &elohim_epr_cli::flow::station_crossing::shape_registry(),
    )
    .unwrap();
    let intent = atom_cid(&"sibling-misses-intent".to_string()).unwrap();
    let miss = landing_record(
        "misses",
        &intent.to_string(),
        LANDING_CHANGE,
        &[
            ("at", "1792769289.123"),
            ("base", LANDING_BASE),
            ("change", LANDING_CHANGE),
            ("commit", LANDING_TREE),
            ("dseq", "7"),
            ("miss", "eprfs=abcdef"),
            ("p90", "eprfs=42"),
            ("ref", "refs/heads/self/f4-ask"),
            ("tree", LANDING_TREE),
            ("wait_until", "4102444800"),
        ],
        None,
    );
    let miss_channel = ChannelEvent {
        cid: atom_cid(&miss).unwrap(),
        event: miss,
    };
    let store = SidecarFlowStore::open(b.checkout.path()).unwrap();
    let folded = fold_events(
        &store,
        &a.key.did_key(),
        std::slice::from_ref(&miss_channel),
        &allow,
    )
    .unwrap();
    assert_eq!(folded.appended, 1);
    save_served_table(
        &b,
        b.checkout.path(),
        Some((&a.key.did_key(), 1_792_769_291_000)),
    );

    let misses = intents_misses_json(&b, b.checkout.path(), &policy);

    assert_eq!(misses.as_array().unwrap().len(), 1, "{misses}");
    assert_eq!(misses[0]["intent"], intent.to_string());
    assert_eq!(misses[0]["announcer"], a.key.did_key());
    assert_eq!(misses[0]["project"], "eprfs");
    assert_eq!(misses[0]["closure"], "abcdef");
    assert_eq!(misses[0]["p90S"], 42);
    assert_eq!(
        intents_json(&b, b.checkout.path(), &policy, false)["misses"],
        misses
    );

    let verdict = gate_verdict_record("eprfs", "abcdef", LANDING_TREE, false, None);
    let verdict_channel = ChannelEvent {
        cid: atom_cid(&verdict).unwrap(),
        event: verdict,
    };
    let folded = fold_events(
        &store,
        &a.key.did_key(),
        std::slice::from_ref(&verdict_channel),
        &allow,
    )
    .unwrap();
    assert_eq!(folded.appended, 1);

    assert_eq!(
        intents_misses_json(&b, b.checkout.path(), &policy),
        serde_json::json!([])
    );
}

#[test]
fn peer_intents_does_not_offer_a_miss_whose_commit_landed_on_origin_dev() {
    let (keys, _a, b) = household();
    let policy = steward_policy(keys.path());
    let commit = git_stdout(b.checkout.path(), &["rev-parse", "HEAD"]);
    git(
        b.checkout.path(),
        &["update-ref", "refs/remotes/origin/dev", &commit],
    );
    let intent = atom_cid(&"landed-miss-intent".to_string()).unwrap();
    append(
        b.checkout.path(),
        [landing_record(
            "misses",
            &intent.to_string(),
            LANDING_CHANGE,
            &[
                ("at", "1792769289.123"),
                ("base", LANDING_BASE),
                ("change", LANDING_CHANGE),
                ("commit", &commit),
                ("dseq", "7"),
                ("miss", "eprfs=abcdef"),
                ("p90", "eprfs=42"),
                ("ref", "refs/heads/dev"),
                ("tree", &commit),
                ("wait_until", "4102444800"),
            ],
            None,
        )],
    );

    let view = intents_json(&b, b.checkout.path(), &policy, false);

    assert_eq!(view["misses"], serde_json::json!([]), "{view}");
    assert_eq!(view["settledMisses"].as_array().unwrap().len(), 1, "{view}");
    assert_eq!(view["settledMisses"][0]["by"], "landing", "{view}");
    assert_eq!(view["settledMisses"][0]["miss"]["commit"], commit, "{view}");
    assert_eq!(
        intents_misses_json(&b, b.checkout.path(), &policy),
        serde_json::json!([])
    );
    let text = intents_misses_text(&b, b.checkout.path(), &policy);
    assert!(
        text.contains("1 settled by landing on origin/dev or origin/main, 0 past their wait-until (not offered)"),
        "{text}"
    );
}

#[test]
fn peer_intents_misses_renders_a_live_carry_in_text_and_json() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let intent = atom_cid(&"live-carry-intent".to_string())
        .unwrap()
        .to_string();
    let miss = misses_record(&intent, "abcdef", "7", &a.key.did_key());
    let miss_cid = atom_cid(&miss).unwrap().to_string();
    let until = now_unix_s() + 3_600;
    let commitment = atom_cid(&format!("commitment-abcdef-{until}-8"))
        .unwrap()
        .to_string();
    append(
        b.checkout.path(),
        [
            miss,
            carry_record(&intent, "abcdef", &miss_cid, until, "8", &a.key.did_key()),
        ],
    );
    save_served_table(
        &b,
        b.checkout.path(),
        Some((&a.key.did_key(), 1_792_769_291_000)),
    );

    let misses = intents_misses_json(&b, b.checkout.path(), &policy);
    assert_eq!(
        misses[0]["carriedBy"],
        serde_json::json!([{"device": a.key.did_key(), "until": rfc3339(until), "commitment": commitment}]),
        "{misses}"
    );
    let text = intents_misses_text(&b, b.checkout.path(), &policy);
    assert!(
        text.contains(&format!(
            "carried by {} until {}",
            short_device(&a.key.did_key()),
            rfc3339(until)
        )),
        "{text}"
    );
}

#[test]
fn peer_intents_misses_renders_an_expired_carry_as_dash() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let intent = atom_cid(&"expired-carry-intent".to_string())
        .unwrap()
        .to_string();
    let miss = misses_record(&intent, "abcdef", "7", &a.key.did_key());
    let miss_cid = atom_cid(&miss).unwrap().to_string();
    append(
        b.checkout.path(),
        [
            miss,
            carry_record(
                &intent,
                "abcdef",
                &miss_cid,
                now_unix_s().saturating_sub(1),
                "8",
                &a.key.did_key(),
            ),
        ],
    );
    save_served_table(
        &b,
        b.checkout.path(),
        Some((&a.key.did_key(), 1_792_769_291_000)),
    );

    let misses = intents_misses_json(&b, b.checkout.path(), &policy);
    assert_eq!(misses[0]["carriedBy"], serde_json::json!([]), "{misses}");
    let text = intents_misses_text(&b, b.checkout.path(), &policy);
    assert!(text.trim_end().ends_with("carried -"), "{text}");
}

#[test]
fn peer_intents_misses_does_not_apply_a_carry_for_another_closure() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let intent = atom_cid(&"other-closure-carry-intent".to_string())
        .unwrap()
        .to_string();
    let miss = misses_record(&intent, "abcdef", "7", &a.key.did_key());
    let other_miss = misses_record(&intent, "fedcba", "8", &a.key.did_key());
    let other_miss_cid = atom_cid(&other_miss).unwrap().to_string();
    append(
        b.checkout.path(),
        [
            miss,
            other_miss,
            carry_record(
                &intent,
                "fedcba",
                &other_miss_cid,
                now_unix_s() + 3_600,
                "9",
                &a.key.did_key(),
            ),
        ],
    );
    save_served_table(
        &b,
        b.checkout.path(),
        Some((&a.key.did_key(), 1_792_769_291_000)),
    );

    let misses = intents_misses_json(&b, b.checkout.path(), &policy);
    let target = misses
        .as_array()
        .unwrap()
        .iter()
        .find(|miss| miss["closure"] == "abcdef")
        .unwrap();
    assert_eq!(target["carriedBy"], serde_json::json!([]), "{misses}");
    let text = intents_misses_text(&b, b.checkout.path(), &policy);
    let target = text
        .lines()
        .find(|line| line.contains("closure abcdef"))
        .unwrap();
    assert!(target.ends_with("carried -"), "{text}");
}

#[test]
fn peer_intents_counts_a_settling_row_only_from_the_announcing_device() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let own = intent_atom(
        b.checkout.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[],
        "low",
        None,
    );
    let sibling = atom_cid(&"sibling-authority".to_string())
        .unwrap()
        .to_string();
    append(
        b.checkout.path(),
        [
            announcement(&sibling, Some(&a.key.did_key()), "4"),
            landing_record(
                "withdraw",
                &own,
                LANDING_CHANGE,
                &[("dseq", "5")],
                Some(&a.key.did_key()),
            ),
            landing_record("withdraw", &own, LANDING_CHANGE, &[("dseq", "6")], None),
            landing_record(
                "landed",
                &sibling,
                LANDING_CHANGE,
                &[("dseq", "7"), ("landed_as", "ff")],
                Some(&a.key.did_key()),
            ),
            landing_record(
                "landed",
                &sibling,
                LANDING_CHANGE,
                &[("dseq", "8"), ("landed_as", "moved")],
                None,
            ),
        ],
    );
    save_served_table(&b, b.checkout.path(), Some((&a.key.did_key(), 50)));
    let view = intents_json(&b, b.checkout.path(), &policy, true);
    assert_eq!(
        view["intents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["intent"] == own)
            .unwrap()["state"],
        "withdrawn"
    );
    assert_eq!(
        view["intents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["intent"] == sibling)
            .unwrap()["state"],
        "landed"
    );
    assert_eq!(view["advisory"].as_array().unwrap().len(), 2, "{view}");
    assert!(view["advisory"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["intent"] == own && row["kind"] == "withdraw"));
    assert!(view["advisory"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["intent"] == sibling && row["kind"] == "landed"));
}

#[test]
fn peer_intents_never_orders_by_fold_position() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let left = checkout();
    let right = checkout();
    let roster_rel = format!(".eprfs/status/participants/{HANDLE}.jsonl");
    for root in [left.path(), right.path()] {
        std::fs::create_dir_all(root.join(".eprfs/status/participants")).unwrap();
        std::fs::copy(b.checkout.path().join(&roster_rel), root.join(&roster_rel)).unwrap();
    }
    let sibling = atom_cid(&"fold-order".to_string()).unwrap().to_string();
    let events = [
        announcement(&sibling, Some(&a.key.did_key()), "41"),
        landing_record(
            "withdraw",
            &sibling,
            LANDING_CHANGE,
            &[("dseq", "43")],
            Some(&a.key.did_key()),
        ),
        landing_record(
            "landed",
            &sibling,
            LANDING_CHANGE,
            &[("dseq", "42"), ("landed_as", "ff")],
            Some(&a.key.did_key()),
        ),
        landing_record("dismiss", &sibling, LANDING_CHANGE, &[("dseq", "44")], None),
    ];
    append(left.path(), events.clone());
    append(right.path(), events.into_iter().rev());
    save_served_table(&b, left.path(), Some((&a.key.did_key(), 100)));
    let one = intents_json(&b, left.path(), &policy, true);
    save_served_table(&b, right.path(), Some((&a.key.did_key(), 100)));
    let two = intents_json(&b, right.path(), &policy, true);
    assert_eq!(one["intents"], two["intents"]);
    assert_eq!(one["advisory"], two["advisory"]);
    let row = one["intents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["intent"] == sibling)
        .unwrap();
    assert_eq!(row["dseq"], 41);
    assert_eq!(row["settled"][0]["dseq"], 42);
}

#[test]
fn peer_intents_reads_the_served_store_from_a_linked_worktree() {
    let (keys, _a, b) = household();
    let policy = steward_policy(keys.path());
    let served = checkout();
    let cid = intent_atom(
        served.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[],
        "low",
        None,
    );
    save_served_table(&b, served.path(), None);
    let view = intents_json(&b, b.checkout.path(), &policy, false);
    assert_eq!(view["intents"][0]["intent"], cid);
    assert_eq!(
        view["store"],
        served.path().canonicalize().unwrap().to_str().unwrap()
    );
}

#[test]
fn peer_intents_refuses_a_gone_store_and_creates_nothing() {
    let (keys, _a, b) = household();
    let policy = steward_policy(keys.path());
    let missing = b.checkout.path().join("gone/flows.jsonl");
    HeadTable {
        store: Some(StorePlace {
            root: b.checkout.path().to_path_buf(),
            log: missing.clone(),
        }),
        ..HeadTable::default()
    }
    .save(&b.peer_dir())
    .unwrap();
    let output = intents_output(&b, b.checkout.path(), &policy, false);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains(missing.to_str().unwrap()));
    assert!(!missing.exists());
}

#[test]
fn peer_intents_on_a_device_without_a_flow_store_refuses_and_creates_nothing() {
    let (keys, _a, b) = household();
    let view = intents_json(&b, b.checkout.path(), &steward_policy(keys.path()), false);
    assert_eq!(view["store"], serde_json::Value::Null);
    assert_eq!(view["intents"], serde_json::json!([]));
    assert!(view["error"]
        .as_str()
        .unwrap()
        .contains("has no flow store at"));
    assert!(!b.checkout.path().join(".eprfs/status/flows.jsonl").exists());
}

#[test]
fn peer_intents_on_a_non_device_without_a_flow_store_is_empty() {
    let keys = TempDir::new().unwrap();
    let device = Device::new(&keys, "not-device-empty");
    let view = intents_json(
        &device,
        device.checkout.path(),
        &steward_policy(keys.path()),
        false,
    );
    assert_eq!(view["standing"], "not_a_device");
    assert_eq!(view["intents"], serde_json::json!([]));
    assert_eq!(view["error"], serde_json::Value::Null);
}

#[test]
fn peer_intents_without_a_served_store_reports_siblings_not_read() {
    let (keys, _a, b) = household();
    let cid = intent_atom(
        b.checkout.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[],
        "low",
        None,
    );
    let view = intents_json(&b, b.checkout.path(), &steward_policy(keys.path()), false);
    assert_eq!(view["intents"][0]["intent"], cid);
    assert_eq!(view["siblingsRead"], false);
    assert!(view["siblingsWhy"]
        .as_str()
        .unwrap()
        .contains("no epr peer serve"));
}

#[test]
fn peer_intents_supersession_leaves_only_the_re_raise_live() {
    let (keys, _a, b) = household();
    let policy = steward_policy(keys.path());
    let prior = intent_atom(
        b.checkout.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[],
        "low",
        None,
    );
    let successor = intent_atom(
        b.checkout.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[],
        "low",
        Some(&prior),
    );
    save_served_table(&b, b.checkout.path(), None);
    let live = intents_json(&b, b.checkout.path(), &policy, false);
    assert_eq!(live["intents"].as_array().unwrap().len(), 1);
    assert_eq!(live["intents"][0]["intent"], successor);
    let all = intents_json(&b, b.checkout.path(), &policy, true);
    assert_eq!(
        all["intents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["intent"] == prior)
            .unwrap()["state"],
        "superseded"
    );
}

#[test]
fn peer_intents_successor_of_a_withdrawn_intent_is_live() {
    let (keys, _a, b) = household();
    let policy = steward_policy(keys.path());
    let prior = intent_atom(
        b.checkout.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[],
        "low",
        None,
    );
    append(
        b.checkout.path(),
        [landing_record(
            "withdraw",
            &prior,
            LANDING_CHANGE,
            &[("dseq", "2")],
            None,
        )],
    );
    let successor = intent_atom(
        b.checkout.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[],
        "low",
        Some(&prior),
    );
    save_served_table(&b, b.checkout.path(), None);
    let all = intents_json(&b, b.checkout.path(), &policy, true);
    assert_eq!(
        all["intents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["intent"] == prior)
            .unwrap()["state"],
        "withdrawn"
    );
    assert_eq!(
        all["intents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["intent"] == successor)
            .unwrap()["state"],
        "live"
    );
}

#[test]
fn peer_intents_on_a_non_device_lists_own_intents_only() {
    let keys = TempDir::new().unwrap();
    let device = Device::new(&keys, "not-device-own");
    let own = intent_atom(
        device.checkout.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[],
        "low",
        None,
    );
    let sibling = atom_cid(&"not-device-sibling".to_string())
        .unwrap()
        .to_string();
    append(
        device.checkout.path(),
        [announcement(&sibling, Some("did:key:unread"), "8")],
    );
    let view = intents_json(
        &device,
        device.checkout.path(),
        &steward_policy(keys.path()),
        false,
    );
    assert_eq!(view["intents"].as_array().unwrap().len(), 1);
    assert_eq!(view["intents"][0]["intent"], own);
    assert_eq!(view["intents"][0]["own"], true);
}

/// Station-records-cross design §4 and §10 (policy pin): `station-record@1` is listed under
/// `berth.channel.shaped` with its five kinds and its shape, and `station-record@2` (§13, ruled
/// again 2026-12-21) with its three attributed kinds, neither under `crosses`, and the
/// repository's allow-list built with `epr`'s registry has no missing shape.
#[test]
fn the_station_record_measure_is_shaped_and_never_listed_under_crosses() {
    // gate-reads: genesis/agentic/pool-policy.json
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|dir| dir.join("genesis/agentic/pool-policy.json"))
        .find(|path| path.is_file())
        .expect("the repository's pool-policy.json");
    let policy: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("policy")).expect("policy JSON");
    let channel = &policy["berth"]["channel"];
    assert!(channel["crosses"].get("station-record@1").is_none());
    assert_eq!(
        channel["shaped"]["station-record@1"],
        serde_json::json!({
            "kinds": ["claim", "fulfil", "verdict", "appoint", "accept"],
            "shape": "station-record@1"
        })
    );
    let allow = checked_in_allow_list();
    assert_eq!(
        allow.shape_enabled("feedback-claim@1"),
        cfg!(feature = "feedback-readings")
    );
    assert!(channel["crosses"].get("station-record@2").is_none());
    assert_eq!(
        channel["shaped"]["station-record@2"],
        serde_json::json!({
            "kinds": ["verdict", "appoint", "accept"],
            "shape": "station-record@2"
        })
    );
    assert!(!allow
        .missing_shapes()
        .iter()
        .any(|(name, _)| name == "station-record@1" || name == "station-record@2"));
    let none = CrossingAllowList::from_policy_file(&path, &eprfs_peer::ShapeRegistry::none())
        .expect("policy");
    assert_eq!(
        none.missing_shapes(),
        vec![
            ("feedback-claim@1".into(), "feedback-claim@1".into()),
            ("meaning@1".into(), "meaning@1".into()),
            ("station-record@1".into(), "station-record@1".into()),
            ("station-record@2".into(), "station-record@2".into()),
        ]
    );
}

fn folded_station(extra: Vec<FlowEvent>) -> (TempDir, Device, String, HeadTable, u64) {
    use elohim_epr_cli::flow::{station_crossing as crossing, stations};
    let (keys, a, b) = household();
    let root = a.checkout.path();
    let did = b.key.did_key();
    for (rel, text) in [
        (".claude/epr-meta/recipes.yaml", "version: 1\nrecipes:\n  - id: fixture\n    version: 1\n    description: Fixture\n    stages:\n      - {name: plan, artifactKind: 'doc:plan', paths: ['plans/*.md']}\n    edges: []\n"),
        (".epr-meta/work.habit.md", "---\nepr-habit-version: 1\nid: work\nstatus: red\nactive: true\ninvariant: Work together\nretire-when: Done\nchecks: [echo fixture]\n---\n"),
        (".epr-meta/work.stations.md", "---\nepr-stations-version: 1\nhabit: work\nversion: 1\n---\n\n- **A** — work together\n\n  Verify: it holds.\n"),
        ("genesis/agentic/pool-policy.json", r#"{"berth":{"channel":{"freshness_s":120,"max_skew_s":30}}}"#),
    ] {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path,text).unwrap();
        git(root, &["add",rel]);
    }
    git(root, &["commit", "-qm", "station fixture"]);
    let declared = stations::declared(root);
    let station = declared
        .stations
        .iter()
        .find(|s| s.address == "work/A")
        .expect("committed station");
    let store = atom_cid(&"remote incarnation".to_string()).unwrap();
    let claim_id = atom_cid(&"remote claim".to_string()).unwrap();
    let record = crossing::StationRecord {
        kind: "claim",
        record: claim_id,
        commitment: claim_id,
        intent: station.intent.parse().unwrap(),
        address: station.address.clone(),
        evidence: None,
        verdict: None,
        supersedes: None,
        wording: Some(station.wording.clone()),
        prose: None,
        provider: AgentRef("agent:implementer@test".into()),
        receiver: AgentRef("repo:ethosengine/elohim".into()),
        in_scope_of: claim_id,
        occurred_at: "2026-12-13T10:00:00Z".into(),
        attribution: Vec::new(),
    };
    let event = crossing::crossing_event(&record, &store, None);
    let list = CrossingAllowList::from_policy(
        &serde_json::json!({"berth":{"channel":{
            "crosses":{"dev-berth-events@1":["moor","unmoor"]},
            "shaped":{"station-record@1":{"shape":"station-record@1","kinds":["claim"]}}
        }}}),
        &crossing::shape_registry(),
    )
    .unwrap();
    let events: Vec<_> = std::iter::once(event)
        .chain(extra)
        .map(|event| ChannelEvent {
            cid: atom_cid(&event).unwrap(),
            event,
        })
        .collect();
    let outcome =
        fold_events(&SidecarFlowStore::open(root).unwrap(), &did, &events, &list).unwrap();
    assert_eq!(outcome.appended, events.len() as u64);
    let now = now_unix_s() * 1000;
    save_served_table(&a, root, Some((&did, now)));
    let mut table = HeadTable::load(&a.peer_dir()).unwrap();
    let head = table.devices.get_mut(&did).unwrap();
    head.events_folded = outcome.appended;
    head.coverage = Some(FoldCoverage {
        events: outcome.appended,
        log_offset: crossing::ledger_len(root),
    });
    let signed = crossing::Statement {
        version: crossing::STATEMENT_VERSION.into(),
        device: did.clone(),
        chain_root: a.key.did_key(),
        repository: "repo:ethosengine/elohim".into(),
        stores: vec![store.to_string()],
        lane_v1: None,
        lane_ready_v1: None,
        awareness_v1: None,
    }
    .sign(|bytes| b.key.sign(bytes));
    crossing::cache_statement(
        root,
        &did,
        1,
        &head.root.to_string(),
        &signed.to_bytes(),
        Some((
            &root.join(".eprfs/status/participants/matthew.jsonl"),
            &a.key.did_key(),
        )),
    )
    .unwrap();
    (keys, a, did, table, now)
}

#[test]
fn live_contacts_expire_independently_of_station_evidence() {
    let now = now_unix_s();
    let events = [
        ("moor", "first", 20),
        ("moor", "second", 15),
        ("moor", "expired", 11_000),
        ("moor", "short", 30),
        ("moor", "gone", 10),
        ("unmoor", "gone", 5),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (kind, session, age))| {
        let mut event = berth_record(kind, "", session, &format!("{}.000", now - age), None);
        event
            .classified_as
            .retain(|s| !s.starts_with("env:resource=") && !s.starts_with("env:claimed_at="));
        event.classified_as.extend([
            format!("env:dseq={}", i + 1),
            format!(r#"env:recipient={{"session":"{session}","runtime":"codex"}}"#),
            if session == "short" {
                r#"env:bounds={"ttl_s":10}"#.into()
            } else {
                r#"env:bounds={"ttl_s":10800,"write_set":["private-marker"]}"#.into()
            },
            "env:task=private-marker".into(),
        ]);
        event
    })
    .collect();
    let (_keys, a, did, mut table, at) = folded_station(events);
    let check = |table: &HeadTable, participant: &str, expected: &[&str]| {
        table.save(&a.peer_dir()).unwrap();
        let out = a.epr(&[
            "flow",
            "presence",
            "--root",
            a.root(),
            "--brief",
            "--json",
            "--participant",
            participant,
        ]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let view: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(view["version"], "work-presence@1");
        assert!(!view.to_string().contains("private-marker"));
        let rows = view["rows"].as_array().unwrap();
        if participant == did {
            assert!(rows
                .iter()
                .any(|r| r["relation"] == "peerEvidence" && r["subject"] == "station:work/A"));
        }
        let mut found = Vec::new();
        for row in rows.iter().filter(|r| r["relation"] == "moored") {
            let session = row["session"].as_str().unwrap();
            assert_eq!(row["device"], did);
            assert_eq!(row["subject"], format!("session:{session}"));
            assert_eq!(row["activity"], "unknown");
            assert_eq!(row["currentView"], true);
            assert!(row["seenS"].is_u64());
            assert_eq!(row["writes"], serde_json::json!([]));
            assert_eq!(row["evidence"], "berth peer fold");
            found.push(session);
        }
        found.sort_unstable();
        assert_eq!(found, expected, "{view}");
    };
    table.channel.advertised.insert(did.clone(), 1);
    check(&table, &did, &["first", "second"]);
    check(&table, "second", &["second"]);
    check(&table, "sec", &[]);
    let nacks = table.nacks.entry(did.clone()).or_default();
    nacks.refused.insert("unclassified".into());
    check(&table, &did, &[]);
    let nacks = table.nacks.get_mut(&did).unwrap();
    nacks.unrelated.clone_from(&nacks.refused);
    check(&table, &did, &["first", "second"]);
    table.nacks.remove(&did);
    table.channel.advertised.insert(did.clone(), 2);
    check(&table, &did, &[]);
    table.channel.advertised.insert(did.clone(), 1);
    table.devices.get_mut(&did).unwrap().folded_at = at - 121_000;
    check(&table, &did, &[]);
    table.devices.get_mut(&did).unwrap().folded_at = at;
    check(&table, &did, &["first", "second"]);
    table.devices.get_mut(&did).unwrap().coverage = None;
    check(&table, &did, &[]);
}

#[test]
fn fresh_station_suggestions_require_complete_current_heads_and_survive_reconnect() {
    let (_keys, a, did, mut table, now) = folded_station(vec![]);
    let root = a.checkout.path();
    use elohim_epr_cli::flow::arrival;
    let pass = arrival::pass(root, now / 1000);
    assert_eq!(pass.unclaimed.count, 1, "{pass:?}");
    arrival::write(root, &pass).unwrap();
    let check = |table: &HeadTable, omit: bool| {
        table.save(&a.peer_dir()).unwrap();
        let out = a.epr(&[
            "flow",
            "stations",
            "--presence",
            "--root",
            a.root(),
            "--json",
        ]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let view: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        let read = a.epr(&[
            "flow",
            "stations",
            "--arrival",
            "--session",
            "fixture",
            "--root",
            a.root(),
        ]);
        let lines = String::from_utf8(read.stdout).unwrap();
        assert!(
            read.status.success() && lines.contains("also claimed on"),
            "{lines}"
        );
        assert_eq!(lines.contains("next: work/A"), !omit, "{lines}");
        assert!(
            lines.contains(if omit { "(work): 0 " } else { "(work): 1 " }),
            "{lines}"
        );
        assert_eq!(view["peers"][0]["device"], did);
        assert_eq!(view["localClaims"], serde_json::json!([]));
        assert_eq!(
            view["omitFromSuggestions"],
            if omit {
                serde_json::json!(["work/A"])
            } else {
                serde_json::json!([])
            },
            "{view}"
        );
    };
    check(&table, false);
    table.channel.advertised.insert(did.clone(), 1);
    table
        .nacks
        .entry(did.clone())
        .or_default()
        .refused
        .insert("legacy-unclassified".to_string());
    check(&table, false);
    table.nacks.remove(&did);
    check(&table, true);
    table.channel.advertised.insert(did.clone(), 2);
    check(&table, false);
    table.devices.get_mut(&did).unwrap().seq = 2;
    table.devices.get_mut(&did).unwrap().folded_at = now - 121_000;
    check(&table, false);
    table.devices.get_mut(&did).unwrap().folded_at = now;
    check(&table, true);
    let coverage = table.devices.get_mut(&did).unwrap().coverage.take();
    check(&table, false);
    table.devices.get_mut(&did).unwrap().coverage = coverage;
    check(&table, true);

    // Two people can claim and edit independently even while the remote claim is fresh.
    let run = |args: &[&str]| {
        let out = a
            .command()
            .current_dir(root)
            .env("EPR_UNDER_TEST", "1")
            .env_remove("CODEX_THREAD_ID")
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap()
    };
    run(&[
        "actor",
        "claim",
        "--as",
        "agent:implementer@fixture",
        "--session",
        "fixture",
        "--json",
    ]);
    let offer_args = [
        "flow",
        "presence",
        "--intend",
        "station:work/A",
        "--session",
        "fixture",
        "--path",
        "src/**",
        "--json",
    ];
    let offer = run(&offer_args);
    assert_eq!(offer, run(&offer_args));
    let brief = [
        "flow",
        "presence",
        "--brief",
        "--session",
        "fixture",
        "--json",
    ];
    let before = run(&brief);
    assert_eq!(before["baseline"], true);
    let unclaimed = run(&["flow", "presence", "--on", "station:work/A", "--json"]);
    let paths = run(&[
        "flow",
        "presence",
        "--path",
        "src/a.rs",
        "--participant",
        "fixture",
        "--json",
    ]);
    assert_eq!(paths["rows"][0]["evidence"], offer["cid"], "{paths}");
    let lane = run(&[
        "flow",
        "presence",
        "--intend",
        "lane:dev-integration",
        "--session",
        "fixture",
        "--json",
    ]);
    let withdrawal = [
        "flow",
        "presence",
        "--withdraw",
        lane["cid"].as_str().unwrap(),
        "--session",
        "other",
        "--json",
    ];
    assert!(!a
        .command()
        .current_dir(root)
        .args(withdrawal)
        .output()
        .unwrap()
        .status
        .success());
    let mut own = withdrawal;
    own[5] = "fixture";
    run(&own);
    let gone = run(&["flow", "presence", "--on", "lane:dev-integration", "--json"]);
    assert!(!gone["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["relation"] == "intends"));
    run(&[
        "flow",
        "claim",
        "--on",
        "work/A",
        "--session",
        "fixture",
        "--json",
    ]);
    let after = run(&brief);
    assert_eq!(after["baseline"], false);
    assert!(after["changes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|c| c.as_str().unwrap().contains("work/A")));
    let station = run(&["flow", "presence", "--on", "station:work/A", "--json"]);
    for (cursor, gap) in [
        (station["cursor"].as_str().unwrap(), false),
        (after["cursor"].as_str().unwrap(), true),
        (unclaimed["cursor"].as_str().unwrap(), true),
        ("bad", true),
    ] {
        let resumed = run(&[
            "flow",
            "presence",
            "--on",
            "station:work/A",
            "--since",
            cursor,
            "--json",
        ]);
        assert_eq!(resumed["advisoryBrief"], false);
        assert_eq!(resumed["rows"], station["rows"]);
        assert_eq!(resumed["historyGap"], gap);
        if !gap {
            assert_eq!(resumed["changes"], serde_json::json!([]));
        }
    }
    let filtered = run(&[
        "flow",
        "presence",
        "--brief",
        "--on",
        "station:work/A",
        "--since",
        after["cursor"].as_str().unwrap(),
        "--json",
    ]);
    assert_eq!(filtered["historyGap"], true);
    assert!(filtered.get("changes").is_none());
    let delta = run(&[
        "flow",
        "presence",
        "--brief",
        "--since",
        before["cursor"].as_str().unwrap(),
        "--json",
    ]);
    assert_eq!(delta["changes"], after["changes"]);
    let contribution = station["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["device"] == "local")
        .filter_map(|row| row["contributions"].as_array())
        .flatten()
        .find(|entry| entry["session"] == "fixture")
        .expect("the local fixture contributed to work/A");
    assert!(contribution["satisfies"]
        .as_array()
        .unwrap()
        .contains(&offer["cid"]));
    assert_eq!(contribution["state"], "claimed");
    assert!(station["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["device"] == did));
    assert_eq!(
        run(&["flow", "presence", "--since", "bad", "--json"])["historyGap"],
        true
    );
    std::fs::write(root.join("README.md"), "local edit").unwrap();
    let view = run(&["flow", "stations", "--presence", "--json"]);
    assert_eq!(view["localClaims"][0]["address"], "work/A", "{view}");
    assert_eq!(view["peers"][0]["device"], did);
    assert_eq!(
        std::fs::read_to_string(root.join("README.md")).unwrap(),
        "local edit"
    );
}

#[test]
fn lane_freeze_survives_restart_and_never_activates_on_legacy_or_tampered_evidence() {
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    let root = a.checkout.path();
    append(root, [claim("fixture")]);
    save_served_table(&a, root, None);
    let did = a.key.did_key();
    let policy_path = root.join("genesis/agentic/pool-policy.json");
    std::fs::create_dir_all(policy_path.parent().unwrap()).unwrap();
    std::fs::write(
        policy_path,
        r#"{"berth":{"resources":{"dev-integration":{"capacity":1,"scope":"steward"}},"channel":{"freshness_s":120,"max_skew_s":30}}}"#,
    )
    .unwrap();
    let run = |args: &[&str]| a.command().current_dir(root).args(args).output().unwrap();
    assert!(leases_json(&a, a.root(), &policy)
        .get("lanePresence")
        .is_none());
    assert!(!run(&["peer", "lane-freeze", "--check", "--peer", &did])
        .status
        .success());
    assert!(!run(&["peer", "lane-freeze", "--peer", &did])
        .status
        .success());
    assert!(run(&["peer", "lane-stage", "--peer", &did])
        .status
        .success());
    assert!(!run(&["peer", "lane-freeze", "--peer", &did])
        .status
        .success());
    assert!(leases_json(&a, a.root(), &policy)
        .get("lanePresence")
        .is_none());
    use elohim_epr_cli::flow::station_crossing as crossing;
    let before = tree_listing(&a.peer_dir());
    let status = run(&["peer", "lane-status", "--json"]);
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    let row: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
    assert_eq!(row["phase"], "legacy");
    assert_eq!(row["readyToAcknowledge"], false);
    assert_eq!(before, tree_listing(&a.peer_dir()));
    assert!(run(&["peer", "lane-unstage"]).status.success());
    assert!(!run(&["peer", "lane-freeze", "--peer", &did])
        .status
        .success());
    assert!(run(&["peer", "lane-stage", "--peer", &did])
        .status
        .success());
    let stage: crossing::SignedStatement =
        serde_json::from_slice(&std::fs::read(a.peer_dir().join("lane-stage-v1.json")).unwrap())
            .unwrap();
    let other = b.key.did_key();
    save_served_table(&a, root, Some((&other, now_unix_s() * 1000)));
    let mut heads = HeadTable::load(&a.peer_dir()).unwrap();
    heads.channel.advertised.insert(other.clone(), 1);
    heads.devices.get_mut(&other).unwrap().coverage = Some(eprfs_peer::FoldCoverage {
        events: 0,
        log_offset: std::fs::metadata(root.join(".eprfs/status/flows.jsonl"))
            .unwrap()
            .len(),
    });
    heads.save(&a.peer_dir()).unwrap();
    let mut s = stage.statement;
    s.device = other.clone();
    s.stores = vec![s.chain_root.clone()];
    let signed = s.sign(|bytes| b.key.sign(bytes));
    crossing::cache_statement(
        root,
        &other,
        1,
        &heads.devices[&other].root.to_string(),
        &signed.to_bytes(),
        None,
    )
    .unwrap();
    let out = run(&["peer", "lane-freeze", "--peer", &did]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!run(&["peer", "lane-freeze", "--peer", &b.key.did_key()])
        .status
        .success());
    let view = leases_json(&a, a.root(), &policy);
    assert_eq!(view["lanePresence"]["always_on"], serde_json::json!([did]));
    assert!(view["lanePresence"]["active_from_ms"].is_null());
    assert!(!run(&["peer", "lane-unstage"]).status.success());
    let path = a.peer_dir().join("lane-freeze-v1.json");
    let mut signed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    signed["statement"]["laneV1"]["frozen_ms"] = 0.into();
    std::fs::write(path, serde_json::to_vec(&signed).unwrap()).unwrap();
    assert!(!run(&[
        "peer",
        "leases",
        "--json",
        "--policy",
        policy.to_str().unwrap()
    ])
    .status
    .success());
}

#[path = "support/build_note.rs"]
mod build_note;
#[path = "support/lane_rehearsal.rs"]
mod lane_rehearsal;

/// Each command starts a new process. The isolated fixture signs its votes with
/// a controlled time so that neither of the two 660s drains needs a real sleep.
#[test]
fn lane_freeze_rolls_twice_on_two_real_device_keys() {
    use lane_rehearsal::{publish, read};
    let (keys, a, b) = household();
    let policy = steward_policy(keys.path());
    for (device, sibling) in [(&a, &b), (&b, &a)] {
        let root = device.checkout.path();
        append(root, [claim("fixture")]);
        let path = root.join("genesis/agentic/pool-policy.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, r#"{"berth":{"resources":{"dev-integration":{"capacity":1,"scope":"steward"}},"channel":{"freshness_s":120,"max_skew_s":30}}}"#).unwrap();
        save_served_table(
            device,
            root,
            Some((&sibling.key.did_key(), now_unix_s() * 1000)),
        );
    }
    let call = |d: &Device, verb: &str, host: &str, ok: bool| {
        let result = d
            .command()
            .current_dir(d.checkout.path())
            .args(["peer", verb, "--peer", host])
            .output()
            .unwrap();
        assert_eq!(
            result.status.success(),
            ok,
            "{verb}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    let mut previous = "legacy".to_owned();
    for (seq, host) in [(1, a.key.did_key()), (6, b.key.did_key())] {
        for d in [&a, &b] {
            call(d, "lane-stage", &host, true);
        }
        publish(&a, &b, seq);
        publish(&b, &a, seq);
        call(&b, "lane-freeze", &host, false);
        call(&a, "lane-freeze", &host, true);
        publish(&a, &b, seq + 1);
        // The new vote has arrived but B has not yet acknowledged it.
        let pending = leases_json(&b, b.root(), &policy);
        assert!(pending["lanePresence"].is_object());
        assert!(pending["lanePresence"]["active_from_ms"].is_null());
        call(&b, "lane-freeze", &host, true);
        publish(&b, &a, seq + 1);
        for d in [&a, &b] {
            assert!(leases_json(d, d.root(), &policy)["lanePresence"]["active_from_ms"].is_null());
            call(d, "lane-stage", &host, false);
            let mut fixture = read(d, "lane-freeze-v1.json").statement;
            let vote = fixture.lane_v1.as_mut().unwrap();
            assert_eq!(vote.revision.as_ref().unwrap().predecessor, previous);
            vote.frozen_ms -= 661_000;
            std::fs::write(
                d.peer_dir().join("lane-freeze-v1.json"),
                fixture.sign(|m| d.key.sign(m)).to_bytes(),
            )
            .unwrap();
        }
        publish(&a, &b, seq + 2);
        publish(&b, &a, seq + 2);
        let left = leases_json(&a, a.root(), &policy);
        let right = leases_json(&b, b.root(), &policy);
        assert_eq!(left["lanePresence"], right["lanePresence"]);
        assert!(left["lanePresence"]["active_from_ms"].is_number());
        assert_eq!(left["lanePresence"]["always_on"], serde_json::json!([host]));
        previous = left["lanePresence"]["revision"]
            .as_str()
            .unwrap()
            .to_owned();
    }
}

#[test]
fn live_host_requires_separate_signed_bounded_delegation() {
    let (dir, issuer, reader) = household();
    let call = |d: &Device, args: &[&str]| {
        d.command()
            .current_dir(d.root())
            .args(["peer", "live-host"])
            .args(args)
            .output()
            .unwrap()
    };
    let host = reader.key.did_key();
    let delegation = call(&issuer, &["issue", &host]);
    assert!(
        delegation.status.success(),
        "{}",
        String::from_utf8_lossy(&delegation.stderr)
    );
    let file = dir.path().join("host.json");
    let install = ["install", file.to_str().unwrap()];
    assert!(!call(&reader, &["issue", &host]).status.success());
    let mut edited: serde_json::Value = serde_json::from_slice(&delegation.stdout).unwrap();
    edited["terms"]["hosts"] = serde_json::json!([issuer.key.did_key()]);
    std::fs::write(&file, edited.to_string()).unwrap();
    assert!(!call(&reader, &install).status.success());
    std::fs::write(&file, &delegation.stdout).unwrap();
    let accepted = call(&reader, &install);
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    assert!(!call(&reader, &install).status.success(), "no replay");
    let status: serde_json::Value =
        serde_json::from_slice(&call(&reader, &["status"]).stdout).unwrap();
    assert_eq!(status["authorized"], serde_json::json!([host]));
    assert_eq!(status["boundedPeer"], false);
    let (_other_keys, _, foreign) = household();
    assert!(!call(&foreign, &install).status.success());
}

/// FB-4a: exercise real unattended daemons, including the release check and
/// projection of spool notes. The sender and receiver own separate state homes.
#[cfg(feature = "feedback-readings")]
#[test]
fn unattended_feedback_round_trip() {
    use elohim_device_runtime::bin_store::{Registry, Store};
    use serde_json::json;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    let (keys, a, b) = household();
    let root = keys.path();
    let policy = root.join("channel.json");
    fs::write(&policy,json!({"berth":{"channel":{"freshness_s":90,"feedbackStewards":[HANDLE],"shaped":{"feedback-claim@1":{"shape":"feedback-claim@1","kinds":["open","reopened","retired","cured"]}}}}}).to_string()).unwrap();
    let registry = root.join("tools.json");
    fs::write(
        &registry,
        json!({"version":1,"tools":{"brit":{"bins":["brit"]},"epr":{"bins":["epr"]}}}).to_string(),
    )
    .unwrap();
    let brit = root.join("brit-store");
    let store = Store::new(&brit, "brit", &Registry::load(&registry).unwrap()).unwrap();
    fs::create_dir_all(&brit).unwrap();
    fs::write(brit.join("brit"), b"fixture").unwrap();
    fs::set_permissions(brit.join("brit"), fs::Permissions::from_mode(0o755)).unwrap();
    let cid = store.release_cid_of(&brit).unwrap();
    let release = brit.join(&cid);
    fs::create_dir_all(&release).unwrap();
    fs::rename(brit.join("brit"), release.join("brit")).unwrap();
    let at = "2026-12-01T00:00:00Z";
    fs::write(release.join("record.json"),json!({"cid":cid,"rcid":cid,"tool":"brit","bins":{"brit":cid},"version":"brit 0.3.20","sourceCommit":"a".repeat(40),"treeClean":true,"ingestedAt":at,"landedAt":at,"ring":"landed"}).to_string()).unwrap();
    fs::write(brit.join("current.json"), json!({"cid":cid}).to_string()).unwrap();
    assert!(store.verified(&cid));
    let spool = a.config.path().join("brit/feedback-spool");
    fs::create_dir_all(&spool).unwrap();
    for n in 0..4 {
        let emitter = if n == 3 {
            "unrecorded:1".into()
        } else {
            format!("release:{cid}")
        };
        fs::write(spool.join(format!("{n}.json")),json!({"v":1,"at":"2026-12-10T01:23:45Z","session":format!("{:064x}",n.min(1)),"cause":"refused","claim":"epr/recorder-unavailable:refused","emitter":emitter,"stderr":"PRIVATE TEXT"}).to_string()).unwrap();
    }
    let command = |device: &Device| {
        let mut cmd = device.command();
        cmd.current_dir(device.checkout.path())
            .env("BRIT_STORE", &brit)
            .env("EPR_PEER_RELAYS", "off")
            .env("EPR_BIN_TOOLS", &registry)
            .env("XDG_STATE_HOME", device.config.path());
        cmd
    };
    for device in [&a, &b] {
        let root = device.checkout.path();
        fs::create_dir_all(root.join(".epr-meta")).unwrap();
        fs::write(
            root.join(".epr-meta/feedback-policy.json"),
            json!({
                "id":"fixture@1","authority":"human:fixture","participant":null,
                "producers":["brit","epr"],"automaticCapture":true,"deliberateEvidence":true,
                "response":"repair","sharing":"separately-authorized"
            })
            .to_string(),
        )
        .unwrap();
        fs::write(
            root.join(".epr-meta/feedback-capacity.json"),
            json!({"policy":"feedback-local-retention@1","params":{}}).to_string(),
        )
        .unwrap();
        // gate-reads: .claude/epr-meta/policies.yaml
        fs::create_dir_all(root.join(".claude/epr-meta")).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../..")
                .join(".claude/epr-meta/policies.yaml"),
            root.join(".claude/epr-meta/policies.yaml"),
        )
        .unwrap();
        let out = command(device)
            .args(["feedback", "migrate", "--legacy-writers-quiesced"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let device_only = command(&a)
        .env("EPR_FEEDBACK_CLAIM", "brit/command:status")
        .env("EPR_FEEDBACK_EMITTER", format!("release:{cid}"))
        .env("ELOHIM_SESSION_ID", "private-session")
        .args([
            "feedback",
            "capture",
            "--producer",
            "brit",
            "--operation",
            "status",
            "--outcome",
            "failed",
        ])
        .output()
        .unwrap();
    assert!(
        device_only.status.success(),
        "{}",
        String::from_utf8_lossy(&device_only.stderr)
    );
    let launch = |device: &Device, port: u16, peer: &Device, other: u16| {
        let mut child = command(device)
            .args([
                "peer",
                "serve",
                "--root",
                device.root(),
                "--listen",
                &format!("127.0.0.1:{port}"),
                "--policy",
                policy.to_str().unwrap(),
                "--peer",
                &format!("{}@127.0.0.1:{other}", peer.node_id()),
            ])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let line = wait_for_serving(&mut child);
        assert!(
            line.starts_with(elohim_epr_cli::peer::SERVING_LINE),
            "{line:?}"
        );
        child
    };
    let ap = free_port();
    let bp = std::iter::repeat_with(free_port)
        .find(|p| *p != ap)
        .unwrap();
    // The same sender without the steward opt-in must leave no local envelope.
    let enabled = fs::read(&policy).unwrap();
    let mut disabled: serde_json::Value = serde_json::from_slice(&enabled).unwrap();
    disabled["berth"]["channel"]["feedbackStewards"] = json!([]);
    fs::write(&policy, disabled.to_string()).unwrap();
    let mut denied = launch(&a, ap, &b, bp);
    let mut fresh = launch(&b, bp, &a, ap);
    std::thread::sleep(Duration::from_secs(1));
    signal_and_wait(&mut denied, libc::SIGTERM);
    signal_and_wait(&mut fresh, libc::SIGTERM);
    let count = |device: &Device| {
        SidecarFlowStore::open(device.checkout.path())
            .unwrap()
            .events()
            .unwrap()
            .into_iter()
            .filter(|(_, e)| {
                e.classified_as
                    .first()
                    .is_some_and(|tag| tag == "feedback:summary")
            })
            .count()
    };
    assert_eq!(count(&a), 0);
    assert_eq!(count(&b), 0);
    let empty = command(&b)
        .args(["feedback", "list", "--json"])
        .output()
        .unwrap();
    assert!(empty.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&empty.stdout).unwrap()["experiences"],
        json!([])
    );
    fs::write(&policy, enabled).unwrap();
    let mut sender = launch(&a, ap, &b, bp);
    let mut receiver = launch(&b, bp, &a, ap);
    let mut report = json!(null);
    for _ in 0..60 {
        std::thread::sleep(Duration::from_millis(500));
        let out = command(&b)
            .args(["peer", "feedback", "--json"])
            .output()
            .unwrap();
        if out.status.success() {
            report = serde_json::from_slice(&out.stdout).unwrap();
            if report["lastReportedOpen"][0]["sessions"] == 2 {
                break;
            }
        }
    }
    signal_and_wait(&mut sender, libc::SIGTERM);
    signal_and_wait(&mut receiver, libc::SIGTERM);
    assert_eq!(
        report["lastReportedOpen"],
        json!([{"claim":"epr/recorder-unavailable:refused","devices":1,"sessions":2}]),
        "{report}"
    );
    let mut restart = launch(&a, ap, &b, bp);
    let mut reconnect = launch(&b, bp, &a, ap);
    std::thread::sleep(Duration::from_secs(1));
    signal_and_wait(&mut restart, libc::SIGTERM);
    signal_and_wait(&mut reconnect, libc::SIGTERM);
    let repeated = command(&b)
        .args(["peer", "feedback", "--json"])
        .output()
        .unwrap();
    assert!(repeated.status.success());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&repeated.stdout).unwrap()["lastReportedOpen"],
        report["lastReportedOpen"]
    );
    assert_eq!(count(&a), 1);
    assert_eq!(count(&b), 1);
    let retained = command(&b)
        .args(["feedback", "list", "--json"])
        .output()
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&retained.stdout).unwrap()["experiences"],
        json!([])
    );
    assert_eq!(report["local"], json!([]));
    assert_eq!(fs::read_dir(spool).unwrap().count(), 4);
    let rows = SidecarFlowStore::open(b.checkout.path())
        .unwrap()
        .events()
        .unwrap();
    let wire = serde_json::to_string(
        &rows
            .iter()
            .filter(|(_, e)| {
                e.classified_as
                    .first()
                    .is_some_and(|s| s == "feedback:summary")
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        wire.contains("feedback:summary")
            && !wire.contains("PRIVATE")
            && !wire.contains("matthew")
            && !wire.contains(&"0".repeat(60))
    );
}

#[test]
fn standing_host_consent_is_specific_and_adjustable() {
    let (dir, root, host) = household();
    let call = |device: &Device, args: &[&str]| {
        device
            .command()
            .current_dir(device.root())
            .args(["peer", "live-host"])
            .args(args)
            .output()
            .unwrap()
    };
    let did = host.key.did_key();
    let issue = |slots: &str| {
        call(
            &root,
            &[
                "delegate",
                "collective:ethosengine/elohim",
                slots,
                "3",
                &did,
            ],
        )
    };
    let file = dir.path().join("standing.json");
    let install = ["install", file.to_str().unwrap()];
    assert!(!issue("17").status.success());
    let first = issue("4");
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let mut tampered: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    tampered["terms"]["standing"]["slots"] = serde_json::json!(12);
    std::fs::write(&file, tampered.to_string()).unwrap();
    assert!(!call(&host, &install).status.success());
    std::fs::write(&file, first.stdout).unwrap();
    assert!(call(&host, &install).status.success());
    let slots = || {
        serde_json::from_slice::<serde_json::Value>(&call(&host, &["status"]).stdout).unwrap()
            ["offeredSlots"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(slots(), 0);
    assert!(!call(&host, &["contribute", "5"]).status.success());
    assert!(call(&host, &["contribute", "2"]).status.success());
    assert_eq!(slots(), 2);
    assert!(call(&host, &["contribute", "0"]).status.success());
    assert_eq!(slots(), 0);
    assert!(call(&host, &["contribute", "1"]).status.success());
    std::fs::write(&file, issue("6").stdout).unwrap();
    assert!(call(&host, &install).status.success());
    assert_eq!(slots(), 0, "new limits require consent again");
}

#[test]
fn standing_readers_are_explicit_even_within_one_roster() {
    let (keys, root, host, guest) = lane_rehearsal::trio();
    let call = |d: &Device, args: &[&str]| {
        d.command()
            .current_dir(d.root())
            .args(["peer", "live-host"])
            .args(args)
            .output()
            .unwrap()
    };
    let host_id = host.key.did_key();
    let guest_id = guest.key.did_key();
    let issue = |extra: &[&str]| {
        let mut args = vec![
            "delegate",
            "collective:ethosengine/elohim",
            "3",
            "2",
            &host_id,
        ];
        args.extend_from_slice(extra);
        call(&root, &args)
    };
    let path = keys.path().join("scope.json");
    let install = ["install", path.to_str().unwrap()];
    assert!(!issue(&["--readers"]).status.success());
    assert!(!issue(&["--readers", "did:key:zUnadmitted"])
        .status
        .success());
    let narrow = issue(&[]);
    assert!(narrow.status.success());
    std::fs::write(&path, narrow.stdout).unwrap();
    assert!(!call(&guest, &install).status.success());
    assert!(call(&host, &install).status.success());
    assert!(call(&host, &["contribute", "1"]).status.success());
    let extended = issue(&["--readers", &guest_id]);
    assert!(extended.status.success());
    std::fs::write(&path, extended.stdout).unwrap();
    assert!(call(&guest, &install).status.success());
    assert!(!call(&guest, &["contribute", "1"]).status.success());
    assert!(call(&host, &install).status.success());
    let status: serde_json::Value =
        serde_json::from_slice(&call(&host, &["status"]).stdout).unwrap();
    assert_eq!(status["offeredSlots"], 0);
}

// --- Review-crosses (agents-arrive-briefed/Review-crosses): review, appointment and acceptance
// --- recorded on one admitted device count for a station fulfilled on another. ---------------

/// One device's seat in the cross-device acceptance fixture: its checkout carries the station
/// declaration, and every act runs as `epr` with the device's own key.
fn seat_run(device: &Device, args: &[&str]) -> serde_json::Value {
    let out = device
        .command()
        .current_dir(device.checkout.path())
        .env("EPR_UNDER_TEST", "1")
        .env_remove("CODEX_THREAD_ID")
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn seat_refused(device: &Device, args: &[&str]) -> String {
    let out = device
        .command()
        .current_dir(device.checkout.path())
        .env("EPR_UNDER_TEST", "1")
        .env_remove("CODEX_THREAD_ID")
        .args(args)
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "{args:?} was admitted: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Declare and commit station `work/A` in a device's checkout.
fn declare_work_station(root: &Path) {
    for (rel, text) in [
        (".claude/epr-meta/recipes.yaml", "version: 1\nrecipes:\n  - id: fixture\n    version: 1\n    description: Fixture\n    stages:\n      - {name: plan, artifactKind: 'doc:plan', paths: ['plans/*.md']}\n    edges: []\n"),
        (".epr-meta/work.habit.md", "---\nepr-habit-version: 1\nid: work\nstatus: red\nactive: true\ninvariant: Work together\nretire-when: Done\nchecks: [echo fixture]\n---\n"),
        (".epr-meta/work.stations.md", "---\nepr-stations-version: 1\nhabit: work\nversion: 1\n---\n\n- **A** — work together\n\n  Verify: it holds.\n"),
        ("reports/a.md", "# A\n\nDone.\n"),
    ] {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        git(root, &["add", rel]);
    }
    git(root, &["commit", "-qm", "station fixture"]);
}

/// Cross `from`'s own station envelopes into `to`, as a fold of `from`'s channel would, and cache
/// `from`'s serve statement on `to` listing `from`'s store (and `extra_stores`).
fn cross(from: &Device, to: &Device, chain_root: &Device, extra_stores: &[String]) {
    cross_in(from, to, chain_root, extra_stores, &|_| false);
}

/// [`cross`], with the envelopes `later` picks held back to a second fetch: one fetch is sorted
/// into the sender's order, but a fetch truncated before an earlier event folds a later one first
/// (`eprfs_peer` fold.rs, `order_sender_events`).
fn cross_in(
    from: &Device,
    to: &Device,
    chain_root: &Device,
    extra_stores: &[String],
    later: &dyn Fn(&ChannelEvent) -> bool,
) {
    use elohim_epr_cli::flow::station_crossing as crossing;
    let from_root = from.checkout.path();
    let to_root = to.checkout.path();
    let did = from.key.did_key();
    crossing::repair_at(from_root, &did, crossing::Mode::Write).unwrap();
    let raw = SidecarFlowStore::open(from_root)
        .unwrap()
        .records()
        .unwrap();
    let store = crossing::incarnation_of(&raw).unwrap().1;
    let events: Vec<ChannelEvent> = raw
        .into_iter()
        .filter_map(|(_, record)| match record {
            FlowRecord::Event(event)
                if crossing::is_crossing_envelope(&event) && !crossing::is_folded(&event) =>
            {
                Some(ChannelEvent {
                    cid: atom_cid(&event).unwrap(),
                    event,
                })
            }
            _ => None,
        })
        .collect();
    let (held, first): (Vec<ChannelEvent>, Vec<ChannelEvent>) =
        events.into_iter().partition(|e| later(e));
    let list = checked_in_allow_list();
    for batch in [first, held] {
        fold_events(
            &SidecarFlowStore::open(to_root).unwrap(),
            &did,
            &batch,
            &list,
        )
        .unwrap();
    }
    let mut stores = vec![store.to_string()];
    stores.extend(extra_stores.iter().cloned());
    let signed = crossing::Statement {
        version: crossing::STATEMENT_VERSION.into(),
        device: did.clone(),
        chain_root: chain_root.key.did_key(),
        repository: "repo:ethosengine/elohim".into(),
        stores,
        lane_v1: None,
        lane_ready_v1: None,
        awareness_v1: None,
    }
    .sign(|bytes| from.key.sign(bytes));
    let seq = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos() as u64;
    crossing::cache_statement(
        to_root,
        &did,
        seq,
        "root",
        &signed.to_bytes(),
        Some((
            &to_root.join(format!(".eprfs/status/participants/{HANDLE}.jsonl")),
            &chain_root.key.did_key(),
        )),
    )
    .unwrap();
}

/// What the cross-device fixture leaves: A fulfilled `work/A`; B's one session reviewed it by
/// CID; A's one session appointed B's seat; B's seat accepted. Each act was crossed to the other
/// device as a fold would carry it.
struct CrossDevice {
    _keys: TempDir,
    a: Device,
    b: Device,
    commitment: String,
    review: String,
    appointment: String,
    acceptance: String,
}

/// Declare the station on a device and record its checkout as the store its peer serves, so each
/// station verb there crosses its own record at once (the after-verb pass), as on a live device.
fn serving_device(device: &Device) {
    declare_work_station(device.checkout.path());
    save_served_table(device, device.checkout.path(), None);
}

/// The kinds and records of a device's own attributed envelopes, read straight after a verb.
fn attributed_now(device: &Device) -> Vec<(String, String)> {
    own_attributed(device)
        .iter()
        .map(|e| {
            let slot = |prefix: &str| {
                e.classified_as
                    .iter()
                    .find_map(|s| s.strip_prefix(prefix))
                    .unwrap_or_default()
                    .to_string()
            };
            (slot("reason:"), slot("record:"))
        })
        .collect()
}

/// `args` with the value after `flag` replaced.
fn with_flag(mut args: Vec<String>, flag: &str, value: &str) -> Vec<String> {
    let at = args.iter().position(|a| a == flag).unwrap() + 1;
    args[at] = value.to_string();
    args
}

fn cross_device_acceptance() -> CrossDevice {
    let (keys, a, b) = household();
    serving_device(&a);
    serving_device(&b);

    // A: one session claims and fulfils.
    let implementer = seat_run(
        &a,
        &[
            "actor",
            "claim",
            "--as",
            "agent:implementer@fixture",
            "--session",
            "seat-a",
            "--json",
        ],
    )["recordCid"]
        .as_str()
        .unwrap()
        .to_string();
    let claim = seat_run(
        &a,
        &[
            "flow",
            "claim",
            "--on",
            "work/A",
            "--session",
            "seat-a",
            "--json",
        ],
    );
    let commitment = claim["commitment_cid"].as_str().unwrap().to_string();
    let done = seat_run(
        &a,
        &[
            "flow",
            "fulfill",
            "--on",
            "work/A",
            "--report",
            "reports/a.md",
            "--status",
            "DONE",
            "--session",
            "seat-a",
            "--json",
        ],
    );
    let fulfillment = done["record_cid"].as_str().unwrap().to_string();
    let resource = done["evidence"].as_str().unwrap().to_string();
    cross(&a, &b, &a, &[]);

    // B: one session, the same role title as A's seat, reviews A's commitment by its CID.
    let seat = seat_run(
        &b,
        &[
            "actor",
            "claim",
            "--as",
            "agent:implementer@fixture",
            "--session",
            "seat-b",
            "--json",
        ],
    )["recordCid"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(seat, implementer);
    let review = seat_run(
        &b,
        &[
            "flow",
            "note",
            "--on",
            &commitment,
            "--kind",
            "verdict",
            "--verdict",
            "approved",
            "--reason",
            "technical review passed",
            "--session",
            "seat-b",
            "--json",
        ],
    )["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    // The verb itself crossed it, attributed, before any repair (review of eaaa1163b570, E1).
    assert_eq!(
        attributed_now(&b),
        [("verdict".to_string(), review.clone())]
    );
    cross(&b, &a, &a, &[]);

    // A appoints B's seat; the appointment crosses attributed.
    let appointment = seat_run(
        &a,
        &[
            "flow",
            "note",
            "--on",
            &commitment,
            "--kind",
            "ruling",
            "--reason",
            "appoint the sibling's seat",
            "--appoint",
            &seat,
            "--session",
            "seat-a",
            "--json",
        ],
    )["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        attributed_now(&a),
        [("appoint".to_string(), appointment.clone())]
    );

    // B accepts, with a report pinning the fulfilment's resource.
    let report = serde_json::json!({
        "intent": "the station does what it says", "revision": "fixture",
        "environment": "household fixture", "actions": ["read the report"],
        "observations": ["it holds"], "limitations": [],
        "evidence": [{"path": "reports/a.md", "cid": resource}],
    });
    for device in [&a, &b] {
        std::fs::write(
            device.checkout.path().join("acceptance.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
    let accept = |fulfillment: &str| {
        vec![
            "flow".to_string(),
            "note".into(),
            "--on".into(),
            commitment.clone(),
            "--kind".into(),
            "verdict".into(),
            "--verdict".into(),
            "approved".into(),
            "--reason".into(),
            "used it against its intent".into(),
            "--purpose".into(),
            "acceptance".into(),
            "--appointment".into(),
            appointment.clone(),
            "--fulfillment".into(),
            fulfillment.to_string(),
            "--review".into(),
            review.clone(),
            "--report".into(),
            "acceptance.json".into(),
            "--session".into(),
            "seat-b".into(),
            "--json".into(),
        ]
    };
    let refuse = |args: Vec<String>| {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        seat_refused(&b, &args)
    };
    // Before A's appointment has crossed to B, an acceptance naming it is refused as not observed
    // here yet, not as a wrong appointment (review of eaaa1163b570, T1).
    let unobserved = refuse(accept(&fulfillment));
    assert!(
        unobserved.contains(&format!(
            "the appointment {appointment} is not observed on this device yet"
        )),
        "{unobserved}"
    );
    cross(&a, &b, &a, &[]);
    // A review that names no record here is unobserved; one that is observed and wrong says so.
    let unobserved = refuse(with_flag(accept(&fulfillment), "--review", &resource));
    assert!(
        unobserved.contains(&format!(
            "the review {resource} is not observed on this device yet"
        )),
        "{unobserved}"
    );
    let wrong = refuse(with_flag(accept(&fulfillment), "--appointment", &review));
    assert!(
        wrong.contains("appointment does not appoint this actor to this commitment"),
        "{wrong}"
    );
    let wrong = refuse(with_flag(accept(&fulfillment), "--review", &appointment));
    assert!(
        wrong.contains("review must be an approved technical verdict on the commitment"),
        "{wrong}"
    );
    // Refused on B before anything is written: a fulfilment that is not the current one.
    assert!(refuse(accept(&review)).contains("current fulfilment"));
    // B's seat cannot appoint itself.
    let mut own = accept(&fulfillment);
    own.truncate(4);
    own.extend(
        [
            "--kind",
            "ruling",
            "--reason",
            "appoint myself",
            "--appoint",
            &seat,
            "--session",
            "seat-b",
        ]
        .map(String::from),
    );
    assert!(refuse(own).contains("appoint itself"));
    let args = accept(&fulfillment);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let acceptance = seat_run(&b, &args)["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        attributed_now(&b),
        [
            ("verdict".to_string(), review.clone()),
            ("accept".to_string(), acceptance.clone())
        ]
    );
    cross(&b, &a, &a, &[]);
    CrossDevice {
        _keys: keys,
        a,
        b,
        commitment,
        review,
        appointment,
        acceptance,
    }
}

/// B's own acts on A's commitment as B's store crosses them: attributed, naming A's commitment and
/// station, the seat's claim, its session and the criterion.
fn own_attributed(device: &Device) -> Vec<FlowEvent> {
    SidecarFlowStore::open(device.checkout.path())
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| {
            elohim_epr_cli::flow::station_crossing::is_crossing_envelope(e)
                && !elohim_epr_cli::flow::station_crossing::is_folded(e)
                && e.classified_as
                    .iter()
                    .any(|s| s == "measure:station-record@2")
        })
        .collect()
}

#[test]
fn a_sibling_seat_records_on_a_crossed_commitment_and_its_acts_cross_attributed() {
    let fx = cross_device_acceptance();
    let slot = |e: &FlowEvent, prefix: &str| {
        e.classified_as
            .iter()
            .find_map(|s| s.strip_prefix(prefix))
            .map(str::to_string)
    };
    let on_b = own_attributed(&fx.b);
    let kinds: Vec<_> = on_b.iter().map(|e| slot(e, "reason:").unwrap()).collect();
    assert_eq!(kinds, ["verdict", "accept"]);
    for e in &on_b {
        assert_eq!(slot(e, "commitment:"), Some(fx.commitment.clone()));
        assert_eq!(slot(e, "address:").as_deref(), Some("work/A"));
        assert_eq!(slot(e, "session:").as_deref(), Some("seat-b"));
        assert_eq!(slot(e, "independence:").as_deref(), Some("device@1"));
    }
    assert_eq!(slot(&on_b[0], "record:"), Some(fx.review.clone()));
    assert_eq!(slot(&on_b[1], "record:"), Some(fx.acceptance.clone()));
    assert_eq!(slot(&on_b[1], "appointment:"), Some(fx.appointment.clone()));
    // A's appointment of B's seat crosses attributed too; A's claim and fulfilment stay @1.
    let on_a = own_attributed(&fx.a);
    assert_eq!(on_a.len(), 1);
    assert_eq!(slot(&on_a[0], "reason:").as_deref(), Some("appoint"));
    assert_eq!(slot(&on_a[0], "record:"), Some(fx.appointment.clone()));
}

fn store_of(device: &Device) -> String {
    let raw = SidecarFlowStore::open(device.checkout.path())
        .unwrap()
        .records()
        .unwrap();
    elohim_epr_cli::flow::station_crossing::incarnation_of(&raw)
        .unwrap()
        .1
        .to_string()
}

/// The commitment's evidence as `epr flow context` reads it on its home device.
fn evidence_of(device: &Device, commitment: &str) -> serde_json::Value {
    let context = serde_json::to_value(
        elohim_epr_cli::flow::context::context(
            device.checkout.path(),
            ".epr-meta/work.stations.md",
        )
        .unwrap(),
    )
    .unwrap();
    fn find(value: &serde_json::Value, commitment: &str) -> Option<serde_json::Value> {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("commitment").and_then(|c| c.as_str()) == Some(commitment)
                    && map.contains_key("acceptance")
                {
                    return Some(value.clone());
                }
                map.values().find_map(|v| find(v, commitment))
            }
            serde_json::Value::Array(items) => items.iter().find_map(|v| find(v, commitment)),
            _ => None,
        }
    }
    find(&context, commitment).unwrap_or_else(|| panic!("no evidence for {commitment}: {context}"))
}

#[test]
fn a_sibling_review_and_acceptance_count_on_the_home_device_with_their_criterion() {
    let fx = cross_device_acceptance();
    let (a, b, commitment) = (&fx.a, &fx.b, &fx.commitment);
    let read = evidence_of(a, commitment);
    assert!(
        read["technical_reviews"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == &serde_json::json!(fx.review)),
        "{read}"
    );
    // B's own replay of A's chain never reads accepted: the acceptance lives in B's chain, on a
    // claim B's chain does not hold, and only A judges it.
    {
        use elohim_epr_cli::flow::{station_crossing as crossing, stations};
        let root = b.checkout.path();
        let raw = SidecarFlowStore::open(root).unwrap().records().unwrap();
        let readings = crossing::readings(root, &raw, &stations::declared(root));
        let of_a: Vec<_> = readings.iter().filter(|r| r.address == "work/A").collect();
        assert!(!of_a.is_empty());
        for reading in of_a {
            assert_ne!(
                reading.recorded_state,
                Some("accepted"),
                "{:?}",
                reading.lines
            );
        }
    }
    assert_eq!(read["acceptance"], "accepted", "{read}");
    assert!(
        read["independence"]
            .as_str()
            .is_some_and(|text| text.starts_with("device@1")),
        "{read}"
    );
    assert!(
        read["acceptance_records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == &serde_json::json!(fx.acceptance)),
        "{read}"
    );

    // B's statement now lists A's store: B is no longer another device for A's records.
    cross(b, a, a, &[store_of(a)]);
    let read = evidence_of(a, commitment);
    assert_ne!(read["acceptance"], "accepted", "{read}");
    assert!(
        read["crossed"]
            .to_string()
            .contains("also lists this device's store"),
        "{read}"
    );
    // Restored, it counts again; then B's statement is gone from A's cache and nothing counts.
    cross(b, a, a, &[]);
    assert_eq!(evidence_of(a, commitment)["acceptance"], "accepted");
    let cache = a
        .checkout
        .path()
        .join(".eprfs/status/crossing-binding.json");
    let mut held: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&cache).unwrap()).unwrap();
    held["devices"]
        .as_object_mut()
        .unwrap()
        .remove(&b.key.did_key());
    std::fs::write(&cache, serde_json::to_vec(&held).unwrap()).unwrap();
    let read = evidence_of(a, commitment);
    assert_ne!(read["acceptance"], "accepted", "{read}");
    assert!(
        read["crossed"].to_string().contains("no serve statement"),
        "{read}"
    );
}

/// Review of eaaa1163b570, finding E2, end to end: B requests changes on A's first fulfilment; A
/// folds that and fulfils again; B approves and accepts the second. A reads accepted: the red on
/// the first fulfilment is not later than an acceptance of the second. Then B requests changes on
/// the second: a genuine later red, and A no longer reads accepted.
#[test]
fn a_sibling_red_on_an_earlier_fulfilment_recovers_and_a_later_red_still_counts() {
    let (_keys, a, b) = household();
    serving_device(&a);
    serving_device(&b);
    let seat_of = |device: &Device, session: &str| {
        seat_run(
            device,
            &[
                "actor",
                "claim",
                "--as",
                "agent:implementer@fixture",
                "--session",
                session,
                "--json",
            ],
        )["recordCid"]
            .as_str()
            .unwrap()
            .to_string()
    };
    seat_of(&a, "seat-a");
    let commitment = seat_run(
        &a,
        &[
            "flow",
            "claim",
            "--on",
            "work/A",
            "--session",
            "seat-a",
            "--json",
        ],
    )["commitment_cid"]
        .as_str()
        .unwrap()
        .to_string();
    // The fulfil verb by address; on a fulfilled commitment it appends nothing and reports the
    // report's evidence address.
    let fulfil = |on: &str| {
        seat_run(
            &a,
            &[
                "flow",
                "fulfill",
                "--on",
                on,
                "--report",
                "reports/a.md",
                "--status",
                "DONE",
                "--session",
                "seat-a",
                "--json",
            ],
        )
    };
    let first_done = fulfil("work/A");
    let first = first_done["record_cid"].as_str().unwrap().to_string();
    cross(&a, &b, &a, &[]);
    let seat = seat_of(&b, "seat-b");
    let verdict = |value: &str| {
        seat_run(
            &b,
            &[
                "flow",
                "note",
                "--on",
                &commitment,
                "--kind",
                "verdict",
                "--verdict",
                value,
                "--reason",
                "read against the station",
                "--session",
                "seat-b",
                "--json",
            ],
        )["record_cid"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let red_on_first = verdict("changes-requested");
    cross(&b, &a, &a, &[]);

    // A addresses the request: the report changes on both checkouts, and A fulfils again.
    for device in [&a, &b] {
        let root = device.checkout.path();
        std::fs::write(root.join("reports/a.md"), "# A\n\nDone, with the change.\n").unwrap();
        git(root, &["commit", "-qam", "address the requested change"]);
    }
    // The verb never fulfils a fulfilled commitment again, but the ledger holds several
    // productions on one commitment (a production by another means, or a restored record): the
    // second is A's first fulfilment with the changed report's address, appended as it would be.
    let done = fulfil(&commitment);
    assert_eq!(done["appended"], false, "{done}");
    let resource = done["evidence"].as_str().unwrap().to_string();
    let old_resource = first_done["evidence"].as_str().unwrap().to_string();
    assert_ne!(resource, old_resource);
    let mut store = SidecarFlowStore::open(a.checkout.path()).unwrap();
    let Some(FlowRecord::Event(mut production)) = store
        .records()
        .unwrap()
        .into_iter()
        .find(|(cid, _)| cid.to_string() == first)
        .map(|(_, record)| record)
    else {
        panic!("no first fulfilment {first}")
    };
    production.resource = resource.parse().unwrap();
    for slot in production.classified_as.iter_mut() {
        *slot = slot.replace(&old_resource, &resource);
    }
    production.occurred_at = rfc3339(now_unix_s() + 1);
    let second = store
        .append(FlowRecord::Event(production))
        .unwrap()
        .to_string();
    assert_ne!(first, second);
    cross(&a, &b, &a, &[]);
    let review = verdict("approved");
    cross(&b, &a, &a, &[]);
    let appointment = seat_run(
        &a,
        &[
            "flow",
            "note",
            "--on",
            &commitment,
            "--kind",
            "ruling",
            "--reason",
            "appoint the sibling's seat",
            "--appoint",
            &seat,
            "--session",
            "seat-a",
            "--json",
        ],
    )["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    cross(&a, &b, &a, &[]);
    let report = serde_json::json!({
        "intent": "the station does what it says", "revision": "fixture",
        "environment": "household fixture", "actions": ["read the report"],
        "observations": ["it holds"], "limitations": [],
        "evidence": [{"path": "reports/a.md", "cid": resource}],
    });
    for device in [&a, &b] {
        std::fs::write(
            device.checkout.path().join("acceptance.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
    }
    let acceptance = seat_run(
        &b,
        &[
            "flow",
            "note",
            "--on",
            &commitment,
            "--kind",
            "verdict",
            "--verdict",
            "approved",
            "--reason",
            "used it against its intent",
            "--purpose",
            "acceptance",
            "--appointment",
            &appointment,
            "--fulfillment",
            &second,
            "--review",
            &review,
            "--report",
            "acceptance.json",
            "--session",
            "seat-b",
            "--json",
        ],
    )["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    cross(&b, &a, &a, &[]);

    let red_line = |record: &str| format!("subsequent evidence requires revalidation: {record}");
    let read = evidence_of(&a, &commitment);
    assert_eq!(read["acceptance"], "accepted", "{read}");
    for counted in [&red_on_first, &review] {
        assert!(
            read["technical_reviews"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r == &serde_json::json!(counted)),
            "{read}"
        );
    }
    assert!(
        read["acceptance_records"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r == &serde_json::json!(acceptance)),
        "{read}"
    );
    assert!(
        !read.to_string().contains(&red_line(&red_on_first)),
        "{read}"
    );

    // B now requests changes on the second fulfilment: later in B's chain than its acceptance.
    let red_on_second = verdict("changes-requested");
    cross(&b, &a, &a, &[]);
    let read = evidence_of(&a, &commitment);
    assert_ne!(read["acceptance"], "accepted", "{read}");
    assert!(
        read.to_string().contains(&red_line(&red_on_second)),
        "{read}"
    );
    assert!(
        !read.to_string().contains(&red_line(&red_on_first)),
        "{read}"
    );
}

/// Start B's peer serving B's checkout under `policy`, on a fresh port; the peer address to fold
/// from, and the channel root B now serves.
async fn serve_b(a: &Device, b: &Device, policy: &Path) -> (PeerDaemon, String, String) {
    let shapes = elohim_epr_cli::flow::station_crossing::shape_registry();
    let allow = CrossingAllowList::from_policy_file(policy, &shapes).unwrap();
    let rules = eprfs_peer::Rules::from_policy_file(policy, &shapes).unwrap();
    let b_store = SidecarFlowStore::open(b.checkout.path()).unwrap();
    let root = project_channel(&b_store, &allow)
        .unwrap()
        .root()
        .to_string();
    let port = free_port();
    let b_signer = DeviceKey::load(&b.key_file).unwrap();
    let daemon = PeerDaemon::start(PeerConfig {
        key: PeerKey::load_or_generate(&b.peer_dir()).unwrap(),
        device: b.key.did_key(),
        chain_root: a.key.did_key(),
        flow_root: b.checkout.path().to_path_buf(),
        roster: b
            .checkout
            .path()
            .join(format!(".eprfs/status/participants/{HANDLE}.jsonl")),
        state_dir: b.peer_dir(),
        rules,
        policy: Some(policy.to_path_buf()),
        relay: None,
        listen: Some(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)),
        peers: Vec::new(),
        signer: Arc::new(move |m: &[u8]| b_signer.sign(m)),
        verifier: Arc::new(|d: &str, m: &[u8], s: &[u8]| device_key::verify(d, m, s)),
        log: Arc::new(|_: &str| {}),
        payload_store: None,
        install: Default::default(),
        shapes,
        binding: Default::default(),
    })
    .await
    .unwrap();
    // The daemon projects on its first tick.
    tokio::time::sleep(std::time::Duration::from_millis(600)).await;
    (daemon, format!("{}@127.0.0.1:{port}", b.node_id()), root)
}

/// Review of eaaa1163b570, finding T3: a real two-binary run. `EPR_OLD_RECEIVER` names a released
/// `epr` that registers `station-record@1` and not `station-record@2`; device A folds B's channel
/// with that binary as its `epr flow fold`, while B's sender is this build. (a) B's tail is one
/// attributed `station-record@2` verdict; (b) a `station-record@1` claim follows it. Then this
/// build folds the same, unchanged head on A. Without `EPR_OLD_RECEIVER` the test says so and
/// passes without running anything: it is a probe for a named binary, not a simulation of one.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_receiver_refuses_attributed_records_and_this_build_folds_them_after() {
    let Some(old) = std::env::var_os("EPR_OLD_RECEIVER") else {
        eprintln!("two-binary probe: SKIPPED, EPR_OLD_RECEIVER is not set; nothing was run");
        return;
    };
    let version = Command::new(&old).arg("--version").output().unwrap();
    assert!(version.status.success());
    eprintln!(
        "two-binary probe: RAN, old receiver {} reports {}",
        std::path::Path::new(&old).display(),
        String::from_utf8_lossy(&version.stdout).trim()
    );
    let (keys, a, b) = household();
    serving_device(&a);
    serving_device(&b);
    let policy = keys.path().join("pool-policy.json");
    std::fs::write(
        &policy,
        r#"{"berth": {"channel": {"crosses": {}, "shaped": {
            "station-record@1": {"kinds": ["claim", "fulfil", "verdict", "appoint", "accept"], "shape": "station-record@1"},
            "station-record@2": {"kinds": ["verdict", "appoint", "accept"], "shape": "station-record@2"}
        }}}}"#,
    )
    .unwrap();
    for (device, session) in [(&a, "seat-a"), (&b, "seat-b")] {
        seat_run(
            device,
            &[
                "actor",
                "claim",
                "--as",
                "agent:implementer@fixture",
                "--session",
                session,
                "--json",
            ],
        );
    }
    let commitment = seat_run(
        &a,
        &[
            "flow",
            "claim",
            "--on",
            "work/A",
            "--session",
            "seat-a",
            "--json",
        ],
    )["commitment_cid"]
        .as_str()
        .unwrap()
        .to_string();
    seat_run(
        &a,
        &[
            "flow",
            "fulfill",
            "--on",
            "work/A",
            "--report",
            "reports/a.md",
            "--status",
            "DONE",
            "--session",
            "seat-a",
            "--json",
        ],
    );
    cross(&a, &b, &a, &[]);
    seat_run(
        &b,
        &[
            "flow",
            "note",
            "--on",
            &commitment,
            "--kind",
            "verdict",
            "--verdict",
            "approved",
            "--reason",
            "read against the station",
            "--session",
            "seat-b",
            "--json",
        ],
    );
    let attributed = own_attributed(&b);
    assert_eq!(attributed.len(), 1);
    let attributed = atom_cid(&attributed[0]).unwrap().to_string();

    let b_did = b.key.did_key();
    let policy_arg = policy.to_str().unwrap().to_string();
    let fold = |program: &std::ffi::OsStr, peer: &str, root: &str| {
        let template = a.command();
        let mut command = Command::new(program);
        for (key, value) in template.get_envs() {
            match value {
                Some(value) => command.env(key, value),
                None => command.env_remove(key),
            };
        }
        let out = command
            .args([
                "flow",
                "fold",
                "--from",
                &b_did,
                "--root",
                root,
                "--repo",
                a.root(),
                "--peer",
                peer,
                "--policy",
                &policy_arg,
                "--json",
            ])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(out.status.success(), "{stderr}");
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        (json, stderr)
    };
    let folded_from_b = || -> Vec<String> {
        SidecarFlowStore::open(a.checkout.path())
            .unwrap()
            .events()
            .unwrap()
            .into_iter()
            .filter(|(_, e)| via_device(e) == Some(b_did.as_str()))
            .map(|(_, e)| {
                e.classified_as
                    .iter()
                    .find(|s| s.starts_with("measure:"))
                    .cloned()
                    .unwrap_or_default()
            })
            .collect()
    };
    let refused_on_a = || -> Vec<String> {
        HeadTable::load(&a.peer_dir())
            .unwrap()
            .nacks
            .get(&b_did)
            .map(|n| n.refused.iter().cloned().collect())
            .unwrap_or_default()
    };

    // (a) The old receiver, B's tail only the attributed verdict: refused, named, nothing folded.
    let (daemon, peer, root_a) = serve_b(&a, &b, &policy).await;
    let (json, stderr) = fold(&old, &peer, &root_a);
    eprintln!("(a) old receiver: {json} {stderr}");
    assert_eq!(json["appended"], 0, "{json}");
    assert_eq!(json["refused"], 1, "{json}");
    assert!(stderr.contains("station-record@2"), "{stderr}");
    assert!(folded_from_b().is_empty());
    assert_eq!(refused_on_a(), std::slice::from_ref(&attributed));
    daemon.shutdown().await;

    // (b) B claims its own station after the verdict: a station-record@1 follows the @2.
    let stations = b.checkout.path().join(".epr-meta/work.stations.md");
    let mut text = std::fs::read_to_string(&stations).unwrap();
    text.push_str("\n- **B** — work together too\n\n  Verify: it holds.\n");
    std::fs::write(&stations, text).unwrap();
    git(b.checkout.path(), &["commit", "-qam", "a second station"]);
    seat_run(
        &b,
        &[
            "flow",
            "claim",
            "--on",
            "work/B",
            "--session",
            "seat-b",
            "--json",
        ],
    );
    let (daemon, peer, root_b) = serve_b(&a, &b, &policy).await;
    assert_ne!(root_a, root_b);
    let (json, stderr) = fold(&old, &peer, &root_b);
    eprintln!("(b) old receiver: {json} {stderr}");
    assert_eq!(json["appended"], 1, "{json}");
    assert_eq!(json["refused"], 1, "{json}");
    assert_eq!(folded_from_b(), ["measure:station-record@1"]);

    // This build, on A, folds the same unchanged head: the verdict it refused now folds.
    let (json, stderr) = fold(env!("CARGO_BIN_EXE_epr").as_ref(), &peer, &root_b);
    eprintln!("upgraded receiver: {json} {stderr}");
    assert_eq!(json["appended"], 1, "{json}");
    assert_eq!(json["refused"], 0, "{json}");
    assert!(!stderr.contains("station-record@2"), "{stderr}");
    let mut folded = folded_from_b();
    folded.sort();
    assert_eq!(
        folded,
        ["measure:station-record@1", "measure:station-record@2"]
    );
    // The one-shot fold records refusals and never retires one, so A's table still lists the
    // verdict's envelope; the serving daemon retires a refusal whose original now folds under its
    // allow-list (`recheck_held`, on restart or relist), which this probe does not run.
    assert_eq!(refused_on_a(), [attributed]);
    daemon.shutdown().await;
}

/// Review of 627ffe224a07, E2: the fulfilment a seat judged is pinned when `epr flow note` records
/// its verdict, from the bound prefix of the home device's chain in that chain's order. B folds A's
/// records as claim, F2, F1 for A's chain claim -> F1 -> F2: B's red names F2 on its note and on its
/// envelope, and a later repair emits the same pin.
#[test]
fn a_seat_pins_the_fulfilment_it_judged_by_chain_order_not_arrival() {
    use elohim_epr_cli::flow::station_crossing as crossing;
    let (_keys, a, b) = household();
    serving_device(&a);
    serving_device(&b);
    for (device, session) in [(&a, "seat-a"), (&b, "seat-b")] {
        seat_run(
            device,
            &[
                "actor",
                "claim",
                "--as",
                "agent:implementer@fixture",
                "--session",
                session,
                "--json",
            ],
        );
    }
    let commitment = seat_run(
        &a,
        &[
            "flow",
            "claim",
            "--on",
            "work/A",
            "--session",
            "seat-a",
            "--json",
        ],
    )["commitment_cid"]
        .as_str()
        .unwrap()
        .to_string();
    let first = seat_run(
        &a,
        &[
            "flow",
            "fulfill",
            "--on",
            "work/A",
            "--report",
            "reports/a.md",
            "--status",
            "DONE",
            "--session",
            "seat-a",
            "--json",
        ],
    )["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    // A second production on the commitment, as in the end-to-end E2 test: the verb never fulfils
    // a fulfilled commitment again, so it is appended as the ledger would hold it.
    let mut store = SidecarFlowStore::open(a.checkout.path()).unwrap();
    let Some(FlowRecord::Event(mut production)) = store
        .records()
        .unwrap()
        .into_iter()
        .find(|(cid, _)| cid.to_string() == first)
        .map(|(_, record)| record)
    else {
        panic!("no first fulfilment {first}")
    };
    production.occurred_at = rfc3339(now_unix_s() + 1);
    let (was, now) = (
        production.resource.to_string(),
        elohim_epr_cli::flow::body_cid("a second production"),
    );
    production.resource = now;
    for slot in production.classified_as.iter_mut() {
        *slot = slot.replace(&was, &now.to_string());
    }
    let second = store
        .append(FlowRecord::Event(production))
        .unwrap()
        .to_string();
    crossing::repair_at(a.checkout.path(), &a.key.did_key(), crossing::Mode::Write).unwrap();
    // B receives F2 before F1: F1 is held back to a second fetch.
    let slot = |e: &ChannelEvent| {
        e.event
            .classified_as
            .iter()
            .find_map(|s| s.strip_prefix("record:"))
            .unwrap_or_default()
            .to_string()
    };
    cross_in(&a, &b, &a, &[], &|e| slot(e) == first);
    let arrived: Vec<String> = SidecarFlowStore::open(b.checkout.path())
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .filter_map(|(_, e)| {
            e.classified_as
                .iter()
                .find_map(|s| s.strip_prefix("record:"))
                .map(str::to_string)
        })
        .filter(|r| *r == first || *r == second)
        .collect();
    assert_eq!(arrived, [second.clone(), first.clone()]);
    let red = seat_run(
        &b,
        &[
            "flow",
            "note",
            "--on",
            &commitment,
            "--kind",
            "verdict",
            "--verdict",
            "changes-requested",
            "--reason",
            "read against the station",
            "--session",
            "seat-b",
            "--json",
        ],
    )["record_cid"]
        .as_str()
        .unwrap()
        .to_string();
    let note_slots = SidecarFlowStore::open(b.checkout.path())
        .unwrap()
        .events()
        .unwrap()
        .into_iter()
        .find(|(cid, _)| cid.to_string() == red)
        .map(|(_, e)| e.classified_as)
        .unwrap();
    assert!(
        note_slots.contains(&format!("{}{second}", crossing::JUDGED_SLOT)),
        "{note_slots:?}"
    );
    let evidence = || {
        own_attributed(&b)
            .iter()
            .find(|e| e.classified_as.contains(&format!("record:{red}")))
            .and_then(|e| {
                e.classified_as
                    .iter()
                    .find_map(|s| s.strip_prefix("evidence:"))
                    .map(str::to_string)
            })
    };
    assert_eq!(evidence(), Some(second.clone()));
    let again =
        crossing::repair_at(b.checkout.path(), &b.key.did_key(), crossing::Mode::Write).unwrap();
    assert_eq!((again.appended, again.divergent), (0, 0), "{again:?}");
    assert_eq!(evidence(), Some(second));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn meaning_qualification_returns_over_iroh_and_reconnect_is_idempotent() {
    use serde_json::{json, Value};

    fn meaning(device: &Device, args: &[&str]) -> Value {
        let out = device
            .command()
            .current_dir(device.root())
            .args(["flow", "meaning"])
            .args(args)
            .args(["--root", device.root(), "--json"])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }

    async fn transfer(a: &Device, from: &Device, to: &Device, policy: &Path, expected: usize) {
        let (daemon, address, _) = serve_b(a, from, policy).await;
        let mut receiver = serve_command(to, policy)
            .args(["--peer", &address])
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let ready = wait_for_serving(&mut receiver);
        let start = Instant::now();
        let mut observed = 0;
        while ready.starts_with(elohim_epr_cli::peer::SERVING_LINE)
            && start.elapsed() < Duration::from_secs(45)
        {
            observed = meaning(to, &["inbox"])["historical"]
                .as_array()
                .unwrap()
                .len();
            if observed >= expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        signal_and_wait(&mut receiver, libc::SIGTERM);
        daemon.shutdown().await;
        assert_eq!(observed, expected, "{ready}");
    }

    let (keys, a, b) = household();
    let policy = policy(keys.path());
    std::fs::write(
        &policy,
        json!({"berth":{"channel":{"crosses":{},"shaped":{
            "meaning@1":{"shape":"meaning@1","kinds":["proposal","qualification"]}
        }}}})
        .to_string(),
    )
    .unwrap();
    // Establish each device's own served store before using its local CLI.
    for device in [&a, &b] {
        let mut child = spawn_serve(device, &policy);
        let ready = wait_for_serving(&mut child);
        signal_and_wait(&mut child, libc::SIGTERM);
        assert!(ready.starts_with(elohim_epr_cli::peer::SERVING_LINE));
    }
    // Use the real historical pair when a frozen checkout is supplied. Ordinary
    // runs use only the quoted passages and pin the reduced sources separately.
    let plan = "genesis/docs/superpowers/plans/2026-07-25-resiliency-saga-valueflow-plan.md";
    let feature =
        "genesis/a2o/features/dataplane/resiliency-saga/12-custody-admission-is-scoped.feature";
    let mut proposal: Value =
        serde_json::from_str(include_str!("../../fixtures/meaning-resiliency.json")).unwrap();
    let frozen = std::env::var_os("EPR_MEANING_REPLAY_ROOT").map(PathBuf::from);
    for (side, path) in [("left", plan), ("right", feature)] {
        let source = if let Some(root) = &frozen {
            std::fs::read_to_string(root.join(path)).unwrap()
        } else {
            let mut text = proposal[side]["passage"].as_str().unwrap().to_string();
            if side == "left" {
                text = format!("---\ntitle: Fixture\ntier: plan\nserves: [work]\n---\n{text}\n\n- [ ] **A** — work together (serves work)\n");
            }
            proposal[side]["sourceCid"] =
                json!(elohim_epr::cid::compute_raw_cid(text.as_bytes()).to_string());
            text
        };
        for device in [&a, &b] {
            let target = device.checkout.path().join(path);
            std::fs::create_dir_all(target.parent().unwrap()).unwrap();
            std::fs::write(target, &source).unwrap();
        }
    }
    proposal["evidence"] = json!([proposal["left"]["sourceCid"]]);
    let adjacent = format!("{plan}.meaning.json");
    let file = adjacent.as_str();
    std::fs::write(a.checkout.path().join(file), proposal.to_string()).unwrap();
    let original = meaning(&a, &["compare", file]);
    let cid = original["proposalCid"].as_str().unwrap();
    assert_eq!(original["comparison"]["leftToRight"], "broader");
    assert_eq!(
        meaning(&a, &["share", file, cid, "proposal"])["alreadyRecorded"],
        false
    );
    transfer(&a, &a, &b, &policy, 1).await;
    let received = meaning(&b, &["inbox"]);
    assert_eq!(received["historical"][0]["reading"], original);

    // B qualifies the interpretation without claiming that the missing check passed.
    let mut revised = received["historical"][0]["reading"]["proposal"].clone();
    std::fs::write(b.checkout.path().join(file), revised.to_string()).unwrap();
    let located = meaning(&b, &["explain", file, plan, feature]);
    assert_eq!(located["sourcesLocated"], json!([true, true]));
    assert_eq!(located["proposalCid"], cid);
    revised["supersedes"] = json!(cid);
    revised["right"]["scope"] =
        json!("Trusted and higher scopes require separate custody evidence");
    std::fs::write(b.checkout.path().join(file), revised.to_string()).unwrap();
    let reply = meaning(&b, &["compare", file]);
    let child = reply["proposalCid"].as_str().unwrap();
    assert_ne!(child, cid);
    for prior in [false, true] {
        assert_eq!(
            meaning(&b, &["share", file, child, "qualification"])["alreadyRecorded"],
            prior
        );
    }
    transfer(&a, &b, &a, &policy, 1).await;
    let history = meaning(&a, &["inbox"]);
    assert_eq!(history["historical"][0]["reading"], reply);
    assert_eq!(reply["authority"], "unverified");
    assert_eq!(
        reply["comparison"]["rightOnly"],
        original["comparison"]["rightOnly"]
    );
    // A fresh reply proves the restarted channel actually exchanged data.
    // It qualifies the child, so it must not inflate the original's count.
    revised["supersedes"] = json!(child);
    std::fs::write(b.checkout.path().join(file), revised.to_string()).unwrap();
    let next = meaning(&b, &["compare", file]);
    meaning(
        &b,
        &[
            "share",
            file,
            next["proposalCid"].as_str().unwrap(),
            "qualification",
        ],
    );
    transfer(&a, &b, &a, &policy, 2).await;
    let lineage = meaning(&a, &["lineage", cid, "--file", file]);
    assert_eq!(lineage["peerHistory"], "available");
    assert_eq!(lineage["total"], 2);
    assert_eq!(lineage["items"][1]["proposalCid"], child);
    assert_eq!(lineage["items"][1]["relation"], "child");
    let reconnected = meaning(&a, &["inbox"]);
    let rows = reconnected["historical"].as_array().unwrap();
    for expected in [&reply, &next] {
        assert_eq!(
            rows.iter()
                .filter(|row| &row["reading"] == expected)
                .count(),
            1
        );
    }
    let registry = ".claude/epr-meta/measures.yaml";
    let target = a.checkout.path().join(registry);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(
        target,
        include_str!("../../../../.claude/epr-meta/measures.yaml"),
    )
    .unwrap();
    if let Some(root) = &frozen {
        std::fs::write(
            a.checkout.path().join(".claude/epr-meta/recipes.yaml"),
            include_str!("../../../../.claude/epr-meta/recipes.yaml"),
        )
        .unwrap();
        for stem in [
            "genesis/agentic/.epr-meta/planning-converges",
            "elohim/elohim-storage/.epr-meta/dataplane-convergence",
        ] {
            for suffix in ["habit", "stations"] {
                let path = format!("{stem}.{suffix}.md");
                let target = a.checkout.path().join(&path);
                std::fs::create_dir_all(target.parent().unwrap()).unwrap();
                std::fs::copy(root.join(path), target).unwrap();
            }
        }
    } else {
        declare_work_station(a.checkout.path());
    }
    let planning = || {
        let out = a
            .command()
            .current_dir(a.root())
            .args([
                "flow",
                "planning",
                "--on",
                plan,
                "--convergence",
                "--root",
                a.root(),
                "--json",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        report["convergence"]["meaning"]["peerHistory"].clone()
    };
    assert_eq!(
        planning(),
        json!({"proposalDevices":0,"qualificationDevices":0,"directQualificationDevices":1})
    );
    std::fs::write(&policy, r#"{"berth":{"channel":{"crosses":{}}}}"#).unwrap();
    assert!(planning().is_null());
    let local = meaning(&a, &["lineage", cid, "--file", file]);
    assert_eq!(local["peerHistory"], "unavailable");
    assert_eq!(local["total"], 1);
    assert_eq!(meaning(&a, &["compare", file]), original);
}
