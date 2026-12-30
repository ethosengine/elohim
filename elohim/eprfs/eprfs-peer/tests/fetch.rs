//! The sibling fetch (artifact-store design §3.b): a device draws a derivation artifact one of its
//! person's other devices holds, manifest first and capped, every chunk verified before it is
//! stored, the manifest stored last, and the install read whole-blob verified; every other outcome
//! is a typed `FetchGap`.
//!
//! Holders here are either a real tier with an artifact mount (E3's `serve-blob`, which records
//! what it served) or a scripted tier that answers the same frames and can stall, trickle, corrupt
//! a chunk or hang up, and counts what it was asked.

mod support;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use elohim_epr::profile::ByteProfile;
use elohim_epr_rea::{atom_cid, AgentRef, FlowEvent, FlowStore, MemoryFlowStore, ReaVerb};
use eprfs_core::{
    BlobCid, BlobPresence, DerivationBasis, DerivationKey, DerivationRecord, EprfsStorage,
    ItemAbsence, KeyInput, MethodDescriptor, ReachReason, ReachRefusal, TreePath, Witness,
};
use eprfs_peer::{
    bind, channel_tier_id, fetch_artifact, install_fetched, key_cid, open_payload_store,
    put_local_blob, put_method_record, resolve_holders, stream_local_blob, BlobMount, ChannelStore,
    DeviceScope, DrawOutcome, FetchBudget, FetchGap, FetchTransport, FetchedArtifact, Holder,
    LocalBlobContext, PeerKey, Rules, ServedDraw, SiblingRecord, TierAnswer, TierLimits,
    TierProtocol, TierRequest, TIER_ALPN,
};
use eprfs_storage::{put_tier_blob, MemoryStorage, TierBlobChunk, TierBlobManifest};
use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr as NodeAddr};
use serde::Serialize;
use support::{binding, device, endpoint_row, genesis, loopback, peer_key, verifier, Device};
use tokio::sync::mpsc;

const WITHIN: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------------------
// fixtures
// ---------------------------------------------------------------------------

/// The person's three devices: A and B hold, C fetches.
struct Three {
    a: Device,
    b: Device,
    c: Device,
    key_a: PeerKey,
    key_b: PeerKey,
    key_c: PeerKey,
    rows: Vec<elohim_epr_rea::ParticipantRow>,
    /// The peer key directories of A, B and C, in that order.
    _dirs: Vec<tempfile::TempDir>,
}

fn three() -> Three {
    let (a, b, c) = (
        device("DeviceA", 1),
        device("DeviceB", 2),
        device("DeviceC", 3),
    );
    let (da, key_a) = peer_key();
    let (db, key_b) = peer_key();
    let (dc, key_c) = peer_key();
    let rows = vec![
        genesis(&a),
        binding(&a, &b),
        binding(&a, &c),
        endpoint_row(&a, &a, &key_a),
        endpoint_row(&a, &b, &key_b),
        endpoint_row(&a, &c, &key_c),
    ];
    Three {
        a,
        b,
        c,
        key_a,
        key_b,
        key_c,
        rows,
        _dirs: vec![da, db, dc],
    }
}

fn descriptor() -> MethodDescriptor {
    MethodDescriptor {
        name: "mesh-build".into(),
        tools: BTreeMap::from([("toolchain".to_string(), "1.96.1".to_string())]),
        flags: vec!["--bin=elohim-storage".into(), "--profile=dev".into()],
        params: None,
        exec: None,
        step: Some("mesh-build:elohim-storage".into()),
        embedder: None,
        view: Vec::new(),
        non_path_inputs: BTreeMap::new(),
        deterministic: false,
    }
}

fn key_for(closure: &str) -> DerivationKey {
    DerivationKey {
        method: descriptor().cid().expect("method"),
        input: KeyInput::Raw(BlobCid::compute_bytes(closure.as_bytes())),
    }
}

fn record(key: &DerivationKey, bytes: &[u8]) -> DerivationRecord {
    DerivationRecord {
        key: key.clone(),
        output: BlobCid::compute_bytes(bytes),
        computed_by: "a".repeat(64),
        basis: DerivationBasis::Computed,
        deterministic: false,
        witness: Witness::Attestation {
            epr: "brit-build-ref:mesh-build:elohim-storage@0000".into(),
        },
    }
}

/// Bytes the content-defined chunker cuts into several chunks.
fn artifact_bytes(seed: u64, len: usize) -> Bytes {
    let mut state = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    Bytes::from(
        (0..len)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                (state >> 33) as u8
            })
            .collect::<Vec<u8>>(),
    )
}

fn context(custodian: &str) -> LocalBlobContext {
    LocalBlobContext {
        custodian: AgentRef(custodian.to_string()),
        in_scope_of: atom_cid(&"artifact-scope").expect("scope"),
        occurred_at: "2026-11-08T12:00:00Z".into(),
        crossing: None,
    }
}

fn budget() -> FetchBudget {
    FetchBudget {
        stall: Duration::from_secs(10),
        total: Duration::from_secs(60),
        ..FetchBudget::default()
    }
}

fn payload() -> (tempfile::TempDir, Arc<dyn EprfsStorage>) {
    let dir = tempfile::tempdir().expect("payload dir");
    let store = open_payload_store(&dir.path().join("payload")).expect("payload store");
    (dir, store)
}

fn distinct(manifest: &TierBlobManifest) -> Vec<TierBlobChunk> {
    let mut seen = std::collections::BTreeSet::new();
    manifest
        .chunks
        .iter()
        .filter(|chunk| seen.insert(chunk.cid.clone()))
        .cloned()
        .collect()
}

async fn is_held(store: &dyn EprfsStorage, cid: &BlobCid) -> bool {
    matches!(store.has_blob(cid).await, Ok(BlobPresence::Local))
}

fn slots(event: &FlowEvent) -> Vec<&str> {
    event.classified_as.iter().map(String::as_str).collect()
}

fn uses(flow: &MemoryFlowStore) -> Vec<FlowEvent> {
    flow.events()
        .expect("events")
        .into_iter()
        .map(|(_, event)| event)
        .filter(|event| event.action == ReaVerb::Use)
        .collect()
}

// ---------------------------------------------------------------------------
// a real holder: a tier with an artifact mount (E3)
// ---------------------------------------------------------------------------

struct RealHolder {
    store: Arc<dyn EprfsStorage>,
    flow: MemoryFlowStore,
    mount: Arc<BlobMount>,
    served: mpsc::Receiver<ServedDraw>,
    addr: NodeAddr,
    _router: Router,
    _dir: tempfile::TempDir,
}

async fn real_holder(t: &Three, me: &Device, key: &PeerKey) -> RealHolder {
    let (dir, store) = payload();
    let (mount, served) = BlobMount::new(store.clone(), me.did.clone());
    let mount = Arc::new(mount);
    let admission = Arc::new(RwLock::new(elohim_epr_rea_admission(t)));
    let channel = Arc::new(ChannelStore::default());
    let mut policy = support::policy();
    policy["berth"]["artifacts"] = serde_json::json!({ "serves": { "mesh-build": ["steward"] }, "discloseMethod": ["mesh-build"] });
    let serves = Rules::from_policy(&policy, &eprfs_peer::ShapeRegistry::none())
        .expect("rules")
        .serves()
        .clone();
    let scope = DeviceScope::new(
        channel.clone(),
        Some(mount.clone()),
        Arc::new(RwLock::new(Some(serves))),
        admission.clone(),
    );
    let protocol = TierProtocol::with_scope(
        channel_tier_id(),
        channel,
        admission,
        TierLimits::default(),
        Arc::new(scope),
        Some(mount.clone()),
    )
    .expect("protocol");
    let endpoint = bind(key, None, vec![TIER_ALPN.to_vec()])
        .await
        .expect("bind holder");
    let addr = loopback(&endpoint);
    let router = Router::builder(endpoint)
        .accept(TIER_ALPN, protocol)
        .spawn();
    RealHolder {
        store,
        flow: MemoryFlowStore::new(),
        mount,
        served,
        addr,
        _router: router,
        _dir: dir,
    }
}

fn elohim_epr_rea_admission(t: &Three) -> eprfs_peer::Admission {
    eprfs_peer::Admission::from_roster(&t.rows, &t.a.did, &*verifier(&[&t.a, &t.b, &t.c]))
}

impl RealHolder {
    /// Put `bytes` in this holder's custody under `key`, with the method record, and index it.
    async fn put(&mut self, custodian: &str, key: &DerivationKey, bytes: Bytes) -> BlobCid {
        put_method_record(self.store.as_ref(), &descriptor())
            .await
            .expect("method record");
        let put = put_local_blob(
            self.store.as_ref(),
            &mut self.flow,
            record(key, &bytes),
            bytes,
            &context(custodian),
        )
        .await
        .expect("put");
        let events = self.flow.events().expect("events");
        let unindexed = self.mount.rebuild_from_flow(&events).await;
        assert!(unindexed.is_empty(), "{unindexed:?}");
        put.manifest_cid
    }

    fn holder(&self, device: &str, manifest: &BlobCid) -> Holder {
        Holder {
            device: device.to_string(),
            addr: self.addr.clone(),
            manifest: manifest.clone(),
        }
    }
}

// ---------------------------------------------------------------------------
// a scripted holder: the tier's frames, with faults
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct Faults {
    /// The first this many manifest asks answer that the artifact index is still warming.
    manifest_warming: usize,
    /// Every manifest ask answers established absence.
    manifest_no_record: bool,
    /// Every manifest answer waits this long first (the ask is timed on arrival).
    delay_manifest: Option<Duration>,
    /// Every chunk answer waits this long first.
    delay_chunks: Option<Duration>,
    /// The first this many payload-chunk asks to this holder are answered at once, and
    /// `delay_chunks` applies only after them. Manifest asks and a method-record ask are not
    /// counted.
    undelayed_first: usize,
    /// This chunk is answered with other bytes under its CID.
    corrupt: Option<BlobCid>,
    /// After this many chunk answers, the holder hangs up on the next chunk asked.
    hang_up_after: Option<usize>,
}

#[derive(Clone)]
struct Scripted {
    store: Arc<MemoryStorage>,
    manifest: (BlobCid, Bytes),
    /// The method record's CID, asked under the artifact like a chunk but not a payload chunk.
    method: BlobCid,
    faults: Faults,
    asked: Arc<Mutex<Vec<TierRequest>>>,
    connections: Arc<AtomicUsize>,
    answered: Arc<AtomicUsize>,
    /// Payload-chunk asks seen by this holder (not the manifest, not the method record).
    payload_asked: Arc<AtomicUsize>,
    manifest_answered: Arc<AtomicUsize>,
    manifest_answered_at: Arc<Mutex<Vec<Instant>>>,
}

impl std::fmt::Debug for Scripted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scripted").finish_non_exhaustive()
    }
}

async fn read_request(recv: &mut RecvStream) -> Option<TierRequest> {
    let mut header = [0u8; 4];
    recv.read_exact(&mut header).await.ok()?;
    let len = u32::from_be_bytes(header) as usize;
    let mut body = vec![0u8; len];
    recv.read_exact(&mut body).await.ok()?;
    serde_ipld_dagcbor::from_slice(&body).ok()
}

async fn write_answer(send: &mut SendStream, answer: &TierAnswer) {
    let body = serde_ipld_dagcbor::to_vec(answer).expect("encode");
    let mut frame = u32::try_from(body.len())
        .expect("small")
        .to_be_bytes()
        .to_vec();
    frame.extend_from_slice(&body);
    let _ = send.write_all(&frame).await;
    let _ = send.finish();
}

