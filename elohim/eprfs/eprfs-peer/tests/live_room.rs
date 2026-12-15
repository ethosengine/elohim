//! Real iroh endpoints, generated device keys and isolated rosters. Exercise the
//! station service without touching a steward's checkout or transport state.
#![cfg(unix)]

mod support;

use elohim_epr_rea::SidecarRoster;
use eprfs_peer::{
    live::{snapshot, station_room, Options, Publisher, ReaderHost},
    PeerConfig, PeerDaemon, PeerKey, Rules, ShapeRegistry,
};
use iroh::NodeAddr;
use std::{
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};
use support::{
    binding, device, endpoint_row, genesis, peer_key, policy, verifier, Checkout, Device, HANDLE,
};

const REPO: &str = "repo:fixture/stations";
const STATION: &str = "station:agents-arrive-briefed/Work-intents";

struct Machine {
    device: Device,
    key: PeerKey,
    state: tempfile::TempDir,
    checkout: Checkout,
    envelope_checks: Arc<AtomicUsize>,
    suspended: Arc<AtomicBool>,
}

impl Machine {
    fn new(name: &str, seed: u8) -> Self {
        let (state, key) = peer_key();
        Self {
            device: device(name, seed),
            key,
            state,
            checkout: Checkout::new(),
            envelope_checks: Arc::default(),
            suspended: Arc::default(),
        }
    }

    async fn start(
        &self,
        members: &[&Self],
        peers: Vec<NodeAddr>,
        hosts: &[ReaderHost],
    ) -> (PeerDaemon, Publisher) {
        let root = &members[0].device;
        let roster = SidecarRoster::open(self.checkout.dir.path(), HANDLE).unwrap();
        roster.append(genesis(root)).unwrap();
        for member in &members[1..] {
            roster.append(binding(root, &member.device)).unwrap();
        }
        for member in members {
            roster
                .append(endpoint_row(root, &member.device, &member.key))
                .unwrap();
        }
        let devices: Vec<_> = members.iter().map(|m| &m.device).collect();
        let config = PeerConfig {
            key: PeerKey::load(self.state.path()).unwrap(),
            device: self.device.did.clone(),
            chain_root: root.did.clone(),
            flow_root: self.checkout.dir.path().to_owned(),
            roster: roster.log_path().to_owned(),
            state_dir: self.state.path().to_owned(),
            rules: Rules::from_policy(&policy(), &ShapeRegistry::none()).unwrap(),
            policy: None,
            relay: None,
            listen: Some(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0)),
            peers,
            signer: Arc::new(self.device.signer()),
            verifier: verifier(&devices),
            log: Arc::new(|msg| eprintln!("{msg}")),
            payload_store: None,
            install: Default::default(),
            shapes: ShapeRegistry::none(),
            binding: Default::default(),
        };
        let (mut options, publisher) = Options::new(REPO.into());
        options.serve = hosts.iter().any(|host| host.device == self.device.did);
        options.hosts = hosts.to_vec();
        if options.serve {
            let checks = Arc::clone(&self.envelope_checks);
            let suspended = self.suspended.clone();
            options.envelope = Some(Arc::new(move || {
                checks.fetch_add(1, Ordering::Relaxed);
                !suspended.load(Ordering::Relaxed)
            }));
        }
        (
            PeerDaemon::start_live(config, options).await.unwrap(),
            publisher,
        )
    }

    async fn expect_relay_checks(&self, minimum: usize) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while self.envelope_checks.load(Ordering::Relaxed) < minimum {
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .expect("the elected host checked its envelope before forwarding");
    }

    async fn expect_focus(&self, origin: &Self, present: bool) {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                if let Ok(rows) = snapshot(self.state.path(), &origin.device.did, REPO) {
                    if !present && rows.is_empty() {
                        break;
                    }
                    if present && !rows.is_empty() {
                        assert_eq!(rows.len(), 1, "one slot even over multiple paths");
                        assert_eq!(rows[0].device, origin.device.did);
                        assert_eq!(rows[0].session, "fixture-session");
                        assert_eq!(rows[0].station.as_deref(), Some(STATION));
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
        })
        .await
        .expect("the station view converges within five seconds");
    }
}

