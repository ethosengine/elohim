use super::*;
use elohim_epr_cli::flow::station_crossing::{cache_statement, SignedStatement};
pub(super) fn read(device: &Device, file: &str) -> SignedStatement {
    let bytes = std::fs::read(device.peer_dir().join(file)).unwrap();
    SignedStatement::verified(&bytes, &device.key.did_key()).unwrap()
}
pub(super) fn publish(device: &Device, recipient: &Device, seq: u64) {
    let mut statement = read(device, "lane-stage-v1.json").statement;
    if device.peer_dir().join("lane-freeze-v1.json").exists() {
        statement.lane_v1 = read(device, "lane-freeze-v1.json").statement.lane_v1;
    }
    statement.stores.push(statement.chain_root.clone());
    let did = device.key.did_key();
    let bytes = statement.sign(|m| device.key.sign(m)).to_bytes();
    let root = recipient.checkout.path();
    let mut heads = HeadTable::load(&recipient.peer_dir()).unwrap();
    heads.channel.advertised.insert(did.clone(), seq);
    let head = heads.devices.get_mut(&did).unwrap();
    head.seq = seq;
    head.folded_at = now_unix_s() * 1000;
    head.coverage = Some(eprfs_peer::FoldCoverage {
        events: 0,
        log_offset: std::fs::metadata(root.join(".eprfs/status/flows.jsonl"))
            .unwrap()
            .len(),
    });
    assert!(cache_statement(root, &did, seq, &head.root.to_string(), &bytes, None).unwrap());
    heads.save(&recipient.peer_dir()).unwrap();
}

#[test]
fn three_devices_agree_before_drain() {
    rehearse(false);
}

#[test]
#[ignore = "observes the full 660-second settlement interval"]
fn three_devices_complete_real_drain() {
    rehearse(true);
}

pub(super) fn trio() -> (TempDir, Device, Device, Device) {
    let (keys, a, b) = household();
    let c = Device::new(&keys, "thinkpad");
    let root = a.checkout.path();
    let request = device_enroll(root, HANDLE, &c.key).unwrap();
    let authorization =
        device_authorize(root, &serde_json::to_string(&request).unwrap(), &a.key).unwrap();
    device_bind(
        root,
        &serde_json::to_string(&authorization).unwrap(),
        &c.key,
    )
    .unwrap();
    device_endpoint(root, None, &c.node_id(), &c.key).unwrap();
    let rel = format!(".eprfs/status/participants/{HANDLE}.jsonl");
    let devices = [&a, &b, &c];
    for d in devices {
        let checkout = d.checkout.path();
        if checkout != root {
            std::fs::create_dir_all(checkout.join(".eprfs/status/participants")).unwrap();
            std::fs::copy(root.join(&rel), checkout.join(&rel)).unwrap();
        }
    }
    (keys, a, b, c)
}

fn rehearse(wait: bool) {
    let (_keys, a, b, c) = trio();
    let devices = [&a, &b, &c];
    for d in devices {
        let checkout = d.checkout.path();
        append(checkout, [claim("fixture")]);
        let path = checkout.join("genesis/agentic/pool-policy.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, r#"{"berth":{"resources":{"dev-integration":{"capacity":1,"scope":"steward"}},"channel":{"freshness_s":120,"max_skew_s":30}}}"#).unwrap();
        let mut heads = HeadTable::default();
        for other in devices {
            if other.checkout.path() == checkout {
                continue;
            }
            save_served_table(
                d,
                checkout,
                Some((&other.key.did_key(), now_unix_s() * 1000)),
            );
            let table = HeadTable::load(&d.peer_dir()).unwrap();
            heads.store = table.store;
            heads.devices.extend(table.devices);
        }
        heads.save(&d.peer_dir()).unwrap();
    }
    let run = |d: &Device, verb: &str, ok: bool| {
        let mut command = d.command();
        command.current_dir(d.checkout.path()).args(["peer", verb]);
        if verb == "lane-status" {
            command.arg("--json");
        } else {
            command.args(["--peer", &a.key.did_key(), "--peer", &b.key.did_key()]);
        }
        let result = command.output().unwrap();
        assert_eq!(
            result.status.success(),
            ok,
            "{verb}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        result.stdout
    };
    let status = |d: &Device| -> serde_json::Value {
        serde_json::from_slice(&run(d, "lane-status", true)).unwrap()
    };
    let broadcast = |d: &Device, seq| {
        for recipient in devices {
            if recipient.checkout.path() != d.checkout.path() {
                publish(d, recipient, seq);
            }
        }
    };
    for d in devices {
        run(d, "lane-stage", true);
        broadcast(d, 1);
    }
    let revision = status(&a)["proposed"]["revision"].clone();
    assert_eq!(revision["predecessor"], "legacy");
    for d in devices {
        assert_eq!(status(d)["proposed"]["revision"], revision);
    }
    for d in [&b, &c] {
        run(d, "lane-freeze", false);
    }
    let mut last_vote = 0;
    for d in devices {
        run(d, "lane-freeze", true);
        broadcast(d, 2);
        last_vote = last_vote.max(
            read(d, "lane-freeze-v1.json")
                .statement
                .lane_v1
                .unwrap()
                .frozen_ms,
        );
    }
    let start = last_vote + 660_000;
    for d in devices {
        let view = status(d);
        assert_eq!(view["phase"], "draining", "{view}");
        assert_eq!(view["activeFromMs"], start);
    }
    if wait {
        eprintln!("Three matching signed revisions. Last vote {last_vote}, activation {start}");
        std::thread::sleep(std::time::Duration::from_secs(660));
        for d in devices {
            let view = status(d);
            assert_eq!(view["phase"], "active", "{view}");
            assert_eq!(view["agreement"]["revision"], revision);
            assert_eq!(view["activeFromMs"], start);
        }
    }
}

// The laptop advertises one intent over the real local peer transport. Each
// integrator must independently see the same candidate and its origin.
#[tokio::test(flavor = "multi_thread")]
async fn both_integrators_fold_the_laptops_candidate() {
    let (keys, a, other, b) = trio();
    let policy = steward_policy(keys.path());
    let intent = intent_atom(
        b.checkout.path(),
        LANDING_CHANGE,
        LANDING_TREE,
        LANDING_BASE,
        &[("eprfs", "abcdef")],
        "low",
        None,
    );
    append(b.checkout.path(), [announcement(&intent, None, "2")]);
    let b_store = SidecarFlowStore::open(b.checkout.path()).unwrap();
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

    for recipient in [&a, &other] {
        let out = fold(recipient);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let view = intents_json(recipient, recipient.checkout.path(), &policy, false);
        let rows = view["intents"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "{view}");
        assert_eq!(rows[0]["intent"], intent);
        assert_eq!(rows[0]["announcer"], b_did);
        assert_eq!(rows[0]["own"], false);
    }
    daemon.shutdown().await;
}
