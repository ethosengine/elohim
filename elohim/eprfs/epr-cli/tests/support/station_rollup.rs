//! The two agents-arrive-briefed scenarios in devflow/station-identity.feature.
use super::*;
use std::time::{Duration, Instant};

fn plan(addresses: &[String]) -> Fixture {
    let fx = Fixture::new();
    for id in ["tend", "mend"] {
        write(&fx.root, &format!(".epr-meta/{id}.habit.md"), &habit(id));
    }
    let mut text = String::from("---\nid: parent\nkind: work\nstatus: open\nserves: [tend, mend]\n---\n\n# Parent\n\n## Stations\n\n");
    for address in addresses {
        let (id, name) = address.split_once('/').unwrap();
        text.push_str(&format!(
            "- [ ] **{name}** — complete the work (serves {id})\n\n  Verify: it holds.\n\n"
        ));
    }
    fx.edit(PLAN, &text);
    fx.actor("agent:reviewer@claude-opus-5-5", REVIEW_SESSION);
    fx
}

#[test]
fn thirty_reviewed_stations_in_one_answer() {
    let addresses: Vec<_> = ["tend", "mend"]
        .into_iter()
        .flat_map(|habit| (1..=15).map(move |n| format!("{habit}/S{n}")))
        .collect();
    let fx = plan(&addresses);
    for address in &addresses {
        fx.claim(address);
        json(&fx.fulfil(address, SESSION));
        json(&fx.verdict(address, REVIEW_SESSION));
    }
    let start = Instant::now();
    let answer = fx.epr(&["flow", "stations", "--sprint", "--on", PLAN]);
    let elapsed = start.elapsed();
    assert!(answer.status.success(), "{}", stderr(&answer));
    assert!(
        elapsed <= Duration::from_secs(10),
        "one read took {elapsed:?}"
    );
    let text = String::from_utf8(answer.stdout).unwrap();
    let rows: Vec<_> = text.lines().filter(|line| line.starts_with('[')).collect();
    assert_eq!(rows.len(), 30, "{text}");
    for address in addresses {
        let row = rows
            .iter()
            .find(|row| row.split_whitespace().nth(1) == Some(address.as_str()))
            .unwrap_or_else(|| panic!("missing {address} in {text}"));
        assert!(
            row.contains("device fulfilled · household fulfilled"),
            "{row}"
        );
    }
    assert!(!text.contains("more · epr flow stations"), "{text}");
}

#[cfg(feature = "peer")]
mod household {
    use super::*;
    use elohim_epr_cli::actor::{
        device_authorize, device_bind, device_endpoint, device_enroll, witness,
    };
    use elohim_epr_cli::device_key::DeviceKey;
    use elohim_epr_cli::flow::station_crossing as crossing;
    use eprfs_peer::{DeviceHead, HeadTable, PeerKey};
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    const REPOSITORY: &str = "repo:fixture/stations";

    /// Stand in for the exchange only. The read still checks admission, the signed
    /// statement, repository, store, chain links and current station wording.
    fn exchanged(fx: &Fixture, store: cid::Cid) -> String {
        let keys = fx.temporary.path();
        let here = DeviceKey::load_or_generate(&keys.join("absent-device")).unwrap();
        let ethos = DeviceKey::load_or_generate(&keys.join("ethos/seed")).unwrap();
        let did = ethos.did_key();
        let root = &fx.root;
        witness(
            root,
            "human:matthew",
            "agent:orchestrator@claude-opus-5-5",
            "steward",
            "operator of this stewarded device",
            false,
            &here,
        )
        .unwrap();
        let request = device_enroll(root, "matthew", &ethos).unwrap();
        let auth =
            device_authorize(root, &serde_json::to_string(&request).unwrap(), &here).unwrap();
        device_bind(root, &serde_json::to_string(&auth).unwrap(), &ethos).unwrap();
        let peer_dir = keys.join("config/epr/peer");
        for (dir, key) in [(&peer_dir, &here), (&keys.join("ethos/peer"), &ethos)] {
            let node = PeerKey::load_or_generate(dir).unwrap().node_id();
            device_endpoint(root, None, &node.to_string(), key).unwrap();
        }
        let channel = eprfs_core::BlobCid::compute(b"fixture channel head");
        let signed = crossing::Statement {
            version: crossing::STATEMENT_VERSION.into(),
            device: did.clone(),
            chain_root: here.did_key(),
            repository: REPOSITORY.into(),
            stores: vec![store.to_string()],
            lane_v1: None,
            lane_ready_v1: None,
            awareness_v1: None,
        }
        .sign(|bytes| ethos.sign(bytes));
        crossing::cache_statement(
            root,
            &did,
            1,
            &channel.to_string(),
            &signed.to_bytes(),
            Some((
                &root.join(".eprfs/status/participants/matthew.jsonl"),
                &here.did_key(),
            )),
        )
        .unwrap();
        let folded_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            * 1000
            - 600_000;
        let mut table = HeadTable::default();
        table.devices.insert(
            did.clone(),
            DeviceHead {
                seq: 1,
                root: channel,
                at: folded_at - 1,
                highest_at: None,
                folded_at,
                events_folded: 4,
                folded: Default::default(),
                nack: Default::default(),
                coverage: None,
            },
        );
        table.save(&peer_dir).unwrap();
        did
    }