impl Scripted {
    async fn answer(&self, connection: Connection, mut send: SendStream, mut recv: RecvStream) {
        let Some(request) = read_request(&mut recv).await else {
            return;
        };
        self.asked.lock().expect("asked").push(request.clone());
        let answer = match &request {
            TierRequest::Manifest { .. } | TierRequest::Record { cid: None, .. } => {
                self.manifest_answered_at
                    .lock()
                    .expect("manifest attempt times")
                    .push(Instant::now());
                if let Some(delay) = self.faults.delay_manifest {
                    tokio::time::sleep(delay).await;
                }
                let answered = self.manifest_answered.fetch_add(1, Ordering::SeqCst);
                let reason = if answered < self.faults.manifest_warming {
                    Some(ReachReason::IndexWarming)
                } else if self.faults.manifest_no_record {
                    Some(ReachReason::NoRecord)
                } else {
                    None
                };
                if let Some(reason) = reason {
                    TierAnswer::Unanswered {
                        cid: self.manifest.0.clone(),
                        path: TreePath::root(),
                        why: ItemAbsence::refused(
                            &channel_tier_id(),
                            ReachRefusal::new(
                                reason,
                                Some(format!("manifest:{}", self.manifest.0)),
                            ),
                        ),
                    }
                } else {
                    TierAnswer::Blob {
                        cid: self.manifest.0.clone(),
                        bytes: self.manifest.1.clone(),
                    }
                }
            }
            TierRequest::Blob { cid, .. } | TierRequest::Record { cid: Some(cid), .. } => {
                let answered = self.answered.fetch_add(1, Ordering::SeqCst) + 1;
                if self
                    .faults
                    .hang_up_after
                    .is_some_and(|limit| answered > limit)
                {
                    connection.close(VarInt::from_u32(9), b"hung up");
                    return;
                }
                let undelayed = *cid != self.method
                    && self.payload_asked.fetch_add(1, Ordering::SeqCst)
                        < self.faults.undelayed_first;
                if let Some(delay) = self.faults.delay_chunks.filter(|_| !undelayed) {
                    tokio::time::sleep(delay).await;
                }
                let bytes = self
                    .store
                    .fetch_blob(cid, eprfs_core::FetchPolicy::LocalOnly)
                    .await
                    .expect("scripted holder holds every chunk")
                    .bytes;
                let bytes = if self.faults.corrupt.as_ref() == Some(cid) {
                    Bytes::from(vec![0u8; bytes.len()])
                } else {
                    bytes
                };
                TierAnswer::Blob {
                    cid: cid.clone(),
                    bytes,
                }
            }
            _ => TierAnswer::Failed {
                reason: "scripted".into(),
            },
        };
        write_answer(&mut send, &answer).await;
    }

    fn chunk_asks(&self) -> Vec<BlobCid> {
        self.asked
            .lock()
            .expect("asked")
            .iter()
            .filter_map(|request| match request {
                TierRequest::Blob { cid, .. } | TierRequest::Record { cid: Some(cid), .. } => {
                    Some(cid.clone())
                }
                _ => None,
            })
            .collect()
    }

    fn manifest_asks(&self) -> usize {
        self.asked
            .lock()
            .expect("asked")
            .iter()
            .filter(|request| {
                matches!(
                    request,
                    TierRequest::Manifest { .. } | TierRequest::Record { cid: None, .. }
                )
            })
            .count()
    }

    fn manifest_attempt_times(&self) -> Vec<Instant> {
        self.manifest_answered_at
            .lock()
            .expect("manifest attempt times")
            .clone()
    }
}

impl ProtocolHandler for Scripted {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        self.connections.fetch_add(1, Ordering::SeqCst);
        let mut streams = tokio::task::JoinSet::new();
        while let Ok((send, recv)) = connection.accept_bi().await {
            let this = self.clone();
            let connection = connection.clone();
            streams.spawn(async move { this.answer(connection, send, recv).await });
        }
        while streams.join_next().await.is_some() {}
        Ok(())
    }
}

/// An artifact held in memory: its chunks, manifest bytes and CID.
struct Held {
    store: Arc<MemoryStorage>,
    manifest_cid: BlobCid,
    manifest_bytes: Bytes,
    manifest: TierBlobManifest,
    bytes: Bytes,
}

async fn held_artifact(key: &DerivationKey, bytes: Bytes) -> Held {
    let store = Arc::new(MemoryStorage::default());
    let put = put_tier_blob(store.as_ref(), record(key, &bytes), bytes.clone())
        .await
        .expect("put");
    let manifest_bytes = store
        .fetch_blob(&put.manifest_cid, eprfs_core::FetchPolicy::LocalOnly)
        .await
        .expect("manifest")
        .bytes;
    Held {
        store,
        manifest_cid: put.manifest_cid,
        manifest_bytes,
        manifest: put.manifest,
        bytes,
    }
}

struct Running {
    tier: Scripted,
    addr: NodeAddr,
    _router: Router,
    _key: tempfile::TempDir,
}

async fn scripted(held: &Held, faults: Faults) -> Running {
    let (dir, key) = peer_key();
    let (tier, addr, router) = scripted_as(&key, held, faults).await;
    Running {
        tier,
        addr,
        _router: router,
        _key: dir,
    }
}

/// A scripted holder at the node `key` names, as an admitted device's own.
async fn scripted_as(key: &PeerKey, held: &Held, faults: Faults) -> (Scripted, NodeAddr, Router) {
    let tier = Scripted {
        store: held.store.clone(),
        manifest: (held.manifest_cid.clone(), held.manifest_bytes.clone()),
        method: held.manifest.record.key.method.clone(),
        faults,
        asked: Arc::default(),
        connections: Arc::default(),
        answered: Arc::default(),
        payload_asked: Arc::default(),
        manifest_answered: Arc::default(),
        manifest_answered_at: Arc::default(),
    };
    let endpoint = bind(key, None, vec![TIER_ALPN.to_vec()])
        .await
        .expect("bind scripted");
    let addr = loopback(&endpoint);
    let router = Router::builder(endpoint)
        .accept(TIER_ALPN, tier.clone())
        .spawn();
    (tier, addr, router)
}

impl Running {
    fn holder(&self, device: &str, manifest: &BlobCid) -> Holder {
        Holder {
            device: device.to_string(),
            addr: self.addr.clone(),
            manifest: manifest.clone(),
        }
    }
}

async fn fetcher(key: &PeerKey) -> Endpoint {
    bind(key, None, vec![]).await.expect("bind fetcher")
}

async fn within<T>(what: &str, future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(WITHIN, future)
        .await
        .unwrap_or_else(|_| panic!("{what} within {WITHIN:?}"))
}

