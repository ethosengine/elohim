//! Two device daemons in one process, over real iroh endpoints: each announces its signed head on
//! the steward topic, folds the other's crossing events, and acknowledges them (spec §3.2–§3.3).
//! A device contested on the roster is dropped with no restart (review focus item 3).

mod support;

use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use elohim_epr_rea::{FlowRecord, FlowStore as _, ParticipantRow, SidecarRoster};
use eprfs_peer::{
    via_device, ChannelHead, ChannelStore, CrossingAllowList, HeadTable, PeerConfig, PeerDaemon,
    PeerKey, PeerRecoveryStatus, Rules, TierLimits, TierProtocol, INDEX_RETRY_FIRST,
    STREAM_RETRY_FIRST, TIER_ALPN,
};
use futures_lite::StreamExt;
use iroh::endpoint::{Connection, VarInt};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use serde::Deserialize;
use support::parts::{Split, SplitStore};
use support::{
    berth_event, binding, contest, device, endpoint_row, event_with, genesis, policy, verifier,
    Checkout, Device, HANDLE,
};

// Only a failing wait takes this long; a loaded host needs far more than a quiet one.
const WITHIN: Duration = Duration::from_secs(120);

struct Side {
    checkout: Checkout,
    state: tempfile::TempDir,
}

impl Side {
    fn new(rows: &[ParticipantRow]) -> Side {
        let checkout = Checkout::new();
        let roster = SidecarRoster::open(checkout.dir.path(), HANDLE).expect("roster");
        for row in rows {
            roster.append(row.clone()).expect("row");
        }
        Side {
            checkout,
            state: tempfile::tempdir().expect("state"),
        }
    }

    fn roster_path(&self) -> std::path::PathBuf {
        SidecarRoster::open(self.checkout.dir.path(), HANDLE)
            .expect("roster")
            .log_path()
            .to_path_buf()
    }

    fn table(&self) -> HeadTable {
        HeadTable::load(self.state.path()).expect("table")
    }
}

fn config(
    me: &Device,
    chain_root: &str,
    key: PeerKey,
    side: &Side,
    devices: &[&Device],
    peers: Vec<iroh::EndpointAddr>,
    listen: std::net::SocketAddrV4,
) -> PeerConfig {
    let signer = me.signer();
    PeerConfig {
        key,
        device: me.did.clone(),
        chain_root: chain_root.to_string(),
        flow_root: side.checkout.dir.path().to_path_buf(),
        roster: side.roster_path(),
        state_dir: side.state.path().to_path_buf(),
        rules: Rules::from_policy(&policy(), &eprfs_peer::ShapeRegistry::none()).expect("policy"),
        policy: None,
        relay: None,
        listen: Some(listen),
        peers,
        signer: Arc::new(signer),
        verifier: verifier(devices),
        log: Arc::new(|_line: &str| {}),
        payload_store: None,
        install: Default::default(),
        shapes: eprfs_peer::ShapeRegistry::none(),
        binding: Default::default(),
    }
}

fn free_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .and_then(|s| s.local_addr())
        .map(|a| a.port())
        .expect("a free port")
}

fn local(port: u16) -> std::net::SocketAddrV4 {
    std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, port)
}

async fn eventually(what: &str, mut check: impl FnMut() -> bool) {
    tokio::time::timeout(WITHIN, async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what} within {WITHIN:?}"));
}

fn load_key(dir: &Path) -> PeerKey {
    PeerKey::load_or_generate(dir).expect("key")
}

/// Replace `path`'s bytes in one rename, so a reader never sees the file truncated and empty:
/// a truncate-then-write lets the daemon read an empty policy between the two, which logs a
/// second reason the test then counts (backlog steward-device-arrival-open-items row 145).
fn write_atomically(path: &Path, bytes: &[u8]) {
    let dir = path.parent().expect("the policy file has a directory");
    let mut staged = tempfile::NamedTempFile::new_in(dir).expect("staged policy");
    std::io::Write::write_all(&mut staged, bytes).expect("write staged policy");
    staged
        .persist(path)
        .expect("rename the staged policy into place");
}

#[derive(Debug, Clone)]
struct MuteGossip;

impl ProtocolHandler for MuteGossip {
    async fn accept(&self, _connection: Connection) -> Result<(), AcceptError> {
        std::future::pending().await
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum OlderTierRequest {
    Read,
}

#[derive(Debug, Clone)]
struct OlderTier;

impl ProtocolHandler for OlderTier {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        while let Ok((mut send, mut recv)) = connection.accept_bi().await {
            let mut header = [0; 4];
            if recv.read_exact(&mut header).await.is_err() {
                continue;
            }
            let mut body = vec![0; u32::from_be_bytes(header) as usize];
            if recv.read_exact(&mut body).await.is_err() {
                continue;
            }
            match serde_ipld_dagcbor::from_slice::<OlderTierRequest>(&body) {
                Ok(OlderTierRequest::Read) => {}
                Err(_) => {
                    let code = VarInt::from_u32(1);
                    let _ = recv.stop(code);
                    let _ = send.reset(code);
                }
            }
        }
        Ok(())
    }
}

struct ProbePeer {
    head: Arc<RwLock<Option<ChannelHead>>>,
    router: Router,
    addr: iroh::EndpointAddr,
}

async fn probe_peer(
    me: &Device,
    other: &Device,
    key: PeerKey,
    rows: &[ParticipantRow],
    head: ChannelHead,
    store: Arc<ChannelStore>,
) -> ProbePeer {
    let admission = Arc::new(RwLock::new(eprfs_peer::Admission::from_roster(
        rows,
        &me.did,
        &*verifier(&[me, other]),
    )));
    let served = Arc::new(RwLock::new(Some(head)));
    let endpoint = eprfs_peer::bind(
        &key,
        None,
        vec![TIER_ALPN.to_vec(), iroh_gossip::ALPN.to_vec()],
    )
    .await
    .expect("probe peer binds");
    let addr = support::loopback(&endpoint);
    let tier = TierProtocol::new(
        eprfs_peer::channel_tier_id(),
        store,
        admission,
        TierLimits::default(),
    )
    .expect("tier")
    .with_head(served.clone());
    let router = Router::builder(endpoint)
        .accept(TIER_ALPN, tier)
        .accept(iroh_gossip::ALPN, MuteGossip)
        .spawn();
    ProbePeer {
        head: served,
        router,
        addr,
    }
}

async fn older_probe_peer(key: &PeerKey) -> (Router, iroh::EndpointAddr) {
    let endpoint = eprfs_peer::bind(
        key,
        None,
        vec![TIER_ALPN.to_vec(), iroh_gossip::ALPN.to_vec()],
    )
    .await
    .expect("older probe peer binds");
    let addr = support::loopback(&endpoint);
    let router = Router::builder(endpoint)
        .accept(TIER_ALPN, OlderTier)
        .accept(iroh_gossip::ALPN, MuteGossip)
        .spawn();
    (router, addr)
}

/// Move the recovery clock and wait until a tick that STARTED after the move has completed. One
/// more completed tick is not enough: a tick already in flight when the clock moved read the old
/// time and still increments the count, so two moves can merge into one sweep. The second completed
/// tick can only be one that began after the move.
async fn advance_recovery_clock_seen(
    daemon: &PeerDaemon,
    clock: &Arc<Mutex<Instant>>,
    by: Duration,
) {
    let before = daemon.ticks();
    *clock.lock().expect("clock") += by;
    eventually(
        "the recovery clock reaches a daemon tick that started after it",
        || daemon.ticks() >= before + 2,
    )
    .await;
}

/// How many `step` moves [`advance_until`] makes after the first before it gives up: 12 x 30 s
/// covers the 90 s staleness, three sweeps and a probe, with room for two 90 s probe backoffs.
const ADVANCE_ROUNDS: usize = 12;

/// Advance the virtual clock by `first`, then by `step` at a time, up to [`ADVANCE_ROUNDS`] steps,
/// until `done` holds, polling briefly after each move. Virtual time stops when the test stops
/// moving it, so a fixed number of moves strands an event that missed one (a sweep merged with
/// another, or a probe past its deadline, which schedules the next probe a backoff later): this
/// keeps moving the clock instead. On failure it panics with `diagnose()`.
async fn advance_until(
    daemon: &PeerDaemon,
    clock: &Arc<Mutex<Instant>>,
    first: Duration,
    step: Duration,
    what: &str,
    mut done: impl FnMut() -> bool,
    diagnose: impl Fn() -> String,
) {
    advance_recovery_clock_seen(daemon, clock, first).await;
    for _ in 0..ADVANCE_ROUNDS {
        if holds_soon(&mut done).await {
            return;
        }
        advance_recovery_clock_seen(daemon, clock, step).await;
    }
    assert!(
        holds_soon(&mut done).await,
        "{what} within {ADVANCE_ROUNDS} virtual steps after the first\n{}",
        diagnose()
    );
}

/// Whether `done` holds within a second of real time.
async fn holds_soon(done: &mut impl FnMut() -> bool) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(1);
    loop {
        if done() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mute_receiver_reachable_tier_probes_resubscribes_and_folds_probe_head() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let side_a = Side::new(&rows);
    let b_checkout = Checkout::new();
    b_checkout.append(berth_event("claim", "mute-probe", "sb", "1.0"));
    let allow = CrossingAllowList::from_policy(&policy(), &eprfs_peer::ShapeRegistry::none())
        .expect("policy");
    let tree = eprfs_peer::project_channel(&b_checkout.store(), &allow).expect("B projects");
    let root = tree.root().clone();
    let store = Arc::new(ChannelStore::default());
    store.install(&tree);
    let head = ChannelHead::sign(
        b.did.clone(),
        root.clone(),
        1,
        1,
        Default::default(),
        &b.signer(),
    )
    .expect("B signs");
    let peer = probe_peer(&a, &b, key_b, &rows, head, store).await;
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_daemon = clock.clone();
    let daemon = PeerDaemon::start_with_clock(
        config(
            &a,
            &a.did,
            key_a,
            &side_a,
            &[&a, &b],
            vec![peer.addr.clone()],
            local(free_port()),
        ),
        Arc::new(move || *clock_for_daemon.lock().expect("clock")),
    )
    .await
    .expect("A starts");

    advance_until(
        &daemon,
        &clock,
        Duration::from_secs(30),
        Duration::from_secs(30),
        "the probe head is folded and the muted topic is resubscribed once",
        || {
            let folded = side_a
                .table()
                .devices
                .get(&b.did)
                .is_some_and(|folded| folded.seq == 1 && folded.root == root);
            let status = daemon.recovery_status();
            folded
                && status.resubscriptions == 1
                && status.devices.get(&b.did).is_some_and(|device| {
                    device.last_probe.is_some_and(|probe| probe.ok)
                        && device.resubscriptions == 1
                        && device.rejoins_since_head == 0
                })
        },
        || format!("recovery_status: {:#?}", daemon.recovery_status()),
    )
    .await;
    eventually("the probe head is folded", || {
        side_a
            .table()
            .devices
            .get(&b.did)
            .is_some_and(|folded| folded.seq == 1 && folded.root == root)
    })
    .await;
    eventually("the muted topic is resubscribed once", || {
        let status = daemon.recovery_status();
        status.resubscriptions == 1
            && status.devices.get(&b.did).is_some_and(|device| {
                device.last_probe.is_some_and(|probe| probe.ok)
                    && device.resubscriptions == 1
                    && device.rejoins_since_head == 0
            })
    })
    .await;

    // B confirms its root and is settled. Then it can no longer, and a probe hears that.
    let marked = || side_a.table().channel.unsettled.unwrap().contains(&b.did);
    eventually("B is settled", || !marked()).await;
    *peer.head.write().expect("head") = None;
    advance_until(
        &daemon,
        &clock,
        Duration::from_secs(30),
        Duration::from_secs(30),
        "a probe without a head marks B",
        marked,
        || format!("recovery_status: {:#?}", daemon.recovery_status()),
    )
    .await;

    daemon.shutdown().await;
    peer.router.shutdown().await.expect("probe peer stops");
}

#[tokio::test(flavor = "multi_thread")]
async fn forged_and_rolled_back_probe_heads_use_gossip_admission_and_are_counted() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let side_a = Side::new(&rows);
    let b_checkout = Checkout::new();
    b_checkout.append(berth_event("claim", "probe-admission", "sb", "1.0"));
    let allow = CrossingAllowList::from_policy(&policy(), &eprfs_peer::ShapeRegistry::none())
        .expect("policy");
    let tree = eprfs_peer::project_channel(&b_checkout.store(), &allow).expect("B projects");
    let root = tree.root().clone();
    let store = Arc::new(ChannelStore::default());
    store.install(&tree);
    let forged = ChannelHead::sign(
        b.did.clone(),
        root.clone(),
        4,
        4,
        Default::default(),
        &a.signer(),
    )
    .expect("another key can produce a forged frame");
    let peer = probe_peer(&a, &b, key_b, &rows, forged, store).await;
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_daemon = clock.clone();
    // The daemon's own log, so a failure says what the recovery loop did.
    let logs = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured = logs.clone();
    let mut cfg = config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &b],
        vec![peer.addr.clone()],
        local(free_port()),
    );
    cfg.log = Arc::new(move |line| captured.lock().expect("logs").push(line.to_string()));
    let daemon = PeerDaemon::start_with_clock(
        cfg,
        Arc::new(move || *clock_for_daemon.lock().expect("clock")),
    )
    .await
    .expect("A starts");
    let diagnose = || {
        let table = side_a.table();
        format!(
            "ticks {}, virtual clock +{:?}\nB recovery: {:?}\ndropped: {:?}\nB head row: {:?}\n\
             daemon log:\n{}",
            daemon.ticks(),
            clock.lock().expect("clock").duration_since(start),
            daemon.recovery_status().devices.get(&b.did),
            table.dropped,
            table.devices.get(&b.did),
            logs.lock().expect("logs").join("\n")
        )
    };
    advance_until(
        &daemon,
        &clock,
        Duration::from_secs(30),
        Duration::from_secs(30),
        "the forged probe head is counted",
        || side_a.table().dropped.forged == 1 && side_a.table().devices.is_empty(),
        diagnose,
    )
    .await;

    let valid = ChannelHead::sign(
        b.did.clone(),
        root.clone(),
        5,
        5,
        Default::default(),
        &b.signer(),
    )
    .expect("B signs");
    *peer.head.write().expect("probe head") = Some(valid);
    advance_until(
        &daemon,
        &clock,
        Duration::from_secs(90),
        Duration::from_secs(30),
        "the valid probe head is folded",
        || {
            side_a
                .table()
                .devices
                .get(&b.did)
                .is_some_and(|head| head.seq == 5)
        },
        diagnose,
    )
    .await;

    let rollback = ChannelHead::sign(b.did.clone(), root, 3, 3, Default::default(), &b.signer())
        .expect("B signs an older head");
    *peer.head.write().expect("probe head") = Some(rollback);
    advance_until(
        &daemon,
        &clock,
        Duration::from_secs(90),
        Duration::from_secs(30),
        "the rollback probe head is counted",
        || {
            let table = side_a.table();
            table.dropped.rollback == 1
                && table.devices.get(&b.did).is_some_and(|head| head.seq == 5)
        },
        diagnose,
    )
    .await;

    daemon.shutdown().await;
    peer.router.shutdown().await.expect("probe peer stops");
}

#[tokio::test(flavor = "multi_thread")]
async fn older_peer_head_refusal_is_unsupported_and_takes_the_outbound_reset_backoff() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let side_a = Side::new(&rows);
    let (router, addr) = older_probe_peer(&key_b).await;
    let logs = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured = logs.clone();
    let mut cfg = config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &b],
        vec![addr],
        local(free_port()),
    );
    cfg.log = Arc::new(move |line| captured.lock().expect("logs").push(line.to_string()));
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_daemon = clock.clone();
    let daemon = PeerDaemon::start_with_clock(
        cfg,
        Arc::new(move || *clock_for_daemon.lock().expect("clock")),
    )
    .await
    .expect("A starts");

    for _ in 0..4 {
        advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(30)).await;
    }
    eventually(
        "the older peer is recorded as reachable unsupported",
        || {
            let recovery = daemon.recovery_status();
            recovery.resubscriptions == 0
                && recovery.devices.get(&b.did).is_some_and(|state| {
                    state
                        .last_probe
                        .is_some_and(|probe| probe.ok && probe.unsupported)
                        && state.resubscriptions == 0
                        && state.connection_resets == 1
                })
        },
    )
    .await;
    assert!(logs
        .lock()
        .expect("logs")
        .iter()
        .any(|line| line.contains("probe unsupported (older peer)")));
    assert!(!side_a.table().devices.contains_key(&b.did));
    advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(89)).await;
    advance_recovery_clock_seen(&daemon, &clock, Duration::ZERO).await;
    assert_eq!(
        logs.lock()
            .expect("logs")
            .iter()
            .filter(|line| line.contains("probe unsupported (older peer)"))
            .count(),
        1,
        "the unsupported peer observes the first reset backoff"
    );
    advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(30)).await;
    eventually("the unsupported peer reaches the next reset rung", || {
        logs.lock()
            .expect("logs")
            .iter()
            .filter(|line| line.contains("probe unsupported (older peer)"))
            .count()
            == 2
    })
    .await;

    daemon.shutdown().await;
    router.shutdown().await.expect("older peer stops");
}

#[tokio::test(flavor = "multi_thread")]
async fn unreachable_tier_resets_and_redials_with_capped_backoff_without_resubscribe_storm() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let side_a = Side::new(&rows);
    let absent = iroh::EndpointAddr::new(key_b.node_id())
        .with_ip_addr(std::net::SocketAddr::V4(local(free_port())));
    let logs = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured = logs.clone();
    let mut cfg = config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &b],
        vec![absent],
        local(free_port()),
    );
    cfg.log = Arc::new(move |line| captured.lock().expect("logs").push(line.to_string()));
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_daemon = clock.clone();
    let daemon = PeerDaemon::start_with_clock(
        cfg,
        Arc::new(move || *clock_for_daemon.lock().expect("clock")),
    )
    .await
    .expect("A starts");
    for _ in 0..4 {
        advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(30)).await;
    }
    eventually("the first unreachable probe resets the path", || {
        daemon
            .recovery_status()
            .devices
            .get(&b.did)
            .is_some_and(|state| {
                state.connection_resets == 1 && state.last_probe.is_some_and(|probe| !probe.ok)
            })
    })
    .await;

    // Each step waits for its own reset before the clock moves again: a probe to an absent node
    // takes real time, and on a loaded host it can still be in flight when the next advance would
    // pass its due time, so advancing ahead of it schedules the backoff from the later clock and
    // skips a reset. The ladder itself is time-injected; only the test's pacing was not.
    for (step, delay) in [90, 180, 360, 720, 900].into_iter().enumerate() {
        advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(delay)).await;
        let expected = 2 + step as u64;
        eventually(
            &format!("reset {expected} after a {delay}s backoff"),
            || {
                daemon
                    .recovery_status()
                    .devices
                    .get(&b.did)
                    .is_some_and(|state| state.connection_resets == expected)
            },
        )
        .await;
    }
    advance_recovery_clock_seen(&daemon, &clock, Duration::ZERO).await;
    assert_eq!(
        logs.lock()
            .expect("logs")
            .iter()
            .filter(|line| line.contains("tier probe failed"))
            .count(),
        5,
        "one line for each changed backoff, none for the repeated 15 minute cap"
    );
    assert_eq!(daemon.recovery_status().resubscriptions, 0);

    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn topic_wide_silence_resubscribes_once_per_ten_minutes_when_probe_is_live() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let side_a = Side::new(&rows);
    let b_checkout = Checkout::new();
    let allow = CrossingAllowList::from_policy(&policy(), &eprfs_peer::ShapeRegistry::none())
        .expect("policy");
    let tree = eprfs_peer::project_channel(&b_checkout.store(), &allow).expect("B projects");
    let store = Arc::new(ChannelStore::default());
    store.install(&tree);
    let head = ChannelHead::sign(
        b.did.clone(),
        tree.root().clone(),
        1,
        1,
        Default::default(),
        &b.signer(),
    )
    .expect("B signs");
    let peer = probe_peer(&a, &b, key_b, &rows, head, store).await;
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_daemon = clock.clone();
    let daemon = PeerDaemon::start_with_clock(
        config(
            &a,
            &a.did,
            key_a,
            &side_a,
            &[&a, &b],
            vec![peer.addr.clone()],
            local(free_port()),
        ),
        Arc::new(move || *clock_for_daemon.lock().expect("clock")),
    )
    .await
    .expect("A starts");

    advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(600)).await;
    eventually("one silence resubscribe completes", || {
        PeerRecoveryStatus::load(side_a.state.path()).resubscriptions == 1
    })
    .await;
    // The probe at +600 s requests a resubscribe; with the clock held there, the next loop
    // completes it and pins the silence window to +600 s. +1199 s is strictly inside that window,
    // while +1200 s reopens it. The old +601/+1200/+1201 padding depended on which tick saw a move.
    advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(599)).await;
    advance_recovery_clock_seen(&daemon, &clock, Duration::ZERO).await;
    assert_eq!(
        PeerRecoveryStatus::load(side_a.state.path()).resubscriptions,
        1
    );
    advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(1)).await;
    eventually("the next window permits one more resubscribe", || {
        PeerRecoveryStatus::load(side_a.state.path()).resubscriptions == 2
    })
    .await;
    advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(599)).await;
    advance_recovery_clock_seen(&daemon, &clock, Duration::ZERO).await;
    assert_eq!(
        PeerRecoveryStatus::load(side_a.state.path()).resubscriptions,
        2,
        "no third resubscribe occurs strictly inside the next ten-minute window"
    );

    daemon.shutdown().await;
    peer.router.shutdown().await.expect("probe peer stops");
}

#[tokio::test(flavor = "multi_thread")]
async fn lag_after_a_rung_resubscribe_reopens_after_stream_retry_not_silence_window() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let side_a = Side::new(&rows);
    let b_checkout = Checkout::new();
    let allow = CrossingAllowList::from_policy(&policy(), &eprfs_peer::ShapeRegistry::none())
        .expect("policy");
    let tree = eprfs_peer::project_channel(&b_checkout.store(), &allow).expect("B projects");
    let store = Arc::new(ChannelStore::default());
    store.install(&tree);
    let head = ChannelHead::sign(
        b.did.clone(),
        tree.root().clone(),
        1,
        1,
        Default::default(),
        &b.signer(),
    )
    .expect("B signs");
    let peer = probe_peer(&a, &b, key_b, &rows, head, store).await;
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_daemon = clock.clone();
    let daemon = PeerDaemon::start_with_clock(
        config(
            &a,
            &a.did,
            key_a,
            &side_a,
            &[&a, &b],
            vec![peer.addr.clone()],
            local(free_port()),
        ),
        Arc::new(move || *clock_for_daemon.lock().expect("clock")),
    )
    .await
    .expect("A starts");

    advance_recovery_clock_seen(&daemon, &clock, Duration::from_secs(600)).await;
    eventually("the rung resubscribe completes", || {
        PeerRecoveryStatus::load(side_a.state.path()).resubscriptions == 1
    })
    .await;

    daemon.lag_gossip_stream();
    // Hold +600 s until the lag request is observed. Its +1 s stream retry cannot run at this
    // instant, regardless of how many ticks the exact-count assertion races with.
    advance_recovery_clock_seen(&daemon, &clock, Duration::ZERO).await;
    advance_recovery_clock_seen(&daemon, &clock, Duration::ZERO).await;
    assert_eq!(
        PeerRecoveryStatus::load(side_a.state.path()).resubscriptions,
        1,
        "stream retry has not elapsed"
    );
    advance_recovery_clock_seen(&daemon, &clock, STREAM_RETRY_FIRST).await;
    eventually("the lagged stream reaches its first retry", || {
        daemon.resubscriptions() == 2
    })
    .await;
    advance_recovery_clock_seen(&daemon, &clock, Duration::ZERO).await;
    assert_eq!(
        daemon.resubscriptions(),
        2,
        "the lagged stream reopens at the first stream retry"
    );
    daemon.shutdown().await;
    let recovery = PeerRecoveryStatus::load(side_a.state.path());
    assert_eq!(
        recovery.resubscriptions, 2,
        "the exit flush records the stream-failure resubscribe before S"
    );
    peer.router.shutdown().await.expect("probe peer stops");
}

