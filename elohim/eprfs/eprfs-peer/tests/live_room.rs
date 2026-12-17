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
    contribution: Arc<AtomicUsize>,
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
            contribution: Arc::new(AtomicUsize::new(16)),
        }
    }

    async fn start(
        &self,
        members: &[&Self],
        peers: Vec<NodeAddr>,
        hosts: &[ReaderHost],
    ) -> (PeerDaemon, Publisher) {
        self.start_scoped(members, peers, hosts, members).await
    }

    async fn start_scoped(
        &self,
        members: &[&Self],
        peers: Vec<NodeAddr>,
        hosts: &[ReaderHost],
        readers: &[&Self],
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
            payload_store: Some(
                eprfs_peer::open_payload_store(&self.state.path().join("payload")).unwrap(),
            ),
            install: Default::default(),
            shapes: ShapeRegistry::none(),
            binding: Default::default(),
        };
        let (mut options, publisher) = Options::new(REPO.into());
        if readers.len() != members.len() {
            options.readers = Some(Arc::new(
                readers.iter().map(|m| m.device.did.clone()).collect(),
            ));
        }
        options.serve = hosts.iter().any(|host| host.device == self.device.did);
        options.hosts = hosts.to_vec();
        if options.serve {
            let offer = self.contribution.clone();
            options.contribution = Some(Arc::new(move || offer.load(Ordering::Relaxed)));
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
    // Concurrent fixtures represent different devices, not two instances
    // of one host sharing its device-wide capacity.
    let relay = if suspended {
        Machine::new("Suspended", 56)
    } else {
        Machine::new("RoundTripHost", 55)
    };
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
    let evidence = status(&reader, &source);
    assert_eq!(
        evidence["counters"]["receivedViaRelay"],
        u64::from(!suspended)
    );
    assert_eq!(evidence["counters"]["receivedDirect"], u64::from(suspended));
    assert_eq!(
        status(&relay, &source)["relaySlots"],
        usize::from(!suspended)
    );
    assert!(!evidence.to_string().contains(STATION));
    assert!(
        eprfs_peer::live::diagnostics(reader.state.path(), &source.device.did, "wrong").is_err()
    );
    publisher.update(Default::default());
    relay.expect_focus(&source, false).await;
    relay
        .expect_relay_checks(if suspended { 2 } else { 4 })
        .await;
    reader.expect_focus(&source, false).await;
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let after = status(&relay, &source);
            if after["relaySlots"] == 0 {
                assert_eq!(after["releasedSlots"], u64::from(!suspended));
                assert_eq!(after["delivered"], if suspended { 0 } else { 2 });
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    sender.shutdown().await;
    host.shutdown().await;
    receiver.shutdown().await;
}

fn status(machine: &Machine, root: &Machine) -> serde_json::Value {
    eprfs_peer::live::diagnostics(machine.state.path(), &root.device.did, REPO).unwrap()
}

/// This changes only fixture limits. Run with --ignored --nocapture.
/// Model one publication per participant at each renewal, two hosts, one
/// surviving host, direct fallback, then restoration. Clock is virtual.
/// Local timing covers decode and register application, not WAN or crypto.
#[test]
#[ignore = "sizing run outside the 16-sender pilot"]
fn hundred_participant_sizing() {
    use elohim_live_session::{
        focus::{Board, Focus},
        Limits, EXPIRY_MS, RENEW_INTERVAL_MS,
    };
    use std::time::Instant;
    fn rss_kib() -> Option<u64> {
        std::fs::read_to_string("/proc/self/status")
            .ok()?
            .lines()
            .find_map(|s| {
                s.strip_prefix("VmRSS:")?
                    .split_whitespace()
                    .next()?
                    .parse()
                    .ok()
            })
    }
    let base = rss_kib();
    let room = station_room("test", REPO);
    let devices: Vec<_> = (0..100)
        .map(|i| device(&format!("member{i}"), i + 1))
        .collect();
    let verify = verifier(&devices.iter().collect::<Vec<_>>());
    let mut boards: Vec<_> = (0..100)
        .map(|_| {
            Board::new(
                room,
                Limits {
                    max_senders: 100,
                    ..Limits::default()
                },
                Default::default(),
            )
        })
        .collect();
    let mut timings = Vec::new();
    let mut peak = 0;
    for (round, hosts) in [2usize, 1, 0, 2].into_iter().enumerate() {
        let wall = 1 + round as u64 * RENEW_INTERVAL_MS;
        let mut volume = 0;
        let mut messages = 0;
        let mut fanout = [0usize; 100];
        let mut delivered = 0;
        for (sender, d) in devices.iter().enumerate() {
            let f = Focus {
                room,
                device: d.did.clone(),
                session: "active".into(),
                generation: 1,
                seq: round as u64 + 1,
                issued_ms: wall,
                station: Some(STATION.into()),
            }
            .sign(d.signer())
            .unwrap();
            let wire = serde_json::to_vec(&f).unwrap();
            let mut authenticated = false;
            let mut send = |from: usize, to: usize| {
                fanout[from] += 1;
                volume += wire.len();
                messages += 1;
                let start = Instant::now();
                let decoded = serde_json::from_slice(&wire).unwrap();
                let result = boards[to].receive(decoded, wall, wall, |did, msg, sig| {
                    // Every copy is decoded from this identical immutable buffer.
                    authenticated = authenticated || verify.verify(did, msg, sig);
                    authenticated
                });
                timings.push(start.elapsed().as_nanos());
                if result.is_ok() {
                    delivered += 1;
                } else {
                    assert_eq!(result, Err(elohim_live_session::focus::Reject::Replay));
                }
            };
            if hosts == 0 || sender < hosts {
                for to in 0..100 {
                    if to != sender {
                        send(sender, to);
                    }
                }
            } else {
                for relay in 0..hosts {
                    send(sender, relay);
                    for to in hosts..100 {
                        if to != sender {
                            send(relay, to);
                        }
                    }
                }
            }
        }
        assert_eq!(delivered, 9900);
        assert!(boards.iter().all(|b| b.current(wall, wall).count() == 99));
        peak = peak.max(rss_kib().unwrap_or_default());
        timings.sort_unstable();
        println!("hosts={hosts} messages={messages} bytes={volume} peak_fanout={} unique={delivered} p95_apply_ns={} rss_delta_kib={:?}",fanout.iter().max().unwrap(),timings[timings.len()*95/100],base.map(|v|peak.saturating_sub(v)));
        timings.clear();
    }
    let end = 1 + 3 * RENEW_INTERVAL_MS + EXPIRY_MS;
    for b in &mut boards {
        b.expire(end, end);
        assert_eq!(b.current(end, end).count(), 0);
    }
}

#[test]
fn membership_withdrawal() {
    use elohim_live_session::{
        focus::{Board, Focus},
        Limits, EXPIRY_MS,
    };
    let source = device("sender", 11);
    let verify = verifier(&[&source]);
    let room = station_room(&source.did, REPO);
    let mut board = Board::new(room, Limits::default(), Default::default());
    let frame = Focus {
        room,
        device: source.did.clone(),
        session: "member".into(),
        generation: 1,
        seq: 1,
        issued_ms: 1,
        station: Some(STATION.into()),
    }
    .sign(source.signer())
    .unwrap();
    board
        .receive(frame.clone(), 1, 1, |did, m, s| verify.verify(did, m, s))
        .unwrap();
    assert_eq!(board.current(1, 1).count(), 1);
    board.retain(|d| d != source.did);
    assert_eq!(board.current(2, 2).count(), 0);
    assert!(board
        .receive(frame, 3, 3, |did, m, s| verify.verify(did, m, s))
        .is_err());
    assert_eq!(board.latest(EXPIRY_MS + 1, EXPIRY_MS + 1).count(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn surviving_relay_then_direct_then_restored() {
    let source = Machine::new("Author", 71);
    let a = Machine::new("First", 72);
    let b = Machine::new("Second", 73);
    let reader = Machine::new("Watcher", 74);
    let members = [&source, &a, &b, &reader];
    let hosts = [&a, &b].map(|m| ReaderHost {
        device: m.device.did.clone(),
        device_kind: None,
        household: None,
        room: station_room(&source.device.did, REPO).0,
        reader: true,
        reachable: true,
        commitment: elohim_epr::cid::compute_raw_cid(m.device.did.as_bytes()).to_string(),
        expires_ms: u64::MAX,
        max_senders: 1,
    });
    let replica = eprfs_peer::open_payload_store(&b.state.path().join("payload")).unwrap();
    let cid = replica
        .put_blob(bytes::Bytes::from_static(b"independent custody"))
        .await
        .unwrap();
    let (receiver, _rx) = reader.start(&members, vec![], &hosts).await;
    let (first, _a) = a.start(&members, vec![address(&receiver)], &hosts).await;
    let (second, _b) = b.start(&members, vec![address(&receiver)], &hosts).await;
    let (sender, publisher) = source
        .start(
            &members,
            vec![address(&first), address(&second), address(&receiver)],
            &hosts,
        )
        .await;
    assert_eq!(status(&a, &source)["relaySlots"], 0);
    publish(&publisher);
    reader.expect_focus(&source, true).await;
    a.expect_focus(&source, true).await;
    b.expect_focus(&source, true).await;
    assert_eq!(status(&reader, &source)["counters"]["receivedViaRelay"], 1);
    first.shutdown().await;
    publisher.update(Default::default());
    reader.expect_focus(&source, false).await;
    assert_eq!(status(&reader, &source)["counters"]["receivedViaRelay"], 2);
    b.suspended.store(true, Ordering::Relaxed);
    publish(&publisher);
    reader.expect_focus(&source, true).await;
    assert_eq!(status(&reader, &source)["counters"]["receivedDirect"], 1);
    // Reader visibility can precede the acknowledgement on the return path.
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let view = status(&source, &source);
            if view["directReceipts"].as_u64().unwrap() > 0
                && view["relayAcceptances"].as_u64().unwrap() > 0
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    b.suspended.store(false, Ordering::Relaxed);
    publisher.update(Default::default());
    reader.expect_focus(&source, false).await;
    assert_eq!(status(&reader, &source)["counters"]["receivedViaRelay"], 3);

    // Withdraw capacity while demand is still present. The same peer must
    // release the sender without dropping its independent local payload.
    publish(&publisher);
    reader.expect_focus(&source, true).await;
    assert_eq!(status(&b, &source)["relaySlots"], 1);
    b.contribution.store(0, Ordering::Relaxed);
    tokio::time::timeout(Duration::from_secs(5), async {
        while status(&b, &source)["relaySlots"] != 0 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    let view = status(&b, &source);
    assert_eq!(view["lastRefusal"], "noOffer");
    let held = replica
        .fetch_blob(&cid, eprfs_core::FetchPolicy::LocalOnly)
        .await
        .unwrap();
    assert_eq!(held.cid, cid);
    assert!(cid.verifies(&held.bytes));
    publisher.update(Default::default());
    reader.expect_focus(&source, false).await;
    assert_eq!(status(&reader, &source)["counters"]["receivedDirect"], 2);
    sender.shutdown().await;
    second.shutdown().await;
    receiver.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_roster_device_outside_the_room_cannot_read_or_publish() {
    // The fixture name determines the DID. Concurrent rooms with the same
    // host DID share the device budget and its cumulative release count.
    let source = Machine::new("RosterSource", 11);
    let relay = Machine::new("RosterHost", 22);
    let reader = Machine::new("RosterReader", 33);
    let excluded = Machine::new("RosterGuest", 44);
    let members = [&source, &relay, &reader, &excluded];
    let room = &members[..3];
    let hosts = [ReaderHost {
        device: relay.device.did.clone(),
        household: None,
        device_kind: None,
        room: station_room(&source.device.did, REPO).0,
        reader: true,
        reachable: true,
        commitment: elohim_epr::cid::compute_raw_cid(b"explicit membership").to_string(),
        expires_ms: u64::MAX,
        max_senders: 1,
    }];
    // The excluded device knows the room and trusts the host. A local filter
    // on that device would hide a disclosure by either sender.
    let (receiver, _rx) = reader.start_scoped(&members, vec![], &hosts, room).await;
    let (other, foreign) = excluded
        .start(&members, vec![address(&receiver)], &hosts)
        .await;
    let routes = vec![address(&receiver), address(&other)];
    let (host, _hp) = relay
        .start_scoped(&members, routes.clone(), &hosts, room)
        .await;
    let (sender, publisher) = source
        .start_scoped(
            &members,
            vec![address(&host), routes[0].clone(), routes[1].clone()],
            &hosts,
            room,
        )
        .await;
    publish(&publisher);
    reader.expect_focus(&source, true).await;
    assert_eq!(status(&reader, &source)["counters"]["receivedViaRelay"], 1);
    publish(&foreign);
    publisher.update(Default::default());
    reader.expect_focus(&source, false).await;
    relay.suspended.store(true, Ordering::Relaxed);
    publish(&publisher);
    reader.expect_focus(&source, true).await;
    assert_eq!(status(&reader, &source)["counters"]["receivedDirect"], 1);
    // Wait for outstanding sends, including the excluded peer's attempts.
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if [&source, &relay, &excluded]
                .iter()
                .all(|m| status(m, &source)["inFlight"] == 0)
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    excluded.expect_focus(&source, false).await;
    reader.expect_focus(&source, true).await;
    assert_eq!(status(&excluded, &source)["counters"]["receivedDirect"], 0);
    assert_eq!(
        status(&excluded, &source)["counters"]["receivedViaRelay"],
        0
    );
    sender.shutdown().await;
    host.shutdown().await;
    receiver.shutdown().await;
    other.shutdown().await;
}