fn address(daemon: &PeerDaemon) -> NodeAddr {
    let port = daemon
        .bound_sockets()
        .into_iter()
        .find(SocketAddr::is_ipv4)
        .unwrap()
        .port();
    NodeAddr::new(daemon.node_id())
        .with_direct_addresses([SocketAddr::from((Ipv4Addr::LOCALHOST, port))])
}

fn publish(publisher: &Publisher) {
    publisher.update([("fixture-session".into(), (STATION.into(), u64::MAX))].into());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn direct_focus_respects_roster_and_disappears_on_withdrawal() {
    let source = Machine::new("Source", 11);
    let reader = Machine::new("Reader", 22);
    let outsider = Machine::new("Stranger", 33);
    let members = [&source, &reader];
    let (receiver, _reader_source) = reader.start(&members, vec![], &[]).await;
    // Simulate a stale roster on an excluded device. It can address the reader
    // and sign in the same room, but the reader no longer admits it.
    let (other, excluded) = outsider
        .start(
            &[&source, &reader, &outsider],
            vec![address(&receiver)],
            &[],
        )
        .await;
    publish(&excluded);
    let (sender, publisher) = source
        .start(&members, vec![address(&receiver), address(&other)], &[])
        .await;
    publish(&publisher);
    reader.expect_focus(&source, true).await;
    // A configured address alone cannot join the roster. A read from a
    // second repository also cannot surface another repository's focus.
    outsider.expect_focus(&source, false).await;
    assert!(
        snapshot(reader.state.path(), &source.device.did, "repo:another")
            .unwrap()
            .is_empty()
    );
    publisher.update(Default::default());
    reader.expect_focus(&source, false).await;
    let bytes = std::fs::read_to_string(reader.state.path().join("live-watermarks.json")).unwrap();
    assert!(!bytes.contains(STATION));
    assert!(!bytes.contains("fixture-session"));
    assert!(reader.checkout.events().is_empty());
    sender.shutdown().await;
    receiver.shutdown().await;
    other.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_reader_host_relays_the_original_join_and_leave() {
    relay_round_trip(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn a_host_without_an_envelope_declines_and_the_origin_falls_back_to_direct() {
    relay_round_trip(true).await;
}

async fn relay_round_trip(suspended: bool) {
    let source = Machine::new("Source", 44);
    let relay = Machine::new("Host", 55);
    let reader = Machine::new("Reader", 66);
    relay.suspended.store(suspended, Ordering::Relaxed);
    let members = [&source, &reader, &relay];
    let hosts = [ReaderHost {
        device: relay.device.did.clone(),
        device_kind: None,
        household: None,
        room: station_room(&source.device.did, REPO).0,
        reader: true,
        reachable: true,
        commitment: elohim_epr::cid::compute_raw_cid(b"fixture grant").to_string(),
        expires_ms: u64::MAX,
        max_senders: 4,
    }];
    let (receiver, _reader_source) = reader.start(&members, vec![], &hosts).await;
    let (host, _host_source) = relay
        .start(&members, vec![address(&receiver)], &hosts)
        .await;
    // Give the sender only the relay's address. The receiver checks the
    // origin's signature while seeing a different authenticated transport peer.
    let mut routes = vec![address(&host)];
    if suspended {
        routes.push(address(&receiver));
    }
    let (sender, publisher) = source.start(&members, routes, &hosts).await;
    publish(&publisher);
    relay.expect_focus(&source, true).await;
    relay.expect_relay_checks(1).await;
    reader.expect_focus(&source, true).await;
    publisher.update(Default::default());
    relay.expect_focus(&source, false).await;
    relay
        .expect_relay_checks(if suspended { 2 } else { 4 })
        .await;
    reader.expect_focus(&source, false).await;
    sender.shutdown().await;
    host.shutdown().await;
    receiver.shutdown().await;
}