#[tokio::test(flavor = "multi_thread")]
async fn healthy_exchange_never_recovers_and_writes_status_at_most_once_per_silence_window() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let (id_a, id_b) = (key_a.node_id(), key_b.node_id());
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let (side_a, side_b) = (Side::new(&rows), Side::new(&rows));
    side_a
        .checkout
        .append(berth_event("claim", "healthy-a", "sa", "1.0"));
    side_b
        .checkout
        .append(berth_event("claim", "healthy-b", "sb", "1.0"));
    let (port_a, port_b) = (free_port(), free_port());
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_a = clock.clone();
    let daemon_a = PeerDaemon::start_with_clock(
        config(
            &a,
            &a.did,
            key_a,
            &side_a,
            &[&a, &b],
            vec![
                iroh::EndpointAddr::new(id_b).with_ip_addr(std::net::SocketAddr::V4(local(port_b)))
            ],
            local(port_a),
        ),
        Arc::new(move || *clock_for_a.lock().expect("clock")),
    )
    .await
    .expect("A starts");
    let clock_for_b = clock.clone();
    let daemon_b = PeerDaemon::start_with_clock(
        config(
            &b,
            &a.did,
            key_b,
            &side_b,
            &[&a, &b],
            vec![
                iroh::EndpointAddr::new(id_a).with_ip_addr(std::net::SocketAddr::V4(local(port_a)))
            ],
            local(port_b),
        ),
        Arc::new(move || *clock_for_b.lock().expect("clock")),
    )
    .await
    .expect("B starts");
    eventually("both healthy heads fold", || {
        side_a.table().devices.contains_key(&b.did) && side_b.table().devices.contains_key(&a.did)
    })
    .await;
    for (side, other) in [(&side_a, &b), (&side_b, &a)] {
        let recovery = PeerRecoveryStatus::load(side.state.path());
        assert_eq!(recovery.resubscriptions, 0);
        let device = recovery.devices.get(&other.did).expect("other device");
        assert!(device.last_probe.is_none());
        assert_eq!(device.connection_resets, 0);
    }

    eventually("A writes its first healthy recovery snapshot", || {
        daemon_a.recovery_saves() >= 1
    })
    .await;
    let baseline_saves = daemon_a.recovery_saves();
    let mut previous_seq = side_a.table().devices[&b.did].seq;
    for index in 0..3 {
        side_b.checkout.append(berth_event(
            "claim",
            &format!("healthy-b-{index}"),
            "sb",
            "1.0",
        ));
        advance_recovery_clock_seen(&daemon_a, &clock, Duration::from_secs(30)).await;
        eventually("A hears and folds B's next healthy head", || {
            side_a
                .table()
                .devices
                .get(&b.did)
                .is_some_and(|head| head.seq > previous_seq)
        })
        .await;
        previous_seq = side_a.table().devices[&b.did].seq;
        advance_recovery_clock_seen(&daemon_a, &clock, Duration::ZERO).await;
        assert_eq!(
            daemon_a.recovery_saves(),
            baseline_saves,
            "healthy HEARD updates stay in memory inside S"
        );
    }
    advance_recovery_clock_seen(&daemon_a, &clock, Duration::from_secs(510)).await;
    advance_recovery_clock_seen(&daemon_a, &clock, Duration::ZERO).await;
    assert!(
        daemon_a.recovery_saves() <= baseline_saves + 1,
        "recovery.json is written at most once per S"
    );

    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restart_rechecks_only_the_authors_held_and_now_admissible_refusals() {
    let mut s = skewed();
    let (daemon_a, daemon_b, verdict) = refused_under_narrow_rules(&mut s).await;
    let mut cfg = load_key_again(&s);
    cfg.rules =
        Rules::from_policy_file(s.policy_a.path(), &eprfs_peer::ShapeRegistry::none()).unwrap();
    daemon_a.shutdown().await;

    // Reproduce a legacy refusal surviving the append of the same sender's event.
    // The first fold after restart skips fetching known CIDs, even on a full listing.
    let did = &s.b.did;
    let mut held = event_with("gate-verdict@1", "verdict", Vec::new());
    held.classified_as.push(format!("via:{did}"));
    s.side_a.checkout.append(held);
    let mut table = s.side_a.table();
    let nack = table.nacks.get_mut(did).unwrap();
    // Also cover a restart on unchanged rules where the held event is already allowed.
    let mut allowed = berth_event("claim", "cargo", "prior", "1.0");
    let allowed_cid = elohim_epr_rea::atom_cid(&allowed).unwrap().to_string();
    allowed.classified_as.push(format!("via:{did}"));
    s.side_a.checkout.append(allowed);
    nack.refused.insert(allowed_cid.clone());
    let elsewhere = berth_event("claim", "cargo", "other", "1.0");
    let other_cid = elohim_epr_rea::atom_cid(&elsewhere).unwrap().to_string();
    s.side_a.checkout.append(elsewhere);
    nack.refused.insert(other_cid.clone());
    nack.refused.insert("unknown".into());
    nack.quarantined.insert("quarantine".into());
    table.save(s.side_a.state.path()).unwrap();

    let daemon_a = PeerDaemon::start(cfg).await.expect("A restarts");
    s.side_b
        .checkout
        .append(berth_event("claim", "dev-integration", "sb", "2.0"));
    eventually("A folds a new event under narrow rules", || {
        folded_via(&s.side_a, did).len() == 3
            && !s.side_a.table().nacks[did].refused.contains(&allowed_cid)
    })
    .await;
    assert!(s.side_a.table().nacks[did]
        .refused
        .contains(&verdict.to_string()));
    write_atomically(
        s.policy_a.path(),
        &serde_json::to_vec(&broad_policy()).unwrap(),
    );
    eventually("A loads the broader policy", || {
        s.side_a.table().rules.as_ref().map(|r| &r.digest)
            != table.rules.as_ref().map(|r| &r.digest)
    })
    .await;
    s.side_b
        .checkout
        .append(berth_event("release", "dev-integration", "sb", "3.0"));
    eventually(
        "A removes the exact held verdict from its refusal set",
        || {
            !s.side_a.table().nacks[did]
                .refused
                .contains(&verdict.to_string())
        },
    )
    .await;
    let after = &s.side_a.table().nacks[did];
    assert!(after.refused.contains(&other_cid));
    assert!(after.refused.contains("unknown"));
    assert!(after.quarantined.contains("quarantine"));
    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_policy_edit_reloads_the_rules_and_a_comment_only_edit_does_not_flap() {
    let a = device("DeviceA", 1);
    let key_dir = tempfile::tempdir().expect("key dir");
    let key = load_key(key_dir.path());
    let rows = vec![genesis(&a), endpoint_row(&a, &a, &key)];
    let side = Side::new(&rows);
    let policy_file = tempfile::NamedTempFile::new().expect("policy file");
    let initial = policy();
    std::fs::write(
        policy_file.path(),
        serde_json::to_vec_pretty(&initial).expect("policy JSON"),
    )
    .expect("write policy");
    let logs = Arc::new(Mutex::new(Vec::<String>::new()));
    let mut cfg = config(
        &a,
        &a.did,
        key,
        &side,
        &[&a],
        Vec::new(),
        local(free_port()),
    );
    cfg.rules = Rules::from_policy_file(policy_file.path(), &eprfs_peer::ShapeRegistry::none())
        .expect("initial rules");
    cfg.policy = Some(policy_file.path().to_path_buf());
    let captured = logs.clone();
    cfg.log = Arc::new(move |line| captured.lock().expect("logs").push(line.to_string()));
    let daemon = PeerDaemon::start(cfg).await.expect("daemon starts");

    eventually("the daemon records its loaded rules", || {
        side.table().rules.is_some() && side.table().own.is_some()
    })
    .await;
    let before = side.table();
    let digest_one = before.rules.expect("rules state").digest;
    let seq_one = before.own.expect("own head").seq;
    let mut comment_only = initial.clone();
    comment_only["_comment"] = serde_json::json!(
        "a longer comment changes the file stamp without changing enforced rules"
    );
    comment_only["berth"]["channel"]["confirm_wait_s"] = serde_json::json!(77);
    write_atomically(
        policy_file.path(),
        &serde_json::to_vec_pretty(&comment_only).expect("comment policy JSON"),
    );
    tokio::time::sleep(Duration::from_millis(750)).await;
    let after_comment = side.table();
    assert_eq!(after_comment.rules.expect("rules state").digest, digest_one);
    assert_eq!(after_comment.own.expect("own head").seq, seq_one);
    assert!(logs
        .lock()
        .expect("logs")
        .iter()
        .all(|line| !line.contains("rules reloaded")));

    let mut changed = comment_only.clone();
    changed["berth"]["channel"]["crosses"]["dev-berth-events@1"]
        .as_array_mut()
        .expect("kinds")
        .push(serde_json::json!("refuse"));
    write_atomically(
        policy_file.path(),
        &serde_json::to_vec_pretty(&changed).expect("changed policy JSON"),
    );
    eventually("the semantic policy edit reloads", || {
        side.table()
            .rules
            .as_ref()
            .is_some_and(|state| state.digest != digest_one)
    })
    .await;
    let digest_two = side.table().rules.expect("rules state").digest;
    assert!(logs
        .lock()
        .expect("logs")
        .iter()
        .any(|line| line.contains("rules reloaded")));

    write_atomically(policy_file.path(), b"{malformed");
    eventually("the malformed replacement is pending", || {
        side.table()
            .rules
            .as_ref()
            .is_some_and(|state| state.pending.is_some() && state.digest == digest_two)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(750)).await;
    assert_eq!(
        logs.lock()
            .expect("logs")
            .iter()
            .filter(|line| line.contains("rules not reloaded"))
            .count(),
        1
    );
    write_atomically(
        policy_file.path(),
        &serde_json::to_vec_pretty(&changed).expect("restored policy JSON"),
    );
    eventually("the restored policy clears pending", || {
        side.table()
            .rules
            .as_ref()
            .is_some_and(|state| state.pending.is_none() && state.digest == digest_two)
    })
    .await;

    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn skewed_allow_lists_settle_on_nacks_not_digest() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (
        tempfile::tempdir().expect("A key dir"),
        tempfile::tempdir().expect("B key dir"),
    );
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let (id_a, id_b) = (key_a.node_id(), key_b.node_id());
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let (side_a, side_b) = (Side::new(&rows), Side::new(&rows));
    let policy_a = tempfile::NamedTempFile::new().expect("A policy");
    let policy_b = tempfile::NamedTempFile::new().expect("B policy");
    let broad = serde_json::json!({
        "berth": {"channel": {"crosses": {
            "dev-berth-events@1": ["claim", "release"],
            "gate-verdict@1": ["verdict"]
        }}}
    });
    let narrow = serde_json::json!({
        "berth": {"channel": {"crosses": {
            "dev-berth-events@1": ["claim", "release"]
        }}}
    });
    for (file, value) in [(&policy_a, &broad), (&policy_b, &narrow)] {
        std::fs::write(
            file.path(),
            serde_json::to_vec_pretty(value).expect("policy JSON"),
        )
        .expect("write policy");
    }
    let (port_a, port_b) = (free_port(), free_port());
    let addr =
        |id, port| iroh::EndpointAddr::new(id).with_ip_addr(std::net::SocketAddr::V4(local(port)));
    let mut cfg_a = config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &b],
        vec![addr(id_b, port_b)],
        local(port_a),
    );
    cfg_a.rules = Rules::from_policy_file(policy_a.path(), &eprfs_peer::ShapeRegistry::none())
        .expect("A rules");
    cfg_a.policy = Some(policy_a.path().to_path_buf());
    let mut cfg_b = config(
        &b,
        &a.did,
        key_b,
        &side_b,
        &[&a, &b],
        vec![addr(id_a, port_a)],
        local(port_b),
    );
    cfg_b.rules = Rules::from_policy_file(policy_b.path(), &eprfs_peer::ShapeRegistry::none())
        .expect("B rules");
    cfg_b.policy = Some(policy_b.path().to_path_buf());
    let daemon_a = PeerDaemon::start(cfg_a).await.expect("A starts");
    let daemon_b = PeerDaemon::start(cfg_b).await.expect("B starts");
    eventually("both rule digests are recorded", || {
        side_a.table().rules.is_some() && side_b.table().rules.is_some()
    })
    .await;
    assert_ne!(
        side_a.table().rules.expect("A rules").digest,
        side_b.table().rules.expect("B rules").digest
    );

    side_a
        .checkout
        .append(berth_event("claim", "dev-integration", "sa", "1.0"));
    eventually("B folds A's admitted claim", || {
        side_b
            .checkout
            .events()
            .iter()
            .any(|(_, event)| via_device(event) == Some(a.did.as_str()))
    })
    .await;
    // B can fold A's event before its head table records A's head: wait for the head itself.
    eventually("B records A's head", || {
        side_b.table().devices.contains_key(&a.did)
    })
    .await;
    let a_seq = side_b.table().devices[&a.did].seq;
    eventually("A sees B acknowledge the admitted claim", || {
        side_a
            .table()
            .devices
            .get(&b.did)
            .and_then(|head| head.folded.get(&a.did))
            .is_some_and(|seq| *seq >= a_seq)
    })
    .await;

    let gate = event_with("gate-verdict@1", "verdict", Vec::new());
    let refused = side_a.checkout.append(gate);
    eventually("A sees B's nack for the refused gate verdict", || {
        side_a
            .table()
            .devices
            .get(&b.did)
            .is_some_and(|head| head.nack.contains(&refused.to_string()))
    })
    .await;
    // Settlement reads acknowledgements and nacks; the deliberately different digests are
    // advisory and never enter the fold or lease verdict.

    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_daemons_fold_each_others_heads_and_drop_a_contested_device() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let bound = binding(&a, &b);
    let rows = vec![
        genesis(&a),
        bound.clone(),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let (id_a, id_b) = (key_a.node_id(), key_b.node_id());
    let side_a = Side::new(&rows);
    let side_b = Side::new(&rows);
    let claim = side_b
        .checkout
        .append(berth_event("claim", "dev-integration", "sb", "1.0"));
    let (port_a, port_b) = (free_port(), free_port());
    let addr =
        |id, port| iroh::EndpointAddr::new(id).with_ip_addr(std::net::SocketAddr::V4(local(port)));

    let daemon_a = PeerDaemon::start(config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &b],
        vec![addr(id_b, port_b)],
        local(port_a),
    ))
    .await
    .expect("A starts");
    let daemon_b = PeerDaemon::start(config(
        &b,
        &a.did,
        key_b,
        &side_b,
        &[&a, &b],
        vec![addr(id_a, port_a)],
        local(port_b),
    ))
    .await
    .expect("B starts");

    // Each lists the other's head, and A folds B's claim via B.
    eventually("A holds B's head", || {
        side_a.table().devices.contains_key(&b.did)
    })
    .await;
    eventually("B holds A's head", || {
        side_b.table().devices.contains_key(&a.did)
    })
    .await;
    eventually("A folds B's claim", || {
        side_a
            .checkout
            .events()
            .iter()
            .any(|(_, e)| via_device(e) == Some(b.did.as_str()))
    })
    .await;
    let known = eprfs_peer::folded_from(&side_a.checkout.store(), &b.did).expect("known");
    assert!(known.contains(&claim));

    // B's head carrying the claim is acknowledged: A's announced ack reaches B.
    // A can fold B's event before its head table records B's head: wait for the head itself.
    eventually("A records B's head", || {
        side_a.table().devices.contains_key(&b.did)
    })
    .await;
    let b_seq = side_a.table().devices[&b.did].seq;
    assert!(side_a.table().channel.event_lists.contains_key(&b.did));
    eventually("B sees A acknowledge its claim", || {
        side_b
            .table()
            .devices
            .get(&a.did)
            .and_then(|head| head.folded.get(&b.did).copied())
            .is_some_and(|acked| acked >= b_seq)
    })
    .await;

    // A contests B's binding in its own checkout: no restart, and B's heads are dropped.
    let dropped_before = side_a.table().dropped.unadmitted;
    let folded_before = side_a.table().devices[&b.did].seq;
    SidecarRoster::open(side_a.checkout.dir.path(), HANDLE)
        .expect("roster")
        .append(contest(&a, &bound))
        .expect("contest");
    // The reload forgets B's last head: heads.json, and every head A announces after it, stop
    // naming a device A no longer admits.
    eventually("A's head table forgets B", || {
        !side_a.table().devices.contains_key(&b.did)
    })
    .await;
    let lists = side_a.table().channel.event_lists;
    assert_eq!(
        lists.keys().collect::<Vec<_>>(),
        [&a.did],
        "only its own is kept"
    );
    side_b
        .checkout
        .append(berth_event("claim", "alpha-fleet", "sb", "2.0"));
    // B's newer head is dropped as unadmitted if it still arrives; or B's connection is closed
    // and refused, and it never arrives at all.
    let node_b = hex(id_b);
    eventually("A drops B's newer head, or refuses B's connection", || {
        let table = side_a.table();
        table.dropped.unadmitted > dropped_before
            || table
                .channel
                .refused_connections
                .get(&node_b)
                .copied()
                .unwrap_or(0)
                > 0
    })
    .await;
    // The negative checks must see B's newer heads have been sent: wait until B itself announced
    // past what A had folded, then let B keep broadcasting (a change a second, each announced
    // after the 1 s debounce) for 3 s before asserting that nothing more was folded.
    eventually("B announces a head past what A folded", || {
        side_b
            .table()
            .own
            .as_ref()
            .is_some_and(|own| own.seq > folded_before)
    })
    .await;
    for i in 0..6 {
        side_b.checkout.append(berth_event(
            "claim",
            &format!("lane:settle-{i}"),
            "sb",
            &format!("{}.0", 3 + i),
        ));
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert!(
        side_b
            .table()
            .own
            .as_ref()
            .is_some_and(|own| own.seq > folded_before + 1),
        "B kept announcing while A was contested"
    );
    assert!(
        !side_a.table().devices.contains_key(&b.did),
        "no head of a contested device is recorded again"
    );
    assert_eq!(
        eprfs_peer::folded_from(&side_a.checkout.store(), &b.did)
            .expect("known")
            .len(),
        1,
        "nothing more is folded from a contested device"
    );

    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

/// Two admitted devices homed to one relay, with no `--peer` direct address on either side, find
/// each other's heads: the roster's bare node ids are seeded with the relay URL at start.
#[tokio::test(flavor = "multi_thread")]
async fn two_daemons_find_each_other_through_the_relay_with_no_peer_address() {
    let (_map, relay_url, _relay) = iroh::test_utils::run_relay_server()
        .await
        .expect("in-process relay");
    let relay: url::Url = relay_url.into();
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let (side_a, side_b) = (Side::new(&rows), Side::new(&rows));
    let with_relay = |mut cfg: PeerConfig| {
        cfg.relay = Some(relay.clone());
        cfg.listen = None;
        cfg
    };
    let daemon_a = PeerDaemon::start(with_relay(config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &b],
        Vec::new(),
        local(0),
    )))
    .await
    .expect("A starts");
    let daemon_b = PeerDaemon::start(with_relay(config(
        &b,
        &a.did,
        key_b,
        &side_b,
        &[&a, &b],
        Vec::new(),
        local(0),
    )))
    .await
    .expect("B starts");
    eventually("A holds B's head through the relay", || {
        side_a.table().devices.contains_key(&b.did)
    })
    .await;
    eventually("B holds A's head through the relay", || {
        side_b.table().devices.contains_key(&a.did)
    })
    .await;
    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_then_unchanged_heads_reuse_the_index_and_skip_idle_fold_work() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let id_a = key_a.node_id();
    let side_a = Side::new(&rows);
    let b_checkout = Checkout::new();
    b_checkout.append(berth_event("claim", "dev-integration", "sb", "1.0"));
    let allow = CrossingAllowList::from_policy(&policy(), &eprfs_peer::ShapeRegistry::none())
        .expect("policy");
    let b_store = Arc::new(eprfs_peer::ChannelStore::default());
    let first = eprfs_peer::project_channel(&b_checkout.store(), &allow).expect("projects");
    b_store.install(&first);
    let b_admission = Arc::new(std::sync::RwLock::new(eprfs_peer::Admission::from_roster(
        &rows,
        &a.did,
        &*verifier(&[&a, &b]),
    )));
    let endpoint_b = eprfs_peer::bind(
        &key_b,
        None,
        vec![eprfs_peer::TIER_ALPN.to_vec(), iroh_gossip::ALPN.to_vec()],
    )
    .await
    .expect("bind B");
    let addr_b = support::loopback(&endpoint_b);
    let gossip_b = iroh_gossip::Gossip::builder().spawn(endpoint_b.clone());
    let router_b = iroh::protocol::Router::builder(endpoint_b.clone())
        .accept(
            eprfs_peer::TIER_ALPN,
            eprfs_peer::TierProtocol::new(
                eprfs_peer::channel_tier_id(),
                b_store.clone(),
                b_admission,
                eprfs_peer::TierLimits::default(),
            )
            .expect("tier"),
        )
        .accept(iroh_gossip::ALPN, gossip_b.clone())
        .spawn();
    let port_a = free_port();
    let daemon_a = PeerDaemon::start(config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &b],
        vec![addr_b],
        local(port_a),
    ))
    .await
    .expect("A starts");
    endpoint_b.address_lookup().expect("open endpoint").add(
        iroh::address_lookup::MemoryLookup::from_endpoint_info([
            iroh::EndpointAddr::new(id_a).with_ip_addr(std::net::SocketAddr::V4(local(port_a)))
        ]),
    );
    let (sender_b, mut receiver_b) = gossip_b
        .subscribe(eprfs_peer::topic_for(&a.did), vec![id_a])
        .await
        .expect("B joins")
        .split();
    let joined = tokio::time::timeout(WITHIN, async {
        loop {
            match receiver_b.next().await {
                Some(Ok(iroh_gossip::Event::NeighborUp(node))) if node == id_a => break true,
                Some(_) => {}
                None => break false,
            }
        }
    })
    .await
    .expect("B sees A as a gossip neighbour");
    assert!(joined, "B's gossip stream stays open after joining A");
    let signer_b = b.signer();
    let send = |seq, root: &eprfs_core::BlobCid| {
        eprfs_peer::ChannelHead::sign(
            b.did.clone(),
            root.clone(),
            seq,
            seq,
            Default::default(),
            &signer_b,
        )
        .expect("signs")
        .to_wire()
        .expect("wire")
    };
    sender_b
        .broadcast(send(1, first.root()).into())
        .await
        .expect("first head");
    eventually("A folds B's first head", || {
        side_a
            .table()
            .devices
            .get(&b.did)
            .is_some_and(|head| head.seq >= 1)
    })
    .await;
    assert_eq!(daemon_a.fold_stats().store_parses, 1);
    // B's list as A verified it: 137 bytes an event, and 19.
    let b_list = || side_a.table().channel.event_lists[&b.did];
    assert_eq!((b_list().events, b_list().bytes), (1, 156));

    b_checkout.append(berth_event("release", "dev-integration", "sb", "2.0"));
    let second = eprfs_peer::project_channel(&b_checkout.store(), &allow).expect("projects");
    b_store.install(&second);
    sender_b
        .broadcast(send(2, second.root()).into())
        .await
        .expect("second head");
    eventually("A folds B's changed second head", || {
        side_a
            .table()
            .devices
            .get(&b.did)
            .is_some_and(|head| head.seq >= 2)
    })
    .await;
    // This head was folded from a diff, not from a listing.
    let measured = b_list();
    assert_eq!((measured.events, measured.bytes), (2, 293));
    let after_changed = daemon_a.fold_stats();
    assert_eq!(
        after_changed.store_parses, 1,
        "the held-CID index was reused"
    );

    sender_b
        .broadcast(send(3, second.root()).into())
        .await
        .expect("unchanged head");
    eventually("A records B's unchanged third head", || {
        side_a
            .table()
            .devices
            .get(&b.did)
            .is_some_and(|head| head.seq >= 3)
    })
    .await;
    assert_eq!(
        daemon_a.fold_stats(),
        after_changed,
        "an unchanged root starts no task and parses no store"
    );
    assert_eq!(b_list().at, measured.at, "nothing was measured again");

    daemon_a.shutdown().await;
    // After a restart that hears nothing from B, its size is still there with the time it had. It
    // is over half full here, and many ticks log that once.
    let mut table = side_a.table();
    let own_seq = table.own.as_ref().map_or(0, |own| own.seq);
    let filling = eprfs_peer::EventList {
        events: 17_310,
        bytes: 2_371_491,
        ..measured
    };
    table.channel.event_lists.insert(b.did.clone(), filling);
    table.save(side_a.state.path()).expect("saved");
    let warned = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = warned.clone();
    let mut again = config(
        &a,
        &a.did,
        load_key(key_dir_a.path()),
        &side_a,
        &[&a, &b],
        Vec::new(),
        local(free_port()),
    );
    again.log = Arc::new(move |line: &str| {
        if line.contains("WARN") {
            log.lock().expect("log").push(line.to_string());
        }
    });
    let restarted = PeerDaemon::start(again).await.expect("A starts again");
    eventually("A announces again", || {
        side_a.table().own.is_some_and(|own| own.seq > own_seq)
    })
    .await;
    let kept = b_list();
    assert_eq!((kept.events, kept.at), (17_310, measured.at));
    assert_eq!(kept.pace.held, 2, "read from the records held here");
    let warned = warned.lock().expect("log").clone();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(
        warned[0].contains(&b.did) && warned[0].contains("event list 56% full"),
        "{warned:?}"
    );
    restarted.shutdown().await;
    router_b.shutdown().await.expect("shutdown B");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_running_daemon_folds_a_neighbours_head_after_that_neighbour_restarts() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let key_a = load_key(key_dir_a.path());
    let key_b = load_key(key_dir_b.path());
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let (id_a, id_b) = (key_a.node_id(), key_b.node_id());
    let (side_a, side_b) = (Side::new(&rows), Side::new(&rows));
    side_b
        .checkout
        .append(berth_event("claim", "dev-integration", "sb", "1.0"));
    let (port_a, port_b) = (free_port(), free_port());
    let addr =
        |id, port| iroh::EndpointAddr::new(id).with_ip_addr(std::net::SocketAddr::V4(local(port)));
    let daemon_a = PeerDaemon::start(config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &b],
        vec![addr(id_b, port_b)],
        local(port_a),
    ))
    .await
    .expect("A starts");
    let daemon_b = PeerDaemon::start(config(
        &b,
        &a.did,
        key_b,
        &side_b,
        &[&a, &b],
        vec![addr(id_a, port_a)],
        local(port_b),
    ))
    .await
    .expect("B starts");
    eventually("A folds B before the restart", || {
        side_a.table().devices.contains_key(&b.did)
    })
    .await;
    let before = side_a.table().devices[&b.did].seq;

    daemon_b.shutdown().await;
    side_b
        .checkout
        .append(berth_event("release", "dev-integration", "sb", "2.0"));
    let restarted_b = PeerDaemon::start(config(
        &b,
        &a.did,
        load_key(key_dir_b.path()),
        &side_b,
        &[&a, &b],
        vec![addr(id_a, port_a)],
        local(port_b),
    ))
    .await
    .expect("B restarts on the same key and port");
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let newer = side_a
                .table()
                .devices
                .get(&b.did)
                .is_some_and(|head| head.seq > before);
            let crossed = side_a
                .checkout
                .events()
                .iter()
                .filter(|(_, event)| via_device(event) == Some(b.did.as_str()))
                .count()
                >= 2;
            if newer && crossed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("A re-joins and folds B's new head within 60 seconds");
    assert!(
        side_a
            .checkout
            .events()
            .iter()
            .filter(|(_, event)| via_device(event) == Some(b.did.as_str()))
            .count()
            >= 2,
        "the post-restart event crossed without restarting A"
    );

    daemon_a.shutdown().await;
    restarted_b.shutdown().await;
}