    fn copies(fx: &Fixture, store: cid::Cid, did: &str) {
        let mut ledger = SidecarFlowStore::open(&fx.root).unwrap();
        for station in stations::declared(&fx.root).stations {
            let via = match station.address.as_str() {
                "tend/B" | "tend/D" => did,
                "tend/E" => "did:key:z6MkUnadmittedFixture",
                _ => continue,
            };
            let claim = flow::body_cid(&format!("remote claim {}", station.address));
            let mut record = crossing::StationRecord {
                kind: "claim",
                record: claim,
                commitment: claim,
                intent: station.intent.parse().unwrap(),
                address: station.address,
                wording: Some(station.wording),
                evidence: None,
                verdict: None,
                supersedes: None,
                prose: None,
                provider: AgentRef("agent:implementer@elsewhere".into()),
                receiver: AgentRef(REPOSITORY.into()),
                in_scope_of: flow::habits::habit_resource("tend").unwrap(),
                occurred_at: "2026-12-13T00:00:00Z".into(),
                attribution: Vec::new(),
            };
            let mut prev = None;
            for kind in ["claim", "fulfil"] {
                if kind == "fulfil" {
                    record.kind = kind;
                    record.record = flow::body_cid(&format!("remote delivery {claim}"));
                    record.wording = None;
                }
                let mut event = crossing::crossing_event(&record, &store, prev.as_ref());
                prev = Some(FlowRecord::Event(event.clone()).cid().unwrap());
                event.classified_as.push(format!("via:{via}"));
                ledger.append(FlowRecord::Event(event)).unwrap();
            }
        }
    }

    #[test]
    fn local_and_household_readings_differ_only_on_bound_deliveries() {
        let fx = plan(&["tend/A", "tend/B", "tend/D", "tend/E", "mend/C"].map(String::from));
        let claim = fx.claim("tend/A");
        let a = accepting_exact(&fx, claim["commitment_cid"].as_str().unwrap(), SESSION);
        fx.ok(&accept_args("tend/A", &a));
        fx.claim("tend/D");
        let store = flow::body_cid("ethos");
        let did = exchanged(&fx, store);
        copies(&fx, store, &did);
        let before = fx.ledger_bytes();
        let brief = fx.ok(&["flow", "presence", "--brief", "--json"]);
        let b = brief["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["subject"] == "station:tend/B" && row["relation"] == "peerEvidence")
            .unwrap();
        assert_eq!(b["evidence"]["recordedState"], "fulfilled", "{b}");
        let view = fx.ok(&["flow", "stations", "--sprint", "--on", PLAN, "--json"]);
        assert_eq!(before, fx.ledger_bytes());
        let rows = view["stations"].as_array().unwrap();
        assert_eq!(rows.len(), 5, "{view}");
        for (address, here, household) in [
            ("tend/A", "accepted", "accepted"),
            ("tend/B", "no claim", "fulfilled"),
            ("tend/D", "claimed", "fulfilled"),
            ("tend/E", "no claim", "no claim"),
            ("mend/C", "no claim", "no claim"),
        ] {
            let row = rows.iter().find(|r| r["address"] == address).unwrap();
            assert_eq!(row["deviceState"], here, "{row}");
            assert_eq!(row["householdState"], household, "{row}");
            let peers = row["peers"].as_array().unwrap();
            match address {
                "tend/B" | "tend/D" => {
                    assert_eq!(peers.len(), 1);
                    assert_eq!(peers[0]["store"], store.to_string());
                    assert_eq!(peers[0]["servedBy"], json!([did]));
                }
                "tend/E" => {
                    assert_eq!(row["action"], "available");
                    assert_eq!(peers[0]["bound"], false);
                    assert_eq!(
                        peers[0]["lines"][0],
                        "crossed, not bound (its device is not admitted now)"
                    );
                }
                _ => assert!(peers.is_empty()),
            }
        }
        assert_eq!(view["differ"], json!(["tend/B", "tend/D"]));
        assert_eq!(
            view["deviceCounts"],
            json!({"accepted":1,"fulfilled":0,"claimed":1,"no claim":3})
        );
        assert_eq!(
            view["householdCounts"],
            json!({"accepted":1,"fulfilled":2,"claimed":0,"no claim":2})
        );
        let age = view["heads"][&did]["ageS"]
            .as_u64()
            .unwrap_or_else(|| panic!("missing exchange age in {view}"));
        assert!((600..660).contains(&age), "{age}");
        let basis = view["basis"].as_str().unwrap();
        assert!(
            basis.contains("record ages") && basis.contains("unknown"),
            "{basis}"
        );
    }
}