// ---------------------------------------------------------------------------
// tests
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn index_warming_retries_within_the_existing_fetch_deadline_and_draws() {
    let t = three();
    let key = key_for("warming-then-ready");
    let held = held_artifact(&key, artifact_bytes(9, 1024)).await;
    let server = scripted(
        &held,
        Faults {
            manifest_warming: 2,
            ..Faults::default()
        },
    )
    .await;
    let endpoint = fetcher(&t.key_c).await;
    let (_dir, store) = payload();

    fetch_artifact(
        &endpoint,
        store.as_ref(),
        &key,
        &held.manifest.record.output,
        &[server.holder(&t.a.did, &held.manifest_cid)],
        &budget(),
    )
    .await
    .expect("the same holder becomes ready inside the existing bound");

    assert_eq!(server.tier.manifest_asks(), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_record_is_not_retried() {
    let t = three();
    let key = key_for("established-absence");
    let held = held_artifact(&key, artifact_bytes(10, 1024)).await;
    let server = scripted(
        &held,
        Faults {
            manifest_no_record: true,
            ..Faults::default()
        },
    )
    .await;
    let endpoint = fetcher(&t.key_c).await;
    let (_dir, store) = payload();

    let gap = fetch_artifact(
        &endpoint,
        store.as_ref(),
        &key,
        &held.manifest.record.output,
        &[server.holder(&t.a.did, &held.manifest_cid)],
        &budget(),
    )
    .await
    .expect_err("established absence remains a refusal");

    assert!(matches!(gap, FetchGap::Refused { .. }), "{gap:?}");
    assert_eq!(server.tier.manifest_asks(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn index_warming_retries_are_spaced_and_stay_within_the_existing_deadline() {
    let t = three();
    let key = key_for("warming-past-bound");
    let held = held_artifact(&key, artifact_bytes(11, 1024)).await;
    let server = scripted(
        &held,
        Faults {
            manifest_warming: usize::MAX,
            ..Faults::default()
        },
    )
    .await;
    let endpoint = fetcher(&t.key_c).await;
    let (_dir, store) = payload();
    // The outcome is IndexWarming only once a first warming answer has reached the fetch before its
    // deadline; a deadline that passes first is DeadlineExceeded, by design. The budget is wide
    // enough that the first answer cannot lose that race to connect time on a loaded gate host (dev's
    // 30 ms budget did, 2026-11-27, backlog row 125), and nothing below depends on how fast the host is.
    let budget = FetchBudget {
        stall: Duration::from_secs(5),
        total: Duration::from_secs(5),
        ..FetchBudget::default()
    };
    let started = Instant::now();

    let gap = fetch_artifact(
        &endpoint,
        store.as_ref(),
        &key,
        &held.manifest.record.output,
        &[server.holder(&t.a.did, &held.manifest_cid)],
        &budget,
    )
    .await
    .expect_err("warming cannot extend the fetch deadline");

    assert_eq!(gap, FetchGap::IndexWarming);
    assert_eq!(gap.kind(), "index-warming");
    assert_eq!(gap.to_string(), "the sibling is still indexing");
    // The retry never sleeps past the deadline: it gives up when the next wait would cross it, so the
    // fetch ends near the deadline, never a further wait (up to 2 s) after it. The slack is loose on
    // purpose: it covers scheduling and the last round trip on a loaded host, and still catches a wait
    // slept across the deadline.
    let elapsed = started.elapsed();
    assert!(
        elapsed <= budget.total + Duration::from_millis(500),
        "{elapsed:?} past {:?}",
        budget.total
    );
    // The waits double from 50 ms to a 2 s cap: 50, 100, 200, 400, 800, 1600 fit in 5 s and the next
    // does not, so at most 7 asks, whatever the host's speed, because a sleep never returns early. A
    // fixed small delay would make hundreds. There is no lower bound on the count: a slow host asks
    // fewer times, and that is not a failure. Each gap is at least its scheduled wait.
    let attempts = server.tier.manifest_attempt_times();
    assert!(
        (1..=7).contains(&attempts.len()),
        "expected a few backed-off asks, got {}: {attempts:?}",
        attempts.len()
    );
    for (i, pair) in attempts.windows(2).enumerate() {
        let wait = (Duration::from_millis(50) * 2u32.pow(u32::try_from(i).expect("few attempts")))
            .min(Duration::from_secs(2));
        assert!(
            pair[1].duration_since(pair[0]) >= wait,
            "ask {} came {:?} after the one before, under its {wait:?} wait: {attempts:?}",
            i + 1,
            pair[1].duration_since(pair[0])
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sibling_fetches_the_closure_from_one_holder_and_records_use_against_the_holders_produce()
{
    let t = three();
    let mut a = real_holder(&t, &t.a, &t.key_a).await;
    let key = key_for("closure-at-head");
    let bytes = artifact_bytes(11, 3 * 1024 * 1024);
    let manifest = a.put(&t.a.did, &key, bytes.clone()).await;
    let produce = a
        .flow
        .events()
        .expect("events")
        .into_iter()
        .map(|(_, event)| event)
        .find(|event| event.action == ReaVerb::Produce)
        .expect("the holder's Produce");
    let output = BlobCid::compute_bytes(&bytes);

    let endpoint = fetcher(&t.key_c).await;
    let (_cdir, store) = payload();
    let fetched = within(
        "the fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &output,
            &[a.holder(&t.a.did, &manifest)],
            &budget(),
        ),
    )
    .await
    .expect("fetched");
    assert_eq!(fetched.manifest_cid, manifest);
    assert_eq!(fetched.chunks_resumed, 0);
    assert_eq!(fetched.chunks_fetched, distinct(&fetched.manifest).len());
    assert_eq!(fetched.wasted, 0);
    assert!(
        is_held(store.as_ref(), &manifest).await,
        "the manifest is stored last, and stored"
    );

    let dest_dir = tempfile::tempdir().expect("dest");
    let dest = dest_dir.path().join("mesh-bin/elohim-storage");
    let mut flow = MemoryFlowStore::new();
    install_fetched(
        store.as_ref(),
        &mut flow,
        &fetched,
        &context(&t.c.did),
        &dest,
    )
    .await
    .expect("installed");
    assert_eq!(
        std::fs::read(&dest).expect("installed bytes"),
        bytes.to_vec()
    );

    // The fetcher's one Use draws the very resource the holder's Produce produced.
    let used = uses(&flow);
    assert_eq!(used.len(), 1, "{used:?}");
    let draw = &used[0];
    assert_eq!(draw.resource, produce.resource);
    assert_eq!(draw.receiver, AgentRef(t.c.did.clone()));
    let draw_slots = slots(draw);
    for slot in [
        "draw:hit",
        "copy:self",
        "basis:sibling",
        &format!("fetched-from:{}", t.a.did),
        "wasted:0",
    ] {
        assert!(draw_slots.contains(&slot), "{slot} in {draw_slots:?}");
    }
    assert!(
        !draw_slots.iter().any(|slot| slot.starts_with("measure:")),
        "the install Use never crosses"
    );

    // And the holder recorded serving it to the fetcher.
    let served = within("the holder's serve record", a.served.recv())
        .await
        .expect("a draw");
    assert_eq!(served.requester, t.c.did);
    assert_eq!(served.artifact, output);
    assert_eq!(served.outcome, DrawOutcome::Completed);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_fetch_draws_one_artifact_over_one_connection() {
    let t = three();
    let key = key_for("closure-at-head");
    // A real holder: one connection is one serve session, recorded once as completed.
    let mut a = real_holder(&t, &t.a, &t.key_a).await;
    let bytes = artifact_bytes(12, 5 * 1024 * 1024);
    let manifest = a.put(&t.a.did, &key, bytes.clone()).await;
    let output = BlobCid::compute_bytes(&bytes);
    let endpoint = fetcher(&t.key_c).await;
    let (_cdir, store) = payload();
    let fetched = within(
        "the fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &output,
            &[a.holder(&t.a.did, &manifest)],
            &budget(),
        ),
    )
    .await
    .expect("fetched");
    assert!(fetched.chunks_fetched > 1, "a multi-chunk artifact");
    let served = within("the holder's serve record", a.served.recv())
        .await
        .expect("a draw");
    assert_eq!(served.outcome, DrawOutcome::Completed);
    assert_eq!(served.chunks, served.of);
    // Nothing further: no partial session per chunk.
    tokio::time::sleep(Duration::from_millis(500)).await;
    a.mount
        .sweep_idle(Instant::now() + Duration::from_secs(3600));
    assert!(
        a.served.try_recv().is_err(),
        "exactly one serve-blob session"
    );

    // A scripted holder counts the connections themselves.
    let held = held_artifact(&key, artifact_bytes(13, 5 * 1024 * 1024)).await;
    let b = scripted(&held, Faults::default()).await;
    let (_ddir, store) = payload();
    let output = held.manifest.record.output.clone();
    within(
        "the fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &output,
            &[b.holder(&t.b.did, &held.manifest_cid)],
            &budget(),
        ),
    )
    .await
    .expect("fetched");
    assert_eq!(b.tier.connections.load(Ordering::SeqCst), 1);
    assert_eq!(b.tier.manifest_asks(), 1);
    assert_eq!(b.tier.chunk_asks().len(), distinct(&held.manifest).len());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_fetch_resumes_only_missing_chunks_from_the_remaining_holder() {
    let t = three();
    let key = key_for("closure-at-head");
    let held = held_artifact(&key, artifact_bytes(21, 8 * 1024 * 1024)).await;
    let output = held.manifest.record.output.clone();
    let chunks = distinct(&held.manifest);
    assert!(
        chunks.len() >= 5,
        "enough chunks to interrupt: {}",
        chunks.len()
    );
    let endpoint = fetcher(&t.key_c).await;
    let (_cdir, store) = payload();

    // Past the most this fetch accepts, nothing moves.
    let whole = scripted(&held, Faults::default()).await;
    let past = within(
        "the refused fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &output,
            &[whole.holder(&t.a.did, &held.manifest_cid)],
            &FetchBudget {
                max_bytes: Some(held.manifest.byte_len - 1),
                ..budget()
            },
        ),
    )
    .await;
    assert!(
        matches!(past, Err(FetchGap::ManifestRejected { .. })),
        "{past:?}"
    );
    for chunk in &chunks {
        assert!(!is_held(store.as_ref(), &chunk.cid).await);
    }

    // A hangs up after three chunks.
    let a = scripted(
        &held,
        Faults {
            hang_up_after: Some(3),
            ..Faults::default()
        },
    )
    .await;
    let first = within(
        "the interrupted fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &output,
            &[a.holder(&t.a.did, &held.manifest_cid)],
            &FetchBudget {
                in_flight_per_holder: 1,
                ..budget()
            },
        ),
    )
    .await;
    assert!(
        matches!(first, Err(FetchGap::NoRoute { .. })),
        "a hung-up holder is a gap: {first:?}"
    );
    assert!(
        !is_held(store.as_ref(), &held.manifest_cid).await,
        "no manifest before every chunk"
    );
    let mut already = Vec::new();
    for chunk in &chunks {
        if is_held(store.as_ref(), &chunk.cid).await {
            already.push(chunk.cid.clone());
        }
    }
    assert!(
        !already.is_empty(),
        "the interrupted fetch kept what verified"
    );
    assert!(already.len() < chunks.len());

    // B is asked for exactly the chunks still missing.
    let b = scripted(&held, Faults::default()).await;
    let fetched = within(
        "the resumed fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &output,
            &[b.holder(&t.b.did, &held.manifest_cid)],
            &budget(),
        ),
    )
    .await
    .expect("resumed");
    assert_eq!(fetched.chunks_resumed, already.len());
    assert_eq!(fetched.chunks_fetched, chunks.len() - already.len());
    let asked = b.tier.chunk_asks();
    assert_eq!(asked.len(), chunks.len() - already.len());
    assert!(
        asked.iter().all(|cid| !already.contains(cid)),
        "nothing held is asked again"
    );
    assert!(is_held(store.as_ref(), &held.manifest_cid).await);
    let dest = tempfile::tempdir().expect("dest");
    let mut flow = MemoryFlowStore::new();
    install_fetched(
        store.as_ref(),
        &mut flow,
        &fetched,
        &context(&t.c.did),
        &dest.path().join("bin"),
    )
    .await
    .expect("installed");
    assert_eq!(
        std::fs::read(dest.path().join("bin")).unwrap(),
        held.bytes.to_vec()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_trickling_holder_is_abandoned_on_the_total_deadline_and_the_chunk_re_raced() {
    let t = three();
    let key = key_for("closure-at-head");
    let held = held_artifact(&key, artifact_bytes(31, 6 * 1024 * 1024)).await;
    let output = held.manifest.record.output.clone();
    let endpoint = fetcher(&t.key_c).await;

    // A trickles past the stall bound; its chunks are re-raced to B, which finishes.
    let a = scripted(
        &held,
        Faults {
            delay_chunks: Some(Duration::from_secs(3)),
            ..Faults::default()
        },
    )
    .await;
    let b = scripted(&held, Faults::default()).await;
    let (_cdir, store) = payload();
    let started = Instant::now();
    let fetched = within(
        "the re-raced fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &output,
            &[
                a.holder(&t.a.did, &held.manifest_cid),
                b.holder(&t.b.did, &held.manifest_cid),
            ],
            &FetchBudget {
                stall: Duration::from_millis(500),
                total: Duration::from_secs(20),
                ..FetchBudget::default()
            },
        ),
    )
    .await
    .expect("re-raced");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "not held up by the trickler"
    );
    let a_asked = a.tier.chunk_asks();
    assert!(!a_asked.is_empty(), "A was asked first");
    let b_asked = b.tier.chunk_asks();
    assert!(
        a_asked.iter().all(|cid| b_asked.contains(cid)),
        "every chunk A trickled was re-raced to B"
    );
    assert!(fetched.fetched_from.contains(&t.b.did));
    assert_eq!(fetched.chunks_fetched, distinct(&held.manifest).len());

    // Alone, a trickler that answers within the stall bound runs out the total deadline: a typed
    // gap naming what is held, never a partial install.
    //
    // The window, by construction (backlog row 168: CI eprfs #283 saw "0 of 6291456" when a sleep
    // sat in front of the first chunk and a loaded runner spent the rest of the deadline). The
    // fetch is keyed, so no method record is asked (`accept_manifest` asks one only without a
    // key). The holder answers its first payload chunk at once and waits `delay` before every
    // later one, and at one request in flight the chunks go one at a time.
    // Lower bound: no sleep stands before the first chunk; it is held once the dial, the manifest
    // and one transfer, verify and store are done, and only those must fit in `total` (3 s).
    // Upper bound: the other `chunks` - 1 chunks each wait `delay` in turn, so holding every chunk
    // takes at least (`chunks` - 1) × `delay`. This artifact cuts into 4 distinct chunks, which
    // gives 3 × 1.5 s = 4.5 s, more than `total`, so a fast machine still stops short of the
    // whole artifact. At a 1 s delay, 3 × 1 s would only equal `total`. The assertion below
    // keeps this true if the chunker's cut ever changes.
    let delay = Duration::from_millis(1500);
    let total = Duration::from_secs(3);
    let chunks = u32::try_from(distinct(&held.manifest).len()).expect("a few chunks");
    assert!(
        delay * (chunks - 1) > total,
        "{chunks} chunks, all but the first at {delay:?}, must outlast the {total:?} deadline"
    );
    let slow = scripted(
        &held,
        Faults {
            delay_chunks: Some(delay),
            undelayed_first: 1,
            ..Faults::default()
        },
    )
    .await;
    let (_ddir, store) = payload();
    let gap = within(
        "the deadline",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &output,
            &[slow.holder(&t.a.did, &held.manifest_cid)],
            &FetchBudget {
                stall: Duration::from_secs(5),
                total,
                in_flight_per_holder: 1,
                ..FetchBudget::default()
            },
        ),
    )
    .await
    .expect_err("the deadline passes");
    match gap {
        FetchGap::DeadlineExceeded { fetched, total } => {
            assert_eq!(total, held.manifest.byte_len);
            assert!(fetched > 0 && fetched < total, "{fetched} of {total}");
        }
        other => panic!("expected DeadlineExceeded, got {other:?}"),
    }
    assert!(!is_held(store.as_ref(), &held.manifest_cid).await);

    // The total is counted from fetch entry, not from the accepted manifest (backlog row 168):
    // the dial and the manifest are charged to it. The holder waits `manifest_delay` before its
    // manifest answer and `chunk_delay` before every chunk answer, one chunk at a time, under
    // `entry_total`.
    // From entry: the manifest is answered after at least 1 s, and the dial and the manifest
    // have until 3.5 s to be accepted, 2.5 s of slack for a loaded machine; the first chunk
    // cannot arrive before 1 s + 3 s = 4 s, past the deadline. So the deadline passes in the
    // chunk phase with the manifest's length known and nothing held: exactly `fetched` 0 of
    // `byte_len`. A slow machine only makes the chunk later.
    // From the manifest instead: accepted at t, the deadline would fall at t + 3.5 s and the
    // first chunk arrive at t + 3 s, so it would be counted and `fetched` would be one chunk,
    // not 0.
    let manifest_delay = Duration::from_secs(1);
    let chunk_delay = Duration::from_secs(3);
    let entry_total = Duration::from_millis(3500);
    assert!(
        manifest_delay < entry_total,
        "the manifest is accepted before the deadline"
    );
    assert!(
        manifest_delay + chunk_delay > entry_total,
        "from entry, no chunk can arrive before the deadline"
    );
    assert!(
        chunk_delay < entry_total,
        "from the manifest, a chunk would arrive before the deadline"
    );
    let late = scripted(
        &held,
        Faults {
            delay_manifest: Some(manifest_delay),
            delay_chunks: Some(chunk_delay),
            ..Faults::default()
        },
    )
    .await;
    let (_edir, store) = payload();
    let gap = within(
        "the deadline counted from entry",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &output,
            &[late.holder(&t.a.did, &held.manifest_cid)],
            &FetchBudget {
                stall: Duration::from_secs(5),
                total: entry_total,
                in_flight_per_holder: 1,
                ..FetchBudget::default()
            },
        ),
    )
    .await
    .expect_err("the deadline passes");
    match gap {
        FetchGap::DeadlineExceeded { fetched, total } => {
            assert_eq!(total, held.manifest.byte_len, "the manifest was accepted");
            assert_eq!(fetched, 0, "the manifest's wait was charged to the total");
        }
        other => panic!("expected DeadlineExceeded, got {other:?}"),
    }
    assert_eq!(late.tier.manifest_asks(), 1);
    assert!(!is_held(store.as_ref(), &held.manifest_cid).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_oversized_manifest_is_refused_before_any_chunk_moves() {
    let t = three();
    let key = key_for("closure-at-head");
    let held = held_artifact(&key, artifact_bytes(41, 3 * 1024 * 1024)).await;
    let a = scripted(&held, Faults::default()).await;
    let endpoint = fetcher(&t.key_c).await;
    let (_cdir, store) = payload();
    let gap = within(
        "the refusal",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &held.manifest.record.output,
            &[a.holder(&t.a.did, &held.manifest_cid)],
            &FetchBudget {
                manifest_cap: 64,
                ..budget()
            },
        ),
    )
    .await
    .expect_err("refused");
    match &gap {
        FetchGap::ManifestTooLarge { len, cap } => {
            assert_eq!(*cap, 64);
            assert!(*len > 64);
        }
        other => panic!("expected ManifestTooLarge, got {other:?}"),
    }
    assert!(gap.to_string().contains("no chunk moved"), "{gap}");
    assert!(a.tier.chunk_asks().is_empty(), "no chunk was asked");
    for chunk in &held.manifest.chunks {
        assert!(!is_held(store.as_ref(), &chunk.cid).await);
    }
    assert!(!is_held(store.as_ref(), &held.manifest_cid).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn two_holders_with_different_outputs_for_one_key_is_a_mismatch_not_a_fetch() {
    let key = key_for("closure-at-head");
    let x = held_artifact(&key, artifact_bytes(51, 300 * 1024)).await;
    let y = held_artifact(&key, artifact_bytes(52, 300 * 1024)).await;
    let records = vec![
        SiblingRecord {
            family: None,
            requires: None,
            key: key_cid(&key).unwrap(),
            device: "did:key:zDeviceA".into(),
            output: x.manifest.record.output.clone(),
            manifest: x.manifest_cid.clone(),
        },
        SiblingRecord {
            family: None,
            requires: None,
            key: key_cid(&key).unwrap(),
            device: "did:key:zDeviceB".into(),
            output: y.manifest.record.output.clone(),
            manifest: y.manifest_cid.clone(),
        },
    ];
    let gap =
        resolve_holders(&key_cid(&key).unwrap(), &records, "self", None).expect_err("a mismatch");
    let mut expected = vec![
        x.manifest.record.output.clone(),
        y.manifest.record.output.clone(),
    ];
    expected.sort();
    assert_eq!(gap, FetchGap::Mismatch { outputs: expected });
    assert!(gap.to_string().contains("build here"), "{gap}");

    // A device's newer record supersedes its own older one; agreement is then one fetch.
    let agreeing = vec![
        records[0].clone(),
        records[1].clone(),
        SiblingRecord {
            family: None,
            requires: None,
            key: key_cid(&key).unwrap(),
            device: "did:key:zDeviceB".into(),
            output: x.manifest.record.output.clone(),
            manifest: x.manifest_cid.clone(),
        },
    ];
    let chosen =
        resolve_holders(&key_cid(&key).unwrap(), &agreeing, "self", None).expect("one output");
    assert_eq!(chosen.output, x.manifest.record.output);
    assert_eq!(chosen.holders.len(), 2);
    assert_eq!(
        resolve_holders(&key_cid(&key).unwrap(), &[], "self", None),
        Err(FetchGap::NoRecord)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manifest_keyed_for_another_closure_is_rejected() {
    let t = three();
    let key = key_for("closure-at-head");
    let other = key_for("another-closure");
    // The holder's manifest names the same output, under another key.
    let held = held_artifact(&other, artifact_bytes(61, 2 * 1024 * 1024)).await;
    let a = scripted(&held, Faults::default()).await;
    let endpoint = fetcher(&t.key_c).await;
    let (_cdir, store) = payload();
    let gap = within(
        "the rejection",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &held.manifest.record.output,
            &[a.holder(&t.a.did, &held.manifest_cid)],
            &budget(),
        ),
    )
    .await
    .expect_err("rejected");
    match &gap {
        FetchGap::ManifestRejected { reason } => {
            assert!(reason.contains("another closure"), "{reason}");
        }
        other => panic!("expected ManifestRejected, got {other:?}"),
    }
    assert!(
        a.tier.chunk_asks().is_empty(),
        "nothing moved for another closure"
    );
    assert!(!is_held(store.as_ref(), &held.manifest_cid).await);

    // A manifest that is not the one the crossed record named is rejected too.
    let right = held_artifact(&key, artifact_bytes(62, 2 * 1024 * 1024)).await;
    let b = scripted(&right, Faults::default()).await;
    let gap = within(
        "the rejection",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &right.manifest.record.output,
            &[b.holder(&t.b.did, &held.manifest_cid)],
            &budget(),
        ),
    )
    .await
    .expect_err("rejected");
    assert!(matches!(gap, FetchGap::ManifestRejected { .. }), "{gap:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_chunk_that_fails_its_cid_is_metered_as_wasted_and_re_fetched() {
    let t = three();
    let key = key_for("closure-at-head");
    let held = held_artifact(&key, artifact_bytes(71, 4 * 1024 * 1024)).await;
    let chunks = distinct(&held.manifest);
    let bad = chunks[0].clone();
    let a = scripted(
        &held,
        Faults {
            corrupt: Some(bad.cid.clone()),
            ..Faults::default()
        },
    )
    .await;
    let b = scripted(&held, Faults::default()).await;
    let endpoint = fetcher(&t.key_c).await;
    let (_cdir, store) = payload();
    let fetched = within(
        "the fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &held.manifest.record.output,
            &[
                a.holder(&t.a.did, &held.manifest_cid),
                b.holder(&t.b.did, &held.manifest_cid),
            ],
            &budget(),
        ),
    )
    .await
    .expect("fetched");
    assert!(
        a.tier.chunk_asks().contains(&bad.cid),
        "A was asked the chunk it corrupts"
    );
    assert!(
        b.tier.chunk_asks().contains(&bad.cid),
        "the chunk was re-fetched from B"
    );
    // Metered at what actually arrived and was discarded: the corrupt chunk's whole frame.
    assert!(
        fetched.wasted >= u64::from(bad.byte_len)
            && fetched.wasted <= u64::from(bad.byte_len) + 4096,
        "wasted {} for a {}-byte chunk",
        fetched.wasted,
        bad.byte_len
    );
    let dest = tempfile::tempdir().expect("dest");
    let mut flow = MemoryFlowStore::new();
    install_fetched(
        store.as_ref(),
        &mut flow,
        &fetched,
        &context(&t.c.did),
        &dest.path().join("bin"),
    )
    .await
    .expect("installed");
    assert_eq!(
        std::fs::read(dest.path().join("bin")).unwrap(),
        held.bytes.to_vec()
    );
    let used = uses(&flow);
    assert!(
        slots(&used[0]).contains(&format!("wasted:{}", fetched.wasted).as_str()),
        "{:?}",
        used[0].classified_as
    );

    // With no other holder to ask, the corrupt chunk is a typed integrity gap.
    let (_ddir, store) = payload();
    let gap = within(
        "the gap",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &held.manifest.record.output,
            &[a.holder(&t.a.did, &held.manifest_cid)],
            &FetchBudget {
                in_flight_per_holder: 1,
                ..budget()
            },
        ),
    )
    .await
    .expect_err("no holder left");
    assert_eq!(
        gap,
        FetchGap::IntegrityFailed {
            cid: bad.cid.clone()
        }
    );
    assert!(
        !is_held(store.as_ref(), &bad.cid).await,
        "corrupt bytes are never stored"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn pure_iroh_mode_reports_a_typed_transport_gap() {
    let t = three();
    let key = key_for("closure-at-head");
    let held = held_artifact(&key, artifact_bytes(81, 600 * 1024)).await;
    let a = scripted(&held, Faults::default()).await;
    let endpoint = fetcher(&t.key_c).await;
    let (_cdir, store) = payload();
    let gap = fetch_artifact(
        &endpoint,
        store.as_ref(),
        &key,
        &held.manifest.record.output,
        &[a.holder(&t.a.did, &held.manifest_cid)],
        &FetchBudget {
            transport: FetchTransport::IrohBlobs,
            ..budget()
        },
    )
    .await
    .expect_err("no byte path");
    assert_eq!(
        gap,
        FetchGap::TransportCannotDeliver {
            mode: "iroh-blobs".into(),
            cause: None
        }
    );
    assert_eq!(gap.kind(), "transport-cannot-deliver");
    assert_eq!(
        a.tier.connections.load(Ordering::SeqCst),
        0,
        "nothing was dialled"
    );
}

/// A manifest whose derivation record carries a D7 `ext`: the shape a newer writer may send.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RecordWithExt<'a> {
    key: &'a DerivationKey,
    output: &'a BlobCid,
    computed_by: &'a str,
    basis: &'a DerivationBasis,
    deterministic: bool,
    witness: &'a Witness,
    ext: BTreeMap<String, String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ManifestWithExt<'a> {
    epoch: u32,
    profile: &'a ByteProfile,
    record: RecordWithExt<'a>,
    byte_len: u64,
    chunks: &'a [TierBlobChunk],
}

#[tokio::test(flavor = "multi_thread")]
async fn a_manifest_whose_record_carries_ext_keeps_its_cid_through_the_fetch() {
    let t = three();
    let key = key_for("closure-at-head");
    let mut held = held_artifact(&key, artifact_bytes(91, 2 * 1024 * 1024)).await;
    let record = &held.manifest.record;
    let with_ext = ManifestWithExt {
        epoch: held.manifest.epoch,
        profile: &held.manifest.profile,
        record: RecordWithExt {
            key: &record.key,
            output: &record.output,
            computed_by: &record.computed_by,
            basis: &record.basis,
            deterministic: record.deterministic,
            witness: &record.witness,
            ext: BTreeMap::from([("signedBy".to_string(), "a-newer-writer".to_string())]),
        },
        byte_len: held.manifest.byte_len,
        chunks: &held.manifest.chunks,
    };
    let bytes = Bytes::from(serde_ipld_dagcbor::to_vec(&with_ext).expect("encode"));
    let cid = BlobCid::compute(&bytes);
    assert_ne!(
        cid, held.manifest_cid,
        "the extension is part of the manifest's bytes"
    );
    held.store.insert_blob(cid.clone(), bytes.clone()).await;
    held.manifest_cid = cid.clone();
    held.manifest_bytes = bytes.clone();
    let a = scripted(&held, Faults::default()).await;
    let endpoint = fetcher(&t.key_c).await;
    let (_cdir, store) = payload();
    let fetched = within(
        "the fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &held.manifest.record.output,
            &[a.holder(&t.a.did, &cid)],
            &budget(),
        ),
    )
    .await
    .expect("fetched");
    assert_eq!(fetched.manifest_cid, cid);
    // Stored exactly as it verified: never re-encoded, so the extension and the CID survive.
    let stored = store
        .fetch_blob(&cid, eprfs_core::FetchPolicy::LocalOnly)
        .await
        .expect("stored manifest");
    assert_eq!(stored.bytes, bytes);
    let dest = tempfile::tempdir().expect("dest");
    let mut flow = MemoryFlowStore::new();
    install_fetched(
        store.as_ref(),
        &mut flow,
        &fetched,
        &context(&t.c.did),
        &dest.path().join("bin"),
    )
    .await
    .expect("installed");
    assert_eq!(
        std::fs::read(dest.path().join("bin")).unwrap(),
        held.bytes.to_vec()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_held_manifest_with_a_missing_chunk_records_an_unavailable_use() {
    let key = key_for("closure-at-head");
    let held = held_artifact(&key, artifact_bytes(101, 3 * 1024 * 1024)).await;
    let chunks = distinct(&held.manifest);
    let missing = chunks[1].clone();
    // A store holding the manifest and every chunk but one.
    let store = MemoryStorage::default();
    store
        .insert_blob(held.manifest_cid.clone(), held.manifest_bytes.clone())
        .await;
    for chunk in &chunks {
        if chunk.cid != missing.cid {
            let bytes = held
                .store
                .fetch_blob(&chunk.cid, eprfs_core::FetchPolicy::LocalOnly)
                .await
                .expect("chunk")
                .bytes;
            store.insert_blob(chunk.cid.clone(), bytes).await;
        }
    }
    let reason = format!("reason:chunk is missing: {}", missing.cid);

    // The local draw records one Use: unavailable, with its reason.
    let mut flow = MemoryFlowStore::new();
    let mut sink = |_: &TierBlobChunk, _: Bytes| Ok(());
    stream_local_blob(
        &store,
        &mut flow,
        &held.manifest_cid,
        &context("did:key:zDeviceC"),
        &mut sink,
    )
    .await
    .expect("recorded");
    let used = uses(&flow);
    assert_eq!(used.len(), 1);
    let used_slots = slots(&used[0]);
    assert!(used_slots.contains(&"draw:unavailable"), "{used_slots:?}");
    assert!(used_slots.contains(&reason.as_str()), "{used_slots:?}");

    // The install read of a fetch over it is the same unavailable Use, and installs nothing.
    let fetched = FetchedArtifact {
        manifest_cid: held.manifest_cid.clone(),
        manifest: held.manifest.clone(),
        manifest_from: "did:key:zDeviceA".into(),
        fetched_from: ["did:key:zDeviceA".to_string()].into_iter().collect(),
        chunks_fetched: chunks.len() - 1,
        chunks_resumed: 0,
        bytes_fetched: 0,
        wasted: 0,
        elapsed: Duration::ZERO,
    };
    let dest = tempfile::tempdir().expect("dest");
    let target = dest.path().join("bin");
    let mut flow = MemoryFlowStore::new();
    let gap = install_fetched(
        &store,
        &mut flow,
        &fetched,
        &context("did:key:zDeviceC"),
        &target,
    )
    .await
    .expect_err("not installed");
    assert_eq!(
        gap,
        FetchGap::IntegrityFailed {
            cid: held.manifest_cid.clone()
        }
    );
    assert!(
        !target.exists(),
        "nothing reaches the destination unverified"
    );
    assert_eq!(
        std::fs::read_dir(dest.path()).unwrap().count(),
        0,
        "no staging file is left"
    );
    let used = uses(&flow);
    assert_eq!(used.len(), 1);
    let used_slots = slots(&used[0]);
    for slot in [
        "draw:unavailable",
        "copy:self",
        "basis:sibling",
        reason.as_str(),
    ] {
        assert!(used_slots.contains(&slot), "{slot} in {used_slots:?}");
    }
}

// ---------------------------------------------------------------------------
// installation (review H1)
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread")]
async fn a_precreated_staging_link_never_receives_bytes() {
    use std::os::unix::fs::PermissionsExt;
    let key = key_for("closure-at-head");
    let held = held_artifact(&key, artifact_bytes(121, 2 * 1024 * 1024)).await;
    let fetched = FetchedArtifact {
        manifest_cid: held.manifest_cid.clone(),
        manifest: held.manifest.clone(),
        manifest_from: "did:key:zDeviceA".into(),
        fetched_from: ["did:key:zDeviceA".to_string()].into_iter().collect(),
        chunks_fetched: distinct(&held.manifest).len(),
        chunks_resumed: 0,
        bytes_fetched: held.manifest.byte_len,
        wasted: 0,
        elapsed: Duration::ZERO,
    };
    let outside = tempfile::tempdir().expect("outside");
    let victim = outside.path().join("victim");
    std::fs::write(&victim, b"the victim's own bytes").expect("victim");
    let dir = tempfile::tempdir().expect("dest dir");
    let dest = dir.path().join("elohim-storage");
    // Every name an attacker could predict, linked to the victim: the old staging sibling, and a
    // hard link too.
    std::os::unix::fs::symlink(&victim, dir.path().join(".elohim-storage.fetching")).unwrap();
    std::fs::hard_link(&victim, dir.path().join(".elohim-storage.tmp")).unwrap();

    // A failed install (a chunk missing) leaves the victim and the destination untouched.
    let partial = MemoryStorage::default();
    partial
        .insert_blob(held.manifest_cid.clone(), held.manifest_bytes.clone())
        .await;
    let mut flow = MemoryFlowStore::new();
    install_fetched(
        &partial,
        &mut flow,
        &fetched,
        &context("did:key:zDeviceC"),
        &dest,
    )
    .await
    .expect_err("a missing chunk installs nothing");
    assert_eq!(std::fs::read(&victim).unwrap(), b"the victim's own bytes");
    assert!(!dest.exists());

    // A verified install publishes a fresh executable file and still never writes the victim.
    let mut flow = MemoryFlowStore::new();
    install_fetched(
        held.store.as_ref(),
        &mut flow,
        &fetched,
        &context("did:key:zDeviceC"),
        &dest,
    )
    .await
    .expect("installed");
    assert_eq!(std::fs::read(&victim).unwrap(), b"the victim's own bytes");
    let meta = std::fs::symlink_metadata(&dest).unwrap();
    assert!(meta.file_type().is_file(), "a regular file, never a link");
    assert_eq!(
        meta.permissions().mode() & 0o777,
        0o755,
        "executable before publication"
    );
    assert_eq!(std::fs::read(&dest).unwrap(), held.bytes.to_vec());
    let mut left: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        vec![
            ".elohim-storage.fetching",
            ".elohim-storage.tmp",
            "elohim-storage"
        ],
        "no staging directory is left behind"
    );
}

// ---------------------------------------------------------------------------
// the daemon's queue (design §3.b.2; review H2, H5)
// ---------------------------------------------------------------------------

/// One device's checkout (flow store and roster), peer state and payload store, for a daemon.
struct Side {
    checkout: support::Checkout,
    state: tempfile::TempDir,
    payload: tempfile::TempDir,
}

impl Side {
    fn new(rows: &[elohim_epr_rea::ParticipantRow]) -> Side {
        let checkout = support::Checkout::new();
        let roster = elohim_epr_rea::SidecarRoster::open(checkout.dir.path(), support::HANDLE)
            .expect("roster");
        for row in rows {
            roster.append(row.clone()).expect("row");
        }
        Side {
            checkout,
            state: tempfile::tempdir().expect("state"),
            payload: tempfile::tempdir().expect("payload"),
        }
    }

    fn store(&self) -> Arc<dyn EprfsStorage> {
        open_payload_store(&self.payload.path().join("payload")).expect("payload store")
    }

    /// Where this side's daemon may install: under its payload directory only.
    fn install_root(&self) -> std::path::PathBuf {
        self.payload.path().join("mesh-bin")
    }

    async fn start(
        &self,
        t: &Three,
        me: &Device,
        key: PeerKey,
        port: u16,
        peers: Vec<NodeAddr>,
    ) -> eprfs_peer::PeerDaemon {
        let mut policy = support::policy();
        policy["berth"]["artifacts"] = serde_json::json!({ "serves": { "mesh-build": ["steward"] }, "discloseMethod": ["mesh-build"] });
        let roster = elohim_epr_rea::SidecarRoster::open(self.checkout.dir.path(), support::HANDLE)
            .expect("roster")
            .log_path()
            .to_path_buf();
        std::fs::create_dir_all(self.install_root()).expect("install root");
        eprfs_peer::PeerDaemon::start(eprfs_peer::PeerConfig {
            key,
            device: me.did.clone(),
            chain_root: t.a.did.clone(),
            flow_root: self.checkout.dir.path().to_path_buf(),
            roster,
            state_dir: self.state.path().to_path_buf(),
            rules: Rules::from_policy(&policy, &eprfs_peer::ShapeRegistry::none()).expect("rules"),
            policy: None,
            relay: None,
            listen: Some(std::net::SocketAddrV4::new(
                std::net::Ipv4Addr::LOCALHOST,
                port,
            )),
            peers,
            signer: Arc::new(me.signer()),
            verifier: verifier(&[&t.a, &t.b, &t.c]),
            log: Arc::new(|_line: &str| {}),
            payload_store: Some(self.store()),
            install: eprfs_peer::InstallScope {
                roots: vec![self.install_root()],
                mesh_bin_pool: None,
            },
            shapes: eprfs_peer::ShapeRegistry::none(),
            binding: Default::default(),
        })
        .await
        .expect("daemon starts")
    }

    fn queue(&self) -> std::path::PathBuf {
        eprfs_peer::fetch_queue_dir(self.state.path())
    }
}

fn free_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0")
        .and_then(|s| s.local_addr())
        .map(|a| a.port())
        .expect("a free port")
}

fn request_for(
    key: &DerivationKey,
    output: &BlobCid,
    holders: Vec<eprfs_peer::RequestedHolder>,
    dest: std::path::PathBuf,
) -> eprfs_peer::FetchRequest {
    eprfs_peer::FetchRequest {
        conformance_copy: false,
        update_bytes: None,
        inputs_only: false,
        document: None,
        nonce: eprfs_peer::FetchRequest::fresh_nonce(),
        authority: eprfs_peer::FetchAuthority::Derivation {
            key: key.clone(),
            key_cid: key_cid(key).expect("key cid"),
        },
        output: output.clone(),
        expect_output: None,
        holders,
        dest,
        scope: atom_cid(&"artifact-scope").expect("scope").to_string(),
        transport: FetchTransport::Tier,
        stall_s: 10,
        total_s: 30,
    }
}

/// Queue `request` in `queue` and wait for the answer that is for it.
async fn queue_and_wait(
    queue: &std::path::Path,
    request: &eprfs_peer::FetchRequest,
) -> eprfs_peer::FetchDone {
    let stem = request.stem();
    let done_path = eprfs_peer::fetch_done_path(queue, &stem);
    eprfs_peer::write_queue_file(&eprfs_peer::fetch_request_path(queue, &stem), request)
        .expect("queued");
    within("an answer", async {
        loop {
            if let Ok(bytes) = std::fs::read(&done_path) {
                if let Ok(done) = serde_json::from_slice::<eprfs_peer::FetchDone>(&bytes) {
                    let _ = std::fs::remove_file(&done_path);
                    assert_eq!(
                        done.for_request(),
                        &eprfs_peer::FetchFor::of(request),
                        "the answer names its request"
                    );
                    return done;
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn conformance_copy_leaves_a_queued_expected_fetch_of_retained_output_cold() {
    let t = three();
    let key = key_for("closure-at-head");
    let bytes = artifact_bytes(111, 3 * 1024 * 1024);
    let output = BlobCid::compute_bytes(&bytes);

    // A holds the artifact in custody before its daemon starts (a daemon-down put).
    let a_side = Side::new(&t.rows);
    let a_store = a_side.store();
    put_method_record(a_store.as_ref(), &descriptor())
        .await
        .expect("method");
    let put = put_local_blob(
        a_store.as_ref(),
        &mut a_side.checkout.store(),
        record(&key, &bytes),
        bytes.clone(),
        &context(&t.a.did),
    )
    .await
    .expect("put");
    let newer_bytes = artifact_bytes(112, 1024);
    let newer = put_local_blob(
        a_store.as_ref(),
        &mut a_side.checkout.store(),
        record(&key, &newer_bytes),
        newer_bytes,
        &context(&t.a.did),
    )
    .await
    .expect("later production retains the earlier output");
    let records = vec![
        SiblingRecord {
            family: None,
            requires: None,
            key: key_cid(&key).unwrap(),
            device: t.a.did.clone(),
            output: output.clone(),
            manifest: put.manifest_cid.clone(),
        },
        SiblingRecord {
            family: None,
            requires: None,
            key: key_cid(&key).unwrap(),
            device: t.a.did.clone(),
            output: newer.manifest.record.output.clone(),
            manifest: newer.manifest_cid,
        },
    ];
    let selection =
        resolve_holders(&key_cid(&key).unwrap(), &records, &t.c.did, Some(&output)).unwrap();
    assert_eq!(selection.holders.len(), 1);
    assert_eq!(selection.holders[0].device, t.a.did);
    let a_port = free_port();
    let a_key = PeerKey::load_or_generate(t._dirs[0].path()).expect("key a");
    let a_daemon = a_side.start(&t, &t.a, a_key, a_port, Vec::new()).await;
    let a_addr = NodeAddr::new(a_daemon.node_id()).with_ip_addr(std::net::SocketAddr::from((
        std::net::Ipv4Addr::LOCALHOST,
        a_port,
    )));

    let c_side = Side::new(&t.rows);
    let c_key = PeerKey::load_or_generate(t._dirs[2].path()).expect("key c");
    let c_daemon = c_side
        .start(&t, &t.c, c_key, free_port(), vec![a_addr])
        .await;
    let queue = c_side.queue();
    assert!(
        eprfs_peer::queue_dir_is_private(&queue),
        "the daemon made its queue 0700"
    );
    let dest = c_side.install_root().join("elohim-storage");
    let holders = vec![
        selection.holders[0].clone(),
        // A device the roster does not admit is dropped by the daemon, never dialled.
        eprfs_peer::RequestedHolder {
            device: "did:key:zStranger".into(),
            manifest: put.manifest_cid.clone(),
        },
    ];
    // A conformance run must not turn the measured subsequent draw into a local hit.
    let copy_dest = c_side.install_root().join("conformance");
    let copy = within("an isolated conformance copy", async {
        loop {
            let mut request = request_for(&key, &output, holders.clone(), copy_dest.clone());
            request.authority = eprfs_peer::FetchAuthority::Output {
                cid: output.clone(),
            };
            request.conformance_copy = true;
            match queue_and_wait(&queue, &request).await {
                done @ eprfs_peer::FetchDone::Installed { .. } => break done,
                eprfs_peer::FetchDone::Gap {
                    gap: FetchGap::Refused { .. },
                    ..
                } => tokio::time::sleep(Duration::from_millis(300)).await,
                other => panic!("conformance copy: {other:?}"),
            }
        }
    })
    .await;
    assert!(matches!(
        copy,
        eprfs_peer::FetchDone::Installed {
            chunks_resumed: 0,
            use_record: Some(_),
            ..
        }
    ));
    assert_eq!(std::fs::read(&copy_dest).unwrap(), bytes.to_vec());
    assert!(!c_side
        .checkout
        .events()
        .into_iter()
        .any(|(_, e)| e.action == ReaVerb::Produce && e.resource == *output.as_cid()));
    let mut bounded = request_for(
        &key,
        &output,
        holders.clone(),
        c_side.install_root().join("bounded"),
    );
    bounded.authority = eprfs_peer::FetchAuthority::Output {
        cid: output.clone(),
    };
    bounded.conformance_copy = true;
    bounded.update_bytes = Some(bytes.len() as u64 - 1);
    assert!(matches!(
        queue_and_wait(&queue, &bounded).await,
        eprfs_peer::FetchDone::Gap {
            gap: FetchGap::ManifestRejected { .. },
            ..
        }
    ));
    assert!(!bounded.dest.exists());
    let mut occupied = request_for(&key, &output, holders.clone(), copy_dest.clone());
    occupied.authority = eprfs_peer::FetchAuthority::Output {
        cid: output.clone(),
    };
    occupied.conformance_copy = true;
    occupied.update_bytes = Some(bytes.len() as u64);
    std::fs::write(&copy_dest, b"keep").unwrap();
    assert!(matches!(
        queue_and_wait(&queue, &occupied).await,
        eprfs_peer::FetchDone::Gap {
            gap: FetchGap::InstallRefused { .. },
            ..
        }
    ));
    assert_eq!(std::fs::read(&copy_dest).unwrap(), b"keep");
    // An occupied destination is refused before transfer. Recreate the
    // durable first chunk of an interrupted download and resume it with
    // a fresh nonce and destination, without sharing the private bytes.
    let partial = c_side
        .state
        .path()
        .join("private-fetch")
        .join(format!("update-{output}-{}", bytes.len()));
    assert!(!partial.exists());
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&partial)
            .unwrap();
        let cache = open_payload_store(&partial.join("payload")).unwrap();
        let first = &put.manifest.chunks[0].cid;
        let one = a_store
            .fetch_blob(first, eprfs_core::FetchPolicy::LocalOnly)
            .await
            .unwrap()
            .bytes;
        cache.put_blob_verified(first, one).await.unwrap();
    }
    occupied.nonce = eprfs_peer::FetchRequest::fresh_nonce();
    occupied.dest = c_side.install_root().join("resumed");
    let resumed = queue_and_wait(&queue, &occupied).await;
    assert!(
        matches!(resumed, eprfs_peer::FetchDone::Installed {chunks_resumed, chunks_fetched, ..} if chunks_resumed>0 && chunks_fetched>0),
        "{resumed:?}"
    );
    assert_eq!(std::fs::read(&occupied.dest).unwrap(), bytes.to_vec());
    assert!(!partial.exists());
    let store = c_side.store();
    assert!(!is_held(store.as_ref(), &key.method).await);
    assert!(!is_held(store.as_ref(), &put.manifest_cid).await);
    for chunk in &put.manifest.chunks {
        assert!(!is_held(store.as_ref(), &chunk.cid).await);
    }
    // A's mount indexes on its own tick; until then A refuses, which is a gap, so ask again.
    let done = within("an installed answer", async {
        loop {
            let mut request = request_for(&key, &output, holders.clone(), dest.clone());
            request.expect_output = Some(output.clone());
            match queue_and_wait(&queue, &request).await {
                done @ eprfs_peer::FetchDone::Installed { .. } => break done,
                eprfs_peer::FetchDone::Gap {
                    gap: FetchGap::Refused { .. },
                    ..
                } => tokio::time::sleep(Duration::from_millis(300)).await,
                other => panic!("expected an installed answer, got {other:?}"),
            }
        }
    })
    .await;
    match done {
        eprfs_peer::FetchDone::Installed {
            manifest,
            fetched_from,
            chunks_resumed,
            bytes_fetched,
            ..
        } => {
            assert_eq!(chunks_resumed, 0);
            assert_eq!(bytes_fetched, bytes.len() as u64);
            assert_eq!(manifest, put.manifest_cid);
            assert_eq!(fetched_from, vec![t.a.did.clone()]);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(std::fs::read(&dest).expect("installed"), bytes.to_vec());
    let installed: Vec<FlowEvent> = c_side
        .checkout
        .events()
        .into_iter()
        .map(|(_, event)| event)
        .filter(|event| {
            event.action == ReaVerb::Use && event.classified_as.iter().any(|s| s == "draw:hit")
        })
        .collect();
    assert_eq!(installed.len(), 3);
    assert_eq!(
        installed
            .iter()
            .filter(|u| u
                .classified_as
                .iter()
                .any(|s| s == "purpose:conformance-copy"))
            .count(),
        2
    );
    assert_eq!(installed[0].resource, *output.as_cid());
    // CID authority goes through the same real daemon. It must survive without a locally
    // computed key, while a contradictory pin is refused before installation.
    let mut pinned = request_for(&key, &output, holders, dest.clone());
    pinned.authority = eprfs_peer::FetchAuthority::Output {
        cid: output.clone(),
    };
    assert!(matches!(
        queue_and_wait(&queue, &pinned).await,
        eprfs_peer::FetchDone::Installed { .. }
    ));
    assert!(is_held(c_side.store().as_ref(), &key.method).await);
    pinned.nonce = eprfs_peer::FetchRequest::fresh_nonce();
    pinned.output = BlobCid::compute_bytes(b"contradictory pin");
    assert!(matches!(
        queue_and_wait(&queue, &pinned).await,
        eprfs_peer::FetchDone::Gap {
            gap: FetchGap::InstallRefused { .. },
            ..
        }
    ));
    assert_eq!(std::fs::read(&dest).unwrap(), bytes.to_vec());
    c_daemon.shutdown().await;
    a_daemon.shutdown().await;
}

/// The updater's fetch, which nobody waits for, is slow; then a session asks for a file.
#[tokio::test(flavor = "multi_thread")]
async fn a_private_copy_in_flight_gives_way_to_a_fetch_somebody_waits_for() {
    let t = three();
    let key = key_for("gives-way");
    let held = held_artifact(&key, artifact_bytes(113, 1024 * 1024)).await;
    let output = held.manifest.record.output.clone();
    let node = |n: usize| PeerKey::load_or_generate(t._dirs[n].path()).expect("key");
    let slow = Faults {
        delay_chunks: Some(Duration::from_secs(600)),
        ..Faults::default()
    };
    let (a_tier, a_addr, _a) = scripted_as(&node(0), &held, slow).await;
    let (_, b_addr, _b) = scripted_as(&node(1), &held, Faults::default()).await;
    let c_side = Side::new(&t.rows);
    let c_daemon = c_side
        .start(&t, &t.c, node(2), free_port(), vec![a_addr, b_addr])
        .await;
    let queue = c_side.queue();
    let from = |device: &str| {
        vec![eprfs_peer::RequestedHolder {
            device: device.into(),
            manifest: held.manifest_cid.clone(),
        }]
    };

    let private = c_side.install_root().join("private");
    let mut unasked = request_for(&key, &output, from(&t.a.did), private.clone());
    unasked.authority = eprfs_peer::FetchAuthority::Output {
        cid: output.clone(),
    };
    unasked.conformance_copy = true;
    (unasked.stall_s, unasked.total_s) = (500, 520);
    let unasked = {
        let queue = queue.clone();
        tokio::spawn(async move { queue_and_wait(&queue, &unasked).await })
    };
    within("the slow fetch to begin", async {
        while a_tier.chunk_asks().is_empty() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;

    let dest = c_side.install_root().join("elohim-storage");
    let asked = request_for(&key, &output, from(&t.b.did), dest.clone());
    let done = queue_and_wait(&queue, &asked).await;
    assert!(
        matches!(done, eprfs_peer::FetchDone::Installed { .. }),
        "{done:?}"
    );
    assert_eq!(std::fs::read(&dest).unwrap(), held.bytes.to_vec());
    match unasked.await.expect("the slow request is answered") {
        eprfs_peer::FetchDone::Gap {
            gap: FetchGap::InstallRefused { reason, .. },
            ..
        } => assert!(reason.contains("gave way"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert!(!private.exists());
    c_daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn conformance_copy_rejects_non_output_authority_and_mixed_requests() {
    let t = three();
    let key = key_for("conformance");
    let side = Side::new(&t.rows);
    let peer = PeerKey::load_or_generate(t._dirs[2].path()).unwrap();
    let daemon = side.start(&t, &t.c, peer, free_port(), Vec::new()).await;
    let output = BlobCid::compute_bytes(b"sample");
    let dest = side.install_root().join("copy");
    let mut derivation = request_for(&key, &output, vec![], dest.clone());
    let legacy = serde_json::to_value(&derivation).unwrap();
    assert!(legacy.get("conformanceCopy").is_none());
    assert!(legacy.get("updateBytes").is_none());
    let mut bounded = derivation.clone();
    bounded.update_bytes = Some(700);
    assert_eq!(bounded.budget().max_bytes, Some(700));
    let answer = eprfs_peer::FetchFor::of(&bounded);
    bounded.update_bytes = Some(u64::MAX);
    assert_ne!(answer, eprfs_peer::FetchFor::of(&bounded));
    assert_eq!(bounded.budget().max_bytes, Some(256 * 1024 * 1024));
    assert_eq!(
        serde_json::from_value::<eprfs_peer::FetchRequest>(legacy).unwrap(),
        derivation
    );
    derivation.conformance_copy = true;
    assert_eq!(
        serde_json::to_value(&derivation).unwrap()["conformanceCopy"],
        true
    );
    let mut variant = derivation.clone();
    variant.authority = eprfs_peer::FetchAuthority::Variant {
        key: Box::new(key.clone()),
        key_cid: key_cid(&key).unwrap(),
        requested_key: output.clone(),
        variant_set: output.clone(),
        produce: "other".into(),
        output: output.clone(),
    };
    let mut input = derivation.clone();
    input.authority = eprfs_peer::FetchAuthority::Output {
        cid: output.clone(),
    };
    let mut unsupported = input.clone();
    unsupported.transport = FetchTransport::IrohBlobs;
    let mut pin = input.clone();
    pin.expect_output = Some(output.clone());
    let mut document = input.clone();
    document.document = Some(output);
    input.inputs_only = true;
    for mut request in [derivation, variant, input, document, unsupported, pin] {
        request.nonce = eprfs_peer::FetchRequest::fresh_nonce();
        assert!(matches!(
            queue_and_wait(&side.queue(), &request).await,
            eprfs_peer::FetchDone::Gap {
                gap: FetchGap::InstallRefused { .. },
                ..
            }
        ));
    }
    assert!(!dest.exists());
    daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queue_entry_naming_an_outside_destination_is_refused() {
    let t = three();
    let key = key_for("closure-at-head");
    let c_side = Side::new(&t.rows);
    let c_key = PeerKey::load_or_generate(t._dirs[2].path()).expect("key c");
    let c_daemon = c_side.start(&t, &t.c, c_key, free_port(), Vec::new()).await;
    let elsewhere = tempfile::tempdir().expect("elsewhere");
    let output = BlobCid::compute_bytes(b"anything");
    for dest in [
        elsewhere.path().join("bin"),
        // Lexically under the root, but climbing out of it.
        c_side.install_root().join("../../escape"),
    ] {
        let request = request_for(&key, &output, Vec::new(), dest.clone());
        match queue_and_wait(&c_side.queue(), &request).await {
            eprfs_peer::FetchDone::Gap {
                gap: FetchGap::InstallRefused { .. },
                reason,
                ..
            } => assert!(reason.contains("refused to install"), "{reason}"),
            other => panic!(
                "expected InstallRefused for {}, got {other:?}",
                dest.display()
            ),
        }
        assert!(!dest.exists(), "nothing written outside the install scope");
    }
    let mut request = request_for(
        &key,
        &output,
        Vec::new(),
        c_side.install_root().join("expected"),
    );
    request.expect_output = Some(BlobCid::compute_bytes(b"different-output"));
    match queue_and_wait(&c_side.queue(), &request).await {
        eprfs_peer::FetchDone::Gap {
            gap: FetchGap::InstallRefused { .. },
            reason,
            ..
        } => assert!(reason.contains("expected output"), "{reason}"),
        other => panic!("expected output constraint must be checked by the daemon: {other:?}"),
    }
    assert!(!request.dest.exists());
    c_daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fifo_in_the_queue_never_blocks_the_tick() {
    let t = three();
    let key = key_for("closure-at-head");
    let c_side = Side::new(&t.rows);
    let c_key = PeerKey::load_or_generate(t._dirs[2].path()).expect("key c");
    let c_daemon = c_side.start(&t, &t.c, c_key, free_port(), Vec::new()).await;
    let queue = c_side.queue();
    // Sorted first, so the daemon meets it before the real request.
    let fifo = queue.join("0000-fifo.json");
    let made = std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .expect("mkfifo runs");
    assert!(made.success());
    let link = queue.join("0001-link.json");
    std::os::unix::fs::symlink("/dev/zero", &link).expect("link");
    let request = request_for(
        &key,
        &BlobCid::compute_bytes(b"anything"),
        Vec::new(),
        tempfile::tempdir().unwrap().path().join("bin"),
    );
    // The daemon still answers the real request: neither entry blocked or redirected its read.
    let done = queue_and_wait(&queue, &request).await;
    assert!(
        matches!(done, eprfs_peer::FetchDone::Gap { .. }),
        "{done:?}"
    );
    assert!(
        std::fs::symlink_metadata(&fifo).is_err(),
        "the FIFO was removed unread"
    );
    assert!(
        std::fs::symlink_metadata(&link).is_err(),
        "the link was removed unread"
    );
    c_daemon.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_orphaned_staging_dir_from_a_killed_run_is_removed_by_the_next_install() {
    let key = key_for("closure-at-head");
    let held = held_artifact(&key, artifact_bytes(131, 1024 * 1024)).await;
    let fetched = FetchedArtifact {
        manifest_cid: held.manifest_cid.clone(),
        manifest: held.manifest.clone(),
        manifest_from: "did:key:zDeviceA".into(),
        fetched_from: ["did:key:zDeviceA".to_string()].into_iter().collect(),
        chunks_fetched: distinct(&held.manifest).len(),
        chunks_resumed: 0,
        bytes_fetched: held.manifest.byte_len,
        wasted: 0,
        elapsed: Duration::ZERO,
    };
    let dir = tempfile::tempdir().expect("dest dir");
    let dest = dir.path().join("elohim-storage");
    let staging = |tag: &str| dir.path().join(format!(".fetch-elohim-storage.{tag}"));
    // A killed run: its directory, its lock file (nobody holds it now) and a partial artifact.
    let orphan = staging("0123456789abcdef0123456789abcdef");
    std::fs::create_dir(&orphan).unwrap();
    std::fs::write(orphan.join("lock"), b"").unwrap();
    std::fs::write(orphan.join("artifact"), vec![7u8; 4096]).unwrap();
    // A live run: its lock is held.
    let live = staging("fedcba9876543210fedcba9876543210");
    std::fs::create_dir(&live).unwrap();
    let held_lock = std::fs::File::create(live.join("lock")).unwrap();
    held_lock.lock().unwrap();
    // A run in its first moment (no lock file yet), and another destination's orphan.
    let young = staging("00000000000000000000000000000000");
    std::fs::create_dir(&young).unwrap();
    let other = dir
        .path()
        .join(".fetch-doorway.11111111111111111111111111111111");
    std::fs::create_dir(&other).unwrap();
    std::fs::write(other.join("lock"), b"").unwrap();

    let mut flow = MemoryFlowStore::new();
    install_fetched(
        held.store.as_ref(),
        &mut flow,
        &fetched,
        &context("did:key:zDeviceC"),
        &dest,
    )
    .await
    .expect("installed");
    assert_eq!(std::fs::read(&dest).unwrap(), held.bytes.to_vec());
    assert!(
        !orphan.exists(),
        "the killed run's staging directory is removed"
    );
    assert!(live.exists(), "a live installer's directory is kept");
    assert!(
        young.exists(),
        "a lockless directory inside the grace period is kept"
    );
    assert!(
        other.exists(),
        "another destination's staging is not this install's to sweep"
    );
    drop(held_lock);
}

fn custody_record(key: &BlobCid, device: &str, output: &BlobCid) -> SiblingRecord {
    SiblingRecord {
        family: None,
        requires: None,
        key: key.clone(),
        device: device.into(),
        output: output.clone(),
        manifest: BlobCid::compute(device.as_bytes()),
    }
}

#[test]
fn holder_selection_prefers_expected_then_latest_own_with_remote_custody() {
    let key = BlobCid::compute(b"key");
    let x = BlobCid::compute_bytes(b"x");
    let y = BlobCid::compute_bytes(b"y");
    let row = |device, output| custody_record(&key, device, output);
    let records = vec![
        row("a", &x),
        row("b", &x),
        row("c", &x),
        row("d", &y),
        row("own", &x),
        row("own", &y),
        row("own", &y),
    ];
    let expected = resolve_holders(&key, &records, "own", Some(&x)).unwrap();
    assert_eq!(
        (expected.output, expected.rule, expected.holders.len()),
        (x.clone(), "expected", 3)
    );
    let own = resolve_holders(&key, &records, "own", None).unwrap();
    assert_eq!((own.output, own.rule), (y.clone(), "own"));
    assert_eq!(
        own.holders
            .iter()
            .map(|h| h.device.as_str())
            .collect::<Vec<_>>(),
        ["d"]
    );
    let minority = resolve_holders(&key, &records, "a", Some(&y)).unwrap();
    assert_eq!(
        (minority.output, minority.rule, minority.holders.len()),
        (y.clone(), "expected", 2)
    );
    let plurality = resolve_holders(&key, &records, "elsewhere", None).unwrap();
    assert_eq!(
        (plurality.output, plurality.rule, plurality.holders.len()),
        (x, "plurality", 4)
    );
    let absent = BlobCid::compute_bytes(b"absent");
    for candidates in [&records[..], &[]] {
        assert_eq!(
            resolve_holders(&key, candidates, "own", Some(&absent)),
            Err(FetchGap::ExpectedOutputUnavailable {
                output: absent.clone()
            })
        );
    }
    assert_eq!(
        resolve_holders(&key, &[], "own", None),
        Err(FetchGap::NoRecord)
    );
}

#[test]
fn retained_output_remains_fetchable_and_overlapping_holders_tie() {
    let key = BlobCid::compute(b"key");
    let x = BlobCid::compute_bytes(b"x");
    let y = BlobCid::compute_bytes(b"y");
    let row = |device, output| custody_record(&key, device, output);
    let mut records = vec![row("a", &x), row("a", &y), row("a", &y)];
    let retained = resolve_holders(&key, &records, "fetcher", Some(&x)).unwrap();
    assert_eq!(retained.output, x);
    assert_eq!(
        retained
            .holders
            .iter()
            .map(|h| h.device.as_str())
            .collect::<Vec<_>>(),
        ["a"]
    );
    records.extend([row("b", &x), row("c", &y)]);
    let mut outputs = vec![x.clone(), y.clone()];
    outputs.sort();
    assert_eq!(
        resolve_holders(&key, &records, "fetcher", None),
        Err(FetchGap::Mismatch { outputs })
    );
    let other_key = BlobCid::compute(b"other-key");
    records.push(custody_record(&other_key, "a", &y));
    let held = eprfs_peer::fold_holders(&records);
    assert_eq!(held.len(), 5);
    assert!(held
        .iter()
        .any(|r| r.device == "a" && r.output == x && r.key == key));
}

#[test]
fn local_only_own_custody_falls_through_to_remote_plurality_or_a_typed_gap() {
    let key = BlobCid::compute(b"key");
    let x = BlobCid::compute_bytes(b"x");
    let y = BlobCid::compute_bytes(b"y");
    let z = BlobCid::compute_bytes(b"z");
    let row = |device, output| custody_record(&key, device, output);
    let local = vec![row("own", &x)];
    for expected in [None, Some(&x)] {
        let gap = resolve_holders(&key, &local, "own", expected).unwrap_err();
        assert_eq!(
            gap,
            FetchGap::LocalOnlyCustody {
                outputs: vec![x.clone()]
            }
        );
        assert_eq!(gap.kind(), "local-only-custody");
        assert!(gap.to_string().contains(&x.to_string()));
        assert!(gap.to_string().contains("remote holder"));
    }
    let mut records = vec![row("own", &x), row("a", &y), row("b", &y), row("c", &z)];
    let chosen = resolve_holders(&key, &records, "own", None).unwrap();
    assert_eq!(
        (chosen.output, chosen.rule, chosen.holders.len()),
        (y.clone(), "plurality", 2)
    );
    // The latest own production alone supplies rule (b); earlier remote-held own output is not a fallback.
    records.insert(0, row("own", &z));
    assert_eq!(
        resolve_holders(&key, &records, "own", None).unwrap().rule,
        "plurality"
    );
    // Counting local custody would break this remote tie in favour of y.
    records.insert(0, row("own", &y));
    records.push(row("d", &z));
    assert!(matches!(
        resolve_holders(&key, &records, "own", None),
        Err(FetchGap::Mismatch { .. })
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn plurality_fetch_uses_only_the_chosen_outputs_holders() {
    let key = key_for("divergent-builds");
    let x = held_artifact(&key, artifact_bytes(71, 300 * 1024)).await;
    let y = held_artifact(&key, artifact_bytes(72, 300 * 1024)).await;
    let a = scripted(&x, Faults::default()).await;
    let b = scripted(&x, Faults::default()).await;
    let c = scripted(&y, Faults::default()).await;
    let candidates = [
        a.holder("a", &x.manifest_cid),
        b.holder("b", &x.manifest_cid),
        c.holder("c", &y.manifest_cid),
    ];
    let records: Vec<_> = candidates
        .iter()
        .map(|h| SiblingRecord {
            family: None,
            requires: None,
            key: key_cid(&key).unwrap(),
            device: h.device.clone(),
            manifest: h.manifest.clone(),
            output: if h.device == "c" {
                y.manifest.record.output.clone()
            } else {
                x.manifest.record.output.clone()
            },
        })
        .collect();
    let chosen = resolve_holders(&key_cid(&key).unwrap(), &records, "fetcher", None).unwrap();
    let holders: Vec<_> = chosen
        .holders
        .iter()
        .map(|h| {
            candidates
                .iter()
                .find(|c| c.device == h.device)
                .unwrap()
                .clone()
        })
        .collect();
    let (_dir, peer) = peer_key();
    let endpoint = fetcher(&peer).await;
    let (_store_dir, store) = payload();
    let fetched = within(
        "plurality fetch",
        fetch_artifact(
            &endpoint,
            store.as_ref(),
            &key,
            &chosen.output,
            &holders,
            &budget(),
        ),
    )
    .await
    .unwrap();
    assert_eq!(fetched.manifest.record.output, x.manifest.record.output);
    assert!(fetched.fetched_from.iter().all(|d| d == "a" || d == "b"));
    assert!(
        c.tier.asked.lock().unwrap().is_empty(),
        "the divergent holder receives no request"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn output_authority_fetches_producer_method_and_exact_bytes_without_a_local_key() {
    use eprfs_peer::{fetch_authorized_until, FetchAuthority};
    let t = three();
    let mut a = real_holder(&t, &t.a, &t.key_a).await;
    let key = key_for("only-the-producer-has-this-closure");
    let bytes = artifact_bytes(23, 700_000);
    let manifest = a.put(&t.a.did, &key, bytes.clone()).await;
    let mut b = real_holder(&t, &t.b, &t.key_b).await;
    let other_key = key_for("another-producer-closure");
    let other_manifest = b.put(&t.b.did, &other_key, bytes.clone()).await;
    let output = BlobCid::compute_bytes(&bytes);
    let authority = FetchAuthority::Output {
        cid: output.clone(),
    };
    let endpoint = fetcher(&t.key_c).await;
    let (dir, store) = payload();
    let fetched = fetch_authorized_until(
        &endpoint,
        store.as_ref(),
        &authority,
        &output,
        &[
            a.holder(&t.a.did, &manifest),
            b.holder(&t.b.did, &other_manifest),
        ],
        &budget(),
        Instant::now() + WITHIN,
    )
    .await
    .unwrap();
    assert!(
        is_held(store.as_ref(), &key.method).await,
        "verified method record is retained"
    );
    let dest = dir.path().join("archive");
    install_fetched(
        store.as_ref(),
        &mut MemoryFlowStore::new(),
        &fetched,
        &context(&t.c.did),
        &dest,
    )
    .await
    .unwrap();
    assert_eq!(
        BlobCid::compute_bytes(&std::fs::read(&dest).unwrap()),
        output
    );
    let wrong = BlobCid::compute_bytes(b"different-output");
    assert!(matches!(
        fetch_authorized_until(
            &endpoint,
            store.as_ref(),
            &authority,
            &wrong,
            &[],
            &budget(),
            Instant::now() + WITHIN
        )
        .await,
        Err(FetchGap::ManifestRejected { .. })
    ));
    let wrong_authority = FetchAuthority::Output { cid: wrong.clone() };
    assert!(fetch_authorized_until(
        &endpoint,
        store.as_ref(),
        &wrong_authority,
        &wrong,
        &[a.holder(&t.a.did, &manifest)],
        &budget(),
        Instant::now() + WITHIN
    )
    .await
    .is_err());
    assert_eq!(
        BlobCid::compute_bytes(&std::fs::read(dest).unwrap()),
        output,
        "refusal preserves installed bytes"
    );
}

#[test]
fn output_holders_fold_across_keys_and_report_missing_or_local_only() {
    use eprfs_peer::resolve_output_holders;
    let output = BlobCid::compute_bytes(b"archive");
    let rows = vec![
        SiblingRecord {
            key: BlobCid::compute(b"key1"),
            family: None,
            requires: None,
            device: "a".into(),
            output: output.clone(),
            manifest: BlobCid::compute(b"m1"),
        },
        SiblingRecord {
            key: BlobCid::compute(b"key2"),
            family: None,
            requires: None,
            device: "a".into(),
            output: output.clone(),
            manifest: BlobCid::compute(b"m2"),
        },
        SiblingRecord {
            key: BlobCid::compute(b"key3"),
            family: None,
            requires: None,
            device: "b".into(),
            output: output.clone(),
            manifest: BlobCid::compute(b"m3"),
        },
    ];
    let selection = resolve_output_holders(&output, &rows, "b").unwrap();
    assert_eq!(selection.holders.len(), 1);
    assert_eq!(selection.holders[0].device, "a");
    assert_eq!(
        selection.holders[0].manifest, rows[1].manifest,
        "newest manifest for the same bytes across keys"
    );
    assert!(matches!(
        resolve_output_holders(&output, &rows[..2], "a"),
        Err(FetchGap::LocalOnlyCustody { .. })
    ));
    assert!(matches!(
        resolve_output_holders(&BlobCid::compute_bytes(b"missing"), &rows, "b"),
        Err(FetchGap::ExpectedOutputUnavailable { .. })
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn output_fetch_rejects_wrong_manifest_output_and_corrupt_method_before_chunks() {
    use eprfs_peer::{fetch_authorized_until, FetchAuthority};
    let (_, peer) = peer_key();
    let endpoint = fetcher(&peer).await;
    let key = key_for("producer");
    let held = held_artifact(&key, artifact_bytes(24, 1024)).await;
    put_method_record(held.store.as_ref(), &descriptor())
        .await
        .unwrap();
    let server = scripted(
        &held,
        Faults {
            corrupt: Some(key.method.clone()),
            ..Faults::default()
        },
    )
    .await;
    let output = &held.manifest.record.output;
    let wrong = BlobCid::compute_bytes(b"wrong");
    for pinned in [&wrong, output] {
        let (_, store) = payload();
        let authority = FetchAuthority::Output {
            cid: pinned.clone(),
        };
        let result = fetch_authorized_until(
            &endpoint,
            store.as_ref(),
            &authority,
            pinned,
            &[server.holder("producer", &held.manifest_cid)],
            &budget(),
            Instant::now() + WITHIN,
        )
        .await;
        assert!(
            matches!(result, Err(FetchGap::ManifestRejected { .. })),
            "{result:?}"
        );
        assert!(!is_held(store.as_ref(), &held.manifest_cid).await);
    }
    assert_eq!(
        server.tier.chunk_asks(),
        [key.method],
        "only the method, no payload chunk, was asked"
    );
}

#[path = "support/fetch_inputs.rs"]
mod inputs;

#[path = "support/custody.rs"]
mod custody;