/// Withhold the tier answers. Hand the test the live reply stream for A's exact fold request.
#[derive(Debug, Clone)]
struct StallingTier {
    reader: iroh::EndpointId,
    request: eprfs_peer::TierRequest,
    pending: tokio::sync::mpsc::Sender<iroh::endpoint::SendStream>,
}

impl ProtocolHandler for StallingTier {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let Ok((send, mut recv)) = connection.accept_bi().await else {
            return Ok(());
        };
        if connection.remote_id() == self.reader {
            let cap = eprfs_peer::MAX_REQUEST_FRAME_BYTES as usize + 4;
            if let Ok(frame) = recv.read_to_end(cap).await {
                let request: Option<eprfs_peer::TierRequest> = frame
                    .get(4..)
                    .and_then(|body| serde_ipld_dagcbor::from_slice(body).ok());
                if request.as_ref() == Some(&self.request) {
                    let _ = self.pending.try_send(send);
                }
            }
        }
        connection.closed().await;
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_device_holds_back_neither_another_devices_fold_nor_our_announce() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let c = device("DeviceC", 3);
    let dirs: Vec<tempfile::TempDir> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let (key_a, key_b, key_c) = (
        load_key(dirs[0].path()),
        load_key(dirs[1].path()),
        load_key(dirs[2].path()),
    );
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        binding(&a, &c),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
        endpoint_row(&a, &c, &key_c),
    ];
    let (id_a, id_b) = (key_a.node_id(), key_b.node_id());
    let side_a = Side::new(&rows);
    let side_b = Side::new(&rows);
    let (port_a, port_b) = (free_port(), free_port());
    let addr =
        |id, port| iroh::EndpointAddr::new(id).with_ip_addr(std::net::SocketAddr::V4(local(port)));

    // C: an admitted device that gossips heads but whose tier never answers.
    let root_c = eprfs_core::BlobCid::compute(b"c's root");
    let (pending, mut listing) = tokio::sync::mpsc::channel(1);
    let stall = StallingTier {
        reader: id_a,
        request: eprfs_peer::TierRequest::List {
            root: root_c.clone(),
            path: eprfs_core::TreePath::root(),
        },
        pending,
    };
    let endpoint_c = eprfs_peer::bind(
        &key_c,
        None,
        vec![eprfs_peer::TIER_ALPN.to_vec(), iroh_gossip::ALPN.to_vec()],
    )
    .await
    .expect("bind C");
    let addr_c = support::loopback(&endpoint_c);
    let gossip_c = iroh_gossip::Gossip::builder().spawn(endpoint_c.clone());
    let router_c = iroh::protocol::Router::builder(endpoint_c.clone())
        .accept(eprfs_peer::TIER_ALPN, stall)
        .accept(iroh_gossip::ALPN, gossip_c.clone())
        .spawn();

    let verify = [&a, &b, &c];
    let daemon_a = PeerDaemon::start(config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &verify,
        vec![addr(id_b, port_b), addr_c.clone()],
        local(port_a),
    ))
    .await
    .expect("A starts");
    let daemon_b = PeerDaemon::start(config(
        &b,
        &a.did,
        key_b,
        &side_b,
        &verify,
        vec![addr(id_a, port_a)],
        local(port_b),
    ))
    .await
    .expect("B starts");

    endpoint_c.address_lookup().expect("open endpoint").add(
        iroh::address_lookup::MemoryLookup::from_endpoint_info([addr(id_a, port_a)]),
    );
    let (sender_c, _receiver_c) = gossip_c
        .subscribe(eprfs_peer::topic_for(&a.did), vec![id_a])
        .await
        .expect("C joins")
        .split();
    let signer_c = c.signer();
    let c_did = c.did.clone();
    let c_heads = tokio::spawn(async move {
        for seq in 1..200u64 {
            let head = eprfs_peer::ChannelHead::sign(
                c.did.clone(),
                root_c.clone(),
                seq,
                seq,
                Default::default(),
                &signer_c,
            )
            .expect("signs");
            let _ = sender_c
                .broadcast(head.to_wire().expect("wire").into())
                .await;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    });
    let stalled = tokio::time::timeout(WITHIN, listing.recv())
        .await
        .expect("A asks for C's root")
        .expect("C holds A's unanswered list request");
    c_heads.abort();

    let claim = side_b
        .checkout
        .append(berth_event("claim", "dev-integration", "sb", "1.0"));
    let claim_cid = claim.to_string();
    // B's own log identifies the first signed head carrying its claim. A's folded event can
    // precede its persisted head; B must see A acknowledge at least that specific sequence.
    let acknowledged = eventually("A folds B's claim and B sees A's acknowledgement", || {
        let at_b = side_b.table();
        let Some(sent) = at_b
            .own_log
            .iter()
            .find(|head| head.last.as_deref() == Some(claim_cid.as_str()))
        else {
            return false;
        };
        side_a
            .table()
            .devices
            .get(&b.did)
            .is_some_and(|head| head.root == sent.root && head.seq >= sent.seq)
            && at_b
                .devices
                .get(&a.did)
                .and_then(|head| head.folded.get(&b.did))
                .is_some_and(|acked| *acked >= sent.seq)
            && eprfs_peer::folded_from(&side_a.checkout.store(), &b.did)
                .expect("A's folded event CIDs")
                .contains(&claim)
    });
    // A closes the client connection when its fold finishes, even at its deadline. The same
    // unanswered stream must outlive the acknowledgement; a later attempt cannot stand in.
    tokio::select! {
        biased;
        _ = stalled.stopped() => panic!("A stopped waiting for C before acknowledging B's claim"),
        () = acknowledged => {}
    }
    assert!(
        !side_a.table().devices.contains_key(&c_did),
        "C's stalled fold was never recorded as folded"
    );

    drop(stalled);
    router_c.shutdown().await.expect("shutdown C");
    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

/// A reader of the head table and the log takes a channel for complete when no newer head is
/// recorded. So a head is recorded before its fold can append a row: when it cannot be recorded,
/// no fold starts.
#[tokio::test(flavor = "multi_thread")]
async fn a_head_that_cannot_be_recorded_starts_no_fold() {
    let a = device("DeviceA", 1);
    let c = device("DeviceC", 3);
    let dirs: Vec<tempfile::TempDir> = (0..2).map(|_| tempfile::tempdir().unwrap()).collect();
    let (key_a, key_c) = (load_key(dirs[0].path()), load_key(dirs[1].path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &c),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &c, &key_c),
    ];
    let id_a = key_a.node_id();
    let side_a = Side::new(&rows);
    let port_a = free_port();
    let state_dir = side_a.state.path().join("state");

    let endpoint_c = eprfs_peer::bind(&key_c, None, vec![iroh_gossip::ALPN.to_vec()])
        .await
        .expect("bind C");
    let addr_c = support::loopback(&endpoint_c);
    let gossip_c = iroh_gossip::Gossip::builder().spawn(endpoint_c.clone());
    let router_c = iroh::protocol::Router::builder(endpoint_c.clone())
        .accept(iroh_gossip::ALPN, gossip_c.clone())
        .spawn();

    // Judging C's head is the last step before the daemon records it, so the state directory
    // becomes a file there: every earlier write has succeeded and the next one cannot.
    let armed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let verify = verifier(&[&a, &c]);
    let mut config_a = config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &c],
        vec![addr_c],
        local(port_a),
    );
    config_a.state_dir.clone_from(&state_dir);
    config_a.verifier = {
        let (armed, c_did, state_dir) = (armed.clone(), c.did.clone(), state_dir.clone());
        Arc::new(move |did: &str, message: &[u8], signature: &[u8]| {
            if did == c_did && armed.swap(false, std::sync::atomic::Ordering::SeqCst) {
                std::fs::remove_dir_all(&state_dir).expect("remove the state directory");
                std::fs::write(&state_dir, b"not a directory").expect("block the state directory");
            }
            verify.verify(did, message, signature)
        })
    };
    let mut daemon_a = PeerDaemon::start(config_a).await.expect("A starts");
    armed.store(true, std::sync::atomic::Ordering::SeqCst);

    endpoint_c.address_lookup().expect("open endpoint").add(
        iroh::address_lookup::MemoryLookup::from_endpoint_info([
            iroh::EndpointAddr::new(id_a).with_ip_addr(std::net::SocketAddr::V4(local(port_a)))
        ]),
    );
    let (sender_c, _receiver_c) = gossip_c
        .subscribe(eprfs_peer::topic_for(&a.did), vec![id_a])
        .await
        .expect("C joins")
        .split();
    let signer_c = c.signer();
    let c_did = c.did.clone();
    let c_heads = tokio::spawn(async move {
        for seq in 1..200u64 {
            let head = eprfs_peer::ChannelHead::sign(
                c_did.clone(),
                eprfs_core::BlobCid::compute(b"c's root"),
                seq,
                seq,
                Default::default(),
                &signer_c,
            )
            .expect("signs");
            let _ = sender_c
                .broadcast(head.to_wire().expect("wire").into())
                .await;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    });

    let ended = tokio::time::timeout(WITHIN, daemon_a.wait())
        .await
        .expect("A stops when it cannot record a head");
    c_heads.abort();
    let error = ended.expect_err("the head was not recorded").to_string();
    assert!(
        error.contains("the head table cannot be persisted"),
        "{error}"
    );
    assert_eq!(
        daemon_a.fold_stats().tasks,
        0,
        "a fold started for a head the table does not name"
    );
    router_c.shutdown().await.expect("shutdown C");
}

/// Put `bytes` in `side`'s custody, in `payload`, as the output of the method named `method`
/// (its descriptor record held too), and return (output CID, manifest CID).
async fn put_artifact(
    side: &Side,
    payload: &dyn eprfs_core::EprfsStorage,
    method: &str,
    bytes: &[u8],
) -> (eprfs_core::BlobCid, eprfs_core::BlobCid) {
    put_artifact_with_method(side, payload, method, bytes, true).await
}

/// Put an artifact while optionally withholding its method descriptor from the payload store.
async fn put_artifact_with_method(
    side: &Side,
    payload: &dyn eprfs_core::EprfsStorage,
    method: &str,
    bytes: &[u8],
    store_method: bool,
) -> (eprfs_core::BlobCid, eprfs_core::BlobCid) {
    let descriptor = eprfs_core::MethodDescriptor {
        name: method.to_string(),
        tools: Default::default(),
        flags: Vec::new(),
        params: None,
        exec: None,
        step: None,
        embedder: None,
        view: Vec::new(),
        non_path_inputs: Default::default(),
        deterministic: true,
    };
    let method_cid = descriptor.cid().expect("method cid");
    if store_method {
        payload
            .put_blob_verified(
                &method_cid,
                serde_ipld_dagcbor::to_vec(&descriptor)
                    .expect("descriptor")
                    .into(),
            )
            .await
            .expect("method record");
    }
    let record = eprfs_core::DerivationRecord {
        key: eprfs_core::DerivationKey {
            method: method_cid,
            input: eprfs_core::KeyInput::Raw(eprfs_core::BlobCid::compute_raw(method.as_bytes())),
        },
        output: eprfs_core::BlobCid::compute_bytes(bytes),
        computed_by: "did:key:zDeviceB".into(),
        basis: eprfs_core::DerivationBasis::Computed,
        deterministic: true,
        witness: eprfs_core::Witness::Signature {
            sig: "fixture-signature".into(),
        },
    };
    let context = eprfs_peer::LocalBlobContext {
        custodian: elohim_epr_rea::AgentRef("did:key:zDeviceB".into()),
        in_scope_of: elohim_epr_rea::atom_cid(&"artifact-scope").expect("scope"),
        occurred_at: "2026-11-07T12:00:00Z".into(),
        crossing: None,
    };
    let put = eprfs_peer::put_local_blob(
        payload,
        &mut side.checkout.store(),
        record,
        bytes::Bytes::copy_from_slice(bytes),
        &context,
    )
    .await
    .expect("put");
    (put.manifest.record.output, put.manifest_cid)
}

async fn assert_index_reads_stay(daemon: &PeerDaemon, expected: u64) {
    let until = daemon.ticks() + 4;
    eventually("four artifact-index ticks pass", || daemon.ticks() >= until).await;
    assert_eq!(daemon.artifact_index_flow_reads(), expected);
}

#[tokio::test(flavor = "multi_thread")]
async fn persistent_artifact_index_read_errors_retry_once_per_backoff_window() {
    let b = device("DeviceB", 2);
    let key_dir = tempfile::tempdir().expect("key dir");
    let key = load_key(key_dir.path());
    let rows = vec![genesis(&b), endpoint_row(&b, &b, &key)];
    let side = Side::new(&rows);
    let payload_dir = tempfile::tempdir().expect("payload dir");
    let payload =
        eprfs_peer::open_payload_store(&payload_dir.path().join("payload")).expect("payload store");
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_daemon = clock.clone();
    let mut cfg = config(
        &b,
        &b.did,
        key,
        &side,
        &[&b],
        Vec::new(),
        local(free_port()),
    );
    cfg.payload_store = Some(payload);
    let daemon = PeerDaemon::start_with_clock(
        cfg,
        Arc::new(move || *clock_for_daemon.lock().expect("clock")),
    )
    .await
    .expect("daemon starts");

    eventually("the initial artifact index reads the flow log", || {
        daemon.artifact_index_flow_reads() == 1
    })
    .await;
    daemon.fail_artifact_index_flow_reads();
    side.checkout
        .append(berth_event("claim", "cargo", "sa", "1.0"));
    eventually("the changed log read fails", || {
        daemon.artifact_index_flow_reads() == 2
    })
    .await;
    assert_index_reads_stay(&daemon, 2).await;

    side.checkout
        .append(berth_event("claim", "appended-during-backoff", "sa", "1.0"));
    assert_index_reads_stay(&daemon, 2).await;

    *clock.lock().expect("clock") = start + INDEX_RETRY_FIRST + Duration::from_secs(1);
    eventually("the first backoff window permits one retry", || {
        daemon.artifact_index_flow_reads() == 3
    })
    .await;
    assert_eq!(daemon.artifact_index_flow_reads(), 3);
    assert_index_reads_stay(&daemon, 3).await;

    side.checkout
        .append(berth_event("claim", "still-appending", "sa", "1.0"));
    assert_index_reads_stay(&daemon, 3).await;

    daemon.resume_artifact_index_flow_reads();
    *clock.lock().expect("clock") = start + 2 * INDEX_RETRY_FIRST + Duration::from_secs(2);
    eventually(
        "the cleared error is read after the second backoff expires",
        || daemon.artifact_index_flow_reads() == 4,
    )
    .await;
    assert_eq!(daemon.artifact_index_flow_reads(), 4);
    assert_index_reads_stay(&daemon, 4).await;

    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_slow_read_failure_backs_off_from_when_the_failure_finished() {
    let b = device("DeviceB", 2);
    let key_dir = tempfile::tempdir().expect("key dir");
    let key = load_key(key_dir.path());
    let rows = vec![genesis(&b), endpoint_row(&b, &b, &key)];
    let side = Side::new(&rows);
    let payload_dir = tempfile::tempdir().expect("payload dir");
    let payload =
        eprfs_peer::open_payload_store(&payload_dir.path().join("payload")).expect("payload store");
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_daemon = clock.clone();
    let mut cfg = config(
        &b,
        &b.did,
        key,
        &side,
        &[&b],
        Vec::new(),
        local(free_port()),
    );
    cfg.payload_store = Some(payload);
    let daemon = PeerDaemon::start_with_clock(
        cfg,
        Arc::new(move || *clock_for_daemon.lock().expect("clock")),
    )
    .await
    .expect("daemon starts");

    eventually("the initial artifact index reads the flow log", || {
        daemon.artifact_index_flow_reads() == 1
    })
    .await;

    // The first failing read takes longer than the whole backoff on the daemon's clock.
    let slow = INDEX_RETRY_FIRST + Duration::from_secs(5);
    let failure_done = start + slow;
    let once = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let clock_for_hook = clock.clone();
    daemon.on_failed_artifact_index_flow_read(move || {
        if !once.swap(true, std::sync::atomic::Ordering::SeqCst) {
            *clock_for_hook.lock().expect("clock") = failure_done;
        }
    });
    daemon.fail_artifact_index_flow_reads();
    side.checkout
        .append(berth_event("claim", "cargo", "sa", "1.0"));
    eventually("the changed log read fails slowly", || {
        daemon.artifact_index_flow_reads() == 2
    })
    .await;
    assert_eq!(*clock.lock().expect("clock"), failure_done);

    // Measured from the read's start, the retry would already be due; from its completion it
    // is not, so no read follows until a full backoff has passed after the failure.
    assert_index_reads_stay(&daemon, 2).await;
    side.checkout.append(berth_event(
        "claim",
        "appended-after-slow-failure",
        "sa",
        "1.0",
    ));
    assert_index_reads_stay(&daemon, 2).await;

    *clock.lock().expect("clock") = failure_done + INDEX_RETRY_FIRST + Duration::from_secs(1);
    eventually("one retry follows a full backoff after the failure", || {
        daemon.artifact_index_flow_reads() == 3
    })
    .await;
    assert_index_reads_stay(&daemon, 3).await;

    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn daemon_reindex_reads_flow_only_for_change_or_due_manifest_retry() {
    let b = device("DeviceB", 2);
    let key_dir = tempfile::tempdir().expect("key dir");
    let key = load_key(key_dir.path());
    let rows = vec![genesis(&b), endpoint_row(&b, &b, &key)];
    let side = Side::new(&rows);
    let payload_dir = tempfile::tempdir().expect("payload dir");
    let payload =
        eprfs_peer::open_payload_store(&payload_dir.path().join("payload")).expect("payload store");
    let start = Instant::now();
    let clock = Arc::new(Mutex::new(start));
    let clock_for_daemon = clock.clone();
    let logs = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured_logs = logs.clone();
    let mut cfg = config(
        &b,
        &b.did,
        key,
        &side,
        &[&b],
        Vec::new(),
        local(free_port()),
    );
    cfg.payload_store = Some(payload.clone());
    cfg.log = Arc::new(move |line| {
        captured_logs.lock().expect("logs").push(line.to_string());
    });
    let daemon = PeerDaemon::start_with_clock(
        cfg,
        Arc::new(move || *clock_for_daemon.lock().expect("clock")),
    )
    .await
    .expect("daemon starts");

    eventually("the initial artifact index reads the flow log", || {
        daemon.artifact_index_flow_reads() == 1
    })
    .await;
    assert_index_reads_stay(&daemon, 1).await;

    // More than the first retry interval is still quiet when no manifest is waiting.
    *clock.lock().expect("clock") = start + INDEX_RETRY_FIRST + Duration::from_secs(1);
    assert_index_reads_stay(&daemon, 1).await;

    // A custody append is read once. With its method descriptor withheld, that rebuild leaves
    // MethodUnknown pending at the first retry deadline.
    put_artifact_with_method(
        &side,
        payload.as_ref(),
        "method-arrives-later",
        b"output awaiting its method",
        false,
    )
    .await;
    eventually("the custody append is indexed", || {
        daemon.artifact_index_flow_reads() == 2
    })
    .await;
    assert_index_reads_stay(&daemon, 2).await;
    assert!(logs
        .lock()
        .expect("logs")
        .iter()
        .any(|line| line.contains("its method record is not held here")));

    // The first due retry reads exactly once and schedules the doubled wait.
    *clock.lock().expect("clock") = start + 2 * INDEX_RETRY_FIRST + Duration::from_secs(1);
    eventually("the first manifest retry reads the flow log", || {
        daemon.artifact_index_flow_reads() == 3
    })
    .await;
    assert_index_reads_stay(&daemon, 3).await;

    // One second before the doubled retry, the unchanged log remains unread.
    *clock.lock().expect("clock") = start + 4 * INDEX_RETRY_FIRST;
    assert_index_reads_stay(&daemon, 3).await;

    // An append overrides the pending retry wait and is read on the next tick, once.
    side.checkout
        .append(berth_event("claim", "cargo", "sa", "1.0"));
    eventually("the changed flow log is read immediately", || {
        daemon.artifact_index_flow_reads() == 4
    })
    .await;
    assert_index_reads_stay(&daemon, 4).await;

    daemon.shutdown().await;
}

/// Amended by the artifact mount (artifact-store design F0.2): a started daemon serves its
/// channel roots plus the artifact roots its grant serves, and nothing else — not a flow event, not
/// an unrelated CID, not an artifact of an ungranted method, and never an artifact as a tree.
#[tokio::test(flavor = "multi_thread")]
async fn a_started_daemon_serves_its_channel_roots_and_granted_artifact_roots_only() {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let (key_dir_a, key_dir_b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (key_a, key_b) = (load_key(key_dir_a.path()), load_key(key_dir_b.path()));
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let side_b = Side::new(&rows);
    side_b
        .checkout
        .append(berth_event("claim", "cargo", "sb", "1.0"));
    // In B's own flow store, never in what B serves.
    let refused = side_b
        .checkout
        .append(berth_event("refuse", "cargo", "sb", "2.0"));
    let payload_dir = tempfile::tempdir().expect("payload");
    let payload =
        eprfs_peer::open_payload_store(&payload_dir.path().join("payload")).expect("payload store");
    let mut serving = policy();
    serving["berth"]["artifacts"] = serde_json::json!({"serves": {"mesh-build": ["steward"]}});
    let mut config_b = config(
        &b,
        &a.did,
        key_b,
        &side_b,
        &[&a, &b],
        Vec::new(),
        local(free_port()),
    );
    let port_b = config_b.listen.expect("listen").port();
    config_b.rules =
        Rules::from_policy(&serving, &eprfs_peer::ShapeRegistry::none()).expect("serving policy");
    config_b.payload_store = Some(payload.clone());
    let daemon_b = PeerDaemon::start(config_b).await.expect("B starts");
    eventually("B announces", || side_b.table().own.is_some()).await;
    let root_b = side_b.table().own.expect("own head").root;
    // The head table names the one flow store this device's channel is projected from, and each
    // own head the event it counted up to (here B's second, the local `refuse`), so a reader of
    // the lease view reads that store and can tell when it is no longer the store counted.
    let table_b = side_b.table();
    let place = table_b.store.expect("the channel store is recorded");
    let checkout = side_b
        .checkout
        .dir
        .path()
        .canonicalize()
        .expect("canonical");
    assert_eq!(place.root, checkout);
    assert_eq!(place.log, checkout.join(".eprfs/status/flows.jsonl"));
    let logged = table_b.own_log.last().expect("an own announce");
    assert_eq!(logged.events, 2);
    assert_eq!(logged.last, Some(refused.to_string()));
    // Custody puts while B serves, as a daemon-up put lands: in its payload store and flow store.
    let (granted, granted_manifest) =
        put_artifact(&side_b, payload.as_ref(), "mesh-build", b"a granted build").await;
    let (ungranted, _) = put_artifact(
        &side_b,
        payload.as_ref(),
        "not-shared",
        b"an ungranted build",
    )
    .await;

    let client = eprfs_peer::bind(&key_a, None, vec![])
        .await
        .expect("bind A");
    let to_b = iroh::EndpointAddr::new(daemon_b.node_id())
        .with_ip_addr(std::net::SocketAddr::V4(local(port_b)));
    let limits = eprfs_core::TreeLimits::default();
    let ask = |req| {
        let client = client.clone();
        let to_b = to_b.clone();
        async move {
            tokio::time::timeout(WITHIN, eprfs_peer::tier_call(&client, to_b, req, &limits))
                .await
                .expect("answers in time")
                .expect("answers")
        }
    };
    let listed = ask(eprfs_peer::TierRequest::List {
        root: root_b.clone(),
        path: eprfs_core::TreePath::from_slash_bytes(b"channel/events").expect("path"),
    })
    .await;
    assert!(
        matches!(listed, eprfs_peer::TierAnswer::List(ref l) if l.entries.len() == 1),
        "{listed:?}"
    );
    for root in [
        eprfs_core::BlobCid::parse(&refused.to_string()).expect("cid"),
        eprfs_core::BlobCid::compute(b"anything else this device holds"),
        granted_manifest.clone(),
    ] {
        let answer = ask(eprfs_peer::TierRequest::List {
            root,
            path: eprfs_core::TreePath::root(),
        })
        .await;
        assert!(
            matches!(answer, eprfs_peer::TierAnswer::Unanswered { .. }),
            "{answer:?}"
        );
    }
    // A granted artifact's root passes the root gate, but the tree endpoint reads the channel
    // store alone: it never lists or reads an artifact.
    let as_tree = ask(eprfs_peer::TierRequest::List {
        root: granted.clone(),
        path: eprfs_core::TreePath::root(),
    })
    .await;
    assert!(
        matches!(
            as_tree,
            eprfs_peer::TierAnswer::Unanswered { .. } | eprfs_peer::TierAnswer::Failed { .. }
        ),
        "{as_tree:?}"
    );
    // The granted artifact's root is served, once the mount has indexed it on a tick.
    let mut served = None;
    for _ in 0..100 {
        let answer = ask(eprfs_peer::TierRequest::Manifest {
            artifact: granted.clone(),
        })
        .await;
        if matches!(answer, eprfs_peer::TierAnswer::Blob { .. }) {
            served = Some(answer);
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        matches!(served, Some(eprfs_peer::TierAnswer::Blob { ref cid, .. }) if *cid == granted_manifest),
        "{served:?}"
    );
    // Nothing else is an artifact root: an ungranted method, a flow event, an unrelated CID, the
    // manifest itself, the channel root.
    for artifact in [
        ungranted,
        eprfs_core::BlobCid::parse(&refused.to_string()).expect("cid"),
        eprfs_core::BlobCid::compute(b"anything else this device holds"),
        granted_manifest,
        root_b.clone(),
    ] {
        let answer = ask(eprfs_peer::TierRequest::Manifest { artifact }).await;
        assert!(
            matches!(answer, eprfs_peer::TierAnswer::Unanswered { .. }),
            "{answer:?}"
        );
    }

    client.close().await;
    daemon_b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_projection_failure_is_recorded_where_status_reads_it() {
    let a = device("DeviceA", 1);
    let key_dir = tempfile::tempdir().unwrap();
    let key_a = load_key(key_dir.path());
    let rows = vec![genesis(&a), endpoint_row(&a, &a, &key_a)];
    let side = Side::new(&rows);
    side.checkout
        .append(berth_event("claim", "cargo", "sa", "1.0"));
    let log = side.checkout.store().log_path().to_path_buf();
    let daemon = PeerDaemon::start(config(
        &a,
        &a.did,
        key_a,
        &side,
        &[&a],
        Vec::new(),
        local(free_port()),
    ))
    .await
    .expect("A starts");
    eventually("A announces", || side.table().own.is_some()).await;

    // A tampered line makes the flow store unreadable: the projection fails and says so.
    let text = std::fs::read_to_string(&log).expect("log");
    std::fs::write(&log, text.replace("cargo", "cargx")).expect("tamper");
    eventually("the failure is recorded", || {
        side.table().channel.last_projection_error.is_some()
    })
    .await;
    assert!(side.table().channel.projection_failures >= 1);

    daemon.shutdown().await;
}

#[test]
fn a_failing_projection_is_retried_with_backoff_until_the_store_changes() {
    use eprfs_peer::{ProjectionRetry, PROJECTION_RETRY_FIRST, PROJECTION_RETRY_MAX};
    use std::time::{Duration, Instant};

    let start = Instant::now();
    let mut retry = ProjectionRetry::default();
    // Nothing has failed: every state of the store is projected at once.
    assert!(retry.due(&1u8, start));
    // The first failure of a state is counted once; the same state waits, doubling, to the cap.
    assert!(
        retry.failed(1u8, start),
        "the first failure of a state is new"
    );
    let mut at = start;
    let mut delay = PROJECTION_RETRY_FIRST;
    let mut waits = Vec::new();
    for _ in 0..8 {
        assert!(!retry.due(&1u8, at + delay - Duration::from_millis(1)));
        assert!(retry.due(&1u8, at + delay));
        at += delay;
        waits.push(delay);
        assert!(!retry.failed(1u8, at), "the same state is counted once");
        delay = (delay * 2).min(PROJECTION_RETRY_MAX);
    }
    assert_eq!(waits.first(), Some(&PROJECTION_RETRY_FIRST));
    assert_eq!(waits.last(), Some(&PROJECTION_RETRY_MAX), "{waits:?}");
    // At the 250 ms tick, a minute of one failing state re-parses the store a handful of times,
    // not 240.
    let tries = waits
        .iter()
        .scan(Duration::ZERO, |sum, wait| {
            *sum += *wait;
            Some(*sum)
        })
        .take_while(|sum| *sum <= Duration::from_secs(60))
        .count();
    assert!(tries <= 6, "{tries} retries within a minute");
    // A change to the store resets the wait: the new state is projected on the next tick.
    assert!(retry.due(&2u8, at));
    assert!(retry.failed(2u8, at), "a new state's failure is new");
    assert!(!retry.due(&2u8, at + PROJECTION_RETRY_FIRST - Duration::from_millis(1)));
    // A success forgets the failure.
    retry.succeeded();
    assert!(retry.due(&2u8, at));
}

/// A real channel tier whose answers wait until the test opens a gate: a fold stalled mid-fetch.
#[derive(Debug, Clone)]
struct GatedTier {
    inner: eprfs_peer::TierProtocol,
    open: Arc<tokio::sync::Semaphore>,
    accepted: Arc<std::sync::atomic::AtomicUsize>,
}

impl iroh::protocol::ProtocolHandler for GatedTier {
    async fn accept(
        &self,
        connection: iroh::endpoint::Connection,
    ) -> Result<(), iroh::protocol::AcceptError> {
        self.accepted
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // The gate is opened once, for good: the permit is never returned.
        if let Ok(permit) = self.open.acquire().await {
            permit.forget();
            self.open.add_permits(1);
        }
        self.inner.accept(connection).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_contest_during_a_stalled_fold_appends_nothing_and_records_no_head() {
    let a = device("DeviceA", 1);
    let c = device("DeviceC", 3);
    let dirs: Vec<tempfile::TempDir> = (0..2).map(|_| tempfile::tempdir().unwrap()).collect();
    let (key_a, key_c) = (load_key(dirs[0].path()), load_key(dirs[1].path()));
    let bound_c = binding(&a, &c);
    let rows = vec![
        genesis(&a),
        bound_c.clone(),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &c, &key_c),
    ];
    let id_a = key_a.node_id();
    let side_a = Side::new(&rows);

    // C: a real device with a claim in its channel tree, whose tier answers only once the gate
    // opens.
    let c_checkout = Checkout::new();
    c_checkout.append(berth_event("claim", "alpha-fleet", "sc", "1.0"));
    let allow = CrossingAllowList::from_policy(&policy(), &eprfs_peer::ShapeRegistry::none())
        .expect("policy");
    let tree = eprfs_peer::project_channel(&c_checkout.store(), &allow).expect("projects");
    let store = Arc::new(eprfs_peer::ChannelStore::default());
    store.install(&tree);
    let c_admission = Arc::new(std::sync::RwLock::new(eprfs_peer::Admission::from_roster(
        &rows,
        &a.did,
        &*verifier(&[&a, &c]),
    )));
    let gated = GatedTier {
        inner: eprfs_peer::TierProtocol::new(
            eprfs_peer::channel_tier_id(),
            store,
            c_admission,
            eprfs_peer::TierLimits::default(),
        )
        .expect("tier"),
        open: Arc::new(tokio::sync::Semaphore::new(0)),
        accepted: Arc::default(),
    };
    let endpoint_c = eprfs_peer::bind(
        &key_c,
        None,
        vec![eprfs_peer::TIER_ALPN.to_vec(), iroh_gossip::ALPN.to_vec()],
    )
    .await
    .expect("bind C");
    let addr_c = support::loopback(&endpoint_c);
    let gossip_c = iroh_gossip::Gossip::builder().spawn(endpoint_c.clone());
    let router_c = iroh::protocol::Router::builder(endpoint_c.clone())
        .accept(eprfs_peer::TIER_ALPN, gated.clone())
        .accept(iroh_gossip::ALPN, gossip_c.clone())
        .spawn();

    let port_a = free_port();
    let daemon_a = PeerDaemon::start(config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &c],
        vec![addr_c],
        local(port_a),
    ))
    .await
    .expect("A starts");
    endpoint_c.address_lookup().expect("open endpoint").add(
        iroh::address_lookup::MemoryLookup::from_endpoint_info([
            iroh::EndpointAddr::new(id_a).with_ip_addr(std::net::SocketAddr::V4(local(port_a)))
        ]),
    );
    let (sender_c, _receiver_c) = gossip_c
        .subscribe(eprfs_peer::topic_for(&a.did), vec![id_a])
        .await
        .expect("C joins")
        .split();
    let signer_c = c.signer();
    let c_did = c.did.clone();
    let root_c = tree.root().clone();
    let c_heads = tokio::spawn(async move {
        for seq in 1..200u64 {
            let head = eprfs_peer::ChannelHead::sign(
                c_did.clone(),
                root_c.clone(),
                seq,
                seq,
                Default::default(),
                &signer_c,
            )
            .expect("signs");
            let _ = sender_c
                .broadcast(head.to_wire().expect("wire").into())
                .await;
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    });
    let accepted = gated.accepted.clone();
    eventually("A's fold of C is in flight", || {
        accepted.load(std::sync::atomic::Ordering::SeqCst) > 0
    })
    .await;

    // The Contest lands in A's own checkout while the fold waits; then C's tier answers.
    SidecarRoster::open(side_a.checkout.dir.path(), HANDLE)
        .expect("roster")
        .append(contest(&a, &bound_c))
        .expect("contest");
    let node_c = hex(key_c.node_id());
    eventually(
        "A drops C's heads as unadmitted, or refuses C's connection",
        || {
            let table = side_a.table();
            table.dropped.unadmitted > 0
                || table
                    .channel
                    .refused_connections
                    .get(&node_c)
                    .copied()
                    .unwrap_or(0)
                    > 0
        },
    )
    .await;
    gated.open.add_permits(1);
    tokio::time::sleep(Duration::from_secs(3)).await;

    assert!(
        !side_a
            .checkout
            .events()
            .iter()
            .any(|(_, e)| via_device(e) == Some(c.did.as_str())),
        "nothing of C is appended after its Contest"
    );
    assert!(
        !side_a.table().devices.contains_key(&c.did),
        "the head table records no head of a contested device"
    );

    c_heads.abort();
    router_c.shutdown().await.expect("shutdown C");
    daemon_a.shutdown().await;
}

/// A node id as the head table keys refused connections: its 32 bytes in lowercase hex.
fn hex(node: iroh::EndpointId) -> String {
    node.as_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether a connection the daemon refuses ended as a refusal, and how.
///
/// The daemon closes it with `NOT_ADMITTED`. The client can still see a stateless reset in its
/// place: the daemon forgets a closed connection after three probe timeouts (about 80 ms on
/// loopback) and answers any later packet for it with a reset, and `closed()` reports the last
/// terminal error it was given, so a reset that follows the close replaces it. Both mean the
/// daemon ended the connection; nothing in the product reads the code, and the refusal is proved
/// on the daemon's side by its count. Any other application code, a timeout of the connection or
/// of this wait is not a refusal. A reset prints whether a close frame arrived first, which tells
/// the two orders apart when it is next seen.
async fn refused(connection: &iroh::endpoint::Connection) -> Result<&'static str, String> {
    match tokio::time::timeout(WITHIN, connection.closed()).await {
        Ok(iroh::endpoint::ConnectionError::ApplicationClosed(close))
            if close.error_code.into_inner() == u64::from(eprfs_peer::NOT_ADMITTED) =>
        {
            Ok("not admitted")
        }
        Ok(iroh::endpoint::ConnectionError::Reset) => {
            let stats = connection.stats();
            eprintln!(
                "refused: the connection ended with a reset; close frames received {}, datagrams \
                 received {}",
                stats.frame_rx.connection_close, stats.udp_rx.datagrams
            );
            Ok("reset")
        }
        Ok(other) => Err(format!("the connection closed with {other:?}")),
        Err(_) => Err(format!("still open after {WITHIN:?}")),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_contested_device_is_disconnected_refused_like_a_stranger_and_counted() {
    let a = device("DeviceA", 1);
    let c = device("DeviceC", 3);
    let dirs: Vec<tempfile::TempDir> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let (key_a, key_c, key_d) = (
        load_key(dirs[0].path()),
        load_key(dirs[1].path()),
        load_key(dirs[2].path()),
    );
    let bound = binding(&a, &c);
    let rows = vec![
        genesis(&a),
        bound.clone(),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &c, &key_c),
    ];
    let side_a = Side::new(&rows);
    let port_a = free_port();
    let daemon_a = PeerDaemon::start(config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &c],
        vec![],
        local(port_a),
    ))
    .await
    .expect("A starts");
    let addr_a = iroh::EndpointAddr::new(daemon_a.node_id())
        .with_ip_addr(std::net::SocketAddr::V4(local(port_a)));
    let alpns = vec![eprfs_peer::TIER_ALPN.to_vec(), iroh_gossip::ALPN.to_vec()];
    let endpoint_c = eprfs_peer::bind(&key_c, None, alpns.clone())
        .await
        .expect("C binds");
    let endpoint_d = eprfs_peer::bind(&key_d, None, alpns)
        .await
        .expect("D binds");
    let tree = eprfs_core::TreeLimits::default();
    let question = eprfs_peer::TierRequest::Read {
        root: eprfs_core::BlobCid::compute(b"no such root"),
        path: eprfs_core::TreePath::from_slash_bytes(b"channel").expect("path"),
    };

    // C, admitted, holds an open tier connection that A has answered on.
    let open = endpoint_c
        .connect(addr_a.clone(), eprfs_peer::TIER_ALPN)
        .await
        .expect("C connects");
    eprfs_peer::tier_request(&open, &question, &tree)
        .await
        .expect("A answers an admitted device");

    // A contests C in its own checkout: with no restart, A closes C's open connection.
    SidecarRoster::open(side_a.checkout.dir.path(), HANDLE)
        .expect("roster")
        .append(contest(&a, &bound))
        .expect("contest");
    let ended = refused(&open).await;
    assert!(
        ended.is_ok(),
        "the contested device's open connection is ended by the daemon: {ended:?}"
    );

    // New connections from C are refused exactly as a stranger's (D's): the gossip ALPN closes
    // them with the same code, and the tier gives the same uniform refusal.
    for (who, endpoint) in [("C", &endpoint_c), ("stranger D", &endpoint_d)] {
        let gossip = endpoint
            .connect(addr_a.clone(), iroh_gossip::ALPN)
            .await
            .expect("the handshake completes");
        let ended = refused(&gossip).await;
        assert!(
            ended.is_ok(),
            "{who}'s gossip connection is refused: {ended:?}"
        );
    }
    let ask = |endpoint: iroh::Endpoint| {
        let (addr, question) = (addr_a.clone(), question.clone());
        async move {
            eprfs_peer::tier_call(&endpoint, addr, question, &tree)
                .await
                .expect("an answer")
        }
    };
    let from_c = ask(endpoint_c.clone()).await;
    let from_d = ask(endpoint_d.clone()).await;
    assert!(
        matches!(from_c, eprfs_peer::TierAnswer::Unanswered { .. }),
        "{from_c:?}"
    );
    assert_eq!(from_c, from_d, "C gets a stranger's refusal");

    // A counts the refused connections per node id, in the head table `epr peer status` reads.
    // C is a device the roster names (contested): counted one by one. D is a stranger: counted in
    // the strangers total. Written at most once per re-announce interval, so allow for one.
    tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            let counters = side_a.table().channel;
            if counters
                .refused_connections
                .get(&hex(key_c.node_id()))
                .copied()
                .unwrap_or(0)
                >= 3
                && counters.refused_strangers >= 2
                && !counters
                    .refused_connections
                    .contains_key(&hex(key_d.node_id()))
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("A records C's refused connections and D's as a stranger's within 45 s");

    daemon_a.shutdown().await;
    endpoint_c.close().await;
    endpoint_d.close().await;
}

/// Two daemons A and B, each with its own policy file: B's admits `gate-verdict@1`, A's does not
/// until a test edits it. The returned state keeps every temporary directory alive.
struct Skewed {
    a: Device,
    b: Device,
    side_a: Side,
    side_b: Side,
    policy_a: tempfile::NamedTempFile,
    cfg_a: Option<PeerConfig>,
    cfg_b: Option<PeerConfig>,
    keys: (tempfile::TempDir, tempfile::TempDir),
    port_a: u16,
    peer_b: iroh::EndpointAddr,
}

fn broad_policy() -> serde_json::Value {
    serde_json::json!({
        "berth": {"channel": {"crosses": {
            "dev-berth-events@1": ["claim", "release"],
            "gate-verdict@1": ["verdict"]
        }}}
    })
}

fn narrow_policy() -> serde_json::Value {
    serde_json::json!({
        "berth": {"channel": {"crosses": {
            "dev-berth-events@1": ["claim", "release"]
        }}}
    })
}

fn skewed() -> Skewed {
    let a = device("DeviceA", 1);
    let b = device("DeviceB", 2);
    let keys = (
        tempfile::tempdir().expect("A key dir"),
        tempfile::tempdir().expect("B key dir"),
    );
    let (key_a, key_b) = (load_key(keys.0.path()), load_key(keys.1.path()));
    let (id_a, id_b) = (key_a.node_id(), key_b.node_id());
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
    ];
    let (side_a, side_b) = (Side::new(&rows), Side::new(&rows));
    let policy_a = tempfile::NamedTempFile::new().expect("A policy");
    let policy_b = tempfile::NamedTempFile::new().expect("B policy");
    write_atomically(
        policy_a.path(),
        &serde_json::to_vec_pretty(&narrow_policy()).expect("policy JSON"),
    );
    write_atomically(
        policy_b.path(),
        &serde_json::to_vec_pretty(&broad_policy()).expect("policy JSON"),
    );
    let (port_a, port_b) = (free_port(), free_port());
    let addr =
        |id, port| iroh::EndpointAddr::new(id).with_ip_addr(std::net::SocketAddr::V4(local(port)));
    let mut cfg_a = config(
        &a,
        &a.did,
        key_a,
        &side_a,
        &[&a, &b],
        vec![addr(id_b, port_b)],
        local(port_a),
    );
    cfg_a.rules = Rules::from_policy_file(policy_a.path(), &eprfs_peer::ShapeRegistry::none())
        .expect("A rules");
    cfg_a.policy = Some(policy_a.path().to_path_buf());
    let mut cfg_b = config(
        &b,
        &a.did,
        key_b,
        &side_b,
        &[&a, &b],
        vec![addr(id_a, port_a)],
        local(port_b),
    );
    cfg_b.rules = Rules::from_policy_file(policy_b.path(), &eprfs_peer::ShapeRegistry::none())
        .expect("B rules");
    cfg_b.policy = Some(policy_b.path().to_path_buf());
    // B's policy file lives as long as B's daemon: keep it with the side.
    std::mem::forget(policy_b);
    Skewed {
        a,
        b,
        side_a,
        side_b,
        policy_a,
        cfg_a: Some(cfg_a),
        cfg_b: Some(cfg_b),
        keys,
        port_a,
        peer_b: addr(id_b, port_b),
    }
}

fn folded_via(side: &Side, device: &str) -> Vec<cid::Cid> {
    side.checkout
        .events()
        .into_iter()
        .filter(|(_, event)| via_device(event) == Some(device))
        .map(|(cid, _)| cid)
        .collect()
}

/// A's daemon refuses B's gate verdict under its narrow rules and records B's head; that head is
/// folded and its refused leaf is never offered by a diff again. The refused CID sits in A's nack
/// set for B.
async fn refused_under_narrow_rules(s: &mut Skewed) -> (PeerDaemon, PeerDaemon, cid::Cid) {
    let daemon_a = PeerDaemon::start(s.cfg_a.take().expect("A config"))
        .await
        .expect("A starts");
    let daemon_b = PeerDaemon::start(s.cfg_b.take().expect("B config"))
        .await
        .expect("B starts");
    let verdict = s
        .side_b
        .checkout
        .append(event_with("gate-verdict@1", "verdict", Vec::new()));
    let side_a = &s.side_a;
    let b_did = s.b.did.clone();
    eventually("A refuses B's gate verdict", || {
        side_a
            .table()
            .nacks
            .get(&b_did)
            .is_some_and(|nack| nack.refused.contains(&verdict.to_string()))
    })
    .await;
    assert!(folded_via(side_a, &b_did).is_empty());
    (daemon_a, daemon_b, verdict)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_policy_edit_that_admits_a_refused_leaf_relists_once_and_a_comment_edit_does_not() {
    let mut s = skewed();
    let (daemon_a, daemon_b, verdict) = refused_under_narrow_rules(&mut s).await;
    assert_eq!(daemon_a.fold_stats().relists, 0);
    let digest = s.side_a.table().rules.expect("rules").digest;
    eventually("B sees the refusal of its verdict", || {
        s.side_b
            .table()
            .devices
            .get(&s.a.did)
            .is_some_and(|head| head.nack.contains(&verdict.to_string()))
    })
    .await;

    write_atomically(
        s.policy_a.path(),
        &serde_json::to_vec_pretty(&broad_policy()).expect("policy JSON"),
    );
    eventually("A reloads its broadened rules", || {
        s.side_a
            .table()
            .rules
            .is_some_and(|state| state.digest != digest)
    })
    .await;
    // B's next head: a diff from the last folded root would offer only this claim.
    s.side_b
        .checkout
        .append(berth_event("claim", "dev-integration", "sb", "2.0"));
    let b_did = s.b.did.clone();
    eventually("A's full listing appends the once-refused verdict", || {
        s.side_a.checkout.events().iter().any(|(_, event)| {
            via_device(event) == Some(b_did.as_str())
                && event
                    .classified_as
                    .iter()
                    .any(|slot| slot == "measure:gate-verdict@1")
        })
    })
    .await;
    eventually("A's nack set for B no longer holds it", || {
        s.side_a
            .table()
            .nacks
            .get(&b_did)
            .is_none_or(|nack| !nack.refused.contains(&verdict.to_string()))
    })
    .await;
    eventually(
        "B sees the refusal clear without reposting its verdict",
        || {
            s.side_b
                .table()
                .devices
                .get(&s.a.did)
                .is_some_and(|head| !head.nack.contains(&verdict.to_string()))
        },
    )
    .await;
    let relists = daemon_a.fold_stats().relists;
    assert_eq!(
        relists, 1,
        "one full listing per sibling per change of rules"
    );

    // A comment-only edit keeps the digest, so the next fold diffs as before.
    let mut comment = broad_policy();
    comment["_comment"] = serde_json::json!("words only");
    write_atomically(
        s.policy_a.path(),
        &serde_json::to_vec_pretty(&comment).expect("policy JSON"),
    );
    tokio::time::sleep(Duration::from_millis(750)).await;
    let before = folded_via(&s.side_a, &b_did).len();
    s.side_b
        .checkout
        .append(berth_event("release", "dev-integration", "sb", "3.0"));
    eventually("A folds B's release", || {
        folded_via(&s.side_a, &b_did).len() > before
    })
    .await;
    assert_eq!(daemon_a.fold_stats().relists, relists);

    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_under_rules_that_admit_a_refused_leaf_relists_it() {
    let mut s = skewed();
    let (daemon_a, daemon_b, _verdict) = refused_under_narrow_rules(&mut s).await;
    let restart_key = load_key_again(&s);
    daemon_a.shutdown().await;
    write_atomically(
        s.policy_a.path(),
        &serde_json::to_vec_pretty(&broad_policy()).expect("policy JSON"),
    );
    let mut cfg = restart_key;
    cfg.rules = Rules::from_policy_file(s.policy_a.path(), &eprfs_peer::ShapeRegistry::none())
        .expect("A rules");
    let daemon_a = PeerDaemon::start(cfg).await.expect("A restarts");
    s.side_b
        .checkout
        .append(berth_event("claim", "dev-integration", "sb", "2.0"));
    let b_did = s.b.did.clone();
    eventually(
        "A's first fold after the restart lists the whole channel",
        || {
            s.side_a.checkout.events().iter().any(|(_, event)| {
                via_device(event) == Some(b_did.as_str())
                    && event
                        .classified_as
                        .iter()
                        .any(|slot| slot == "measure:gate-verdict@1")
            })
        },
    )
    .await;
    assert_eq!(daemon_a.fold_stats().relists, 1);
    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

/// A flow log that was replaced while A was down has lost B's stop. The new log has grown past the
/// old offset, so its length alone shows nothing; A still asks B for everything it offers.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_on_a_replaced_log_brings_a_siblings_stop_back() {
    let mut s = skewed();
    let (daemon_a, daemon_b, verdict) = refused_under_narrow_rules(&mut s).await;
    let b_did = s.b.did.clone();
    // A announces its refusal before it folds the stop. Announced later, the head would count the
    // stop, and the lost log would then lack a record that A announced.
    eventually("B sees the refusal of its verdict", || {
        s.side_b
            .table()
            .devices
            .get(&s.a.did)
            .is_some_and(|head| head.nack.contains(&verdict.to_string()))
    })
    .await;
    let halt = s
        .side_b
        .checkout
        .append(event_with("dev-landing@1", "halt", Vec::new()));
    eventually("A folds B's stop", || {
        folded_via(&s.side_a, &b_did).len() == 1
            && s.side_a.table().devices[&b_did]
                .coverage
                .is_some_and(|coverage| coverage.events == 1)
    })
    .await;
    let offset = s.side_a.table().devices[&b_did]
        .coverage
        .expect("coverage")
        .log_offset;
    daemon_a.shutdown().await;

    let log = s.side_a.checkout.store().log_path().to_path_buf();
    std::fs::remove_file(&log).expect("the log is lost");
    let mut written = 0;
    while std::fs::metadata(&log).map_or(0, |log| log.len()) <= offset {
        written += 1;
        s.side_a
            .checkout
            .append(berth_event("claim", "cargo", "sa", &format!("{written}.0")));
    }
    assert!(folded_via(&s.side_a, &b_did).is_empty());

    let restart = |s: &Skewed| {
        let mut cfg = load_key_again(s);
        cfg.rules = Rules::from_policy_file(s.policy_a.path(), &eprfs_peer::ShapeRegistry::none())
            .expect("A rules");
        cfg
    };
    let daemon_a = PeerDaemon::start(restart(&s)).await.expect("A restarts");
    s.side_b
        .checkout
        .append(berth_event("claim", "dev-integration", "sb", "2.0"));
    eventually("A holds B's stop again", || {
        s.side_a.checkout.events().iter().any(|(_, event)| {
            via_device(event) == Some(b_did.as_str())
                && event.classified_as.iter().any(|slot| slot == "reason:halt")
        })
    })
    .await;
    eventually("A records the whole fold", || {
        s.side_a.table().devices[&b_did]
            .coverage
            .is_some_and(|coverage| coverage.events == 2)
    })
    .await;
    assert_eq!(daemon_a.fold_stats().relists, 1, "{halt} came by a relist");
    daemon_a.shutdown().await;

    // An ordinary restart, on the log the daemon left, relists nobody.
    let daemon_a = PeerDaemon::start(restart(&s)).await.expect("A restarts");
    s.side_b
        .checkout
        .append(berth_event("release", "dev-integration", "sb", "3.0"));
    eventually("A folds B's next event", || {
        folded_via(&s.side_a, &b_did).len() == 3
    })
    .await;
    assert_eq!(daemon_a.fold_stats().relists, 0);
    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

/// Three devices that hear one another, A's daemon first.
struct Three {
    sides: [Side; 3],
    dids: [String; 3],
    daemons: Vec<PeerDaemon>,
    _keys: Vec<tempfile::TempDir>,
}

async fn three() -> Three {
    let devices = [
        device("DeviceA", 1),
        device("DeviceB", 2),
        device("DeviceC", 3),
    ];
    let [a, b, c] = &devices;
    let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let keys: Vec<_> = dirs.iter().map(|dir| load_key(dir.path())).collect();
    let ports = [free_port(), free_port(), free_port()];
    let mut rows = vec![genesis(a), binding(a, b), binding(a, c)];
    rows.extend(
        devices
            .iter()
            .zip(&keys)
            .map(|(dev, key)| endpoint_row(a, dev, key)),
    );
    let addrs: Vec<_> = keys
        .iter()
        .zip(ports)
        .map(|(key, port)| {
            iroh::EndpointAddr::new(key.node_id())
                .with_ip_addr(std::net::SocketAddr::V4(local(port)))
        })
        .collect();
    let sides = [(); 3].map(|()| Side::new(&rows));
    let mut daemons = Vec::new();
    for (n, key) in keys.into_iter().enumerate() {
        let peers = addrs
            .iter()
            .enumerate()
            .filter(|(other, _)| *other != n)
            .map(|(_, addr)| addr.clone())
            .collect();
        let cfg = config(
            &devices[n],
            &a.did,
            key,
            &sides[n],
            &[a, b, c],
            peers,
            local(ports[n]),
        );
        daemons.push(PeerDaemon::start(cfg).await.expect("a daemon starts"));
    }
    Three {
        sides,
        dids: devices.map(|dev| dev.did),
        daemons,
        _keys: dirs,
    }
}

/// One failed fold makes A build its index of B's records again, from whatever log stands there by
/// then. `replace` gives that log, from the lines of the old one.
async fn replaced_under_a_running_daemon(
    replace: impl Fn(&[String], &[String; 3]) -> Vec<String>,
) -> (Three, [cid::Cid; 2]) {
    let three = three().await;
    let [a, b, c] = &three.sides;
    let [_, b_did, c_did] = &three.dids;
    // Each stop crosses in one batch with a record that comes after it, so A never announces a log
    // that ends with a stop, and its own-log check does not see that a stop was replaced.
    let stops = [b, c].map(|side| {
        let stop = event_with("dev-landing@1", "halt", Vec::new());
        let cid = elohim_epr_rea::atom_cid(&stop).unwrap();
        let after = (0..)
            .map(|n| berth_event("claim", "after", "s", &format!("{n}.0")))
            .find(|event| elohim_epr_rea::atom_cid(event).unwrap().to_string() > cid.to_string())
            .unwrap();
        let both = [stop, after].map(FlowRecord::Event).to_vec();
        side.checkout.store().append_batch(both).unwrap();
        cid
    });
    let whole = |did: &String| {
        a.table()
            .devices
            .get(did)
            .is_some_and(|head| head.coverage.is_some_and(|coverage| coverage.events == 2))
            && folded_via(a, did).len() == 2
    };
    eventually("A folds both stops", || whole(b_did) && whole(c_did)).await;

    let log = a.checkout.store().log_path().to_path_buf();
    let old: Vec<String> = std::fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect();
    write_atomically(&log, b"{not a record\n");
    b.checkout
        .append(berth_event("claim", "cargo", "sb", "1.0"));
    eventually("A's fold from B fails", || {
        a.table().channel.fold_failures > 0
    })
    .await;
    let new: String = replace(&old, &three.dids)
        .into_iter()
        .map(|line| line + "\n")
        .collect();
    write_atomically(&log, new.as_bytes());
    for side in [b, c] {
        side.checkout
            .append(berth_event("release", "cargo", "s", "2.0"));
    }
    (three, stops)
}

/// A holds `stops` from B and C again, and says so of a log that has them.
async fn both_stops_come_back(three: Three, stops: [cid::Cid; 2]) {
    let a = &three.sides[0];
    for (did, stop) in three.dids[1..].iter().zip(stops) {
        eventually("A holds the older stop again, and a whole fold", || {
            let held = eprfs_peer::folded_from(&a.checkout.store(), did).unwrap();
            let events = held.len() as u64;
            held.contains(&stop)
                && a.table().devices[did]
                    .coverage
                    .is_some_and(|coverage| coverage.events == events)
        })
        .await;
    }
    for daemon in three.daemons {
        daemon.shutdown().await;
    }
}

/// Another record of `via`'s, as long as `line`, which holds a halt with `env`.
fn in_place_of(line: &str, via: &str, env: Vec<String>) -> String {
    let mut event = event_with("dev-landing@1", "land", env);
    event.classified_as.push(format!("via:{via}"));
    let scratch = Checkout::new();
    scratch.append(event);
    let other = std::fs::read_to_string(scratch.store().log_path()).unwrap();
    let other = other.trim_end().to_string();
    assert_eq!(other.len(), line.len());
    other
}

/// B's fold failed and C's did not. The log lost both their stops, so both are asked again.
#[tokio::test(flavor = "multi_thread")]
async fn a_log_replaced_under_a_running_daemon_brings_every_siblings_stop_back() {
    let (three, stops) = replaced_under_a_running_daemon(|_, _| Vec::new()).await;
    both_stops_come_back(three, stops).await;
}

/// The log in place holds as many of B's records as the lost one, ending where they ended, so its
/// count agrees with the recorded fold. B's stop is asked for all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_log_whose_count_agrees_still_brings_the_stop_back() {
    let (three, stops) = replaced_under_a_running_daemon(|old, [_, b_did, _]| {
        old.iter()
            .map(|line| {
                if !(line.contains(&format!("via:{b_did}")) && line.contains("reason:halt")) {
                    return line.clone();
                }
                in_place_of(line, b_did, Vec::new())
            })
            .collect()
    })
    .await;
    both_stops_come_back(three, stops).await;
}

fn signed_head(did: &str, signer: &Device, seq: u64, root: &eprfs_core::BlobCid) -> ChannelHead {
    ChannelHead::sign(
        did.to_string(),
        root.clone(),
        seq,
        seq,
        Default::default(),
        &signer.signer(),
    )
    .expect("signs")
}

/// What a sibling moved by hand does when it is asked for its latest head.
#[derive(Debug, Clone)]
enum Reply {
    Head(ChannelHead),
    NoHead,
    /// Reset the stream, as an epr that does not know the question does.
    Refuse,
}

/// Where a sibling moved by hand is asked for its latest head.
#[derive(Debug)]
struct Desk {
    reply: Mutex<Reply>,
    asked: std::sync::atomic::AtomicUsize,
    /// How many questions, from the first, may have their answer. Each answer is chosen when the
    /// question comes.
    released: std::sync::atomic::AtomicUsize,
    /// The number of one question whose answer waits although it was released, or 0.
    late: std::sync::atomic::AtomicUsize,
    /// Whether every other request, so each fold, waits.
    folds_wait: std::sync::atomic::AtomicBool,
    /// Every directory that was listed, in order.
    lists: Mutex<Vec<String>>,
}

impl Desk {
    fn answer(&self, reply: Reply) {
        *self.reply.lock().expect("reply") = reply;
    }

    fn asked(&self) -> usize {
        self.asked.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn release(&self, questions: usize) {
        self.released
            .store(questions, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Answers `Head` at the desk and hands every other request on to a real tier behind it, which it
/// dials with the key of the device that asks.
#[derive(Debug, Clone)]
struct DeskTier {
    desk: Arc<Desk>,
    behind: iroh::EndpointAddr,
    dial: iroh::Endpoint,
}

impl DeskTier {
    async fn stream(
        &self,
        onward: &tokio::sync::OnceCell<Connection>,
        mut send: iroh::endpoint::SendStream,
        mut recv: iroh::endpoint::RecvStream,
    ) {
        let cap = eprfs_peer::MAX_REQUEST_FRAME_BYTES as usize + 4;
        let Ok(frame) = recv.read_to_end(cap).await else {
            return;
        };
        let request = frame
            .get(4..)
            .and_then(|body| serde_ipld_dagcbor::from_slice(body).ok());
        let answer = if request == Some(eprfs_peer::TierRequest::Head) {
            let reply = self.desk.reply.lock().expect("reply").clone();
            let number = 1 + self
                .desk
                .asked
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            while self.desk.released.load(std::sync::atomic::Ordering::SeqCst) < number
                || self.desk.late.load(std::sync::atomic::Ordering::SeqCst) == number
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let head = match reply {
                Reply::Head(head) => Some(head.to_wire().expect("wire").into()),
                Reply::NoHead => None,
                Reply::Refuse => {
                    let _ = send.reset(VarInt::from_u32(1));
                    return;
                }
            };
            let body = serde_ipld_dagcbor::to_vec(&eprfs_peer::TierAnswer::Head { head })
                .expect("an answer");
            let length = u32::try_from(body.len()).expect("a short answer");
            [&length.to_be_bytes()[..], &body].concat()
        } else {
            if let Some(eprfs_peer::TierRequest::List { path, .. }) = &request {
                let listed = path.to_string();
                self.desk.lists.lock().expect("lists").push(listed);
            }
            while self
                .desk
                .folds_wait
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let connection = onward
                .get_or_try_init(|| async {
                    self.dial
                        .connect(self.behind.clone(), TIER_ALPN)
                        .await
                        .map_err(drop)
                })
                .await;
            let Ok(connection) = connection else { return };
            let Ok((mut ask, mut answer)) = connection.open_bi().await else {
                return;
            };
            if ask.write_all(&frame).await.is_err() || ask.finish().is_err() {
                return;
            }
            let cap = eprfs_peer::MAX_ANSWER_FRAME_BYTES as usize + 4;
            let Ok(answer) = answer.read_to_end(cap).await else {
                return;
            };
            answer
        };
        if send.write_all(&answer).await.is_ok() {
            let _ = send.finish();
        }
    }
}

impl ProtocolHandler for DeskTier {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let onward = Arc::new(tokio::sync::OnceCell::new());
        let mut streams = tokio::task::JoinSet::new();
        while let Ok((send, recv)) = connection.accept_bi().await {
            let (desk, onward) = (self.clone(), onward.clone());
            streams.spawn(async move { desk.stream(&onward, send, recv).await });
        }
        Ok(())
    }
}

/// A sibling moved by hand: it serves the roots it projects and announces only what it is told to.
struct ByHand {
    device: Device,
    checkout: Checkout,
    store: Arc<ChannelStore>,
    split: Arc<SplitStore>,
    desk: Arc<Desk>,
    router: Router,
    _tier: Router,
    gossip: iroh_gossip::Gossip,
    topic: Option<(iroh_gossip::GossipSender, iroh_gossip::GossipReceiver)>,
    _key: tempfile::TempDir,
}

impl ByHand {
    /// Serve what the checkout holds now, and give its root.
    fn root(&self) -> eprfs_core::BlobCid {
        let mut allow = policy();
        allow["berth"]["channel"]["crosses"]["gate-verdict@1"] = serde_json::json!(["verdict"]);
        let allow = CrossingAllowList::from_policy(&allow, &eprfs_peer::ShapeRegistry::none())
            .expect("policy");
        let tree = eprfs_peer::project_channel(&self.checkout.store(), &allow).expect("projects");
        self.store.install(&tree);
        tree.root().clone()
    }

    fn head(&self, seq: u64, root: &eprfs_core::BlobCid) -> ChannelHead {
        signed_head(&self.device.did, &self.device, seq, root)
    }

    /// Answer from now on that its latest head is `seq` on `root`.
    fn answers(&self, seq: u64, root: &eprfs_core::BlobCid) {
        self.desk.answer(Reply::Head(self.head(seq, root)));
    }

    async fn says(&self, seq: u64, root: &eprfs_core::BlobCid) {
        self.says_with(seq, root, Default::default()).await;
    }

    /// Announce it with the acknowledgements `folded`.
    async fn says_with(
        &self,
        seq: u64,
        root: &eprfs_core::BlobCid,
        folded: std::collections::BTreeMap<String, u64>,
    ) {
        let did = self.device.did.clone();
        let signer = self.device.signer();
        let head = ChannelHead::sign(did, root.clone(), seq, seq, folded, &signer).expect("signs");
        let (sender, _) = self.topic.as_ref().expect("on the topic");
        sender
            .broadcast(head.to_wire().expect("wire").into())
            .await
            .expect("the head is sent");
    }
}

/// Gives the config of A's daemon beside its siblings: the same at each start.
type Config = Box<dyn Fn(&Side, &[ByHand; 2]) -> PeerConfig>;

/// A's daemon with siblings B and C moved by hand. `prepare` gives A the state it starts with.
async fn with_siblings_by_hand(
    prepare: impl FnOnce(&Side, &[ByHand; 2]),
) -> (Side, PeerDaemon, [ByHand; 2]) {
    let (side, mut siblings, config) = siblings_by_hand().await;
    prepare(&side, &siblings);
    let daemon = started(config(&side, &siblings), &mut siblings).await;
    (side, daemon, siblings)
}

/// A daemon of `cfg`, and `siblings` on its topic.
async fn started(cfg: PeerConfig, siblings: &mut [ByHand; 2]) -> PeerDaemon {
    let (id, topic) = (cfg.key.node_id(), eprfs_peer::topic_for(&cfg.chain_root));
    let daemon = PeerDaemon::start(cfg).await.expect("A starts");
    for sibling in siblings {
        let (sender, mut receiver) = sibling
            .gossip
            .subscribe(topic, vec![id])
            .await
            .expect("joins")
            .split();
        tokio::time::timeout(WITHIN, async {
            while !receiver.neighbors().any(|node| node == id) {
                receiver
                    .next()
                    .await
                    .expect("the topic stays open")
                    .expect("an event");
            }
        })
        .await
        .expect("A is a neighbour");
        sibling.topic = Some((sender, receiver));
    }
    daemon
}

async fn siblings_by_hand() -> (Side, [ByHand; 2], Config) {
    let a = device("DeviceA", 1);
    let key_dir = tempfile::tempdir().expect("A key dir");
    let key_a = load_key(key_dir.path());
    let id_a = key_a.node_id();
    let names = [("DeviceB", 2), ("DeviceC", 3)];
    let dirs = [(); 2].map(|()| tempfile::tempdir().expect("key dir"));
    let mut rows = vec![genesis(&a), endpoint_row(&a, &a, &key_a)];
    for ((name, seed), dir) in names.iter().zip(&dirs) {
        let sibling = device(name, *seed);
        rows.push(binding(&a, &sibling));
        rows.push(endpoint_row(&a, &sibling, &load_key(dir.path())));
    }
    let siblings = names.map(|(name, seed)| device(name, seed));
    let known = verifier(&[&a, &siblings[0], &siblings[1]]);
    let admission = Arc::new(RwLock::new(eprfs_peer::Admission::from_roster(
        &rows, &a.did, &*known,
    )));
    let port = free_port();
    let dial = eprfs_peer::bind(&load_key(key_dir.path()), None, vec![])
        .await
        .expect("bind");
    let mut by_hand = Vec::new();
    let mut addrs = Vec::new();
    for (device, dir) in siblings.into_iter().zip(dirs) {
        let endpoint = eprfs_peer::bind(
            &load_key(dir.path()),
            None,
            vec![TIER_ALPN.to_vec(), iroh_gossip::ALPN.to_vec()],
        )
        .await
        .expect("bind");
        addrs.push(support::loopback(&endpoint));
        endpoint.address_lookup().expect("open endpoint").add(
            iroh::address_lookup::MemoryLookup::from_endpoint_info([
                iroh::EndpointAddr::new(id_a).with_ip_addr(std::net::SocketAddr::V4(local(port)))
            ]),
        );
        let gossip = iroh_gossip::Gossip::builder().spawn(endpoint.clone());
        let store = Arc::new(ChannelStore::default());
        let split = Arc::new(SplitStore::beside(store.clone()));
        let tier = TierProtocol::new(
            eprfs_peer::channel_tier_id(),
            split.clone(),
            admission.clone(),
            TierLimits::default(),
        )
        .expect("tier");
        let behind = eprfs_peer::bind(&load_key(dir.path()), None, vec![TIER_ALPN.to_vec()])
            .await
            .expect("bind");
        let desk = Arc::new(Desk {
            reply: Mutex::new(Reply::NoHead),
            asked: Default::default(),
            released: usize::MAX.into(),
            late: Default::default(),
            folds_wait: Default::default(),
            lists: Default::default(),
        });
        let asked = DeskTier {
            desk: desk.clone(),
            behind: support::loopback(&behind),
            dial: dial.clone(),
        };
        by_hand.push(ByHand {
            device,
            checkout: Checkout::new(),
            store,
            split,
            desk,
            _tier: Router::builder(behind).accept(TIER_ALPN, tier).spawn(),
            router: Router::builder(endpoint)
                .accept(TIER_ALPN, asked)
                .accept(iroh_gossip::ALPN, gossip.clone())
                .spawn(),
            gossip,
            topic: None,
            _key: dir,
        });
    }
    let Ok(by_hand): Result<[ByHand; 2], _> = by_hand.try_into() else {
        panic!("two siblings");
    };
    let side = Side::new(&rows);
    let config = move |side: &Side, siblings: &[ByHand; 2]| {
        let devices = [&a, &siblings[0].device, &siblings[1].device];
        let key = load_key(key_dir.path());
        config(&a, &a.did, key, side, &devices, addrs.clone(), local(port))
    };
    (side, by_hand, Box::new(config))
}

async fn heard_whole(a: &Side, sibling: &ByHand, seq: u64) {
    eventually("A folds the head", || {
        a.table()
            .devices
            .get(&sibling.device.did)
            .is_some_and(|head| head.seq == seq)
    })
    .await;
}

/// A already folded one record of `sibling`'s, and served root, as its head `seq` 1.
fn folded_before(a: &Side, sibling: &ByHand, mut held: elohim_epr_rea::FlowEvent) {
    let root = sibling.root();
    held.classified_as
        .push(format!("via:{}", sibling.device.did));
    a.checkout.append(held);
    let mut table = a.table();
    let end = std::fs::metadata(a.checkout.store().log_path())
        .unwrap()
        .len();
    table.devices.insert(
        sibling.device.did.clone(),
        eprfs_peer::DeviceHead {
            seq: 1,
            root,
            at: 1,
            highest_at: None,
            folded: Default::default(),
            folded_at: 1,
            events_folded: 1,
            nack: Default::default(),
            coverage: Some(eprfs_peer::FoldCoverage {
                events: 1,
                log_offset: end,
            }),
        },
    );
    // Folded by a daemon that reads parts.
    table.channel.parts_unread.get_or_insert_default();
    table.save(a.state.path()).unwrap();
}

/// B has nothing new after A's restart. A looks through its log once, not at each head B repeats.
#[tokio::test(flavor = "multi_thread")]
async fn a_quiet_siblings_repeated_heads_cost_one_reading_of_the_log() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        let record = berth_event("claim", "cargo", "sb", "1.0");
        b.checkout.append(record.clone());
        folded_before(a, b, record);
    })
    .await;
    let root = b.root();
    for seq in 2..6 {
        b.says(seq, &root).await;
        heard_whole(&a, &b, seq).await;
    }
    let stats = daemon.fold_stats();
    assert_eq!((stats.coverage_checks, stats.tasks), (1, 0));
    // A fold that fails has it looked through once more.
    b.says(6, &eprfs_core::BlobCid::compute(b"a root nobody serves"))
        .await;
    eventually("the fold fails", || a.table().channel.fold_failures == 1).await;
    for seq in 7..9 {
        b.says(seq, &root).await;
        heard_whole(&a, &b, seq).await;
    }
    let stats = daemon.fold_stats();
    assert_eq!((stats.coverage_checks, stats.tasks), (2, 1));
    daemon.shutdown().await;
}

/// A's log lost a record of A's own, which only a person can repair. Until then B's folds fail now
/// and again. Each failure lists B whole once more, and C, listed whole already, never again.
#[tokio::test(flavor = "multi_thread")]
async fn while_the_own_log_is_lost_only_the_sibling_that_fails_is_listed_again() {
    let (a, daemon, [b, c]) = with_siblings_by_hand(|a, siblings| {
        for sibling in siblings {
            sibling
                .checkout
                .append(berth_event("claim", "cargo", "s", "1.0"));
        }
        let mut table = HeadTable::default();
        table.own_log.push(eprfs_peer::OwnAnnounce {
            seq: 1,
            root: eprfs_core::BlobCid::compute(b"an own root"),
            at: 1,
            events: 1,
            last: Some("lost".into()),
            digest: None,
        });
        table.save(a.state.path()).unwrap();
    })
    .await;
    let (root_b, root_c) = (b.root(), c.root());
    let relists = || daemon.fold_stats().relists;
    b.says(1, &root_b).await;
    heard_whole(&a, &b, 1).await;
    c.says(1, &root_c).await;
    heard_whole(&a, &c, 1).await;
    assert_eq!(relists(), 2, "each is listed whole once");
    for round in 1..4 {
        let seq = 2 * round;
        b.says(seq, &eprfs_core::BlobCid::compute(b"a root nobody serves"))
            .await;
        eventually("B's fold fails", || {
            a.table().channel.fold_failures == round
        })
        .await;
        b.says(seq + 1, &root_b).await;
        heard_whole(&a, &b, seq + 1).await;
        assert_eq!(relists(), 2 + round, "B is listed whole again");
        c.says(round + 1, &root_c).await;
        heard_whole(&a, &c, round + 1).await;
        assert_eq!(relists(), 2 + round, "C is not");
    }
    daemon.shutdown().await;
}

/// A failed fold makes A build its index of B's records again, from a log that lost B's stop and
/// holds another record in its place, so its count agrees. The first fold after that is cut short
/// before it reaches the stop. The stop still comes.
#[tokio::test(flavor = "multi_thread")]
async fn a_first_fold_cut_short_still_brings_the_lost_record() {
    let name =
        |event: &elohim_epr_rea::FlowEvent| elohim_epr_rea::atom_cid(event).unwrap().to_string();
    let claims = |resource: &'static str| {
        (0..).map(move |n| berth_event("claim", resource, "sb", &format!("{n}.0")))
    };
    // Of many, the one whose name comes last, so that a fold cut short does not reach it.
    let env = |n: u32| vec![format!("env:n={n}")];
    let (n, stop) = (100..600)
        .map(|n| (n, event_with("dev-landing@1", "halt", env(n))))
        .max_by_key(|(_, event)| name(event))
        .unwrap();
    // Start with B's root recorded and a same-length substitution in A's log.
    // A running daemon could announce a digest of the original log before the
    // substitution. It would then detect the loss and correctly relist B.
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        b.checkout.append(stop.clone());
        folded_before(a, b, stop.clone());
        let log = a.checkout.store().log_path().to_path_buf();
        let original = std::fs::read_to_string(&log).unwrap();
        let other = in_place_of(original.trim_end(), &b.device.did, env(n));
        write_atomically(&log, format!("{other}\n").as_bytes());
    })
    .await;
    eventually("A has announced the substituted log", || {
        a.table()
            .own_log
            .last()
            .is_some_and(|row| row.events == 1 && row.digest.is_some())
    })
    .await;
    b.says(2, &eprfs_core::BlobCid::compute(b"a root nobody serves"))
        .await;
    eventually("the fold fails", || a.table().channel.fold_failures == 1).await;

    let more: Vec<_> = claims("cargo")
        .filter(|event| name(event) < name(&stop))
        .take(eprfs_peer::MAX_FOLD_EVENTS + 10)
        .map(FlowRecord::Event)
        .collect();
    b.checkout.store().append_batch(more).unwrap();
    let held = || eprfs_peer::folded_from(&a.checkout.store(), &b.device.did).unwrap();
    let stop = elohim_epr_rea::atom_cid(&stop).unwrap();
    b.says(3, &b.root()).await;
    eventually("the next fold is cut short", || {
        held().len() == 1 + eprfs_peer::MAX_FOLD_EVENTS
    })
    .await;
    assert!(!held().contains(&stop));
    assert_eq!(daemon.fold_stats().relists, 0, "the log seemed whole");
    b.checkout
        .append(berth_event("release", "cargo", "sb", "9.0"));
    // A head heard while a fold is in flight waits for it, so one is enough.
    b.says(4, &b.root()).await;
    heard_whole(&a, &b, 4).await;
    assert!(held().contains(&stop));
    daemon.shutdown().await;
}

fn is_marked(a: &Side, sibling: &ByHand) -> bool {
    let list = a.table().channel.unsettled.expect("the daemon keeps it");
    list.contains(&sibling.device.did)
}

async fn settled(a: &Side, sibling: &ByHand) {
    eventually("the device is settled", || !is_marked(a, sibling)).await;
}

/// `sibling`'s root, folded by A before its start as head 1, in a table that knows the rule.
fn recorded(a: &Side, sibling: &ByHand, marked: bool) {
    let record = berth_event("claim", "cargo", "s", "1.0");
    sibling.checkout.append(record.clone());
    folded_before(a, sibling, record);
    let mut table = a.table();
    let did = sibling.device.did.clone();
    table.channel.advertised.insert(did.clone(), 1);
    let unsettled = table.channel.unsettled.get_or_insert_default();
    if marked {
        unsettled.insert(did);
    }
    table.save(a.state.path()).unwrap();
}

fn unix_ms() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    u64::try_from(now.unwrap().as_millis()).unwrap()
}

/// The doubt about `device` as A's table says it now.
fn shown(a: &Side, device: &str) -> eprfs_peer::ShownDoubt {
    a.table().shown_doubt(device).expect("the daemon knows it")
}

/// The record of who asks to accept `shown`, at `at`, unix milliseconds.
fn asked(shown: &eprfs_peer::ShownDoubt, at: u64) -> elohim_epr_rea::FlowEvent {
    let mut slots = vec![format!("env:at={}.{:03}", at / 1000, at % 1000)];
    slots.extend(shown.slots());
    let mut event = event_with("dev-landing@1", eprfs_peer::DOUBT_ASKED, slots);
    event
        .classified_as
        .retain(|slot| !slot.starts_with("measure:"));
    event.classified_as[0] = format!("dev-landing:{}", eprfs_peer::DOUBT_ASKED);
    event
}

/// A request to accept what was `shown`, with its record in A's log.
fn request(a: &Side, shown: eprfs_peer::ShownDoubt) -> eprfs_peer::AcceptRequest {
    let event = a.checkout.append(asked(&shown, unix_ms())).to_string();
    eprfs_peer::AcceptRequest { shown, event }
}

/// Leave `request` as `epr flow accept-doubt` does, and give why the daemon changed nothing.
async fn refusal(a: &Side, request: &impl serde::Serialize) -> Option<String> {
    let queue = eprfs_peer::accept_queue_dir(a.state.path());
    eprfs_peer::ensure_queue_dir(&queue).unwrap();
    let name = eprfs_peer::FetchRequest::fresh_nonce();
    let asked = eprfs_peer::fetch_request_path(&queue, &name);
    eprfs_peer::write_queue_file(&asked, request).unwrap();
    let done = eprfs_peer::fetch_done_path(&queue, &name);
    eventually("the daemon answers", || done.exists()).await;
    assert!(!asked.exists(), "the request was taken");
    let answer: eprfs_peer::AcceptAnswer =
        serde_json::from_slice(&eprfs_peer::read_queue_file(&done).unwrap()).unwrap();
    answer.refused
}

/// Accept what A's table says of `device` now.
async fn accept(a: &Side, device: &str) -> Option<String> {
    refusal(a, &request(a, shown(a, device))).await
}

/// B and C are both marked, neither can say more, and a record of each was refused here.
fn both_in_doubt(a: &Side, siblings: &[ByHand; 2]) {
    for sibling in siblings {
        recorded(a, sibling, true);
        sibling.desk.answer(Reply::Refuse);
        let mut table = a.table();
        let did = &sibling.device.did;
        table.channel.advertised.insert(did.clone(), 7);
        let nacks = table.nacks.entry(did.clone()).or_default();
        nacks.refused = ["a record", "a station record"].map(String::from).into();
        nacks.unrelated = ["a station record".to_string()].into();
        nacks.quarantined = ["another".to_string()].into();
        table.save(a.state.path()).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_doubt_takes_away_what_was_shown_and_nothing_else() {
    let (a, daemon, [b, c]) = with_siblings_by_hand(both_in_doubt).await;
    let did = &b.device.did;
    let mut expected = a.table();
    let request = request(&a, shown(&a, did));
    assert_eq!(refusal(&a, &request).await, None);
    expected.channel.unsettled.as_mut().unwrap().remove(did);
    let nacks = expected.nacks.get_mut(did).unwrap();
    nacks.refused.remove("a record");
    nacks.quarantined.clear();
    let table = a.table();
    assert_eq!(table.channel.unsettled, expected.channel.unsettled);
    assert_eq!(table.channel.advertised, expected.channel.advertised);
    assert_eq!(table.devices, expected.devices);
    assert_eq!(table.nacks, expected.nacks);
    assert!(is_marked(&a, &c));

    // The daemon's own record says that it was done, for whom, and which record asked for it.
    let accepted = &table.channel.accepted[did];
    let events = a.checkout.events();
    let find = |named: &str| {
        let mut events = events.iter();
        &events.find(|(cid, _)| cid.to_string() == named).unwrap().1
    };
    let (asked, done) = (find(&request.event), find(&accepted.event));
    assert_eq!(done.resource.to_string(), request.event);
    assert_eq!(done.provider, asked.provider);
    let kind = format!("reason:{}", eprfs_peer::DOUBT_ACCEPTED);
    assert!(done.classified_as.contains(&kind));
    assert!(request
        .shown
        .slots()
        .iter()
        .all(|slot| done.classified_as.contains(slot)));
    let measured = |event: &elohim_epr_rea::FlowEvent| {
        let mut slots = event.classified_as.iter();
        slots.any(|slot| slot.starts_with("measure:"))
    };
    assert!(!measured(done));

    // Records were accepted, so what B offers is listed whole again, and a whole fold marks it.
    b.says(8, &b.root()).await;
    heard_whole(&a, &b, 8).await;
    assert!(is_marked(&a, &b));
    assert!(a.table().channel.accepted.is_empty());
    daemon.shutdown().await;
}

/// B offers one record that A refuses, and nothing else that is refused. It is idle, so it repeats its
/// root after A accepted the doubt.
#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_record_is_back_when_the_device_repeats_its_root() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, [b, _]| {
        b.desk.answer(Reply::Refuse);
    })
    .await;
    let did = &b.device.did;
    let verdict = event_with("gate-verdict@1", "verdict", Vec::new());
    let verdict = b.checkout.append(verdict).to_string();
    let root = b.root();
    let refused = || {
        let table = a.table();
        let nacks = table.nacks.get(did);
        is_marked(&a, &b) && nacks.is_some_and(|nacks| nacks.refused.contains(&verdict))
    };
    b.says(1, &root).await;
    heard_whole(&a, &b, 1).await;
    assert!(refused());
    assert_eq!(accept(&a, did).await, None);
    assert_eq!(a.table().in_doubt(did).refused, Default::default());
    assert!(!is_marked(&a, &b));
    b.says(2, &root).await;
    heard_whole(&a, &b, 2).await;
    assert!(refused());
    daemon.shutdown().await;
}

/// A person accepted a record of B's that A refused, and then B said `said` or, when that is a head
/// that cannot be folded, `announced` it. A stops before it has listed B whole. The record is back all
/// the same when B next repeats its root.
async fn an_accepted_record_is_back_after_a_restart(
    said: impl FnOnce(&eprfs_core::BlobCid) -> (u64, eprfs_core::BlobCid),
    announced: bool,
) {
    let (a, mut siblings, config) = siblings_by_hand().await;
    let daemon = started(config(&a, &siblings), &mut siblings).await;
    let b = &siblings[0];
    let did = b.device.did.clone();
    let verdict = event_with("gate-verdict@1", "verdict", Vec::new());
    let verdict = b.checkout.append(verdict).to_string();
    let root = b.root();
    let refused = || {
        let table = a.table();
        let nacks = table.nacks.get(&did);
        nacks.is_some_and(|nacks| nacks.refused.contains(&verdict))
    };
    b.desk.answer(Reply::Refuse);
    b.says(5, &root).await;
    heard_whole(&a, b, 5).await;
    let (seq, named) = said(&root);
    if !announced {
        // B is asked again after the fold, and the question is out while the person accepts.
        let asked = b.desk.asked();
        b.desk.release(0);
        b.answers(seq, &named);
        eventually("the question is out", || b.desk.asked() > asked).await;
    }
    assert!(refused());
    assert_eq!(accept(&a, &did).await, None);
    assert!(a.table().channel.accepted.contains_key(&did));
    let failures = a.table().channel.fold_failures;
    b.desk.release(usize::MAX);
    if announced {
        b.says(seq, &named).await;
        eventually("the fold fails", || {
            a.table().channel.fold_failures > failures
        })
        .await;
    }
    if named == root {
        // B's word settles nothing while B is still to be listed whole.
        a_moment().await;
        assert!(a.table().channel.accepted.contains_key(&did));
    } else {
        eventually("that ends the acceptance", || {
            a.table().channel.accepted.is_empty()
        })
        .await;
    }
    assert_eq!(is_marked(&a, b), named != root);
    assert!(!refused());
    b.desk.answer(Reply::Refuse);
    if named != root && !announced {
        // Now only the mark is accepted.
        assert_eq!(accept(&a, &did).await, None);
    }
    let to_list_whole = || a.table().channel.to_list_whole;
    assert_eq!(to_list_whole(), [did.clone()].into());

    daemon.shutdown().await;
    let daemon = started(config(&a, &siblings), &mut siblings).await;
    let b = &siblings[0];
    assert!(!refused());
    b.says(9, &root).await;
    heard_whole(&a, b, 9).await;
    assert!(refused() && is_marked(&a, b));
    assert_eq!(to_list_whole(), Default::default());
    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_record_is_back_though_the_device_confirmed_its_root_before_a_restart() {
    an_accepted_record_is_back_after_a_restart(|root| (5, root.clone()), false).await;
}

/// The answer names another root with a lower number, so it marks B and is not folded.
#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_record_is_back_though_there_was_a_new_doubt_before_a_restart() {
    an_accepted_record_is_back_after_a_restart(|_| (3, unserved("another")), false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_record_is_back_though_a_fold_failed_before_a_restart() {
    an_accepted_record_is_back_after_a_restart(|_| (6, unserved("another")), true).await;
}

/// A question to B was out when a person accepted the doubt. B's answer then stands in for that word.
#[tokio::test(flavor = "multi_thread")]
async fn an_acceptance_ends_when_the_device_answers_for_itself() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        recorded(a, b, true);
        b.desk.release(0);
        b.answers(1, &b.root());
    })
    .await;
    let did = &b.device.did;
    eventually("the question is out", || b.desk.asked() == 1).await;
    assert_eq!(accept(&a, did).await, None);
    assert!(a.table().channel.accepted.contains_key(did));
    b.desk.release(1);
    eventually("B's word counts", || a.table().channel.accepted.is_empty()).await;
    assert!(!is_marked(&a, &b));
    daemon.shutdown().await;
}

/// What A tells a person beside the mark: B named a root that A does not have.
#[tokio::test(flavor = "multi_thread")]
async fn a_root_that_is_missing_here_is_named_until_it_is_folded_whole_or_the_mark_goes() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, [b, _]| {
        b.desk.answer(Reply::Refuse);
    })
    .await;
    let did = &b.device.did;
    let missing = || a.table().in_doubt(did).another_root;
    b.says(1, &unserved("one")).await;
    eventually("the root is named", || missing() == Some(unserved("one"))).await;
    b.checkout.append(berth_event("claim", "cargo", "s", "1.0"));
    let root = b.root();
    b.says(5, &root).await;
    heard_whole(&a, &b, 5).await;
    assert_eq!(missing(), None);
    // An answer with a lower number is not taken for a head.
    b.answers(3, &unserved("two"));
    eventually("the answer names one", || {
        missing() == Some(unserved("two"))
    })
    .await;
    assert_eq!(a.table().devices[did].root, root);
    b.answers(5, &root);
    settled(&a, &b).await;
    assert!(a.table().channel.another_root.is_empty());
    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_mark_stays_away_until_the_next_root() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        recorded(a, b, true);
        b.desk.answer(Reply::Refuse);
    })
    .await;
    // Heard once, so that A holds the list of its records.
    b.says(7, &b.root()).await;
    heard_whole(&a, &b, 7).await;
    a_moment().await;
    assert_eq!(accept(&a, &b.device.did).await, None);
    assert!(!is_marked(&a, &b));
    b.says(8, &b.root()).await;
    heard_whole(&a, &b, 8).await;
    assert!(!is_marked(&a, &b));
    let accepted = || a.table().channel.accepted.contains_key(&b.device.did);
    assert!(accepted());
    b.checkout
        .append(berth_event("release", "cargo", "s", "2.0"));
    b.says(9, &b.root()).await;
    heard_whole(&a, &b, 9).await;
    assert!(is_marked(&a, &b));
    assert!(!accepted());
    daemon.shutdown().await;
}

/// Each request differs in one thing from one that the daemon would apply. The record in the log says
/// what the request says.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_is_not_what_the_table_says_now_changes_nothing() {
    type Spoil = fn(&mut eprfs_peer::ShownDoubt);
    let stranger = "did:key:stranger";
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, siblings| {
        both_in_doubt(a, siblings);
        let mut table = a.table();
        let unsettled = table.channel.unsettled.as_mut().unwrap();
        unsettled.insert(stranger.into());
        table.channel.run = Some("an earlier run".into());
        table.channel.doubts = [(siblings[0].device.did.clone(), 7)].into();
        table.save(a.state.path()).unwrap();
    })
    .await;
    let did = b.device.did.clone();
    let table = a.table();
    let cases: [(&str, Spoil); 10] = [
        ("has changed", |s| s.doubt.root = Some(unserved("another"))),
        ("has changed", |s| s.doubt.root = None),
        ("has changed", |s| s.doubt.refused.clear()),
        ("has changed", |s| s.doubt.quarantined.clear()),
        ("has changed", |s| s.doubt.unsettled = false),
        ("has changed", |s| {
            s.doubt.another_root = Some(unserved("another"));
        }),
        ("has changed", |s| s.doubt.parts_unread = true),
        ("a new reason for doubt", |s| s.doubts += 1),
        ("a new reason for doubt", |s| s.doubts = 7),
        ("was started after", |s| s.run = "an earlier run".into()),
    ];
    for (n, (why, spoil)) in cases.into_iter().enumerate() {
        let mut spoiled = shown(&a, &did);
        spoil(&mut spoiled);
        let refused = refusal(&a, &request(&a, spoiled)).await.unwrap_or_default();
        assert!(refused.contains(why), "{n}: {refused}");
    }
    let refused = accept(&a, stranger).await.unwrap_or_default();
    assert!(refused.contains("does not admit"), "{refused}");
    let refused = refusal(&a, &"no request").await.unwrap_or_default();
    assert!(refused.contains("cannot be read"), "{refused}");

    // A directory that others can reach is not read.
    let queue = eprfs_peer::accept_queue_dir(a.state.path());
    let open = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&queue, open).unwrap();
    let asked = eprfs_peer::fetch_request_path(&queue, "open");
    eprfs_peer::write_queue_file(&asked, &request(&a, shown(&a, &did))).unwrap();
    a_moment().await;
    assert!(asked.exists());

    let now = a.table();
    assert_eq!(now.channel.unsettled, table.channel.unsettled);
    assert_eq!(now.nacks, table.nacks);
    daemon.shutdown().await;
}

/// The daemon does nothing for a request alone. Its own log must hold the record of who asked for just
/// that, a moment ago.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_without_its_own_fresh_record_changes_nothing() {
    let (a, daemon, [b, c]) = with_siblings_by_hand(both_in_doubt).await;
    let did = b.device.did.clone();
    let now = shown(&a, &did);
    let before = a.table();
    let good = asked(&now, unix_ms());
    let mut crossed = good.clone();
    crossed.classified_as.push(format!("via:{}", c.device.did));
    let mut of_another_kind = good.clone();
    for slot in &mut of_another_kind.classified_as {
        *slot = slot.replace(eprfs_peer::DOUBT_ASKED, "unhalt");
    }
    let mut a_note = good.clone();
    a_note.classified_as[0] = "run:observation".into();
    let mut cases = vec![
        ("no record of this device", crossed),
        ("no record of this device", a_note),
        ("no record of this device", of_another_kind),
        ("the last 60 s", asked(&now, unix_ms() - 61_000)),
        ("the last 60 s", asked(&now, unix_ms() + 600_000)),
        ("the last 60 s", {
            let mut undated = good.clone();
            undated
                .classified_as
                .retain(|slot| !slot.starts_with("env:at="));
            undated
        }),
    ];
    for slot in now.slots() {
        let mut other = good.clone();
        let slots = &mut other.classified_as;
        let said = slots.iter_mut().find(|said| **said == slot).unwrap();
        said.push_str(" and more");
        cases.push(("says something else", other));
    }
    let ask = |event: String| {
        let shown = now.clone();
        eprfs_peer::AcceptRequest { shown, event }
    };
    for (n, (why, event)) in cases.into_iter().enumerate() {
        let request = ask(a.checkout.append(event).to_string());
        let refused = refusal(&a, &request).await.unwrap_or_default();
        assert!(refused.contains(why), "{n}: {refused}");
    }
    let absent = ask(unserved("no record").to_string());
    let refused = refusal(&a, &absent).await.unwrap_or_default();
    assert!(refused.contains("no record of this device"), "{refused}");

    // One that was carried out gives no leave again, though the table says the same.
    let mut done = good.clone();
    let good = a.checkout.append(good);
    done.resource = good;
    for slot in &mut done.classified_as {
        *slot = slot.replace(eprfs_peer::DOUBT_ASKED, eprfs_peer::DOUBT_ACCEPTED);
    }
    a.checkout.append(done);
    let refused = refusal(&a, &ask(good.to_string())).await;
    let refused = refused.unwrap_or_default();
    assert!(refused.contains("carried out before"), "{refused}");

    let (mut now, mut before) = (a.table(), before);
    for table in [&mut now, &mut before] {
        // The size of A's own list, measured at any time.
        table.channel.event_lists.clear();
    }
    assert_eq!(now.channel, before.channel);
    assert_eq!(now.nacks, before.nacks);
    assert_eq!(accept(&a, &did).await, None);
    daemon.shutdown().await;
}

/// B is marked already, so nothing in the table says that it was heard again.
#[tokio::test(flavor = "multi_thread")]
async fn what_is_heard_after_the_doubt_was_shown_is_not_accepted() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        recorded(a, b, true);
        b.desk.release(0);
    })
    .await;
    let did = &b.device.did;
    let newer = |refused: Option<String>| {
        let refused = refused.unwrap_or_default();
        assert!(refused.contains("a new reason for doubt"), "{refused}");
    };
    eventually("the question is out", || b.desk.asked() == 1).await;
    let before = shown(&a, did);
    b.desk.release(1);
    a_moment().await;
    // It said that it has no head to name. A person who looks now is shown that number.
    assert_eq!(shown(&a, did).doubts, before.doubts + 1);
    newer(refusal(&a, &request(&a, before)).await);

    b.says(5, &b.root()).await;
    heard_whole(&a, &b, 5).await;
    let before = shown(&a, did);
    b.says(3, &unserved("another root")).await;
    eventually("the head is ignored", || a.table().dropped.rollback == 1).await;
    newer(refusal(&a, &request(&a, before)).await);
    assert!(is_marked(&a, &b));

    // Its records are being folded: whether that ends whole is not known yet.
    b.desk
        .folds_wait
        .store(true, std::sync::atomic::Ordering::SeqCst);
    b.checkout
        .append(berth_event("release", "cargo", "s", "2.0"));
    b.says(6, &b.root()).await;
    eventually("the fold runs", || daemon.fold_stats().tasks == 1).await;
    let refused = accept(&a, did).await.unwrap_or_default();
    assert!(refused.contains("being folded"), "{refused}");
    assert!(is_marked(&a, &b));
    b.desk
        .folds_wait
        .store(false, std::sync::atomic::Ordering::SeqCst);
    heard_whole(&a, &b, 6).await;
    daemon.shutdown().await;
}

fn unserved(name: &str) -> eprfs_core::BlobCid {
    eprfs_core::BlobCid::compute(name.as_bytes())
}

/// Long enough for a question, its answer and what follows from it on this machine.
async fn a_moment() {
    tokio::time::sleep(Duration::from_secs(1)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_root_is_folded_asked_about_once_and_settled() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, _| {}).await;
    for (seq, asked) in [(1, 1), (3, 2)] {
        b.checkout
            .append(berth_event("claim", "cargo", "sb", &format!("{seq}.0")));
        let root = b.root();
        // The answer waits, so that the device is seen marked after the fold. The head marked it
        // first; that a whole fold marks by itself is asserted in tests/head.rs.
        b.desk.release(asked - 1);
        b.answers(seq, &root);
        b.says(seq, &root).await;
        heard_whole(&a, &b, seq).await;
        eventually("the question is asked", || b.desk.asked() == asked).await;
        assert!(is_marked(&a, &b));
        b.desk.release(asked);
        settled(&a, &b).await;
        // The same root again: no doubt and no question.
        b.says(seq + 1, &root).await;
        heard_whole(&a, &b, seq + 1).await;
        a_moment().await;
        assert!(!is_marked(&a, &b));
        assert_eq!(b.desk.asked(), asked);
    }
    daemon.shutdown().await;
}

/// The answer may have been chosen before that head, so it says nothing about its root.
#[tokio::test(flavor = "multi_thread")]
async fn a_head_with_another_root_heard_before_the_answer_keeps_the_mark() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        recorded(a, b, true);
        b.desk.release(0);
        b.answers(5, &b.root());
    })
    .await;
    let root = b.root();
    eventually("the question is out", || b.desk.asked() == 1).await;
    b.says(5, &root).await;
    // Ignored by its number, so the recorded root stays the one the question was about.
    b.says(3, &unserved("another root")).await;
    eventually("the other head is heard", || {
        a.table().dropped.rollback == 1
    })
    .await;
    b.desk.release(1);
    eventually("it is asked again", || b.desk.asked() == 2).await;
    a_moment().await;
    assert!(is_marked(&a, &b));
    assert_eq!(a.table().devices[&b.device.did].root, root);
    b.desk.release(usize::MAX);
    b.says(6, &root).await;
    settled(&a, &b).await;
    assert_eq!(daemon.fold_stats().tasks, 0);
    daemon.shutdown().await;
}

/// Each device begins marked, so it is asked at the start.
#[tokio::test(flavor = "multi_thread")]
async fn each_answer_does_what_it_says_and_no_more() {
    type Answer = fn(&ByHand) -> Reply;
    /// The answer, whether the device is marked after it, and how many folds failed.
    type Case = (&'static str, Answer, bool, u64);
    let cases: [[Case; 2]; 4] = [
        [
            (
                "another root with a higher number",
                |b| Reply::Head(b.head(2, &unserved("another root"))),
                true,
                1,
            ),
            (
                "another root with no higher number",
                |b| Reply::Head(b.head(1, &unserved("another root"))),
                true,
                0,
            ),
        ],
        [
            ("no head", |_| Reply::NoHead, true, 0),
            ("no answer", |_| Reply::Refuse, true, 0),
        ],
        [
            (
                "another root, signed by another key",
                |b| {
                    let stranger = device("Stranger", 9);
                    let root = unserved("another root");
                    Reply::Head(signed_head(&b.device.did, &stranger, 2, &root))
                },
                true,
                0,
            ),
            (
                "the recorded root, signed by another key",
                |b| {
                    let stranger = device("Stranger", 9);
                    Reply::Head(signed_head(&b.device.did, &stranger, 2, &b.root()))
                },
                true,
                0,
            ),
        ],
        [
            (
                "the recorded root",
                |b| Reply::Head(b.head(9, &b.root())),
                false,
                0,
            ),
            (
                "the recorded root, from another device",
                |b| {
                    let own = device("DeviceA", 1);
                    Reply::Head(signed_head(&own.did, &own, 9, &b.root()))
                },
                true,
                0,
            ),
        ],
    ];
    for pair in cases {
        let (a, daemon, siblings) = with_siblings_by_hand(|a, siblings| {
            for (sibling, (_, answer, ..)) in siblings.iter().zip(&pair) {
                recorded(a, sibling, true);
                sibling.desk.answer(answer(sibling));
                let mut table = a.table();
                let did = sibling.device.did.clone();
                table.channel.advertised.insert(did, 2);
                table.save(a.state.path()).unwrap();
            }
        })
        .await;
        let failures: u64 = pair.iter().map(|case| case.3).sum();
        eventually("both are asked", || {
            siblings.iter().all(|sibling| sibling.desk.asked() >= 1)
        })
        .await;
        a_moment().await;
        for (sibling, (name, _, after, _)) in siblings.iter().zip(&pair) {
            assert_eq!(is_marked(&a, sibling), *after, "{name}");
            assert_eq!(sibling.desk.asked(), 1, "{name}");
            let table = a.table();
            assert_eq!(table.devices[&sibling.device.did].seq, 1, "{name}");
            if !*after {
                assert_eq!(table.channel.advertised[&sibling.device.did], 1, "{name}");
            }
        }
        assert_eq!(a.table().channel.fold_failures, failures, "{}", pair[0].0);
        daemon.shutdown().await;
    }
}

/// Neither its number nor its time makes that head news, and no answer comes.
#[tokio::test(flavor = "multi_thread")]
async fn an_ignored_head_marks_at_once_and_a_lost_answer_is_asked_for_again() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| recorded(a, b, false)).await;
    let root = b.root();
    b.desk.answer(Reply::Refuse);
    b.says(5, &root).await;
    heard_whole(&a, &b, 5).await;
    assert!(!is_marked(&a, &b));
    assert_eq!(b.desk.asked(), 0);
    b.says(3, &unserved("another root")).await;
    eventually("the head is ignored", || a.table().dropped.rollback == 1).await;
    assert!(is_marked(&a, &b));
    eventually("the question is asked", || b.desk.asked() == 1).await;
    a_moment().await;
    assert!(is_marked(&a, &b));
    // No head is heard any more: the question comes again by itself.
    b.answers(5, &root);
    settled(&a, &b).await;
    assert_eq!(daemon.fold_stats().tasks, 0);
    daemon.shutdown().await;
}

/// A lease reads the acknowledgements and the age of the recorded head. A mark holds back neither.
#[tokio::test(flavor = "multi_thread")]
async fn a_marked_device_still_moves_what_a_lease_reads() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| recorded(a, b, true)).await;
    b.desk.answer(Reply::Refuse);
    let root = b.root();
    let mut before = a.table().devices[&b.device.did].folded_at;
    for seq in 2..5 {
        let folded = std::collections::BTreeMap::from([(device("DeviceA", 1).did, seq * 10)]);
        b.says_with(seq, &root, folded.clone()).await;
        heard_whole(&a, &b, seq).await;
        let head = a.table().devices[&b.device.did].clone();
        assert_eq!(head.folded, folded);
        assert!(head.folded_at > before, "{seq}");
        before = head.folded_at;
        assert!(is_marked(&a, &b));
    }
    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn after_a_restart_a_marked_device_settles_with_no_listing() {
    let (a, daemon, [b, c]) = with_siblings_by_hand(|a, siblings| {
        for sibling in siblings {
            recorded(a, sibling, true);
        }
    })
    .await;
    let root = b.root();
    b.answers(2, &root);
    b.says(2, &root).await;
    settled(&a, &b).await;
    let stats = daemon.fold_stats();
    assert_eq!((stats.tasks, stats.relists), (0, 0));

    // An epr too old for the question is folded as ever, and never settles.
    c.desk.answer(Reply::Refuse);
    c.checkout
        .append(berth_event("release", "cargo", "s", "2.0"));
    let root = c.root();
    for seq in 2..5 {
        c.says(seq, &root).await;
        heard_whole(&a, &c, seq).await;
    }
    eventually("it is asked", || c.desk.asked() >= 1).await;
    a_moment().await;
    assert_eq!(a.table().devices[&c.device.did].root, root);
    assert!(is_marked(&a, &c));
    daemon.shutdown().await;
}

/// What A answers `sibling` when it is asked for its latest head.
async fn answered_by_a(sibling: &ByHand, id_a: eprfs_peer::NodeId) -> Option<ChannelHead> {
    let answer = eprfs_peer::tier_call(
        sibling.router.endpoint(),
        id_a.into(),
        eprfs_peer::TierRequest::Head,
        &eprfs_core::TreeLimits::default(),
    )
    .await
    .expect("A answers");
    let eprfs_peer::TierAnswer::Head { head } = answer else {
        panic!("a head, or none");
    };
    head.map(|head| ChannelHead::from_wire(&head).expect("a head"))
}

/// The saved head can be older than a record in the log, so A does not call it its latest.
#[tokio::test(flavor = "multi_thread")]
async fn a_head_from_before_the_start_is_never_the_answer() {
    let old = unserved("the root of an older table");
    let (_a, daemon, [b, _c]) = with_siblings_by_hand(|a, _| {
        let me = device("DeviceA", 1);
        let table = HeadTable {
            own: Some(signed_head(&me.did, &me, 5, &old)),
            ..HeadTable::default()
        };
        table.save(a.state.path()).unwrap();
    })
    .await;
    let mut answer = answered_by_a(&b, daemon.node_id()).await;
    let until = Instant::now() + WITHIN;
    while answer.is_none() {
        assert!(Instant::now() < until, "A announces");
        tokio::time::sleep(Duration::from_millis(50)).await;
        answer = answered_by_a(&b, daemon.node_id()).await;
    }
    let head = answer.expect("a head");
    assert!(head.seq > 5 && head.root != old, "seq {}", head.seq);
    daemon.shutdown().await;
}

/// The roster file without the rows that name `did`.
fn roster_without(text: &str, did: &str) -> String {
    text.lines()
        .filter(|line| !line.contains(did))
        .map(|line| line.to_string() + "\n")
        .collect()
}

/// The roster becomes unreadable, and A has noticed. Before its first tick A names no device either, so
/// it must first have named both.
async fn admits_nobody(a: &Side, daemon: &PeerDaemon) {
    eventually("A admits both", || {
        daemon.recovery_status().devices.len() == 2
    })
    .await;
    write_atomically(&a.roster_path(), b"not a roster\n");
    eventually("A admits nobody", || {
        daemon.recovery_status().devices.is_empty()
    })
    .await;
}

/// Announce with growing numbers from `seq` until `done`: a device that was dropped may not be on the
/// topic yet, and a head sent then is lost.
async fn says_until(b: &ByHand, seq: u64, root: &eprfs_core::BlobCid, done: impl Fn() -> bool) {
    let until = Instant::now() + WITHIN;
    for seq in seq.. {
        if done() {
            return;
        }
        assert!(Instant::now() < until, "a head of the device arrives");
        b.says(seq, root).await;
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_from_before_the_device_left_and_returned_settles_nothing() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        recorded(a, b, true);
        b.desk.release(0);
        b.answers(2, &b.root());
    })
    .await;
    let root = b.root();
    eventually("the first question is out", || b.desk.asked() == 1).await;
    let rows = std::fs::read_to_string(a.roster_path()).unwrap();
    let did = b.device.did.clone();
    write_atomically(&a.roster_path(), roster_without(&rows, &did).as_bytes());
    eventually("A drops it", || !a.table().devices.contains_key(&did)).await;
    write_atomically(&a.roster_path(), rows.as_bytes());
    says_until(&b, 3, &root, || b.desk.asked() == 2).await;
    assert_eq!(a.table().devices[&did].root, root);
    b.desk.release(1);
    a_moment().await;
    assert!(is_marked(&a, &b));
    b.desk.release(usize::MAX);
    settled(&a, &b).await;
    daemon.shutdown().await;
}

/// Off the roster B is a stranger with nothing recorded, so what it announces then leaves no trace of
/// its own. A roster file that is missing for a moment drops everybody in the same way.
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_announced_while_the_device_is_off_the_roster_leaves_it_in_doubt() {
    for missing in [false, true] {
        let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, _| {}).await;
        let did = b.device.did.clone();
        // Nothing of B is in A's log, so nothing but the mark can show the doubt.
        let empty = b.root();
        b.answers(1, &empty);
        b.says(1, &empty).await;
        heard_whole(&a, &b, 1).await;
        settled(&a, &b).await;
        let rows = std::fs::read_to_string(a.roster_path()).unwrap();
        if missing {
            std::fs::remove_file(a.roster_path()).unwrap();
        } else {
            write_atomically(&a.roster_path(), roster_without(&rows, &did).as_bytes());
        }
        eventually("A drops it", || !a.table().devices.contains_key(&did)).await;
        b.checkout
            .append(berth_event("claim", "cargo", "sb", "2.0"));
        let news = b.root();
        says_until(&b, 2, &news, || a.table().dropped.unadmitted > 0).await;
        write_atomically(&a.roster_path(), rows.as_bytes());
        eventually("B is admitted again", || {
            daemon.recovery_status().devices.contains_key(&did)
        })
        .await;
        a_moment().await;
        assert!(!a.table().devices.contains_key(&did), "missing: {missing}");
        assert!(is_marked(&a, &b), "missing: {missing}");
        // Its next head ends it.
        b.answers(1_000, &news);
        says_until(&b, 1_000, &news, || !is_marked(&a, &b)).await;
        assert_eq!(a.table().devices[&did].root, news);
        daemon.shutdown().await;
    }
}

/// The roster dropped a device while A's daemon was down, and no reload follows at the start.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_dropped_while_the_daemon_was_down_is_forgotten_and_marked_at_the_start() {
    let dropped = device("Dropped", 9).did;
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        recorded(a, b, false);
        let mut table = a.table();
        let head = table.devices[&b.device.did].clone();
        table.devices.insert(dropped.clone(), head);
        table.channel.advertised.insert(dropped.clone(), 1);
        table.save(a.state.path()).unwrap();
    })
    .await;
    let table = a.table();
    assert!(!table.devices.contains_key(&dropped));
    assert!(table.channel.unsettled.unwrap().contains(&dropped));
    assert!(table.devices.contains_key(&b.device.did));
    assert!(!is_marked(&a, &b), "it stayed on the roster");
    daemon.shutdown().await;
}

/// B answered the first question with a root that A has heard nothing of, and that answer is slow.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_with_another_root_keeps_the_mark() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        recorded(a, b, true);
        b.desk.release(0);
        b.answers(9, &unserved("a root with a stop"));
    })
    .await;
    let root = b.root();
    eventually("the first question is out", || b.desk.asked() == 1).await;
    let rows = std::fs::read(a.roster_path()).unwrap();
    admits_nobody(&a, &daemon).await;
    b.answers(3, &root);
    write_atomically(&a.roster_path(), &rows);
    says_until(&b, 3, &root, || b.desk.asked() == 2).await;
    b.desk.answer(Reply::NoHead);
    b.desk.release(1);
    a_moment().await;
    b.desk.release(2);
    eventually("it is asked again", || b.desk.asked() == 3).await;
    b.desk.release(3);
    a_moment().await;
    assert!(is_marked(&a, &b));
    assert_eq!(a.table().devices[&b.device.did].root, root);
    daemon.shutdown().await;
}

/// The first question was asked before the roster failed for a moment, and the second one settled B.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_with_another_root_marks_a_settled_device() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        recorded(a, b, true);
        b.desk.late.store(1, std::sync::atomic::Ordering::SeqCst);
        b.answers(9, &unserved("a root with a stop"));
    })
    .await;
    eventually("the first question is out", || b.desk.asked() == 1).await;
    b.answers(1, &b.root());
    let rows = std::fs::read(a.roster_path()).unwrap();
    admits_nobody(&a, &daemon).await;
    write_atomically(&a.roster_path(), &rows);
    settled(&a, &b).await;
    assert_eq!(b.desk.asked(), 2);
    b.desk.answer(Reply::Refuse);
    b.desk.late.store(0, std::sync::atomic::Ordering::SeqCst);
    eventually("the late answer marks it", || is_marked(&a, &b)).await;
    daemon.shutdown().await;
}

/// The fold is of the root that is recorded already, so only the running fold, and then the coverage
/// it writes, say that the first answer came too early.
#[tokio::test(flavor = "multi_thread")]
async fn an_answer_from_before_the_end_of_a_fold_of_the_same_root_settles_nothing() {
    for during in [true, false] {
        let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
            recorded(a, b, true);
            b.desk.release(0);
            b.answers(1, &b.root());
            // A's log has fewer rows of B than were counted, so the next head lists the whole tree.
            let mut table = a.table();
            let head = table.devices.get_mut(&b.device.did).unwrap();
            head.coverage.as_mut().unwrap().events = 9;
            table.save(a.state.path()).unwrap();
        })
        .await;
        eventually("the question is out", || b.desk.asked() == 1).await;
        let folds_wait = |wait| {
            let flag = &b.desk.folds_wait;
            flag.store(wait, std::sync::atomic::Ordering::SeqCst);
        };
        folds_wait(true);
        b.says(2, &b.root()).await;
        eventually("the fold runs", || daemon.fold_stats().relists == 1).await;
        if during {
            b.desk.release(1);
            a_moment().await;
            assert!(is_marked(&a, &b), "the fold still runs");
            assert_eq!(a.table().devices[&b.device.did].seq, 1);
        }
        folds_wait(false);
        heard_whole(&a, &b, 2).await;
        b.desk.release(1);
        eventually("it is asked again", || b.desk.asked() == 2).await;
        a_moment().await;
        assert!(is_marked(&a, &b), "during the fold: {during}");
        b.desk.release(usize::MAX);
        settled(&a, &b).await;
        daemon.shutdown().await;
    }
}

/// The fold wanted a question while another was out. No head follows, and it is asked all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_question_wanted_while_another_is_out_is_asked_after_it() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        recorded(a, b, true);
        b.desk.release(0);
        b.answers(2, &b.root());
    })
    .await;
    eventually("the first question is out", || b.desk.asked() == 1).await;
    b.checkout
        .append(berth_event("release", "cargo", "s", "2.0"));
    let second = b.root();
    b.answers(3, &second);
    b.says(3, &second).await;
    heard_whole(&a, &b, 3).await;
    a_moment().await;
    assert_eq!(b.desk.asked(), 1, "one question is out at a time");
    assert!(is_marked(&a, &b));
    b.desk.release(usize::MAX);
    settled(&a, &b).await;
    assert_eq!(b.desk.asked(), 2);
    daemon.shutdown().await;
}

/// Nobody is admitted while the roster cannot be read. B says something new meanwhile and C is silent.
#[tokio::test(flavor = "multi_thread")]
async fn a_head_heard_while_the_roster_cannot_be_read_is_asked_about_when_it_can() {
    let (a, daemon, [b, c]) = with_siblings_by_hand(|a, siblings| {
        for sibling in siblings {
            recorded(a, sibling, false);
        }
    })
    .await;
    b.desk.answer(Reply::Refuse);
    let rows = std::fs::read(a.roster_path()).unwrap();
    admits_nobody(&a, &daemon).await;
    let other = unserved("another root");
    says_until(&b, 2, &other, || a.table().dropped.unadmitted > 0).await;
    assert!(is_marked(&a, &b));
    assert!(!is_marked(&a, &c), "a silent device is not marked");
    let table = a.table();
    assert_eq!(table.channel.advertised[&b.device.did], 1);
    assert_eq!(b.desk.asked(), 0, "nobody is admitted, so nobody is asked");
    write_atomically(&a.roster_path(), &rows);
    // Without another head of its.
    eventually("it is asked", || b.desk.asked() >= 1).await;
    assert_eq!(c.desk.asked(), 0);
    daemon.shutdown().await;
}

/// While A cannot read its own log it goes on announcing the root it had, and does not confirm it.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_cannot_project_its_log_does_not_say_which_root_is_its_latest() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, _| {
        a.checkout
            .append(berth_event("claim", "cargo", "sa", "1.0"));
    })
    .await;
    let id_a = daemon.node_id();
    eventually("A announces", || a.table().own.is_some()).await;
    assert!(answered_by_a(&b, id_a).await.is_some());
    let log = a.checkout.store().log_path().to_path_buf();
    let text = std::fs::read_to_string(&log).unwrap();
    write_atomically(&log, text.replace("cargo", "cargx").as_bytes());
    eventually("the projection fails", || {
        a.table().channel.last_projection_error.is_some()
    })
    .await;
    assert_eq!(answered_by_a(&b, id_a).await, None);
    // A head that acknowledges more than A sent makes it announce at once.
    let announces = async |seq: u64| {
        let own = a.table().own.unwrap().seq;
        let folded = [(device("DeviceA", 1).did, own + 10)].into();
        b.says_with(seq, &unserved("nothing"), folded).await;
        eventually("A announces again", || {
            a.table().own.unwrap().seq > own + 10
        })
        .await;
    };
    announces(1).await;
    a_moment().await;
    assert_eq!(answered_by_a(&b, id_a).await, None);
    write_atomically(&log, text.as_bytes());
    eventually("the projection succeeds", || {
        a.table().channel.last_projection_error.is_none()
    })
    .await;
    announces(2).await;
    a_moment().await;
    assert!(answered_by_a(&b, id_a).await.is_some());
    daemon.shutdown().await;
}

/// A's flow log is replaced by another one that reads well. A's latest root then lacks what the old log
/// held, a stop perhaps, so A does not say that this root is its latest.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_whose_log_was_replaced_does_not_say_which_root_is_its_latest() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, _| {
        a.checkout
            .append(berth_event("claim", "cargo", "sa", "1.0"));
    })
    .await;
    let id_a = daemon.node_id();
    eventually("A announces", || a.table().own.is_some()).await;
    // An ordinary record leaves the log the one it was.
    a.checkout.append(berth_event("claim", "gate", "sa", "2.0"));
    eventually("A announces both", || a.table().own_log.len() == 2).await;
    assert!(a
        .table()
        .own_log
        .iter()
        .all(|logged| logged.digest.is_some()));
    a_moment().await;
    assert!(answered_by_a(&b, id_a).await.is_some());

    let other = eprfs_peer::OwnAnnounce {
        events: 1,
        ..a.table().own_log[1].clone()
    };
    write_atomically(a.checkout.store().log_path(), b"");
    a.checkout
        .append(berth_event("claim", "other", "sa", "3.0"));
    eventually("A announces the other log", || {
        a.table()
            .own_log
            .last()
            .is_some_and(|last| last.events == other.events && last.root != other.root)
    })
    .await;
    a_moment().await;
    assert!(a.table().channel.last_projection_error.is_none());
    assert_eq!(answered_by_a(&b, id_a).await, None);
    daemon.shutdown().await;
}

/// What a table says of a log that this device no longer has.
fn of_a_lost_log() -> eprfs_peer::OwnAnnounce {
    eprfs_peer::OwnAnnounce {
        seq: 1,
        root: eprfs_core::BlobCid::compute_raw(b"a root of the lost log"),
        at: 1,
        events: 1,
        last: Some("lost".into()),
        digest: None,
    }
}

/// A sibling acknowledges more than A sent, so that A announces at once.
async fn announces_again(a: &Side, b: &ByHand, seq: u64) {
    let own = a.table().own.unwrap().seq;
    let folded = [(device("DeviceA", 1).did, own + 10)].into();
    b.says_with(seq, &unserved("nothing"), folded).await;
    eventually("A announces again", || {
        a.table().own.unwrap().seq > own + 10
    })
    .await;
    a_moment().await;
}

/// The same found at a start. It lasts while `own_log` names the lost log, and ends by itself with the
/// announcement that pushes the last such entry out, also when no new record is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_log_lost_before_the_start_is_known_until_own_log_no_longer_names_it() {
    for (kept, answers) in [(1, false), (eprfs_peer::OWN_LOG_LEN - 1, true)] {
        let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, _| {
            a.checkout
                .append(berth_event("claim", "cargo", "sa", "1.0"));
            let mut table = a.table();
            table.own_log = vec![of_a_lost_log()];
            table
                .own_log
                .extend((0..kept).map(|_| eprfs_peer::OwnAnnounce {
                    events: 0,
                    last: None,
                    ..of_a_lost_log()
                }));
            table.save(a.state.path()).unwrap();
        })
        .await;
        eventually("A announces", || a.table().own.is_some()).await;
        a_moment().await;
        announces_again(&a, &b, 1).await;
        let answer = answered_by_a(&b, daemon.node_id()).await;
        assert_eq!(answer.is_some(), answers, "{kept} entries after it");
        daemon.shutdown().await;
    }
}

/// The log is moved away and back: its length and time are the ones A last projected.
#[tokio::test(flavor = "multi_thread")]
async fn a_log_that_was_moved_away_and_back_is_projected_again() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, _| {
        a.checkout
            .append(berth_event("claim", "cargo", "sa", "1.0"));
    })
    .await;
    eventually("A announces", || a.table().own.is_some()).await;
    let log = a.checkout.store().log_path().to_path_buf();
    let away = log.with_extension("away");
    // No tick may find the log absent or empty: that projection succeeds and moves the stamp.
    std::fs::hard_link(&log, &away).unwrap();
    write_atomically(&log, b"{not a record\n");
    eventually("the projection fails", || {
        a.table().channel.last_projection_error.is_some()
    })
    .await;
    std::fs::rename(&away, &log).unwrap();
    eventually("the projection succeeds", || {
        a.table().channel.last_projection_error.is_none()
    })
    .await;
    announces_again(&a, &b, 1).await;
    assert!(answered_by_a(&b, daemon.node_id()).await.is_some());
    daemon.shutdown().await;
}

/// The numbers of an older table can agree and hide a doubt, so every device begins marked. B sends no
/// head, and is asked all the same. A device that does not answer stays marked.
#[tokio::test(flavor = "multi_thread")]
async fn at_the_first_start_every_recorded_device_is_marked_until_it_answers() {
    let (a, daemon, [b, c]) = with_siblings_by_hand(|a, siblings| {
        for sibling in siblings {
            recorded(a, sibling, false);
            sibling.desk.release(0);
        }
        let [b, c] = siblings;
        b.answers(1, &b.root());
        c.desk.answer(Reply::Refuse);
        let mut table = a.table();
        table.channel.unsettled = None;
        table.save(a.state.path()).unwrap();
    })
    .await;
    assert!(is_marked(&a, &b) && is_marked(&a, &c));
    b.desk.release(usize::MAX);
    c.desk.release(usize::MAX);
    settled(&a, &b).await;
    eventually("C is asked", || c.desk.asked() >= 1).await;
    a_moment().await;
    assert!(is_marked(&a, &c));
    assert_eq!(b.desk.asked(), 1);
    daemon.shutdown().await;
}

/// B is there and could not confirm yet. Its heads do not arrive here, and C's go on arriving.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_had_no_head_yet_is_asked_again_without_a_head_of_its() {
    let (a, daemon, [b, c]) = with_siblings_by_hand(|a, [b, _]| recorded(a, b, true)).await;
    eventually("it is asked", || b.desk.asked() == 1).await;
    a_moment().await;
    assert_eq!(b.desk.asked(), 1, "not before the wait is over");
    b.answers(1, &b.root());
    let root = c.root();
    says_until(&c, 1, &root, || !is_marked(&a, &b)).await;
    assert_eq!(b.desk.asked(), 2);
    daemon.shutdown().await;
}

/// The policy was read, then replaced, and only then the daemon started.
#[tokio::test(flavor = "multi_thread")]
async fn a_policy_replaced_before_the_start_is_in_force_after_it() {
    let a = device("DeviceA", 1);
    let key_dir = tempfile::tempdir().expect("key dir");
    let key = load_key(key_dir.path());
    let side = Side::new(&[genesis(&a), endpoint_row(&a, &a, &key)]);
    let file = tempfile::NamedTempFile::new().expect("policy file");
    let mut cfg = config(&a, &a.did, key, &side, &[&a], vec![], local(free_port()));
    cfg.policy = Some(file.path().to_path_buf());
    let old = cfg.rules.digest();
    let mut replaced = policy();
    replaced["berth"]["channel"]["crosses"]["gate-verdict@1"] = serde_json::json!(["verdict"]);
    std::fs::write(file.path(), replaced.to_string()).expect("write policy");
    let new = Rules::from_policy(&replaced, &eprfs_peer::ShapeRegistry::none())
        .expect("policy")
        .digest();
    assert_ne!(old, new);
    let daemon = PeerDaemon::start(cfg).await.expect("starts");
    eventually("the replaced policy is in force", || {
        side.table().rules.is_some_and(|state| state.digest == new)
    })
    .await;
    daemon.shutdown().await;
}

/// What `epr flow halts` tells a person to do about a refused or quarantined record: accept it, while
/// the daemon runs.
#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_refused_record_comes_back_while_it_is_offered() {
    let mut s = skewed();
    let lines = Arc::new(Mutex::new(Vec::new()));
    let sink = lines.clone();
    s.cfg_a.as_mut().unwrap().log = Arc::new(move |line: &str| {
        sink.lock().unwrap().push(line.to_string());
    });
    let policy_b = s.cfg_b.as_ref().unwrap().policy.clone().unwrap();
    let (daemon_a, daemon_b, verdict) = refused_under_narrow_rules(&mut s).await;
    let too_large = "x".repeat(eprfs_peer::MAX_EVENT_BYTES);
    let unread = s.side_b.checkout.append(event_with(
        "gate-verdict@1",
        "verdict",
        vec![format!("env:large={too_large}")],
    ));
    let b_did = s.b.did.clone();
    let nacks = || {
        s.side_a
            .table()
            .nacks
            .get(&b_did)
            .cloned()
            .unwrap_or_default()
    };
    let both = || {
        let nacks = nacks();
        nacks.refused.contains(&verdict.to_string())
            && nacks.quarantined.contains(&unread.to_string())
    };
    eventually("A quarantines the other", both).await;
    let mut said = 1;
    let mut appended = |resource: &str| {
        said += 1;
        s.side_b
            .checkout
            .append(berth_event("claim", resource, "sb", &format!("{said}.0")))
    };
    let folded = |cid: cid::Cid| {
        eprfs_peer::folded_from(&s.side_a.checkout.store(), &b_did)
            .unwrap()
            .contains(&cid)
    };
    for offered in [true, false] {
        if !offered {
            let said = s.side_b.table().own.unwrap().root;
            write_atomically(
                &policy_b,
                &serde_json::to_vec_pretty(&narrow_policy()).unwrap(),
            );
            let digest = Rules::from_policy(&narrow_policy(), &eprfs_peer::ShapeRegistry::none())
                .unwrap()
                .digest();
            // Its rules are loaded before it announces the root without them, and until then it
            // answers with the old one.
            eventually("B no longer offers them", || {
                let table = s.side_b.table();
                table.rules.is_some_and(|rules| rules.digest == digest)
                    && table.own.is_some_and(|own| own.root != said)
            })
            .await;
        }
        // B is on, so what is shown may have changed by the time it is accepted.
        tokio::time::timeout(WITHIN, async {
            while accept(&s.side_a, &b_did).await.is_some() {}
        })
        .await
        .expect("A accepts it");
        if offered {
            // B records nothing new.
            eventually("both are back", both).await;
            continue;
        }
        assert_eq!(nacks(), Default::default());
        eventually("B hears that nothing of its is refused", || {
            let table = s.side_b.table();
            let head = table.devices.get(&s.a.did);
            head.is_some_and(|head| head.nack == Default::default())
        })
        .await;
        let next = appended("cargo");
        eventually("A folds B's next record", || folded(next)).await;
        eventually("A's fold is whole", || {
            let table = s.side_a.table();
            table.channel.advertised.get(&b_did) == Some(&table.devices[&b_did].seq)
        })
        .await;
        assert_eq!(nacks(), Default::default());
    }
    let said = lines.lock().unwrap().clone();
    let accepted = said.iter().filter(|line| {
        let named = format!("doubt about {b_did} asked for in ");
        line.starts_with(&named) && line.contains(" accepted at this device: ")
    });
    assert_eq!(accepted.count(), 2);
    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

/// A's restart configuration: the same key, state, checkout and port.
fn load_key_again(s: &Skewed) -> PeerConfig {
    let key = load_key(s.keys.0.path());
    let mut cfg = config(
        &s.a,
        &s.a.did,
        key,
        &s.side_a,
        &[&s.a, &s.b],
        vec![s.peer_b.clone()],
        local(s.port_a),
    );
    cfg.policy = Some(s.policy_a.path().to_path_buf());
    cfg
}

/// What a binding sink saw: the device, the accepted head's seq and the statement bytes.
type Seen = (String, u64, Vec<u8>);

#[tokio::test(flavor = "multi_thread")]
async fn a_serve_statement_set_after_start_reaches_the_siblings_sink() {
    let mut s = skewed();
    let seen: Arc<Mutex<Vec<Seen>>> = Arc::new(Mutex::new(Vec::new()));
    let captured = seen.clone();
    let mut cfg_a = s.cfg_a.take().expect("A config");
    cfg_a.binding.sink = Some(Arc::new(move |binding: &eprfs_peer::BindingSeen<'_>| {
        captured.lock().expect("seen").push((
            binding.device.to_string(),
            binding.seq,
            binding.bytes.to_vec(),
        ));
    }));
    let slot = Arc::new(eprfs_peer::BindingSlot::default());
    let mut cfg_b = s.cfg_b.take().expect("B config");
    cfg_b.binding.own = Some(slot.clone());
    let daemon_a = PeerDaemon::start(cfg_a).await.expect("A starts");
    let daemon_b = PeerDaemon::start(cfg_b).await.expect("B starts");
    s.side_b
        .checkout
        .append(berth_event("claim", "dev-integration", "sb", "1.0"));
    let b_did = s.b.did.clone();
    eventually("A folds B's claim", || {
        !folded_via(&s.side_a, &b_did).is_empty()
    })
    .await;
    assert!(
        seen.lock().expect("seen").is_empty(),
        "no statement placed yet"
    );

    // Set after start, with no flow change: the slot alone reprojects B's channel.
    slot.set(b"signed statement".to_vec()).expect("set");
    eventually("A's sink receives B's statement", || {
        seen.lock()
            .expect("seen")
            .iter()
            .any(|(device, _, bytes)| *device == b_did && bytes == b"signed statement")
    })
    .await;
    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

/// `count` records of a sibling, none of them like another test's.
fn records(test: &str, count: usize) -> Vec<elohim_epr_rea::FlowEvent> {
    (0..count)
        .map(|n| berth_event("claim", test, "sb", &format!("{n}.0")))
        .collect()
}

fn cids(events: &[elohim_epr_rea::FlowEvent]) -> std::collections::BTreeSet<cid::Cid> {
    let cid = |event| elohim_epr_rea::atom_cid(event).expect("cid");
    events.iter().map(cid).collect()
}

/// What A holds from `sibling`, by the CIDs the sibling gave. No record is there twice.
fn held(a: &Side, sibling: &ByHand) -> std::collections::BTreeSet<cid::Cid> {
    let via = format!("via:{}", sibling.device.did);
    let mut events: Vec<_> = a.checkout.events().into_iter().map(|(_, e)| e).collect();
    events.retain(|event| event.classified_as.contains(&via));
    for event in &mut events {
        event.classified_as.retain(|slot| *slot != via);
    }
    let held = cids(&events);
    assert_eq!(held.len(), events.len(), "a record is held once");
    held
}

/// How often `list` was asked for since the last time these were taken.
fn listed(sibling: &ByHand) -> impl Fn(&str) -> usize {
    let lists = std::mem::take(&mut *sibling.desk.lists.lock().expect("lists"));
    move |list| lists.iter().filter(|path| *path == list).count()
}

fn covered(a: &Side, sibling: &ByHand) -> Option<u64> {
    let table = a.table();
    let coverage = table.devices.get(&sibling.device.did)?.coverage?;
    Some(coverage.events)
}

/// [`heard_whole`] for a long log, which a debug build on a busy machine reads slowly. It has the
/// time of a few folds, and says what A recorded when that is not enough.
async fn long_list_folded(a: &Side, sibling: &ByHand, seq: u64) {
    let since = Instant::now();
    let recorded = || a.table().devices.get(&sibling.device.did).map(|d| d.seq);
    while recorded() != Some(seq) {
        let channel = a.table().channel;
        assert!(
            since.elapsed() < Duration::from_secs(600),
            "seq {seq} is not folded whole: at {:?}, {} held, {channel:?}",
            recorded(),
            held(a, sibling).len()
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    println!("seq {seq} folded whole after {:?}", since.elapsed());
}

/// 32,700 records do not fit in one node. A holds most of them already; the rest, which is spread
/// over all lists, crosses. So does a stop recorded after that, and so does the next cut, which
/// takes 8,192 records out of `channel/events` at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_too_long_for_one_node_crosses_in_parts_and_so_does_a_later_stop() {
    const BLOCK: usize = 8_192;
    let mut log = records("too-long", 32_700);
    let before = log.clone();
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, [b, _]| {
        let via = format!("via:{}", b.device.did);
        let held = before
            .into_iter()
            .enumerate()
            .filter(|(n, _)| n % 400 != 0)
            .map(|(_, mut event)| {
                event.classified_as.push(via.clone());
                FlowRecord::Event(event)
            })
            .collect();
        let store = a.checkout.store();
        let mut tx = store.transaction().expect("tx");
        tx.append_batch(held).expect("append");
    })
    .await;
    assert_eq!(b.split.list(&log), None, "one node cannot hold it all");

    let split = Split::cut(&log, BLOCK);
    assert_eq!((split.parts.len(), split.events.len()), (2, 16_316));
    b.says(1, &b.split.serve(&split)).await;
    long_list_folded(&a, &b, 1).await;
    assert_eq!(held(&a, &b), cids(&log));
    assert_eq!(covered(&a, &b), Some(32_700));
    let list = a.table().channel.event_lists[&b.device.did];
    assert_eq!((list.parts, list.events), (2, 16_316));
    let asked = listed(&b);
    for list in ["channel/events", "channel/parts/0", "channel/parts/1"] {
        assert_eq!(asked(list), 1, "{list}");
    }

    let stop = event_with("dev-landing@1", "halt", Vec::new());
    log.push(stop.clone());
    b.says(2, &b.split.serve(&Split::cut(&log, BLOCK))).await;
    long_list_folded(&a, &b, 2).await;
    assert!(held(&a, &b).is_superset(&cids(&[stop])));
    assert_eq!(covered(&a, &b), Some(32_701));
    let asked = listed(&b);
    assert_eq!((asked("channel"), asked("channel/parts")), (3, 0));

    // The log fills its fourth block, so the third becomes a part.
    log.extend(records("too-long-more", 67));
    let split = Split::cut(&log, BLOCK);
    assert_eq!((split.parts.len(), split.events.len()), (3, BLOCK));
    b.says(3, &b.split.serve(&split)).await;
    long_list_folded(&a, &b, 3).await;
    assert_eq!(held(&a, &b), cids(&log));
    assert_eq!(covered(&a, &b), Some(32_768));
    let asked = listed(&b);
    assert_eq!(asked("channel/events"), 0, "it was folded from a diff");
    assert_eq!((asked("channel/parts/0"), asked("channel/parts/1")), (0, 0));
    assert_eq!(asked("channel/parts/2"), 1);
    daemon.shutdown().await;
}

/// B is a real device whose list is too long for one node: nothing of it crosses. Its steward turns
/// `event_parts` on in the policy file, and without a restart the whole list crosses, and a stop
/// after it. The root is the one the test writer makes, so what holds for that writer holds here.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_whose_list_is_full_splits_it_when_its_policy_says_so() {
    let mut s = skewed();
    let mut log = records("full", 32_700);
    // An old stop, which stays in the main list.
    log[7] = event_with("dev-landing@1", "halt", vec!["env:n=old".into()]);
    let via = format!("via:{}", s.b.did);
    let known = log.iter().enumerate().filter(|(n, _)| n % 400 != 7);
    let known = known.map(|(_, event)| {
        let mut event = event.clone();
        event.classified_as.push(via.clone());
        FlowRecord::Event(event)
    });
    let append = |side: &Side, records: Vec<FlowRecord>| {
        let store = side.checkout.store();
        let mut tx = store.transaction().expect("tx");
        tx.append_batch(records).expect("append");
    };
    append(&s.side_a, known.collect());
    append(
        &s.side_b,
        log.iter().cloned().map(FlowRecord::Event).collect(),
    );
    let before = folded_via(&s.side_a, &s.b.did).len();

    let cfg_b = s.cfg_b.take().expect("B config");
    let policy_b = cfg_b.policy.clone().expect("B's policy file");
    let daemon_a = PeerDaemon::start(s.cfg_a.take().expect("A config"));
    let daemon_a = daemon_a.await.expect("A starts");
    let daemon_b = PeerDaemon::start(cfg_b).await.expect("B starts");
    let long = |what: &'static str, check: &dyn Fn() -> bool| {
        let since = Instant::now();
        while !check() {
            assert!(since.elapsed() < Duration::from_secs(600), "{what}");
            std::thread::sleep(Duration::from_millis(200));
        }
    };
    let own = || s.side_b.table().channel;
    long("B says that its list does not fit", &|| {
        own().last_projection_error.is_some()
    });
    let list = own().event_lists[&s.b.did];
    assert_eq!((list.events, list.parts, list.is_full()), (32_700, 0, true));
    assert_eq!(folded_via(&s.side_a, &s.b.did).len(), before);

    // Other rules are tried at once, and not when the wait after the last failure is over.
    let failures = own().projection_failures;
    let mut other = broad_policy();
    other["berth"]["channel"]["crosses"]["another-measure@1"] = serde_json::json!(["kind"]);
    write_atomically(&policy_b, &serde_json::to_vec(&other).expect("policy"));
    long("B tries its list under the changed rules", &|| {
        own().projection_failures == failures + 1
    });

    let mut splitting = broad_policy();
    splitting["berth"]["channel"]["event_parts"] = "on".into();
    write_atomically(&policy_b, &serde_json::to_vec(&splitting).expect("policy"));
    let covered = |events: u64| {
        let table = s.side_a.table();
        let device = table.devices.get(&s.b.did);
        device
            .and_then(|device| device.coverage.as_ref())
            .is_some_and(|coverage| coverage.events == events)
    };
    long("A folds B's list whole", &|| covered(32_700));
    assert_eq!(folded_via(&s.side_a, &s.b.did).len(), log.len());
    assert_eq!(own().last_projection_error, None);
    // 16,316 of the newest, and the old stop.
    let list = own().event_lists[&s.b.did];
    assert_eq!((list.events, list.parts, list.is_low()), (16_317, 2, false));
    let by_hand = SplitStore::default().serve(&Split::cut(&log, eprfs_peer::PART_EVENTS));
    assert_eq!(s.side_a.table().devices[&s.b.did].root, by_hand);

    let stop = event_with("dev-landing@1", "halt", vec!["env:n=new".into()]);
    s.side_b.checkout.append(stop);
    long("A folds the stop", &|| covered(32_701));
    assert_eq!(folded_via(&s.side_a, &s.b.did).len(), log.len() + 1);

    // The switch is taken over when it moves, not when the next record is written.
    splitting["berth"]["channel"]["event_parts"] = "off".into();
    write_atomically(&policy_b, &serde_json::to_vec(&splitting).expect("policy"));
    long("B's list is whole again, and does not fit", &|| {
        own().last_projection_error.is_some()
    });
    assert_eq!(own().event_lists[&s.b.did].parts, 0);
    daemon_a.shutdown().await;
    daemon_b.shutdown().await;
}

/// A holds nothing of B. One fold reads 1,024 records, so the whole split list takes three, and only
/// the last of them is recorded. No list of a part is asked for twice on the way.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_device_takes_in_a_whole_split_list_over_several_folds_and_then_a_stop() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, _| {}).await;
    let mut log = records("newcomer", 2_500);
    let split = Split::cut(&log, 500);
    assert_eq!((split.parts.len(), split.events.len()), (4, 500));
    let root = b.split.serve(&split);
    for (seq, holds) in [(1, 1_024), (2, 2_048)] {
        b.says(seq, &root).await;
        eventually("the fold keeps what it read", || {
            held(&a, &b).len() == holds
        })
        .await;
        a_moment().await;
        assert_eq!(covered(&a, &b), None, "after head {seq}");
        assert!(is_marked(&a, &b), "after head {seq}");
        assert_eq!(held(&a, &b).len(), holds, "one fold reads no more");
    }
    b.says(3, &root).await;
    heard_whole(&a, &b, 3).await;
    assert_eq!(held(&a, &b), cids(&log));
    assert_eq!(covered(&a, &b), Some(2_500));
    let asked = listed(&b);
    for part in 0..4 {
        assert_eq!(asked(&format!("channel/parts/{part}")), 1, "{part}");
    }

    log.push(event_with("dev-landing@1", "halt", vec!["env:n=2".into()]));
    b.says(4, &b.split.serve(&Split::cut(&log, 500))).await;
    heard_whole(&a, &b, 4).await;
    assert_eq!(held(&a, &b), cids(&log));
    assert_eq!(covered(&a, &b), Some(2_501));
    daemon.shutdown().await;
}

/// B's head 1 as an epr that reads no parts left it: folded whole and settled, though A holds only the
/// record in `channel/events`. C has no parts and does not answer, as if it were off.
fn folded_without_parts(a: &Side, [b, c]: &[ByHand; 2], split: &Split) {
    recorded(a, c, false);
    c.desk.answer(Reply::Refuse);
    folded_before(a, b, split.events[0].clone());
    let root = b.split.serve(split);
    let mut table = a.table();
    let did = &b.device.did;
    table.devices.get_mut(did).expect("recorded").root = root.clone();
    table.channel.advertised.insert(did.clone(), 1);
    // Such an epr drops this list when it saves.
    table.channel.parts_unread = None;
    table.save(a.state.path()).expect("saves");
    b.answers(1, &root);
}

/// B has nothing new after A's upgrade, so its root does not move. A must not take that root for
/// whole. Nothing is announced here: B's answer to the question is what starts the fold.
#[tokio::test(flavor = "multi_thread")]
async fn after_an_upgrade_an_unchanged_root_is_in_doubt_until_its_parts_are_read() {
    let log = records("upgrade", 3);
    let split = Split::of(&log[..1], &[&log[1..]]);
    let (a, daemon, [b, c]) =
        with_siblings_by_hand(|a, siblings| folded_without_parts(a, siblings, &split)).await;
    assert!(is_marked(&a, &b) && is_marked(&a, &c));
    eventually("B is asked", || b.desk.asked() == 1).await;
    a_moment().await;
    assert!(is_marked(&a, &b), "it confirmed a root that was not read");
    assert_eq!(held(&a, &b), cids(&log[..1]));

    b.answers(2, &b.split.serve(&split));
    heard_whole(&a, &b, 2).await;
    assert_eq!(held(&a, &b), cids(&log));
    assert_eq!(covered(&a, &b), Some(3));
    settled(&a, &b).await;
    assert!(is_marked(&a, &c), "it was not folded since the upgrade");
    let unread = a.table().channel.parts_unread;
    assert_eq!(unread, Some([c.device.did.clone()].into()));
    daemon.shutdown().await;
}

/// B is in doubt after A's upgrade, and a person accepts that. The record says that parts of B's list
/// were not read. They are still not read then, so A reads them when B is next heard, though B's root
/// did not move.
#[tokio::test(flavor = "multi_thread")]
async fn accepting_a_doubt_leaves_the_parts_of_an_older_epr_to_be_read() {
    let log = records("upgrade-accepted", 3);
    let split = Split::of(&log[..1], &[&log[1..]]);
    let (a, daemon, [b, c]) =
        with_siblings_by_hand(|a, siblings| folded_without_parts(a, siblings, &split)).await;
    let did = &b.device.did;
    let recorded = a.table().channel.parts_unread;
    assert_eq!(recorded, Some([did.clone(), c.device.did.clone()].into()));
    let request = request(&a, shown(&a, did));
    let said = "env:parts_unread=true".to_string();
    assert!(request.shown.slots().contains(&said));
    assert_eq!(refusal(&a, &request).await, None);
    assert!(!is_marked(&a, &b));
    assert_eq!(a.table().channel.parts_unread, recorded);
    assert_eq!(held(&a, &b), cids(&log[..1]));

    b.says(2, &b.split.serve(&split)).await;
    heard_whole(&a, &b, 2).await;
    assert_eq!(held(&a, &b), cids(&log));
    let unread = a.table().channel.parts_unread;
    assert_eq!(unread, Some([c.device.did.clone()].into()));
    // B did not answer since, so the whole fold leaves it marked again.
    assert!(a.table().channel.accepted.is_empty());
    daemon.shutdown().await;
}

/// The daemon was started again before it had folded B whole, and a person had accepted the doubt.
/// That stays accepted, and B's parts are read all the same.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_after_an_upgrade_still_reads_the_parts_of_an_unchanged_root() {
    let log = records("upgrade-again", 3);
    let split = Split::of(&log[..1], &[&log[1..]]);
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|a, siblings| {
        folded_without_parts(a, siblings, &split);
        let mut table = a.table();
        table.channel.parts_unread = Some([siblings[0].device.did.clone()].into());
        table.save(a.state.path()).expect("saves");
    })
    .await;
    assert!(!is_marked(&a, &b));
    b.says(2, &b.split.serve(&split)).await;
    heard_whole(&a, &b, 2).await;
    assert_eq!(held(&a, &b), cids(&log));
    assert_eq!(covered(&a, &b), Some(3));
    settled(&a, &b).await;
    assert_eq!(a.table().channel.parts_unread, Some(Default::default()));
    daemon.shutdown().await;
}

/// A part that is only late is counted, and B stays in doubt until a later head brings it. The parts
/// have half of a fold's 30 s, so this takes more than 15 s.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_part_is_counted_and_leaves_the_device_in_doubt() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, _| {}).await;
    let log = records("late", 3);
    let root = b
        .split
        .serve(&Split::of(&log[..1], &[&log[1..2], &log[2..]]));
    b.answers(1, &root);
    let late = b.split.list(&log[2..]).expect("a part");
    *b.split.stalled.lock().expect("stalled") = Some(late);
    b.says(1, &root).await;
    tokio::time::timeout(Duration::from_secs(60), async {
        while a.table().channel.fold_failures == 0 {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the late part is counted");
    let failure = a.table().channel.last_fold_failure.expect("a failure");
    assert!(failure.reason.contains("in time"), "{failure:?}");
    assert_eq!(held(&a, &b), cids(&log[..2]));
    assert!(is_marked(&a, &b));
    assert_eq!(covered(&a, &b), None);

    *b.split.stalled.lock().expect("stalled") = None;
    b.answers(2, &root);
    b.says(2, &root).await;
    heard_whole(&a, &b, 2).await;
    assert_eq!(held(&a, &b), cids(&log));
    settled(&a, &b).await;
    daemon.shutdown().await;
}

/// With no parts, A asks what it always asked. Then the same records are split: none is lost, none
/// is there twice, and one that stands in both lists counts once.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_that_moves_into_a_part_or_stands_in_both_lists_counts_once() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, _| {}).await;
    let log = records("moves", 6);
    b.says(1, &b.split.serve(&Split::of(&log[..5], &[]))).await;
    heard_whole(&a, &b, 1).await;
    let lists = std::mem::take(&mut *b.desk.lists.lock().expect("lists"));
    let root = eprfs_core::TreePath::root().to_string();
    let (root, channel) = (root.as_str(), "channel");
    let events = [root, channel, "channel/events"];
    let nacks = [root, channel, "channel/nacks"];
    let binding = [root, channel];
    assert_eq!(lists, [&events[..], &nacks, &binding].concat());

    // Records 0 to 2 move, 3 is in both, 4 stays, and 5 is new and in both.
    let split = Split::of(&log[3..], &[&log[..4], &log[5..]]);
    b.says(2, &b.split.serve(&split)).await;
    heard_whole(&a, &b, 2).await;
    assert_eq!(held(&a, &b), cids(&log));
    assert_eq!(covered(&a, &b), Some(6));

    // All of it back in one list again.
    b.says(3, &b.split.serve(&Split::of(&log, &[]))).await;
    heard_whole(&a, &b, 3).await;
    assert_eq!((held(&a, &b).len(), covered(&a, &b)), (6, Some(6)));
    daemon.shutdown().await;
}

/// A part that is named and not served leaves the fold incomplete. What the other lists hold is
/// kept, a stop in a part too. Once it is served, only that part is still to be listed.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_part_leaves_the_fold_incomplete_until_it_is_served() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, _| {}).await;
    let mut log = records("missing", 5);
    log.push(event_with("dev-landing@1", "halt", vec!["env:n=1".into()]));
    let whole = b.split.serve(&Split::of(&log[..1], &[]));
    b.answers(1, &whole);
    b.says(1, &whole).await;
    heard_whole(&a, &b, 1).await;
    settled(&a, &b).await;
    b.desk.answer(Reply::NoHead);

    let split = Split::of(&log[..2], &[&log[2..3], &log[3..4], &log[4..]]);
    let root = b.split.serve(&split);
    let missing = b.split.list(&log[3..4]).expect("a part");
    b.split.lose(&missing);
    drop(listed(&b));
    b.says(2, &root).await;
    let without = cids(&[&log[..3], &log[4..]].concat());
    eventually("the other lists are folded", || held(&a, &b) == without).await;
    eventually("the failure is counted", || {
        a.table().channel.fold_failures == 1
    })
    .await;
    let table = a.table();
    let head = &table.devices[&b.device.did];
    assert_eq!((head.seq, covered(&a, &b)), (1, Some(1)));
    assert!(is_marked(&a, &b), "no reader says that no stop stands");
    let failure = table.channel.last_fold_failure.expect("a failure");
    assert!(failure.reason.contains("channel/parts/1"), "{failure:?}");
    let asked = listed(&b);
    for part in 0..3 {
        assert_eq!(asked(&format!("channel/parts/{part}")), 1, "{part}");
    }

    b.split.list(&log[3..4]).expect("it is served again");
    b.says(3, &root).await;
    heard_whole(&a, &b, 3).await;
    assert_eq!(held(&a, &b), cids(&log));
    assert_eq!(covered(&a, &b), Some(6));
    let asked = listed(&b);
    let again = [0, 1, 2].map(|part| asked(&format!("channel/parts/{part}")));
    assert_eq!(again, [0, 1, 0]);
    daemon.shutdown().await;
}

/// A policy change at the sender cuts its parts anew.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_part_is_listed_again_and_an_unchanged_one_is_not() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, _| {}).await;
    let log = records("changed", 6);
    let split = Split::of(&log[..1], &[&log[1..2], &log[2..4]]);
    b.says(1, &b.split.serve(&split)).await;
    heard_whole(&a, &b, 1).await;
    assert_eq!(held(&a, &b), cids(&log[..4]));
    drop(listed(&b));

    let changed = [&log[1..2], &log[4..]].concat();
    let split = Split::of(&log[..1], &[&changed, &log[2..4]]);
    b.says(2, &b.split.serve(&split)).await;
    heard_whole(&a, &b, 2).await;
    assert_eq!(held(&a, &b), cids(&log));
    assert_eq!(covered(&a, &b), Some(6));
    let asked = listed(&b);
    let again = [0, 1].map(|part| asked(&format!("channel/parts/{part}")));
    assert_eq!((again, asked("channel/events")), ([1, 0], 0));
    daemon.shutdown().await;
}

/// Parts that are not named 0, 1, 2 … are not read, and the fold is incomplete. `channel/events` is
/// folded all the same.
#[tokio::test(flavor = "multi_thread")]
async fn parts_with_a_gap_or_another_name_are_refused() {
    let (a, daemon, [b, _c]) = with_siblings_by_hand(|_, _| {}).await;
    let log = records("gap", 8);
    let too_many: Vec<String> = (0..=eprfs_peer::MAX_CHANNEL_PARTS)
        .map(|n| n.to_string())
        .collect();
    let cases = [
        vec!["0".to_string(), "2".into()],
        vec!["1".into()],
        vec!["0".into(), "01".into()],
        vec!["0".into(), "+1".into()],
        vec!["0".into(), "one".into()],
        too_many,
    ];
    let cases_count = cases.len();
    for (n, names) in (1..).zip(cases) {
        let split = Split {
            events: log[..n].to_vec(),
            parts: names
                .iter()
                .map(|name| (name.clone(), log[7..].to_vec()))
                .collect(),
        };
        let seq = u64::try_from(n).expect("small");
        b.says(seq, &b.split.serve(&split)).await;
        eventually("the refusal is counted", || {
            a.table().channel.fold_failures_invalid == seq
        })
        .await;
        assert_eq!(held(&a, &b), cids(&log[..n]), "{names:?}");
        assert!(!a.table().devices.contains_key(&b.device.did), "{names:?}");
    }
    let split = Split::of(&log[..cases_count], &[&log[7..]]);
    b.says(9, &b.split.serve(&split)).await;
    heard_whole(&a, &b, 9).await;
    assert!(held(&a, &b).is_superset(&cids(&log[7..])));
    daemon.shutdown().await;
}
