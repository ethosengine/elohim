//! The device peer daemon behind `epr peer serve` (spec §3.2): one iroh endpoint serving the tier
//! ALPN over this device's channel tree and the steward topic's gossip, both behind admission.
//!
//! Its loop, every [`TICK`]:
//!
//! - re-reads the roster when the file changed, so a Contest written in this checkout drops its
//!   device at once, with no restart;
//! - re-reads the policy when it changed, keeping the last loaded rules on an unreadable or
//!   malformed replacement and re-projecting when the enforced rules change;
//! - re-indexes the artifact mount, when the daemon has a payload store, from the custody
//!   manifests the flow store records, and records each closed `serve-blob` session as one Use
//!   event ([`BlobMount`]);
//! - re-projects the channel tree when the flow store changed, and installs it in the store the
//!   tier serves (a failure is recorded in the head table, where `epr peer status` reads it, and
//!   the same state of the store is retried with a growing wait: [`ProjectionRetry`]);
//! - announces this device's signed head when one is due ([`Channel::due`]), persisting it first:
//!   a head whose seq could not be persisted is never sent, and the loop ends saying why.
//!
//! Each head heard is judged ([`Channel::judge`]) on the loop. A head to fold is folded by a task
//! of its own, at most one per device: a newer head for a device whose fold is in flight waits,
//! coalesced to the newest, and the result comes back to the loop to be recorded. A slow or
//! silent device therefore never holds back another device's fold, this device's announce, or a
//! roster reload.
//!
//! A device whose records may be incomplete here is marked ([`Channel::doubt`]). It is asked for its
//! latest head on its own tier, also on a task, and the mark goes only when that head names the root
//! recorded here ([`Run::ask`], [`Run::answered`]), or when a person accepts the doubt
//! ([`Run::accept_queued`]). This device answers the same question with the
//! head it announced in this run, and with none while it cannot project its log or that log lacks
//! records it announced.
//!
//! The head table is persisted after every change so `epr peer status` and the
//! steward lease view read what the daemon knows. Nothing here logs a key: the log sink sees
//! device did:keys, seqs, roots and counts only.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{SocketAddr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use elohim_epr_rea::{FlowRecord, FlowStore, ParticipantRow, SidecarFlowStore, SignatureVerifier};
use eprfs_core::{EprfsStorage, TreeLimits};
use futures_lite::StreamExt;
use iroh::endpoint::{Connection, VarInt};
use iroh::protocol::Router;
use iroh::{Endpoint, EndpointAddr as NodeAddr, EndpointId as NodeId};
use iroh_gossip::Gossip;
use iroh_gossip::TopicId;
use iroh_gossip::{Event, GossipReceiver, GossipSender};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use url::Url;

use crate::accept_doubt::{
    accept_queue_dir, accepted_record, asked_record, AcceptAnswer, AcceptRequest,
};
use crate::admission::{roster_rows_from_file, Admission};
use crate::announce::{topic_for, Channel, HeadVerdict, REANNOUNCE_EVERY};
use crate::blob_mount::{
    rfc3339_utc, BlobMount, DeviceScope, ServedDraw, SharedServePolicy, INDEX_RETRY_FIRST,
};
use crate::channel::{channel_tier_id, project_bound, BindingSlot, ChannelStore};
use crate::connections::{ConnectionBook, RECOVERY_RESET};
use crate::endpoint::bind_on;
use crate::error::PeerError;
use crate::event_list::{record_size, ListWarnings};
use crate::fetch::{
    admitted_holders, ensure_queue_dir, fetch_authorized_until, fetch_cancel_path, fetch_done_path,
    fetch_queue_dir, queue_dir_is_private, read_queue_file, write_queue_file, FetchDone, FetchFor,
    FetchGap, FetchRequest, InstallScope,
};
use crate::fold::{fold_root_planned, FoldLimits, FoldPlan, FoldReader, FoldReport, FoldTarget};
use crate::gate::SharedAdmission;
use crate::gossip::GatedGossip;
use crate::head::{ChannelHead, HeadSigner};
use crate::head_table::{FoldCoverage, FoldFailureClass, HeadTable, StorePlace};
use crate::key::PeerKey;
use crate::lease_view::{lease_events, FoldCoverageState};
use crate::local_blob::LocalBlobContext;
use crate::proof::verified_list_size;
use crate::rules::{Rules, RulesDigest, RulesState};
use crate::shape::ShapeRegistry;
use crate::tier::{
    is_peer_stream_refusal, tier_request, TierAnswer, TierLimits, TierProtocol, TierRequest,
    TIER_ALPN,
};

/// How often the daemon looks at its roster and flow store and asks whether a head is due.
pub const TICK: Duration = Duration::from_millis(250);

/// How long a projection that failed waits before it re-reads the same state of the flow store.
pub const PROJECTION_RETRY_FIRST: Duration = Duration::from_secs(1);

/// The longest wait between retries of one failing state of the flow store.
pub const PROJECTION_RETRY_MAX: Duration = Duration::from_secs(30);

/// The first wait after a dropped neighbour before another join attempt.
pub const REJOIN_RETRY_FIRST: Duration = Duration::from_secs(2);
/// The longest wait between join attempts for one dropped neighbour.
pub const REJOIN_RETRY_MAX: Duration = Duration::from_secs(60);

/// The first wait before replacing a failed gossip subscription.
pub const STREAM_RETRY_FIRST: Duration = Duration::from_secs(1);
/// The longest wait between attempts to replace a failed gossip subscription.
pub const STREAM_RETRY_MAX: Duration = Duration::from_secs(60);

/// How often stale admitted devices are considered for re-join, and how old their last head may
/// be before the link is refreshed.
const REJOIN_SWEEP_EVERY: Duration = Duration::from_secs(30);
const HEAD_STALE_AFTER: Duration = Duration::from_secs(90);
const REJOINS_BEFORE_PROBE: u32 = 3;
const TOPIC_SILENCE_AFTER: Duration = Duration::from_secs(10 * 60);
#[cfg(not(feature = "testing"))]
const PROBE_DEADLINE: Duration = Duration::from_secs(5);
#[cfg(feature = "testing")]
const PROBE_DEADLINE: Duration = Duration::from_millis(250);
/// How long a device has to answer what its latest head is ([`Run::ask`]).
#[cfg(not(feature = "testing"))]
const ASK_DEADLINE: Duration = Duration::from_secs(5);
/// Longer than any test holds an answer back, also on a slow machine.
#[cfg(feature = "testing")]
const ASK_DEADLINE: Duration = Duration::from_secs(30);
/// The first and the longest wait before a marked device that did not answer is asked again. Each
/// head heard from it asks too, so this matters only where its heads are lost.
const ASK_RETRY_FIRST: Duration = Duration::from_secs(5);
const ASK_RETRY_MAX: Duration = Duration::from_secs(10 * 60);
const RESET_RETRY_FIRST: Duration = Duration::from_secs(90);
const RESET_RETRY_MAX: Duration = Duration::from_secs(15 * 60);

/// The daemon's bounded recovery evidence, separate from the signed heads and `heads.json`.
pub const RECOVERY_STATUS_FILE: &str = "recovery.json";

/// The latest direct tier probe of one admitted device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeStatus {
    pub ok: bool,
    /// The tier connection was reachable, but its older request decoder refused `Head`.
    #[serde(default)]
    pub unsupported: bool,
    /// This device's unix-millisecond clock when the probe completed.
    pub at: u64,
}

/// Recovery evidence for one admitted device. Counts live for one daemon run.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRecoveryStatus {
    /// This device's clock when it last admitted a verified head, including a replay.
    #[serde(default, alias = "lastHeadAt")]
    pub last_heard_at: Option<u64>,
    pub rejoins_since_head: u32,
    pub neighbor_up_after_last_join: bool,
    pub last_probe: Option<ProbeStatus>,
    pub resubscriptions: u64,
    pub connection_resets: u64,
}

/// Topic and per-device recovery evidence written by the running daemon for `epr peer status`.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRecoveryStatus {
    pub last_gossip_event_at: Option<u64>,
    pub resubscriptions: u64,
    pub devices: BTreeMap<String, DeviceRecoveryStatus>,
}

impl PeerRecoveryStatus {
    /// Best-effort status read. Missing or partial runtime evidence is an empty snapshot, never a
    /// reason to hide the durable head table.
    pub fn load(dir: &std::path::Path) -> PeerRecoveryStatus {
        std::fs::read(dir.join(RECOVERY_STATUS_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
}

/// A pure capped retry clock. Scheduling consumes the current delay; resetting restores the
/// first delay. The owner decides what success means (a join call is not yet a neighbour-up).
#[derive(Debug, Clone)]
pub struct RetryBackoff {
    first: Duration,
    max: Duration,
    next_delay: Duration,
    at: Option<Instant>,
}

impl RetryBackoff {
    /// A retry clock beginning at `first` and doubling no farther than `max`.
    pub fn new(first: Duration, max: Duration) -> RetryBackoff {
        RetryBackoff {
            first,
            max,
            next_delay: first,
            at: None,
        }
    }

    /// Schedule after the current delay and double the following one up to the cap.
    pub fn schedule(&mut self, now: Instant) -> Duration {
        let delay = self.next_delay;
        self.at = Some(now + delay);
        self.next_delay = delay.saturating_mul(2).min(self.max);
        delay
    }

    /// Schedule on the current tick without consuming a delay (used by the stale-head sweep).
    pub fn schedule_now(&mut self, now: Instant) {
        self.at = Some(now);
    }

    #[must_use]
    /// Whether the scheduled retry is due at `now`.
    pub fn due(&self, now: Instant) -> bool {
        self.at.is_some_and(|at| now >= at)
    }

    fn scheduled(&self) -> bool {
        self.at.is_some()
    }

    /// A join request was accepted; wait for neighbour-up, a head, or the stale-head sweep.
    pub fn requested(&mut self) {
        self.at = None;
    }

    /// Forget the schedule and restore the first delay.
    pub fn reset(&mut self) {
        self.next_delay = self.first;
        self.at = None;
    }
}

#[derive(Debug)]
struct RejoinState {
    retry: RetryBackoff,
    failure_logged: bool,
}

#[derive(Debug)]
struct DeviceRecovery {
    device: String,
    reset_retry: RetryBackoff,
    probe_due: Option<Instant>,
    last_logged_reset_delay: Option<Duration>,
}

#[derive(Debug)]
enum TierProbe {
    Answered(Option<Vec<u8>>),
    Unsupported(Connection),
    Unreachable {
        error: String,
        connection: Option<Connection>,
    },
}

#[derive(Debug)]
enum ResubscribeRequest {
    Rung {
        requested: Instant,
        device: Option<String>,
    },
    StreamFailure {
        requested: Instant,
    },
}

impl DeviceRecovery {
    fn new(device: String) -> DeviceRecovery {
        DeviceRecovery {
            device,
            reset_retry: RetryBackoff::new(RESET_RETRY_FIRST, RESET_RETRY_MAX),
            probe_due: None,
            last_logged_reset_delay: None,
        }
    }
}

fn next_due_silence_probe(
    recovery: &HashMap<NodeId, DeviceRecovery>,
    cursor: Option<NodeId>,
    now: Instant,
) -> Option<NodeId> {
    let mut due: Vec<NodeId> = recovery
        .iter()
        .filter_map(|(node, state)| {
            state
                .probe_due
                .is_none_or(|probe_due| now >= probe_due)
                .then_some(*node)
        })
        .collect();
    due.sort_unstable();
    cursor
        .and_then(|cursor| due.iter().copied().find(|node| *node > cursor))
        .or_else(|| due.first().copied())
}

impl RejoinState {
    fn delayed(now: Instant) -> RejoinState {
        let mut retry = RetryBackoff::new(REJOIN_RETRY_FIRST, REJOIN_RETRY_MAX);
        retry.schedule(now);
        RejoinState {
            retry,
            failure_logged: false,
        }
    }

    fn immediate(now: Instant) -> RejoinState {
        let mut retry = RetryBackoff::new(REJOIN_RETRY_FIRST, REJOIN_RETRY_MAX);
        retry.schedule_now(now);
        RejoinState {
            retry,
            failure_logged: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GossipDisposition {
    Handle,
    ResubscribeLater,
}

/// What a gossip event means for the subscription: a lag, an error or the end of the stream all
/// drop the receiver and resubscribe on the tick with backoff, never end the daemon.
fn gossip_disposition<E>(event: Option<&Result<Event, E>>) -> GossipDisposition {
    match event {
        Some(Ok(Event::Lagged)) | Some(Err(_)) | None => GossipDisposition::ResubscribeLater,
        Some(Ok(_)) => GossipDisposition::Handle,
    }
}

/// In-memory evidence of fold work, deliberately absent from heads and the persisted table.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FoldStats {
    /// Fold tasks started; unchanged roots do not increment this.
    pub tasks: u64,
    /// Calls to `folded_from` made to build a device's lazy held-CID index.
    pub store_parses: u64,
    /// Folds that listed a sibling's whole channel and trusted nothing remembered of it.
    pub relists: u64,
    /// Times a running daemon read the flow log to see which siblings' records it still holds.
    pub coverage_checks: u64,
}

#[derive(Debug, Default)]
struct RunStats {
    tasks: AtomicU64,
    store_parses: AtomicU64,
    relists: AtomicU64,
    coverage_checks: AtomicU64,
    #[cfg(feature = "testing")]
    index_flow_reads: AtomicU64,
    #[cfg(feature = "testing")]
    ticks: AtomicU64,
    #[cfg(feature = "testing")]
    recovery_saves: AtomicU64,
    #[cfg(feature = "testing")]
    resubscriptions: AtomicU64,
    #[cfg(feature = "testing")]
    recovery_status: std::sync::Mutex<PeerRecoveryStatus>,
    #[cfg(feature = "testing")]
    force_gossip_lag: std::sync::atomic::AtomicBool,
    #[cfg(feature = "testing")]
    fail_index_flow_reads: std::sync::atomic::AtomicBool,
    #[cfg(feature = "testing")]
    failed_index_read_hook: FailedReadHook,
}

/// A test callback run inside a forced artifact-index read failure, so a test can make that
/// failure take time on its injected clock.
#[cfg(feature = "testing")]
#[derive(Default)]
struct FailedReadHook(std::sync::Mutex<Option<Arc<dyn Fn() + Send + Sync>>>);

#[cfg(feature = "testing")]
impl std::fmt::Debug for FailedReadHook {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FailedReadHook")
    }
}

/// When a projection that failed is tried again. A projection re-parses the whole flow store, so a
/// state of the store that keeps failing is retried after [`PROJECTION_RETRY_FIRST`], then after
/// twice as long each time up to [`PROJECTION_RETRY_MAX`], not on every tick. A change to the
/// store (a new key) is projected at once and starts the wait over; a success forgets the failure.
#[derive(Debug, Clone)]
pub struct ProjectionRetry<K> {
    failing: Option<(K, Duration, Instant)>,
}

impl<K> Default for ProjectionRetry<K> {
    fn default() -> Self {
        ProjectionRetry { failing: None }
    }
}

impl<K: PartialEq> ProjectionRetry<K> {
    /// Whether the state `key` is to be projected at `now`: always for a state that has not
    /// failed, and for the failing one once its wait is over.
    #[must_use]
    pub fn due(&self, key: &K, now: Instant) -> bool {
        match &self.failing {
            Some((failed, _, next)) if failed == key => now >= *next,
            _ => true,
        }
    }

    /// Record that projecting `key` failed at `now`. True when this is the state's first failure
    /// (count and report it once); the wait doubles while the same state keeps failing.
    pub fn failed(&mut self, key: K, now: Instant) -> bool {
        let (first, wait) = match &self.failing {
            Some((failed, wait, _)) if *failed == key => {
                (false, wait.saturating_mul(2).min(PROJECTION_RETRY_MAX))
            }
            _ => (true, PROJECTION_RETRY_FIRST),
        };
        self.failing = Some((key, wait, now + wait));
        first
    }

    /// Forget the failure: the store projected.
    pub fn succeeded(&mut self) {
        self.failing = None;
    }
}

/// How long one fold may take before it is abandoned (and retried on the device's next head). A
/// fold runs off the loop, so this bounds only that device's own fold.
pub const FOLD_DEADLINE: Duration = Duration::from_secs(30);

/// What a device daemon needs. The keys stay with their owners: the peer key moves into the
/// endpoint, and the device key is reached only through `signer`.
pub struct PeerConfig {
    /// This device's iroh key.
    pub key: PeerKey,
    /// This device's did:key.
    pub device: String,
    /// The lineage's chain root: the topic and admission are this lineage's.
    pub chain_root: String,
    /// The checkout whose `.eprfs/status/flows.jsonl` is this device's flow store.
    pub flow_root: PathBuf,
    /// The roster file admission is read from, in this device's own checkout.
    pub roster: PathBuf,
    /// Where the head table is persisted.
    pub state_dir: PathBuf,
    /// The crossing and steward-scope rules this device enforces.
    pub rules: Rules,
    /// The `pool-policy.json` the rules are reloaded from when it changes; `None` holds them fixed
    /// and records no reloadable rules state in the head table.
    pub policy: Option<PathBuf>,
    /// The relay to home to; `None` for direct addresses only.
    pub relay: Option<Url>,
    /// A fixed address to listen on; an ephemeral port when `None`.
    pub listen: Option<SocketAddrV4>,
    /// Direct addresses of other devices (`--peer <node_id>@<addr>`). The roster names node ids
    /// only.
    pub peers: Vec<NodeAddr>,
    /// The device key's signature over a head.
    pub signer: Arc<HeadSigner>,
    /// The did:key verifier (epr-cli's device-key verifier).
    pub verifier: Arc<dyn SignatureVerifier + Send + Sync>,
    /// Where the daemon reports what it did, one line at a time.
    pub log: Arc<dyn Fn(&str) + Send + Sync>,
    /// The device's payload store, whose custody artifacts the tier serves to the devices
    /// `rules.serves()` grants; `None` for a channel-only daemon, which serves no artifact.
    pub payload_store: Option<Arc<dyn EprfsStorage>>,
    /// Where a queued sibling fetch may install its artifact; the default admits nothing.
    pub install: InstallScope,
    /// The shape validators the rules are built and rebuilt with (station-records-cross design
    /// §4), passed as the signer and verifier are: a reload builds its list under this registry.
    pub shapes: ShapeRegistry,
    /// What this daemon places in, and hands over from, the `channel/binding` leaf.
    pub binding: BindingHooks,
}

/// A serve statement read from another device's channel, after a complete fold of a head the
/// channel accepted (not a rollback, a replay or a forgery, and newer than the last folded).
#[derive(Debug, Clone, Copy)]
pub struct BindingSeen<'a> {
    /// The sending device's did:key, as its signed head names it.
    pub device: &'a str,
    pub seq: u64,
    pub root: &'a eprfs_core::BlobCid,
    /// The statement's bytes, uninterpreted here.
    pub bytes: &'a [u8],
}

/// Receives each [`BindingSeen`]: `epr peer serve` verifies the statement and caches it.
pub type BindingSink = dyn Fn(&BindingSeen<'_>) + Send + Sync;

/// The daemon's serve-statement hooks; the default places none and hands none over.
#[derive(Clone, Default)]
pub struct BindingHooks {
    /// This device's own statement, placed at `channel/binding`.
    pub own: Option<Arc<BindingSlot>>,
    /// Where a statement read from another device is handed.
    pub sink: Option<Arc<BindingSink>>,
}

impl std::fmt::Debug for BindingHooks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BindingHooks")
            .field("own", &self.own.is_some())
            .field("sink", &self.sink.is_some())
            .finish()
    }
}

/// A running device daemon.
pub struct PeerDaemon {
    router: Router,
    #[cfg(unix)]
    live: Option<JoinHandle<()>>,
    stop: Option<oneshot::Sender<()>>,
    task: Option<JoinHandle<Result<(), PeerError>>>,
    stats: Arc<RunStats>,
}

/// The siblings whose recorded fold no longer holds against the flow log, so that their next fold
/// lists everything they offer. A log that was replaced or cut short has lost records those
/// siblings already offered, and a fold from the last root would never offer them again: a stop on
/// peer landing could be missing with nothing to show it.
///
/// The recorded coverage stays as it is until a whole fold completes, so a daemon that stops before
/// then finds the same siblings again. So does the list of siblings whose parts may not have been
/// read. A log that is unreadable, or no longer holds this device's
/// own announced records, vouches for none of them. `own_lost` keeps that finding: only a person
/// ends it, so while it lasts each sibling is judged by its own records again.
fn siblings_not_covered(
    flow: &SidecarFlowStore,
    table: &HeadTable,
    own_lost: &mut bool,
) -> Vec<String> {
    let store = lease_events(flow).ok();
    let holds_own = store.as_ref().is_some_and(|store| store.holds_own(table));
    let known_lost = std::mem::replace(own_lost, !holds_own);
    let store = store
        .filter(|_| holds_own || known_lost)
        // The default store was read from no log, so it covers nobody.
        .unwrap_or_default();
    table
        .devices
        .iter()
        .filter(|(device, head)| {
            table.has_parts_unread(device)
                || !matches!(
                    store.fold_coverage(device, head),
                    FoldCoverageState::Complete | FoldCoverageState::Incomplete
                )
        })
        .map(|(device, _)| device.clone())
        .collect()
}

impl PeerDaemon {
    /// Bind the endpoint, mount the tier and gossip behind admission, join the steward topic and
    /// start the loop.
    ///
    /// # Errors
    ///
    /// The roster, head table, flow store and bind errors, and [`PeerError::Gossip`] when the
    /// topic cannot be joined.
    pub async fn start(config: PeerConfig) -> Result<PeerDaemon, PeerError> {
        Self::start_with_now(
            config,
            None,
            Arc::new(Instant::now),
            #[cfg(unix)]
            None,
        )
        .await
    }

    /// Start the daemon with the clock used by artifact-index retry decisions.
    ///
    /// This is a deterministic test seam; production always uses [`Instant::now`].
    #[cfg(feature = "testing")]
    pub async fn start_with_clock(
        config: PeerConfig,
        now: Arc<dyn Fn() -> Instant + Send + Sync>,
    ) -> Result<PeerDaemon, PeerError> {
        Self::start_with_now(
            config,
            None,
            now,
            #[cfg(unix)]
            None,
        )
        .await
    }

    /// Share explicitly declared station focus on this daemon's admitted endpoint.
    ///
    /// # Errors
    /// Propagates the same startup failures as [Self::start].
    #[cfg(unix)]
    pub async fn start_live(
        config: PeerConfig,
        live: crate::live::Options,
    ) -> Result<Self, PeerError> {
        Self::start_with_now(config, None, Arc::new(Instant::now), Some(live)).await
    }

    /// Start with the local storage evidence verifier. Other constructors refuse variants.
    ///
    /// # Errors
    /// Propagates the same startup failures as [Self::start].
    pub async fn start_with_variants(
        config: PeerConfig,
        check: fn(&FetchRequest, &str) -> Result<(), FetchGap>,
        #[cfg(unix)] live: Option<crate::live::Options>,
    ) -> Result<Self, PeerError> {
        Self::start_with_now(
            config,
            Some(check),
            Arc::new(Instant::now),
            #[cfg(unix)]
            live,
        )
        .await
    }

    async fn start_with_now(
        config: PeerConfig,
        variant_check: Option<VariantCheck>,
        now: Arc<dyn Fn() -> Instant + Send + Sync>,
        #[cfg(unix)] live_options: Option<crate::live::Options>,
    ) -> Result<PeerDaemon, PeerError> {
        // Taken before the roster is read, so a roster replaced meanwhile is read again.
        let roster_stamp = stamp(&config.roster);
        let rows = roster_rows_from_file(&config.roster)?;
        let admission: SharedAdmission = Arc::new(RwLock::new(Admission::from_roster(
            &rows,
            &config.chain_root,
            &*config.verifier,
        )));
        let mut table = HeadTable::load(&config.state_dir)?;
        // Empty until this run announces: the saved head may be older than a record in the log, and
        // answering with it would confirm a root that lacks that record.
        let served_head = Arc::new(RwLock::new(None));
        table.begin_unsettled();
        // The roster may have dropped a device while this daemon was down, and the first reload
        // compares with the file as it is now.
        let forgotten = table.forget_unadmitted(&config.device, |device| {
            admission
                .read()
                .is_ok_and(|admission| admission.admits_device(device))
        });
        if !forgotten.is_empty() {
            (config.log)(&forgot(&forgotten));
        }
        table.begin_parts_unread();
        let flow = crate::open_transport_store(&config.flow_root).map_err(PeerError::FlowStore)?;
        // Rules that differ from the ones the table recorded last relist every sibling once: a
        // leaf refused under the old rules is otherwise never offered again (design §9).
        let relist_at_start = config.policy.is_some()
            && table
                .rules
                .as_ref()
                .is_some_and(|state| state.digest != config.rules.digest());
        // The one flow store this device's channel is projected from: recorded before anything
        // is announced, so the lease view and berth read and write this store, not their own.
        table.store = Some(store_place(&config.flow_root, flow.log_path()));
        if let Some(policy) = &config.policy {
            table.rules = Some(RulesState {
                digest: config.rules.digest(),
                policy: std::fs::canonicalize(policy).unwrap_or_else(|_| policy.clone()),
                loaded_at: unix_ms(),
                pending: None,
            });
        }
        table.begin_run();
        table.save(&config.state_dir)?;
        // The fetch queue is this device's own: created 0700 before anything can be queued.
        ensure_queue_dir(&fetch_queue_dir(&config.state_dir))
            .map_err(|e| ended(format!("the fetch queue cannot be created: {e}")))?;
        let store = Arc::new(ChannelStore::default());
        let limits = TierLimits::default();
        let book = ConnectionBook::default();
        book.name(roster_named_nodes(&rows, &config.chain_root));
        // No serve policy in the rules is `None`, never an empty list (K12 threat T5).
        let serves: SharedServePolicy = Arc::new(RwLock::new(config.rules.serve_policy().cloned()));
        let (mount, served_rx) = match &config.payload_store {
            Some(payload) => {
                let (mount, served_rx) = BlobMount::new(payload.clone(), config.device.clone());
                (Some(Arc::new(mount)), Some(served_rx))
            }
            None => (None, None),
        };
        let scope = DeviceScope::new(
            store.clone(),
            mount.clone(),
            serves.clone(),
            admission.clone(),
        );
        let tier = TierProtocol::with_scope(
            channel_tier_id(),
            store.clone(),
            admission.clone(),
            limits.clone(),
            Arc::new(scope),
            mount.clone(),
        )
        .map_err(|e| PeerError::ChannelTree {
            reason: e.to_string(),
        })?
        .with_book(book.clone())
        .with_head(served_head.clone());

        let alpns = vec![TIER_ALPN.to_vec(), iroh_gossip::ALPN.to_vec()];
        #[cfg(unix)]
        let alpns = if live_options.is_some() {
            let mut protocols = alpns;
            protocols.push(crate::live::ALPN.to_vec());
            protocols
        } else {
            alpns
        };
        let endpoint = bind_on(&config.key, config.relay.clone(), alpns, config.listen).await?;
        let gossip = Gossip::builder().spawn(endpoint.clone());
        let router = Router::builder(endpoint.clone());
        #[cfg(unix)]
        let (router, live) = match live_options
            .map(|opts| crate::live::start(&config, admission.clone(), endpoint.clone(), opts))
        {
            Some(Ok((handler, task))) => (router.accept(crate::live::ALPN, handler), Some(task)),
            Some(Err(e)) => {
                (config.log)(&format!("live station service unavailable: {e}"));
                (router, None)
            }
            None => (router, None),
        };
        let router = router
            .accept(TIER_ALPN, tier)
            .accept(
                iroh_gossip::ALPN,
                GatedGossip::new(gossip.clone(), admission.clone()).with_book(book.clone()),
            )
            .spawn();

        let mut peers = HashMap::new();
        for addr in &config.peers {
            peers.insert(addr.id, addr.clone());
        }
        let me = endpoint.id();
        let bootstrap = others(&admission, me);
        // Before the topic is joined: the first head is found through these addresses.
        let lookup = iroh::address_lookup::MemoryLookup::new();
        endpoint
            .address_lookup()
            .map_err(|e| PeerError::Gossip {
                reason: e.to_string(),
            })?
            .add(lookup.clone());
        seed_endpoint(&lookup, config.relay.as_ref(), &bootstrap, &peers);
        let topic = topic_for(&config.chain_root);
        let (sender, receiver) = subscribe(&gossip, topic, bootstrap.clone()).await?;
        let (folds_tx, folds_rx) = mpsc::unbounded_channel();
        let (answers_tx, answers_rx) = mpsc::unbounded_channel();

        let clock_now = now();
        let mut recovery = HashMap::new();
        let mut recovery_status = PeerRecoveryStatus {
            last_gossip_event_at: Some(unix_ms()),
            ..PeerRecoveryStatus::default()
        };
        if let Ok(admission) = admission.read() {
            for node in &bootstrap {
                if let Some(device) = admission.admits(node) {
                    recovery.insert(*node, DeviceRecovery::new(device.to_string()));
                    recovery_status
                        .devices
                        .entry(device.to_string())
                        .or_default();
                }
            }
        }

        let mut relist: HashSet<String> = if relist_at_start {
            admission
                .read()
                .map(|admission| {
                    admission
                        .devices()
                        .into_iter()
                        .filter(|device| *device != config.device)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default()
        } else {
            HashSet::new()
        };
        // Records that a person accepted are looked for again, also when the daemon stopped before the
        // device was next heard.
        relist.extend(table.channel.to_list_whole.iter().cloned());
        let mut own_lost = false;
        relist.extend(siblings_not_covered(&flow, &table, &mut own_lost));
        let stats = Arc::new(RunStats::default());
        let run = Run {
            variant_check,
            relist,
            own_lost,
            coverage_checked: HashSet::new(),
            channel: Channel::new(config.device.clone(), table),
            admission,
            book,
            refused_saved: None,
            flow,
            store,
            endpoint,
            gossip,
            topic,
            sender: Some(sender),
            peers,
            lookup,
            joined: bootstrap,
            rejoins: HashMap::new(),
            last_heard: HashMap::new(),
            last_rejoin_sweep: clock_now,
            recovery,
            recovery_status,
            recovery_dirty: false,
            recovery_observed_since_save: false,
            last_recovery_save: None,
            last_gossip_event: clock_now,
            last_silence_probe: None,
            silence_probe_cursor: None,
            last_resubscribe: None,
            resubscribe_requested: None,
            resubscriptions: 0,
            served_head,
            roster_stamp,
            policy_stamp: None,
            flow_stamp: None,
            log_lost: false,
            reproject: true,
            retry: ProjectionRetry::default(),
            list_warnings: ListWarnings::default(),
            tree: limits.tree,
            folds_tx,
            answers_tx,
            asking: HashMap::new(),
            questions: 0,
            ask_again: HashMap::new(),
            in_flight: HashMap::new(),
            waiting: HashMap::new(),
            held: HashMap::new(),
            stats: stats.clone(),
            mount,
            served_rx,
            index_stamp: None,
            indexed_once: false,
            index_task: None,
            index_retry_at: None,
            index_retry_stamp: None,
            index_retry_failed: false,
            now,
            serves,
            fetch_task: None,
            private_copy_to: None,
            queue_pruned: None,
            queue_open_logged: false,
            config,
        };
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(run.run(receiver, folds_rx, answers_rx, stopped));
        Ok(PeerDaemon {
            router,
            #[cfg(unix)]
            live,
            stop: Some(stop),
            task: Some(task),
            stats,
        })
    }

    /// This daemon's node id.
    pub fn node_id(&self) -> NodeId {
        self.router.endpoint().id()
    }

    /// The sockets the endpoint is bound to.
    pub fn bound_sockets(&self) -> Vec<SocketAddr> {
        self.router.endpoint().bound_sockets()
    }

    /// In-memory fold work since this daemon started. This is a test/diagnostic surface only;
    /// neither counter enters a head or the persisted head table.
    pub fn fold_stats(&self) -> FoldStats {
        FoldStats {
            tasks: self.stats.tasks.load(Ordering::Relaxed),
            store_parses: self.stats.store_parses.load(Ordering::Relaxed),
            relists: self.stats.relists.load(Ordering::Relaxed),
            coverage_checks: self.stats.coverage_checks.load(Ordering::Relaxed),
        }
    }

    /// Full flow-log reads made by the artifact reindex path in this run.
    #[cfg(feature = "testing")]
    pub fn artifact_index_flow_reads(&self) -> u64 {
        self.stats.index_flow_reads.load(Ordering::Relaxed)
    }

    /// Completed daemon timer ticks in this run.
    #[cfg(feature = "testing")]
    pub fn ticks(&self) -> u64 {
        self.stats.ticks.load(Ordering::Relaxed)
    }

    /// Successful writes of `recovery.json` in this run.
    #[cfg(feature = "testing")]
    pub fn recovery_saves(&self) -> u64 {
        self.stats.recovery_saves.load(Ordering::Relaxed)
    }

    /// Successful gossip subscription replacements in this run.
    #[cfg(feature = "testing")]
    pub fn resubscriptions(&self) -> u64 {
        self.stats.resubscriptions.load(Ordering::Relaxed)
    }

    /// The loop's current recovery evidence, before its rate-limited persistence boundary.
    #[cfg(feature = "testing")]
    pub fn recovery_status(&self) -> PeerRecoveryStatus {
        self.stats
            .recovery_status
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Make the loop observe one gossip lag on its next timer tick.
    #[cfg(feature = "testing")]
    pub fn lag_gossip_stream(&self) {
        self.stats.force_gossip_lag.store(true, Ordering::Relaxed);
    }

    /// Make artifact-index flow reads fail persistently at the test seam.
    #[cfg(feature = "testing")]
    pub fn fail_artifact_index_flow_reads(&self) {
        self.stats
            .fail_index_flow_reads
            .store(true, Ordering::Relaxed);
    }

    /// Run `hook` inside each forced artifact-index read failure (a slow failure on the test clock).
    #[cfg(feature = "testing")]
    pub fn on_failed_artifact_index_flow_read(&self, hook: impl Fn() + Send + Sync + 'static) {
        *self
            .stats
            .failed_index_read_hook
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Arc::new(hook));
    }

    /// Let artifact-index flow reads succeed again at the test seam.
    #[cfg(feature = "testing")]
    pub fn resume_artifact_index_flow_reads(&self) {
        self.stats
            .fail_index_flow_reads
            .store(false, Ordering::Relaxed);
    }

    /// Run until the loop ends. It ends on its own only for a reason worth a non-zero exit.
    /// Cancelling this wait retains the loop's join handle so [`Self::shutdown`] can still join it.
    ///
    /// # Errors
    ///
    /// [`PeerError::DaemonEnded`] naming a local fault (a head could not be persisted before it
    /// was announced, or the loop task failed). Gossip loss is recovered in-process.
    pub async fn wait(&mut self) -> Result<(), PeerError> {
        wait_for_task(&mut self.task).await
    }

    /// Stop the loop, then the router (which closes the endpoint and both protocols).
    pub async fn shutdown(mut self) {
        #[cfg(unix)]
        if let Some(task) = self.live.take() {
            task.abort();
            let _ = task.await;
        }
        if let Some(stop) = self.stop.take() {
            // The loop may already have ended; either way it is stopping.
            let _ = stop.send(());
        }
        // Stopped on request: how the loop ended is no longer news.
        let _ = self.wait().await;
        // Best effort: the endpoint is closing either way.
        let _ = self.router.shutdown().await;
    }
}

async fn wait_for_task(
    task: &mut Option<JoinHandle<Result<(), PeerError>>>,
) -> Result<(), PeerError> {
    let Some(task_handle) = task.as_mut() else {
        return Ok(());
    };
    let joined = task_handle.await;
    *task = None;
    match joined {
        Ok(ended) => ended,
        Err(error) => Err(PeerError::DaemonEnded {
            reason: format!("the loop task failed: {error}"),
        }),
    }
}

async fn subscribe(
    gossip: &Gossip,
    topic: TopicId,
    bootstrap: Vec<NodeId>,
) -> Result<(GossipSender, GossipReceiver), PeerError> {
    gossip
        .subscribe(topic, bootstrap)
        .await
        .map(|topic| topic.split())
        .map_err(|e| PeerError::Gossip {
            reason: e.to_string(),
        })
}

/// The admitted node ids other than this device's own.
fn others(admission: &SharedAdmission, me: NodeId) -> Vec<NodeId> {
    admission
        .read()
        .map(|admission| admission.nodes())
        .unwrap_or_default()
        .into_iter()
        .filter(|node| *node != me)
        .collect()
}

/// Tell `endpoint` how to reach every device in `admitted`, and every `--peer` address given.
///
/// With a relay configured, each admitted node id becomes a [`NodeAddr`] carrying that relay URL
/// (merged with its `--peer` direct addresses, when it has them), so a gossip join or a tier
/// dial to a bare roster node id finds the peer through our own relay with no `--peer`. With no
/// relay a node known only by its id stays unaddressed, as before.
fn seed_endpoint(
    lookup: &iroh::address_lookup::MemoryLookup,
    relay: Option<&Url>,
    admitted: &[NodeId],
    peers: &HashMap<NodeId, NodeAddr>,
) {
    let mut addrs: HashMap<NodeId, NodeAddr> = peers.clone();
    if let Some(relay) = relay {
        for node in admitted {
            addrs.entry(*node).or_insert_with(|| NodeAddr::new(*node));
        }
        for addr in addrs.values_mut() {
            addr.addrs
                .retain(|a| !matches!(a, iroh::TransportAddr::Relay(_)));
            addr.addrs
                .insert(iroh::TransportAddr::Relay(relay.clone().into()));
        }
    }
    for addr in addrs.into_values() {
        lookup.set_endpoint_info(addr);
    }
}

/// How long answered and withdrawn queue files are kept.
const QUEUE_RETAIN: Duration = Duration::from_secs(3600);

/// Whether a queued request is for a private copy, which nothing here waits for: the updater asks
/// for one while nobody is at the keyboard, and a conformance run can ask again.
fn is_private_copy(request: &std::path::Path) -> bool {
    read_queue_file(request)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<FetchRequest>(&bytes).ok())
        .is_some_and(|request| request.conformance_copy)
}

/// The oldest-named queued request in `queue` and its stem (`<key>-<nonce>`), one for a
/// private copy only when no other waits: a `.json` entry, never an answer (`.done.json`). An
/// entry that is not a regular file (a link, a FIFO, a device) is removed without being opened.
fn next_request(
    queue: &std::path::Path,
    log: &(dyn Fn(&str) + Send + Sync),
) -> Option<(PathBuf, String)> {
    let mut requests: Vec<(PathBuf, String)> = Vec::new();
    for entry in std::fs::read_dir(queue).ok()?.filter_map(Result::ok) {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".json") else {
            continue;
        };
        if stem.ends_with(".done") {
            continue;
        }
        let path = entry.path();
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_file() => requests.push((path, stem.to_string())),
            _ => {
                log(&format!(
                    "queue entry {name} is not a regular file; removed unread"
                ));
                let _ = std::fs::remove_file(&path);
            }
        }
    }
    requests.sort();
    requests
        .into_iter()
        .min_by_key(|(path, _)| is_private_copy(path))
}

/// A file's length and modification time, to notice it changed.
type Stamp = Option<(u64, SystemTime)>;

fn stamp(path: &std::path::Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

fn forgot(devices: &[String]) -> String {
    format!(
        "forgot the last head of {} device(s) no longer admitted: {}",
        devices.len(),
        devices.join(", ")
    )
}

fn index_rebuild_due(
    indexed_once: bool,
    stamp_unchanged: bool,
    retry_at: Option<Instant>,
    retry_stamp_unchanged: bool,
    retry_failed: bool,
    now: Instant,
) -> bool {
    match retry_at {
        Some(at) if retry_failed || retry_stamp_unchanged => now >= at,
        Some(_) => true,
        None => !indexed_once || !stamp_unchanged,
    }
}

fn index_retry_after_rebuild(
    failed: bool,
    now: Instant,
    mount_retry_due: Option<Instant>,
) -> Option<Instant> {
    failed.then(|| now + INDEX_RETRY_FIRST).or(mount_retry_due)
}

/// Where the channel store is, by canonical path (as given when a path cannot be resolved).
fn store_place(root: &std::path::Path, log: &std::path::Path) -> StorePlace {
    let canonical =
        |path: &std::path::Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    StorePlace {
        root: canonical(root),
        log: canonical(log),
    }
}

pub(crate) fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

fn ended(reason: impl Into<String>) -> PeerError {
    PeerError::DaemonEnded {
        reason: reason.into(),
    }
}

/// A fold task's result, back on the loop.
struct FoldDone {
    head: ChannelHead,
    /// Whether this fold listed the whole tree because the device was in [`Run::relist`].
    relisted: bool,
    /// Whether the index of what is held from the device was built from the log for this fold.
    rebuilt: bool,
    /// The rules used inside this fold, which may no longer be current when it finishes.
    rules_digest: RulesDigest,
    result: Result<FoldReport, PeerError>,
}

/// The question to a device that is out: what is its latest head?
struct Question {
    /// Only the answer with this number can settle the device, so none from before it left the
    /// roster and came back does.
    number: u64,
    /// The recorded root it was asked about.
    root: eprfs_core::BlobCid,
    /// Whether nothing since it was asked says that the device has another root, or that more is
    /// held of it than it was asked about.
    clean: bool,
    /// Whether there was a reason to ask again meanwhile.
    owed: bool,
}

/// What came of a [`Question`], back on the loop.
struct Answered {
    device: String,
    number: u64,
    result: TierProbe,
}

type VariantCheck = fn(&FetchRequest, &str) -> Result<(), FetchGap>;

/// What a private copy leaves free on the disk.
const KEEP_FREE: u64 = 2 * 1024 * 1024 * 1024;

/// The largest private copy whatever the disk has room for. The largest artifact recorded here on
/// 2026-12-23 was 543 MB.
const PRIVATE_COPY_MOST: u64 = 1024 * 1024 * 1024;

/// The largest private copy `free` bytes have room for. Its chunks and the file they make are
/// here together, and may be on one disk.
fn private_copy_room(free: u64) -> u64 {
    (free.saturating_sub(KEEP_FREE) / 2).min(PRIVATE_COPY_MOST)
}

/// Free bytes on the disk that holds `dir`, or that will once the install has made it.
fn free_bytes(dir: &std::path::Path) -> Result<u64, FetchGap> {
    let dir = dir.ancestors().find(|above| above.exists()).unwrap_or(dir);
    let failed = |reason| FetchGap::LocalStore {
        reason: format!("{}: {reason}", dir.display()),
    };
    let space = rustix::fs::statvfs(dir).map_err(|e| failed(e.to_string()))?;
    Ok(space.f_bavail.saturating_mul(space.f_frsize))
}

// Only the daemon holding this device's serve lock touches this directory.
// Keep at most four partial binaries. Never reuse the normal serving store.
fn prepare_private(base: &std::path::Path, request: &FetchRequest) -> Result<PathBuf, FetchGap> {
    let key = request
        .update_bytes
        .map(|n| format!("update-{}-{n}", request.output));
    private_directory(base, key.as_deref()).map_err(|e| FetchGap::LocalStore {
        reason: e.to_string(),
    })
}

fn private_directory(base: &std::path::Path, key: Option<&str>) -> std::io::Result<PathBuf> {
    use std::fs;
    let private = |p: &std::path::Path| {
        if fs::symlink_metadata(p).is_ok() && !queue_dir_is_private(p) {
            return Err(std::io::Error::other(
                "private transfer directory is not private",
            ));
        }
        ensure_queue_dir(p)
    };
    private(base)?;
    let mut old = Vec::new();
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("epr-conformance-") {
            fs::remove_dir_all(entry.path())?;
        } else if name.starts_with("update-") && Some(name.as_ref()) != key {
            old.push((entry.metadata()?.modified()?, entry.path()));
        }
    }
    old.sort_unstable();
    for (_, path) in old.into_iter().rev().skip(3) {
        fs::remove_dir_all(path)?;
    }
    let Some(key) = key else {
        return Ok(base.to_owned());
    };
    let dir = base.join(key);
    private(&dir)?;
    Ok(dir)
}

struct ConformanceStore {
    store: Arc<dyn EprfsStorage>,
    _directory: tempfile::TempDir,
}

fn conformance_store(root: &std::path::Path) -> Result<ConformanceStore, FetchGap> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let dir = builder
        .prefix("epr-conformance-")
        .tempdir_in(root)
        .map_err(|e| FetchGap::LocalStore {
            reason: e.to_string(),
        })?;
    let store = crate::open_payload_store(&dir.path().join("payload")).map_err(|e| {
        FetchGap::LocalStore {
            reason: e.to_string(),
        }
    })?;
    Ok(ConformanceStore {
        store,
        _directory: dir,
    })
}

struct Run {
    variant_check: Option<VariantCheck>,
    /// The devices whose folds list their whole channel until one is whole: the rules digest
    /// changed since their last fold (design §9), or the flow log may have lost their records. Only
    /// the fold base is reset: `seq` and rollback state are kept, and the held-CID filter still
    /// fetches only leaves not appended before.
    relist: HashSet<String>,
    /// Whether the last coverage check found that the flow log lost this device's own records.
    own_lost: bool,
    /// The devices whose coverage was checked since the start or since their last failed fold.
    coverage_checked: HashSet<String>,
    config: PeerConfig,
    channel: Channel,
    admission: SharedAdmission,
    /// The connections the tier and gossip accepted, and those they refused.
    book: ConnectionBook,
    /// When refused-connection counts were last written on their own.
    refused_saved: Option<Instant>,
    flow: SidecarFlowStore,
    store: Arc<ChannelStore>,
    endpoint: Endpoint,
    lookup: iroh::address_lookup::MemoryLookup,
    gossip: Gossip,
    topic: TopicId,
    sender: Option<GossipSender>,
    peers: HashMap<NodeId, NodeAddr>,
    joined: Vec<NodeId>,
    /// Dropped or stale admitted nodes awaiting another join request.
    rejoins: HashMap<NodeId, RejoinState>,
    /// Last verified head received per admitted device, deliberately not persisted.
    last_heard: HashMap<String, Instant>,
    last_rejoin_sweep: Instant,
    recovery: HashMap<NodeId, DeviceRecovery>,
    recovery_status: PeerRecoveryStatus,
    recovery_dirty: bool,
    /// HEARD and gossip timestamps changed; they remain memory-only until the bounded flush.
    recovery_observed_since_save: bool,
    last_recovery_save: Option<Instant>,
    last_gossip_event: Instant,
    last_silence_probe: Option<Instant>,
    silence_probe_cursor: Option<NodeId>,
    last_resubscribe: Option<Instant>,
    resubscribe_requested: Option<ResubscribeRequest>,
    /// Successful in-process replacements of the gossip subscription.
    resubscriptions: u64,
    served_head: Arc<RwLock<Option<ChannelHead>>>,
    roster_stamp: Stamp,
    /// The policy file as it was last read here. `None` before the first tick, which reads it again:
    /// the caller read the rules before this start, and the file may have been replaced or removed.
    policy_stamp: Option<Stamp>,
    flow_stamp: Stamp,
    /// Whether the flow log lacks a record this device announced. Then this device does not say
    /// which root is its latest, since a stop on peer landing may be among what it lost. Asked of
    /// each projection, so it ends as soon as the log or `own_log` is put right.
    log_lost: bool,
    /// A changed rule or nack set reprojects even when the flow log itself did not move.
    reproject: bool,
    /// The state of the log the last failed projection read and the rules it read it under, counted
    /// once and retried with a growing wait rather than re-parsed every tick.
    retry: ProjectionRetry<(Stamp, RulesDigest, bool)>,
    /// When each device's event list was last logged as filling.
    list_warnings: ListWarnings,
    tree: TreeLimits,
    folds_tx: mpsc::UnboundedSender<FoldDone>,
    answers_tx: mpsc::UnboundedSender<Answered>,
    /// Per device, the one question that is out.
    asking: HashMap<String, Question>,
    /// How many questions were asked in this run: the number of the last.
    questions: u64,
    /// Per marked device that did not answer, when to ask it again.
    ask_again: HashMap<String, RetryBackoff>,
    /// Per device, the seq of the head whose fold is in flight, and its task (aborted when a
    /// reload drops the device).
    in_flight: HashMap<String, (u64, tokio::task::AbortHandle)>,
    /// Per device, the newest head that arrived while its fold was in flight.
    waiting: HashMap<String, ChannelHead>,
    /// Original event CIDs held from each device, rebuilt lazily after start or any uncertain fold.
    held: HashMap<String, Arc<HashSet<cid::Cid>>>,
    stats: Arc<RunStats>,
    /// The artifact mount, when this device has a payload store.
    mount: Option<Arc<BlobMount>>,
    /// Closed `serve-blob` sessions, recorded on the tick.
    served_rx: Option<mpsc::Receiver<ServedDraw>>,
    /// The state of the flow log the mount was last indexed from.
    index_stamp: Stamp,
    indexed_once: bool,
    /// The one rebuild of the mount in flight, off the loop: reading and hashing artifacts never
    /// delays a tick (a roster or policy reload, a projection, an announce).
    index_task: Option<JoinHandle<Vec<PeerError>>>,
    /// When a rebuild next falls due with no change to the log, so a manifest whose backoff has
    /// run out is tried again.
    index_retry_at: Option<Instant>,
    /// The uncommitted log stamp whose retry deadline is in `index_retry_at`. A later log change
    /// bypasses that deadline; a failed read never becomes `index_stamp`.
    index_retry_stamp: Option<Stamp>,
    /// Whether `index_retry_at` follows a failed read or rebuild. Failure backoff remains binding
    /// across later appends; a manifest retry may still be bypassed by a changed log stamp.
    index_retry_failed: bool,
    /// Clock shared by the artifact rebuild and its retry-due decision.
    now: Arc<dyn Fn() -> Instant + Send + Sync>,
    /// The serve policy the tier's scope reads; replaced when the rules reload, `None` while the
    /// policy file does not read.
    serves: SharedServePolicy,
    /// The one queued sibling fetch in flight, off the loop (artifact-store design §3.b.2): its
    /// task, its queue stem and who its answer is for.
    fetch_task: Option<(JoinHandle<()>, String, FetchFor)>,
    /// Where the fetch in flight installs, when it is for a private copy.
    private_copy_to: Option<PathBuf>,
    /// When answered and withdrawn queue files were last pruned.
    queue_pruned: Option<Instant>,
    /// Whether a queue directory that is not private has been reported.
    queue_open_logged: bool,
}

impl Run {
    async fn run(
        mut self,
        receiver: GossipReceiver,
        mut folds: mpsc::UnboundedReceiver<FoldDone>,
        mut answers: mpsc::UnboundedReceiver<Answered>,
        mut stopped: oneshot::Receiver<()>,
    ) -> Result<(), PeerError> {
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut receiver = Some(receiver);
        let mut stream_retry = RetryBackoff::new(STREAM_RETRY_FIRST, STREAM_RETRY_MAX);
        let mut stream_failure_logged = false;
        let mut resubscribe_failure_logged = false;
        let ended = loop {
            tokio::select! {
                _ = &mut stopped => break Ok(()),
                _ = tick.tick() => {
                    let now = (self.now)();
                    if receiver.is_none()
                        && stream_retry.due(now)
                        && self.resubscribe_due(now)
                    {
                        match self.resubscribe().await {
                            Ok(fresh) => {
                                receiver = Some(fresh);
                                stream_retry.reset();
                                stream_failure_logged = false;
                                resubscribe_failure_logged = false;
                                self.resubscribe_succeeded(now);
                                self.log(&format!(
                                    "gossip resubscribed ({} in this run)",
                                    self.resubscriptions
                                ));
                            }
                            Err(e) => {
                                if !resubscribe_failure_logged {
                                    self.log(&format!("gossip resubscribe failed: {e}"));
                                    resubscribe_failure_logged = true;
                                }
                                stream_retry.schedule(now);
                            }
                        }
                    }
                    let tick_result = self.tick().await;
                    #[cfg(feature = "testing")]
                    self.stats.ticks.fetch_add(1, Ordering::Relaxed);
                    if let Err(e) = tick_result {
                        break Err(e);
                    }
                    #[cfg(feature = "testing")]
                    if receiver.is_some()
                        && self
                            .stats
                            .force_gossip_lag
                            .swap(false, Ordering::Relaxed)
                    {
                        receiver = None;
                        self.sender = None;
                        stream_failure_logged = true;
                        resubscribe_failure_logged = false;
                        stream_retry.reset();
                        self.request_stream_resubscribe(now);
                        stream_retry.schedule(now);
                    }
                    if receiver.is_some() && self.resubscribe_due(now) {
                        receiver = None;
                        self.sender = None;
                        stream_retry.reset();
                        stream_retry.schedule_now(now);
                    }
                }
                Some(done) = folds.recv() => {
                    if let Err(e) = self.fold_done(done) {
                        break Err(e);
                    }
                }
                Some(answer) = answers.recv() => {
                    if let Err(e) = self.answered(answer) {
                        break Err(e);
                    }
                }
                event = async {
                    match receiver.as_mut() {
                        Some(receiver) => receiver.next().await,
                        None => std::future::pending().await,
                    }
                } => {
                    let disposition = gossip_disposition(event.as_ref());
                    match event {
                    Some(Ok(Event::Received(message))) => {
                        match self.heard(&message.content, (self.now)()) {
                            Ok(Some(verdict)) if verdict != HeadVerdict::Unadmitted => {
                                self.note_gossip_event((self.now)());
                            }
                            Ok(_) => {}
                            Err(e) => break Err(e),
                        }
                    }
                    Some(Ok(Event::NeighborUp(node))) => {
                        if self.neighbor_up(node) {
                            self.note_gossip_event((self.now)());
                        }
                    }
                    Some(Ok(Event::Lagged)) => {
                        if !stream_failure_logged {
                            self.log("gossip lagged; resubscribing to the steward topic");
                        }
                    }
                    Some(Ok(Event::NeighborDown(node))) => {
                        if self.neighbor_down(node) {
                            self.note_gossip_event((self.now)());
                        }
                    }
                    Some(Ok(_)) => {}
                    Some(Err(e)) => {
                        if !stream_failure_logged {
                            self.log(&format!("the steward topic's gossip failed: {e}"));
                        }
                    }
                    None => {
                        if !stream_failure_logged {
                            self.log("the steward topic's gossip stream ended");
                        }
                    }
                    }
                    if disposition == GossipDisposition::ResubscribeLater {
                        receiver = None;
                        self.sender = None;
                        stream_failure_logged = true;
                        resubscribe_failure_logged = false;
                        stream_retry.reset();
                        let now = (self.now)();
                        self.request_stream_resubscribe(now);
                        stream_retry.schedule(now);
                    }
                },
            }
        };
        if let Some(task) = self.index_task.take() {
            task.abort();
        }
        if let Some((task, _, _)) = self.fetch_task.take() {
            task.abort();
        }
        // Best effort on the way out: the counters are worth keeping, the head is already saved.
        self.save_recovery((self.now)(), true);
        let _ = self.save();
        ended
    }

    fn log(&self, line: &str) {
        (self.config.log)(line);
    }

    fn save_recovery(&mut self, now: Instant, force: bool) {
        if !force && !self.recovery_dirty && !self.recovery_observed_since_save {
            return;
        }
        if !force
            && self
                .last_recovery_save
                .is_some_and(|saved| now.duration_since(saved) < TOPIC_SILENCE_AFTER)
        {
            return;
        }
        let path = self.config.state_dir.join(RECOVERY_STATUS_FILE);
        let tmp = self.config.state_dir.join(format!(
            ".{RECOVERY_STATUS_FILE}.{}.tmp",
            std::process::id()
        ));
        let saved = serde_json::to_vec_pretty(&self.recovery_status)
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(&tmp, bytes))
            .and_then(|()| std::fs::rename(&tmp, &path));
        match saved {
            Ok(()) => {
                self.recovery_dirty = false;
                self.recovery_observed_since_save = false;
                self.last_recovery_save = Some(now);
                #[cfg(feature = "testing")]
                self.stats.recovery_saves.fetch_add(1, Ordering::Relaxed);
            }
            Err(error) => self.log(&format!("peer recovery status not saved: {error}")),
        }
    }

    fn note_gossip_event(&mut self, now: Instant) {
        self.last_gossip_event = now;
        self.recovery_status.last_gossip_event_at = Some(unix_ms());
        self.recovery_observed_since_save = true;
    }

    fn request_rung_resubscribe(&mut self, now: Instant, device: Option<String>) {
        if self.resubscribe_requested.is_none() {
            self.resubscribe_requested = Some(ResubscribeRequest::Rung {
                requested: now,
                device,
            });
        }
    }

    fn request_stream_resubscribe(&mut self, now: Instant) {
        // Stream loss is urgent even when a rung request was waiting for its silence window.
        self.resubscribe_requested = Some(ResubscribeRequest::StreamFailure { requested: now });
    }

    fn resubscribe_due(&self, now: Instant) -> bool {
        match &self.resubscribe_requested {
            Some(ResubscribeRequest::Rung { requested, .. }) => {
                now >= *requested
                    && self
                        .last_resubscribe
                        .is_none_or(|last| now.duration_since(last) >= TOPIC_SILENCE_AFTER)
            }
            Some(ResubscribeRequest::StreamFailure { requested }) => now >= *requested,
            None => false,
        }
    }

    fn resubscribe_succeeded(&mut self, now: Instant) {
        let device = match self.resubscribe_requested.take() {
            Some(ResubscribeRequest::Rung { device, .. }) => device,
            Some(ResubscribeRequest::StreamFailure { .. }) | None => None,
        };
        self.last_resubscribe = Some(now);
        self.resubscriptions = self.resubscriptions.saturating_add(1);
        #[cfg(feature = "testing")]
        self.stats.resubscriptions.fetch_add(1, Ordering::Relaxed);
        self.recovery_status.resubscriptions = self.resubscriptions;
        if let Some(device) = device {
            let status = self.recovery_status.devices.entry(device).or_default();
            status.resubscriptions = status.resubscriptions.saturating_add(1);
        }
        self.recovery_dirty = true;
    }

    /// Persist the head table. Every caller treats a failure as the end of the loop: a daemon
    /// that cannot persist what it announced must not announce.
    fn save(&self) -> Result<(), PeerError> {
        self.channel
            .table()
            .save(&self.config.state_dir)
            .map_err(|e| ended(format!("the head table cannot be persisted: {e}")))
    }

    async fn resubscribe(&mut self) -> Result<GossipReceiver, PeerError> {
        let bootstrap = others(&self.admission, self.endpoint.id());
        let (sender, receiver) = subscribe(&self.gossip, self.topic, bootstrap.clone()).await?;
        self.sender = Some(sender);
        for node in &bootstrap {
            if let Some(state) = self.rejoins.get_mut(node) {
                state.retry.requested();
            }
        }
        self.joined = bootstrap;
        Ok(receiver)
    }

    fn neighbor_up(&mut self, node: NodeId) -> bool {
        let admitted = self
            .admission
            .read()
            .is_ok_and(|admission| admission.admits(&node).is_some());
        if admitted {
            self.rejoins.remove(&node);
            if !self.joined.contains(&node) {
                self.joined.push(node);
            }
            if let Some(recovery) = self.recovery.get(&node) {
                self.recovery_status
                    .devices
                    .entry(recovery.device.clone())
                    .or_default()
                    .neighbor_up_after_last_join = true;
            }
        }
        self.channel.neighbor_up((self.now)());
        admitted
    }

    fn neighbor_down(&mut self, node: NodeId) -> bool {
        let admitted = self
            .admission
            .read()
            .is_ok_and(|admission| admission.admits(&node).is_some());
        if !admitted {
            return false;
        }
        self.joined.retain(|joined| *joined != node);
        let now = (self.now)();
        let state = self
            .rejoins
            .entry(node)
            .or_insert_with(|| RejoinState::delayed(now));
        if !state.retry.scheduled() {
            state.retry.schedule(now);
        }
        true
    }

    fn heard_device(&mut self, device: &str, now: Instant) {
        self.last_heard.insert(device.to_string(), now);
        let status = self
            .recovery_status
            .devices
            .entry(device.to_string())
            .or_default();
        status.last_heard_at = Some(unix_ms());
        status.rejoins_since_head = 0;
        status.neighbor_up_after_last_join = true;
        self.recovery_observed_since_save = true;
        let nodes = self
            .admission
            .read()
            .map(|admission| {
                admission
                    .nodes()
                    .into_iter()
                    .filter(|node| admission.admits(node) == Some(device))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for node in nodes {
            self.rejoins.remove(&node);
            if !self.joined.contains(&node) {
                self.joined.push(node);
            }
        }
    }

    fn reset_probe_backoff(&mut self, device: &str) {
        for recovery in self
            .recovery
            .values_mut()
            .filter(|recovery| recovery.device == device)
        {
            recovery.probe_due = None;
            recovery.reset_retry.reset();
            recovery.last_logged_reset_delay = None;
        }
    }

    fn peer_addr(&self, node: NodeId) -> NodeAddr {
        self.peers.get(&node).cloned().unwrap_or_else(|| {
            let addr = NodeAddr::new(node);
            match &self.config.relay {
                Some(relay) => addr.with_relay_url(relay.clone().into()),
                None => addr,
            }
        })
    }

    /// Ask `device` what its latest head is, on a task of its own. Only when a head of its is
    /// recorded and no fold of its runs: the answer is held against the recorded root. While a
    /// question is out the next one is owed to it.
    fn ask(&mut self, device: &str) {
        if self.in_flight.contains_key(device) {
            return;
        }
        if let Some(question) = self.asking.get_mut(device) {
            question.owed = true;
            return;
        }
        let Some(root) = self
            .channel
            .last_folded(device)
            .map(|(_, root)| root.clone())
        else {
            return;
        };
        let node = self
            .admission
            .read()
            .ok()
            .and_then(|admission| admission.node_for(device));
        let Some(node) = node else {
            return;
        };
        self.questions = self.questions.saturating_add(1);
        let number = self.questions;
        self.asking.insert(
            device.to_string(),
            Question {
                number,
                root,
                clean: true,
                owed: false,
            },
        );
        if let Some(retry) = self.ask_again.get_mut(device) {
            retry.requested();
        }
        let endpoint = self.endpoint.clone();
        let peer = self.peer_addr(node);
        let tree = self.tree;
        let device = device.to_string();
        let answers = self.answers_tx.clone();
        tokio::spawn(async move {
            let result = probe(&endpoint, peer, &tree, ASK_DEADLINE).await;
            // The loop has stopped when nobody receives.
            let _ = answers.send(Answered {
                device,
                number,
                result,
            });
        });
    }

    /// The question that is out to `device`, if any, settles nothing any more.
    fn unclean(&mut self, device: &str) {
        if let Some(question) = self.asking.get_mut(device) {
            question.clean = false;
        }
    }

    /// `device` itself said that its latest root is another than the recorded one, the one that `head`
    /// names, or did not confirm it. Saved also when it was marked before: a person who is being asked
    /// about it accepts nothing that is newer.
    fn contradicted(&mut self, device: &str, head: Option<&ChannelHead>) -> Result<(), PeerError> {
        self.unclean(device);
        match head {
            Some(head) => self.channel.doubt_for(head),
            None => self.channel.doubt(device),
        }
        self.save()
    }

    fn ask_if_marked(&mut self, device: &str) {
        if self.channel.is_unsettled(device) {
            self.ask(device);
        }
    }

    /// Ask each marked device that no question is out to, unless its wait after the last answer is
    /// not over. So a device that sends no head here is asked too, from the first tick on.
    fn ask_due(&mut self) {
        let now = (self.now)();
        let channel = &self.channel;
        self.ask_again
            .retain(|device, _| channel.is_unsettled(device));
        let marked = self.channel.table().channel.unsettled.iter().flatten();
        let due: Vec<String> = marked
            .filter(|device| {
                !self.asking.contains_key(*device)
                    && self
                        .ask_again
                        .get(*device)
                        .is_none_or(|retry| !retry.scheduled() || retry.due(now))
                    && self.admitted(device)
            })
            .cloned()
            .collect();
        for device in due {
            self.ask(&device);
        }
    }

    /// Hold a device's answer against what is recorded of it. Its mark goes only when it signed that
    /// its latest root is the recorded one, and nothing heard since the question says otherwise.
    ///
    /// Only the answer to the question that is out can do that. An answer that does not confirm marks
    /// the device whatever its number, for the same devices as a head does ([`Channel::judge`]).
    fn answered(
        &mut self,
        Answered {
            device,
            number,
            result,
        }: Answered,
    ) -> Result<(), PeerError> {
        // Another device's signature, or none that holds, is no answer of this one.
        let answer = match result {
            TierProbe::Answered(None) => Some(None),
            TierProbe::Answered(Some(bytes)) => ChannelHead::from_wire(&bytes)
                .ok()
                .filter(|head| head.verify(&device, &*self.config.verifier).is_ok())
                .map(|head| Some((head, bytes))),
            TierProbe::Unsupported(_) | TierProbe::Unreachable { .. } => None,
        };
        let admitted = self.admitted(&device);
        let against = match &answer {
            None => false,
            Some(None) => true,
            Some(Some((head, _))) => self.channel.names_another_root(head),
        };
        if against && (admitted || self.channel.last_folded(&device).is_some()) {
            let head = answer.iter().flatten().next().map(|(head, _)| head);
            self.contradicted(&device, head)?;
        }
        if !admitted {
            return Ok(());
        }
        let question = match self.asking.remove(&device) {
            Some(question) if question.number == number => question,
            other => {
                // A late answer. It settles nothing, and what it says against the device is asked.
                if let Some(question) = other {
                    self.asking.insert(device.clone(), question);
                }
                if against {
                    self.ask_if_marked(&device);
                }
                return Ok(());
            }
        };
        let mut again = question.owed;
        let now = (self.now)();
        self.ask_again
            .entry(device.clone())
            .or_insert_with(|| RetryBackoff::new(ASK_RETRY_FIRST, ASK_RETRY_MAX))
            .schedule(now);
        match answer {
            // No answer, or it is there and does not confirm: it has not announced since its start,
            // cannot project its log, or does not admit this device.
            None | Some(None) => {}
            Some(Some((head, bytes))) => {
                // While the device is still to be listed whole, a confirmed root does not say that
                // its records are here. Then the answer counts as a head, and its fold asks again.
                if against || self.relist.contains(&device) {
                    let newer = self
                        .channel
                        .last_folded(&device)
                        .is_none_or(|(seq, _)| head.seq > seq);
                    if newer {
                        self.heard(&bytes, now)?;
                    }
                } else if question.clean
                    && question.root == head.root
                    && !self.in_flight.contains_key(&device)
                {
                    // A fold of the same root leaves the question clean while it runs, and it can add
                    // rows. The comparison of the roots is a second line: what moves the recorded
                    // root makes the question unclean, and no test fails without it.
                    self.channel.settle(&device);
                    self.ask_again.remove(&device);
                    self.save()?;
                } else {
                    again = true;
                }
            }
        }
        if again {
            self.ask_if_marked(&device);
        }
        Ok(())
    }

    fn close_outbound_probe(connection: Option<Connection>) -> usize {
        let Some(connection) = connection else {
            return 0;
        };
        if connection.close_reason().is_some() {
            return 0;
        }
        // Close the connection this device dialed. Closing ConnectionBook's accepted inbound
        // side instead can abort a sibling's fetch from us; leaving inbound alone lets that
        // in-flight fetch finish while our next probe negotiates a fresh outbound path.
        connection.close(VarInt::from_u32(RECOVERY_RESET), b"peer recovery");
        1
    }

    fn schedule_probe_backoff(&mut self, node: NodeId, now: Instant) -> (Duration, bool) {
        let Some(recovery) = self.recovery.get_mut(&node) else {
            return (RESET_RETRY_FIRST, true);
        };
        let delay = recovery.reset_retry.schedule(now);
        recovery.probe_due = Some(now + delay);
        let log = recovery.last_logged_reset_delay != Some(delay);
        recovery.last_logged_reset_delay = Some(delay);
        (delay, log)
    }

    async fn rejoin_after_reset(&mut self, node: NodeId, now: Instant) {
        self.joined.retain(|joined| *joined != node);
        self.rejoins
            .entry(node)
            .or_insert_with(|| RejoinState::immediate(now))
            .retry
            .schedule_now(now);
        self.join_node(node, now).await;
    }

    async fn join_node(&mut self, node: NodeId, now: Instant) {
        let Some(sender) = self.sender.as_ref() else {
            let state = self
                .rejoins
                .entry(node)
                .or_insert_with(|| RejoinState::delayed(now));
            if !state.retry.scheduled() {
                state.retry.schedule(now);
            }
            return;
        };
        match sender.join_peers(vec![node]).await {
            Ok(()) => {
                if !self.joined.contains(&node) {
                    self.joined.push(node);
                }
                if let Some(state) = self.rejoins.get_mut(&node) {
                    state.retry.requested();
                    state.failure_logged = false;
                }
                if let Some(recovery) = self.recovery.get(&node) {
                    let status = self
                        .recovery_status
                        .devices
                        .entry(recovery.device.clone())
                        .or_default();
                    status.rejoins_since_head = status.rejoins_since_head.saturating_add(1);
                    status.neighbor_up_after_last_join = false;
                    self.recovery_observed_since_save = true;
                }
            }
            Err(error) => {
                let first_failure = {
                    let state = self
                        .rejoins
                        .entry(node)
                        .or_insert_with(|| RejoinState::delayed(now));
                    let first = !state.failure_logged;
                    state.failure_logged = true;
                    state.retry.schedule(now);
                    first
                };
                if first_failure {
                    self.log(&format!("neighbour {node} not re-joined: {error}"));
                }
            }
        }
    }

    async fn probe_node(&mut self, node: NodeId, now: Instant) -> Result<bool, PeerError> {
        let Some(device) = self.recovery.get(&node).map(|state| state.device.clone()) else {
            return Ok(false);
        };
        let probed = probe(
            &self.endpoint,
            self.peer_addr(node),
            &self.tree,
            PROBE_DEADLINE,
        )
        .await;
        match probed {
            TierProbe::Answered(head) => {
                let status = self
                    .recovery_status
                    .devices
                    .entry(device.clone())
                    .or_default();
                let changed = status.last_probe.is_none_or(|probe| !probe.ok);
                status.last_probe = Some(ProbeStatus {
                    ok: true,
                    unsupported: false,
                    at: unix_ms(),
                });
                self.recovery_dirty = true;
                if changed {
                    self.log(&format!(
                        "peer {device} tier probe ok; steward gossip is reachable but mute"
                    ));
                }
                let folded_new = if let Some(head) = head {
                    // EXACTLY the gossip admission path: decode, signature, current admission,
                    // rollback and replay judgment, then fold only on HeadVerdict::Fold.
                    matches!(self.heard(&head, now)?, Some(HeadVerdict::Fold))
                } else {
                    // It is there and does not confirm, as in [`Run::answered`].
                    self.contradicted(&device, None)?;
                    false
                };
                if folded_new {
                    self.reset_probe_backoff(&device);
                } else {
                    // A reachable but unchanged head does not prove gossip recovered. Space the
                    // next direct probe with the same capped backoff as a failed path.
                    self.schedule_probe_backoff(node, now);
                }
                self.request_rung_resubscribe(now, Some(device));
                Ok(true)
            }
            TierProbe::Unsupported(connection) => {
                let status = self
                    .recovery_status
                    .devices
                    .entry(device.clone())
                    .or_default();
                let changed = status
                    .last_probe
                    .is_none_or(|probe| !probe.ok || !probe.unsupported);
                status.last_probe = Some(ProbeStatus {
                    ok: true,
                    unsupported: true,
                    at: unix_ms(),
                });
                status.connection_resets = status.connection_resets.saturating_add(1);
                status.neighbor_up_after_last_join = false;
                let closed = Self::close_outbound_probe(Some(connection));
                let (delay, log_delay) = self.schedule_probe_backoff(node, now);
                self.recovery_dirty = true;
                if changed || log_delay {
                    self.log(&format!(
                        "peer {device} probe unsupported (older peer); reset {closed} outbound \
                         connection(s), next probe in {}s",
                        delay.as_secs()
                    ));
                }
                self.rejoin_after_reset(node, now).await;
                Ok(false)
            }
            TierProbe::Unreachable { error, connection } => {
                let closed = Self::close_outbound_probe(connection);
                let status = self
                    .recovery_status
                    .devices
                    .entry(device.clone())
                    .or_default();
                let changed = status.last_probe.is_none_or(|probe| probe.ok);
                status.last_probe = Some(ProbeStatus {
                    ok: false,
                    unsupported: false,
                    at: unix_ms(),
                });
                status.connection_resets = status.connection_resets.saturating_add(1);
                status.neighbor_up_after_last_join = false;
                let (delay, log_delay) = self.schedule_probe_backoff(node, now);
                self.recovery_dirty = true;
                if changed || log_delay {
                    self.log(&format!(
                        "peer {device} tier probe failed ({error}); reset {closed} outbound \
                         connection(s), next probe in {}s",
                        delay.as_secs()
                    ));
                }
                self.rejoin_after_reset(node, now).await;
                Ok(false)
            }
        }
    }

    async fn maintain_rejoins(&mut self) -> Result<(), PeerError> {
        let now = (self.now)();
        let mut probes = Vec::new();
        if now.duration_since(self.last_rejoin_sweep) >= REJOIN_SWEEP_EVERY {
            self.last_rejoin_sweep = now;
            let stale: Vec<NodeId> = self
                .admission
                .read()
                .map(|admission| {
                    admission
                        .nodes()
                        .into_iter()
                        .filter(|node| *node != self.endpoint.id())
                        .filter(|node| {
                            admission.admits(node).is_some_and(|device| {
                                self.last_heard.get(device).is_none_or(|heard| {
                                    now.duration_since(*heard) >= HEAD_STALE_AFTER
                                })
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            for node in stale {
                self.joined.retain(|joined| *joined != node);
                let device = self
                    .admission
                    .read()
                    .ok()
                    .and_then(|admission| admission.admits(&node).map(str::to_string));
                if let Some(device) = device {
                    self.recovery
                        .entry(node)
                        .or_insert_with(|| DeviceRecovery::new(device.clone()));
                    self.recovery_status.devices.entry(device).or_default();
                }
                if let Some(due) = self.recovery.get(&node).and_then(|state| state.probe_due) {
                    if now < due {
                        continue;
                    }
                }
                let should_probe = self.recovery.get(&node).is_some_and(|recovery| {
                    self.recovery_status
                        .devices
                        .get(&recovery.device)
                        .is_some_and(|status| {
                            status.rejoins_since_head >= REJOINS_BEFORE_PROBE
                                && !status.neighbor_up_after_last_join
                        })
                });
                if should_probe {
                    probes.push(node);
                    continue;
                }
                let state = self
                    .rejoins
                    .entry(node)
                    .or_insert_with(|| RejoinState::immediate(now));
                if !state.retry.scheduled() {
                    state.retry.schedule_now(now);
                }
            }
        }

        let due: Vec<NodeId> = self
            .rejoins
            .iter()
            .filter_map(|(node, state)| state.retry.due(now).then_some(*node))
            .collect();
        for node in due {
            let admitted = self
                .admission
                .read()
                .is_ok_and(|admission| admission.admits(&node).is_some());
            if !admitted {
                self.rejoins.remove(&node);
                continue;
            }
            self.join_node(node, now).await;
        }

        let probed_any = !probes.is_empty();
        for node in probes {
            self.probe_node(node, now).await?;
        }

        let topic_silent = now.duration_since(self.last_gossip_event) >= TOPIC_SILENCE_AFTER;
        let silence_probe_due = self
            .last_silence_probe
            .is_none_or(|last| now.duration_since(last) >= TOPIC_SILENCE_AFTER);
        if topic_silent && probed_any {
            self.last_silence_probe = Some(now);
        } else if topic_silent && silence_probe_due {
            if let Some(node) =
                next_due_silence_probe(&self.recovery, self.silence_probe_cursor, now)
            {
                self.last_silence_probe = Some(now);
                self.silence_probe_cursor = Some(node);
                self.probe_node(node, now).await?;
            }
        }
        Ok(())
    }

    async fn tick(&mut self) -> Result<(), PeerError> {
        self.reload_roster().await?;
        self.reload_rules()?;
        self.reindex().await;
        self.record_serves();
        self.fetch_queued();
        self.accept_queued()?;
        self.maintain_rejoins().await?;
        self.ask_due();
        #[cfg(feature = "testing")]
        {
            *self
                .stats
                .recovery_status
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = self.recovery_status.clone();
        }
        // A probe-requested subscription change is one transition: persist it after the fresh
        // subscription succeeds, not halfway through with only the probe recorded.
        if self.resubscribe_requested.is_none() {
            self.save_recovery((self.now)(), false);
        }
        // Refused connections reach the head table `epr peer status` reads: kept in memory every
        // tick, written with the next announce, or on their own at most once per re-announce
        // interval — never once per refused connection.
        let (refused, strangers) = (self.book.refused_counts(), self.book.refused_strangers());
        let counters = &self.channel.table().channel;
        if counters.refused_connections != refused || counters.refused_strangers != strangers {
            let counters = self.channel.counters_mut();
            counters.refused_connections = refused;
            counters.refused_strangers = strangers;
            let now = Instant::now();
            if self
                .refused_saved
                .is_none_or(|at| now.duration_since(at) >= REANNOUNCE_EVERY)
            {
                self.refused_saved = Some(now);
                self.save()?;
            }
        }
        self.reproject()?;
        let now = Instant::now();
        self.warn_lists(now);
        if !self.channel.due(now) {
            return Ok(());
        }
        let oldest = self.channel.table().own_log.first().cloned();
        let head = match self.channel.announce(now, unix_ms(), &*self.config.signer) {
            Ok(Some(head)) => head,
            Ok(None) => return Ok(()),
            Err(e) => {
                self.log(&format!("head not signed: {e}"));
                return Ok(());
            }
        };
        // The announcement pushed an entry out: it may be the last one the log does not hold.
        if self.log_lost && self.channel.table().own_log.first() != oldest.as_ref() {
            self.reproject = true;
        }
        // Persisted before it is sent: a seq that did not reach the disk is never announced.
        self.save()?;
        // While the log cannot be projected the root announced is an older one, and this device
        // must not say that it is its latest.
        let projected = self.channel.table().channel.last_projection_error.is_none();
        if projected && !self.log_lost {
            self.serve_head(Some(head.clone()));
        }
        self.broadcast(&head).await;
        Ok(())
    }

    /// What this device answers when it is asked for its latest head.
    fn serve_head(&self, head: Option<ChannelHead>) {
        if let Ok(mut served) = self.served_head.write() {
            *served = head;
        }
    }

    async fn broadcast(&self, head: &ChannelHead) {
        let sent = match head.to_wire() {
            Ok(wire) => match &self.sender {
                Some(sender) => sender
                    .broadcast(wire.into())
                    .await
                    .map_err(|e| e.to_string()),
                None => Err("the steward topic is resubscribing".into()),
            },
            Err(e) => Err(e.to_string()),
        };
        if let Err(e) = sent {
            self.log(&format!("head seq {} not announced: {e}", head.seq));
        }
    }

    /// Re-read admission when the roster file changed. A roster that no longer reads admits
    /// nobody (fail closed) until it does. A marked device is asked at once when it is admitted
    /// again.
    async fn reload_roster(&mut self) -> Result<(), PeerError> {
        let now = stamp(&self.config.roster);
        if now == self.roster_stamp {
            return Ok(());
        }
        self.roster_stamp = now;
        let (rows, read) = match roster_rows_from_file(&self.config.roster) {
            Ok(rows) => (rows, true),
            Err(e) => {
                self.log(&format!("roster unreadable, admitting nobody: {e}"));
                (Vec::new(), false)
            }
        };
        self.book
            .name(roster_named_nodes(&rows, &self.config.chain_root));
        if let Ok(mut admission) = self.admission.write() {
            admission.reload(&rows, &*self.config.verifier);
            // A device the reload dropped keeps nothing it had open here.
            let closed = self.book.close_unadmitted(&admission);
            if closed > 0 {
                self.log(&format!(
                    "closed {closed} connection(s) of devices no longer admitted"
                ));
            }
        }
        self.drop_unadmitted_folds();
        let admission = self.admission.clone();
        let admitted_device = |device: &str| {
            admission
                .read()
                .is_ok_and(|admission| admission.admits_device(device))
        };
        self.held.retain(|device, _| admitted_device(device));
        self.last_heard.retain(|device, _| admitted_device(device));
        self.asking.retain(|device, _| admitted_device(device));
        self.ask_again.retain(|device, _| admitted_device(device));
        if read {
            self.forget_unadmitted_heads()?;
        }
        let me = self.endpoint.id();
        let admitted = others(&self.admission, me);
        self.joined.retain(|node| admitted.contains(node));
        self.rejoins.retain(|node, _| admitted.contains(node));
        self.recovery.retain(|node, _| admitted.contains(node));
        let admitted_devices: HashSet<String> = admitted
            .iter()
            .filter_map(|node| {
                self.admission
                    .read()
                    .ok()
                    .and_then(|admission| admission.admits(node).map(str::to_string))
            })
            .collect();
        self.recovery_status
            .devices
            .retain(|device, _| admitted_devices.contains(device));
        for node in &admitted {
            if let Some(device) = self
                .admission
                .read()
                .ok()
                .and_then(|admission| admission.admits(node).map(str::to_string))
            {
                self.recovery
                    .entry(*node)
                    .or_insert_with(|| DeviceRecovery::new(device.clone()));
                self.recovery_status.devices.entry(device).or_default();
            }
        }
        self.recovery_observed_since_save = true;
        seed_endpoint(
            &self.lookup,
            self.config.relay.as_ref(),
            &admitted,
            &self.peers,
        );
        // A head heard while its device was not admitted left a mark and no question.
        let recorded: Vec<String> = self.channel.table().devices.keys().cloned().collect();
        for device in recorded {
            self.ask_if_marked(&device);
        }
        let fresh: Vec<NodeId> = admitted
            .into_iter()
            .filter(|node| !self.joined.contains(node))
            .collect();
        if fresh.is_empty() {
            return Ok(());
        }
        let now = (self.now)();
        for node in fresh {
            self.rejoins
                .entry(node)
                .or_insert_with(|| RejoinState::immediate(now));
            self.join_node(node, now).await;
        }
        Ok(())
    }

    /// Re-read the enforced rule sets when their policy file changed. A bad replacement keeps
    /// the loaded crossing and steward rules and is recorded for status readers, but revokes
    /// serving: no serve policy is loaded, so no artifact is served by its row or by its reach,
    /// until a policy that reads loads again. A grant is never carried past a policy that no
    /// longer says it, and an unreadable policy is never an empty list (K12 threat T5).
    /// Mark every admitted sibling for one whole listing on its next fold (design §9).
    fn relist_all(&mut self) {
        let me = self.config.device.clone();
        if let Ok(admission) = self.admission.read() {
            self.relist = admission
                .devices()
                .into_iter()
                .filter(|device| *device != me)
                .map(str::to_string)
                .collect();
        }
    }

    fn reload_rules(&mut self) -> Result<(), PeerError> {
        let Some(policy) = self.config.policy.clone() else {
            return Ok(());
        };
        let now = stamp(&policy);
        if self.policy_stamp == Some(now) {
            return Ok(());
        }
        self.policy_stamp = Some(now);
        match Rules::from_policy_file(&policy, &self.config.shapes) {
            Ok(rules) => {
                // Restored on every policy that reads, a revocation's included.
                if let Ok(mut serves) = self.serves.write() {
                    *serves = rules.serve_policy().cloned();
                }
                let old = self.config.rules.digest();
                let new = rules.digest();
                if old == new {
                    if rules.event_parts() != self.config.rules.event_parts() {
                        // Not in the digest, so it is taken over here.
                        self.log(&format!(
                            "event list parts: {}",
                            if rules.event_parts() { "on" } else { "off" }
                        ));
                        self.config.rules = rules;
                        self.reproject = true;
                    }
                    let pending = self
                        .channel
                        .rules_state_mut()
                        .as_mut()
                        .is_some_and(|state| state.pending.take().is_some());
                    if pending {
                        self.save()?;
                    }
                    return Ok(());
                }
                self.log(&format!(
                    "rules reloaded: {} -> {}",
                    old.short(),
                    new.short()
                ));
                self.config.rules = rules;
                self.reproject = true;
                self.relist_all();
                *self.channel.rules_state_mut() = Some(RulesState {
                    digest: new,
                    policy: std::fs::canonicalize(&policy).unwrap_or(policy),
                    loaded_at: unix_ms(),
                    pending: None,
                });
                self.save()
            }
            Err(error) => {
                // Fail closed for serving, every time the file fails to read.
                if let Ok(mut serves) = self.serves.write() {
                    *serves = None;
                }
                let reason = error.to_string();
                let digest = self.config.rules.digest();
                let already_pending = self
                    .channel
                    .table()
                    .rules
                    .as_ref()
                    .is_some_and(|state| state.pending.as_deref() == Some(reason.as_str()));
                if already_pending {
                    return Ok(());
                }
                self.log(&format!(
                    "rules not reloaded, keeping {} and serving no artifact until a policy \
                     reads: {reason}",
                    digest.short()
                ));
                if let Some(state) = self.channel.rules_state_mut().as_mut() {
                    state.pending = Some(reason);
                }
                self.save()
            }
        }
    }

    /// Re-index the artifact mount from the flow store when the log moved, on a task of its own
    /// and one at a time: a finished rebuild reports what it could not index, and a log that
    /// moved meanwhile is rebuilt next. The tick itself only reads the log.
    async fn reindex(&mut self) {
        let Some(mount) = self.mount.clone() else {
            return;
        };
        if self
            .index_task
            .as_ref()
            .is_some_and(JoinHandle::is_finished)
        {
            if let Some(task) = self.index_task.take() {
                let result = task.await;
                let failed = result.is_err();
                match result {
                    Ok(unindexed) => {
                        self.indexed_once = true;
                        for error in unindexed {
                            self.log(&error.to_string());
                        }
                    }
                    Err(e) => self.log(&format!("artifact index rebuild failed: {e}")),
                }
                self.index_retry_at =
                    index_retry_after_rebuild(failed, (self.now)(), mount.next_retry_due());
                self.index_retry_stamp = self.index_retry_at.map(|_| self.index_stamp);
                self.index_retry_failed = failed;
            }
        }
        if self.index_task.is_some() {
            return;
        }
        let now = stamp(self.flow.log_path());
        // A rebuild also falls due when a failed manifest's backoff may have run out.
        let rebuild_at = (self.now)();
        if !index_rebuild_due(
            self.indexed_once,
            now == self.index_stamp,
            self.index_retry_at,
            self.index_retry_stamp.as_ref() == Some(&now),
            self.index_retry_failed,
            rebuild_at,
        ) {
            return;
        }
        #[cfg(feature = "testing")]
        self.stats.index_flow_reads.fetch_add(1, Ordering::Relaxed);
        #[cfg(feature = "testing")]
        let forced_read_error = self.stats.fail_index_flow_reads.load(Ordering::Relaxed);
        #[cfg(not(feature = "testing"))]
        let forced_read_error = false;
        let read = if forced_read_error {
            #[cfg(feature = "testing")]
            {
                let hook = self
                    .stats
                    .failed_index_read_hook
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                if let Some(hook) = hook {
                    hook();
                }
            }
            Err("forced test read error".to_string())
        } else {
            self.flow.events().map_err(|error| error.to_string())
        };
        let events = match read {
            Ok(events) => events,
            Err(e) => {
                self.log(&format!(
                    "artifacts not indexed: the flow store failed: {e}"
                ));
                // Measured from the failure's completion: a read that took longer than the backoff
                // must not leave its retry already due.
                self.index_retry_at = Some((self.now)() + INDEX_RETRY_FIRST);
                self.index_retry_stamp = Some(now);
                self.index_retry_failed = true;
                return;
            }
        };
        // The stamp describes a flow state that was actually read. A failed read remains due even
        // when the log does not move again.
        self.index_stamp = now;
        self.index_retry_at = None;
        self.index_retry_stamp = None;
        self.index_retry_failed = false;
        self.index_task = Some(tokio::spawn(async move {
            mount.rebuild_from_flow_at(&events, rebuild_at).await
        }));
    }

    /// Close idle `serve-blob` sessions and record every closed one as one Use event provided by
    /// this device to its requester. A record that cannot be appended is reported, never retried
    /// into a second event.
    fn record_serves(&mut self) {
        let (Some(mount), Some(served_rx)) = (self.mount.as_ref(), self.served_rx.as_mut()) else {
            return;
        };
        mount.sweep_idle(Instant::now());
        let mut draws = Vec::new();
        while let Ok(draw) = served_rx.try_recv() {
            draws.push(draw);
        }
        for draw in draws {
            let event = draw.use_event(&self.config.device, rfc3339_utc(SystemTime::now()));
            if let Err(source) = self.flow.append(FlowRecord::Event(event)) {
                let error = PeerError::ServeUnrecorded {
                    artifact: Box::new(draw.artifact.clone()),
                    source,
                };
                self.log(&error.to_string());
            }
        }
    }

    /// Start the next fetch `epr artifact fetch` queued in `<state dir>/fetch-queue`, one at a
    /// time and on a task of its own (design §3.b.2): only this daemon holds the device's peer key,
    /// so only it dials.
    ///
    /// The queue is read only while it is private (0700). An entry is read only when it is a
    /// regular file within the size cap, opened without following a link and without blocking;
    /// anything else is removed unread. A request is claimed (removed) before it runs, is answered
    /// in `<key>-<nonce>.done.json` naming its nonce, key, output and destination, and is withdrawn
    /// by `<key>-<nonce>.cancel`. Holders are re-resolved under this daemon's admission now, the
    /// destination must lie in its install scope, and every integrity rule is `fetch_artifact`'s
    /// and `install_fetched`'s, under one deadline from the first dial through the install.
    fn fetch_queued(&mut self) {
        let queue = fetch_queue_dir(&self.config.state_dir);
        if let Some((task, stem, for_request)) = &self.fetch_task {
            if !task.is_finished() {
                let cancel = fetch_cancel_path(&queue, stem);
                if std::fs::symlink_metadata(&cancel).is_ok() {
                    task.abort();
                    let _ = std::fs::remove_file(&cancel);
                    let (stem, for_request) = (stem.clone(), for_request.clone());
                    self.write_done(
                        &fetch_done_path(&queue, &stem),
                        &FetchDone::gap(for_request, FetchGap::Cancelled),
                    );
                    self.log(&format!("fetch {stem} withdrawn by its requester"));
                    self.fetch_task = None;
                    return;
                }
                // A private copy holds the only slot no longer than until somebody waits for it.
                let Some(dest) = self.private_copy_to.clone().filter(|_| {
                    queue_dir_is_private(&queue)
                        && next_request(&queue, &*self.config.log)
                            .is_some_and(|(path, _)| !is_private_copy(&path))
                }) else {
                    return;
                };
                task.abort();
                let (stem, for_request) = (stem.clone(), for_request.clone());
                self.write_done(
                    &fetch_done_path(&queue, &stem),
                    &FetchDone::gap(
                        for_request,
                        FetchGap::InstallRefused {
                            dest: dest.display().to_string(),
                            reason: "it gave way to a fetch that somebody waits for".into(),
                        },
                    ),
                );
                self.log(&format!("fetch {stem} gave way to one that is waited for"));
            }
        }
        self.fetch_task = None;
        self.private_copy_to = None;
        if !queue_dir_is_private(&queue) {
            if !self.queue_open_logged {
                self.queue_open_logged = true;
                self.log(&format!(
                    "the fetch queue {} is not a private (0700) directory; nothing in it is read",
                    queue.display()
                ));
            }
            return;
        }
        self.queue_open_logged = false;
        self.prune_queue(&queue);
        let Some((path, stem)) = next_request(&queue, &*self.config.log) else {
            return;
        };
        let read = read_queue_file(&path);
        // Claimed: a request runs once, whatever it holds.
        let _ = std::fs::remove_file(&path);
        let request = match read.and_then(|bytes| {
            serde_json::from_slice::<FetchRequest>(&bytes).map_err(|e| e.to_string())
        }) {
            Ok(request) => request,
            Err(e) => {
                // Unreadable: nobody can be answered, because nothing names who asked.
                self.log(&format!("fetch request {stem} dropped: {e}"));
                return;
            }
        };
        let for_request = FetchFor::of(&request);
        let done = fetch_done_path(&queue, &stem);
        let refused = |reason: String| {
            FetchDone::gap(
                for_request.clone(),
                FetchGap::InstallRefused {
                    dest: request.dest.display().to_string(),
                    reason,
                },
            )
        };
        if request.update_bytes.is_some() && !request.conformance_copy {
            self.write_done(
                &done,
                &refused("an update requires an exact private copy".into()),
            );
            return;
        }
        if request.conformance_copy
            && (!matches!(request.authority, crate::FetchAuthority::Output { .. })
                || request.inputs_only
                || request.document.is_some()
                || request.expect_output.is_some()
                || request.transport != crate::FetchTransport::Tier)
        {
            self.write_done(
                &done,
                &refused("conformance copy requires only an exact output over tier".into()),
            );
            return;
        }
        if request.stem() != stem || request.authority.validate(&request.output).is_err() {
            let answer =
                refused("the request's key and nonce do not name the file it was queued in".into());
            self.write_done(&done, &answer);
            return;
        }
        if request
            .expect_output
            .as_ref()
            .is_some_and(|output| output != &request.output)
        {
            let answer =
                refused("the selected output differs from the caller's expected output".into());
            self.write_done(&done, &answer);
            return;
        }
        if matches!(request.authority, crate::FetchAuthority::Variant { .. }) {
            let checked = self
                .variant_check
                .ok_or(FetchGap::SetNotAccepted)
                .and_then(|check| check(&request, &self.config.device));
            if let Err(gap) = checked {
                self.write_done(&done, &FetchDone::gap(for_request.clone(), gap));
                return;
            }
        }
        let Some(mount) = self.mount.clone() else {
            self.write_done(
                &done,
                &FetchDone::gap(for_request.clone(), FetchGap::DaemonDown),
            );
            return;
        };
        let holders = admitted_holders(&request.holders, &self.config.device, |device| {
            let node = self.admission.read().ok()?.node_for(device)?;
            Some(self.peers.get(&node).cloned().unwrap_or_else(|| {
                let addr = NodeAddr::new(node);
                match &self.config.relay {
                    Some(relay) => addr.with_relay_url(relay.clone().into()),
                    None => addr,
                }
            }))
        });
        if request.document.is_some() && !request.inputs_only {
            self.write_done(
                &done,
                &refused("document requires a document-only request".into()),
            );
            return;
        }
        if request.inputs_only {
            let Some(key) = request.authority.key().cloned() else {
                self.write_done(
                    &done,
                    &refused("input documents require a derivation key".into()),
                );
                return;
            };
            let endpoint = self.endpoint.clone();
            let log = self.config.log.clone();
            let answer_for = for_request.clone();
            let task = tokio::spawn(async move {
                let document = request.document.as_ref().unwrap_or_else(|| key.input.cid());
                let outcome = crate::fetch::fetch_key_document(
                    &endpoint,
                    &key,
                    document,
                    &request.output,
                    &holders,
                    &request.budget(),
                )
                .await;
                let result = match outcome {
                    Ok(bytes) => {
                        crate::fetch::put_key_document(mount.store().as_ref(), document, bytes)
                            .await
                            .map_err(|e| FetchGap::LocalStore {
                                reason: e.to_string(),
                            })
                    }
                    Err(gap) => Err(gap),
                };
                let answer = match result {
                    Ok(cid) => FetchDone::InputDocument {
                        for_request: answer_for,
                        cid,
                    },
                    Err(gap) => FetchDone::gap(answer_for, gap),
                };
                if let Err(error) = write_queue_file(&done, &answer) {
                    log(&format!(
                        "input document answer {} not written: {error}",
                        done.display()
                    ));
                }
            });
            self.fetch_task = Some((task, stem, for_request));
            return;
        }
        let dest = match self.config.install.admits(&request.dest) {
            Ok(dest) => dest,
            Err(reason) => {
                let answer = refused(reason);
                self.write_done(&done, &answer);
                return;
            }
        };
        if request.conformance_copy && std::fs::symlink_metadata(&dest).is_ok() {
            self.write_done(
                &done,
                &refused("conformance copy requires a fresh destination".into()),
            );
            return;
        }
        let Ok(scope) = request.scope.parse::<cid::Cid>() else {
            let answer = refused(format!("the queued scope {} is not a CID", request.scope));
            self.write_done(&done, &answer);
            return;
        };
        let endpoint = self.endpoint.clone();
        let flow_root = self.config.flow_root.clone();
        let device = self.config.device.clone();
        let variant_check = self.variant_check;
        let admission = self.admission.clone();
        let log = self.config.log.clone();
        self.log(&format!(
            "fetching {} from {} holder(s) into {}",
            request.output,
            holders.len(),
            dest.display()
        ));
        let answer_for = for_request.clone();
        self.private_copy_to = request.conformance_copy.then(|| dest.clone());
        let private_root = self.config.state_dir.join("private-fetch");
        let task = tokio::spawn(async move {
            let mut budget = request.budget();
            let deadline = Instant::now() + budget.total;
            let outcome = async {
                // Keep the private directory alive until the install and its Use
                // complete. An error here must never fall back to the shared store.
                let scratch;
                let store = if request.conformance_copy {
                    let beside = dest.parent().unwrap_or(&dest);
                    let root = prepare_private(&private_root, &request)?;
                    let free = free_bytes(&root)?.min(free_bytes(beside)?);
                    let room = private_copy_room(free);
                    budget.max_bytes = Some(budget.max_bytes.unwrap_or(room).min(room));
                    if request.update_bytes.is_some() {
                        crate::open_payload_store(&root.join("payload")).map_err(|e| {
                            FetchGap::LocalStore {
                                reason: e.to_string(),
                            }
                        })?
                    } else {
                        scratch = conformance_store(&root)?;
                        scratch.store.clone()
                    }
                } else {
                    mount.store().clone()
                };
                let fetched = fetch_authorized_until(
                    &endpoint,
                    store.as_ref(),
                    &request.authority,
                    &request.output,
                    &holders,
                    &budget,
                    deadline,
                )
                .await?;
                if request
                    .update_bytes
                    .is_some_and(|n| n != fetched.manifest.byte_len)
                {
                    return Err(FetchGap::ManifestRejected {
                        reason: "update length differs from offer".into(),
                    });
                }
                if matches!(request.authority, crate::FetchAuthority::Variant { .. }) {
                    let denied = |reason| FetchGap::InstallRefused {
                        dest: dest.display().to_string(),
                        reason,
                    };
                    let check = variant_check.ok_or(FetchGap::SetNotAccepted)?;
                    check(&request, &device)?;
                    if !admission.read().is_ok_and(|roster| {
                        request
                            .holders
                            .iter()
                            .all(|holder| roster.admits_device(&holder.device))
                    }) {
                        return Err(denied("producer no longer admitted".into()));
                    }
                }
                let mut flow =
                    crate::open_transport_store(&flow_root).map_err(|e| FetchGap::LocalStore {
                        reason: e.to_string(),
                    })?;
                let context = LocalBlobContext {
                    custodian: elohim_epr_rea::AgentRef(device),
                    in_scope_of: scope,
                    occurred_at: rfc3339_utc(SystemTime::now()),
                    crossing: None,
                };
                let extra = match &request.authority {
                    crate::FetchAuthority::Variant {
                        variant_set,
                        produce,
                        key_cid,
                        requested_key,
                        ..
                    } => vec![
                        format!("variant-set:{variant_set}"),
                        format!("produce:{produce}"),
                        format!("env:produce={produce}"),
                        format!("requested-key:{requested_key}"),
                        format!("producer-key:{key_cid}"),
                    ],
                    _ => vec![],
                };
                let installing = crate::fetch::install_with_receipt(
                    store.as_ref(),
                    &mut flow,
                    &fetched,
                    &context,
                    &dest,
                    extra,
                    request.conformance_copy,
                );
                let until = tokio::time::Instant::from_std(deadline);
                let receipt = match tokio::time::timeout_at(until, installing).await {
                    Ok(installed) => installed?,
                    Err(_) => {
                        return Err(FetchGap::DeadlineExceeded {
                            fetched: fetched.manifest.byte_len,
                            total: fetched.manifest.byte_len,
                        })
                    }
                };
                if let Some(len) = request.update_bytes {
                    drop(store);
                    let _ = std::fs::remove_dir_all(
                        private_root.join(format!("update-{}-{len}", request.output)),
                    );
                }
                Ok::<_, FetchGap>((fetched, receipt))
            }
            .await;
            let written = match &outcome {
                Ok((fetched, receipt)) => {
                    let mut done = FetchDone::installed(answer_for.clone(), fetched);
                    if let FetchDone::Installed { use_record, .. } = &mut done {
                        *use_record = Some(receipt.to_string());
                    }
                    done
                }
                Err(gap) => FetchDone::gap(answer_for.clone(), gap.clone()),
            };
            match &outcome {
                Ok((fetched, _)) => log(&format!(
                    "fetched {} ({} chunks, {} resumed, {} bytes wasted)",
                    request.output, fetched.chunks_fetched, fetched.chunks_resumed, fetched.wasted
                )),
                Err(gap) => log(&format!("fetch of {} gap: {gap}", request.output)),
            }
            if let Err(e) = write_queue_file(&done, &written) {
                log(&format!("fetch answer {} not written: {e}", done.display()));
            }
        });
        self.fetch_task = Some((task, stem, for_request));
    }

    /// Take the next request of `epr flow accept-doubt`, if any, apply or refuse it, and answer it.
    /// The queue is read under the same conditions as the fetch queue. An error is a table that
    /// cannot be saved; then nothing is answered.
    fn accept_queued(&mut self) -> Result<(), PeerError> {
        let queue = accept_queue_dir(&self.config.state_dir);
        if !queue_dir_is_private(&queue) {
            return Ok(());
        }
        let Some((path, stem)) = next_request(&queue, &*self.config.log) else {
            return Ok(());
        };
        let read = read_queue_file(&path);
        // The command takes a request back by removing it, and then nothing may be applied.
        if std::fs::remove_file(&path).is_err() {
            return Ok(());
        }
        let request = read.and_then(|bytes| {
            serde_json::from_slice::<AcceptRequest>(&bytes).map_err(|e| e.to_string())
        });
        let (about, applied) = match &request {
            Ok(request) => (
                format!("{} asked for in {}", request.shown.device, request.event),
                self.accept(request),
            ),
            Err(e) => (
                "a device".into(),
                Err(format!("the request cannot be read: {e}")),
            ),
        };
        let answer = match applied {
            Ok(event) => {
                self.save()?;
                self.log(&format!(
                    "doubt about {about} accepted at this device: {event}"
                ));
                AcceptAnswer {
                    refused: None,
                    accepted: Some(event),
                }
            }
            Err(why) => {
                self.log(&format!("doubt about {about} not accepted: {why}"));
                AcceptAnswer {
                    refused: Some(why),
                    accepted: None,
                }
            }
        };
        let done = fetch_done_path(&queue, &stem);
        if let Err(e) = write_queue_file(&done, &answer) {
            self.log(&format!("answer {} not written: {e}", done.display()));
        }
        Ok(())
    }

    /// Take away exactly the doubt that `request` names and give the CID of the record that says so,
    /// or say why nothing was changed.
    fn accept(&mut self, request: &AcceptRequest) -> Result<String, String> {
        let device = &request.shown.device;
        if !self.admitted(device) {
            return Err("the roster does not admit that device".into());
        }
        // What it finds may be another reason for doubt.
        if self.in_flight.contains_key(device) {
            return Err("records of that device are being folded now".into());
        }
        self.channel.still_shows(&request.shown)?;
        let unread = |e| format!("this device's flow log cannot be read or written: {e}");
        let events = self.flow.events().map_err(unread)?;
        let asked = asked_record(request, &events, unix_ms())?;
        // Recorded before it is done: no doubt goes away without a record.
        let done = accepted_record(asked, rfc3339_utc(SystemTime::now()));
        let event = self.flow.append(FlowRecord::Event(done)).map_err(unread)?;
        let event = event.to_string();
        self.channel.accept_doubt(&request.shown, event.clone());
        if request.shown.doubt.has_records() {
            // The next head of the device, also one with the recorded root, lists all that it offers,
            // so a record that is still refused comes back. The list of nacks is projected again
            // because the log has grown.
            self.relist.insert(device.clone());
        }
        Ok(event)
    }

    /// Remove answers and withdrawals older than [`QUEUE_RETAIN`] (nobody waits that long), at
    /// most once per [`REANNOUNCE_EVERY`]. The answers to `epr flow accept-doubt` too.
    fn prune_queue(&mut self, queue: &std::path::Path) {
        let now = Instant::now();
        if self
            .queue_pruned
            .is_some_and(|at| now.duration_since(at) < REANNOUNCE_EVERY)
        {
            return;
        }
        self.queue_pruned = Some(now);
        let accepts = accept_queue_dir(&self.config.state_dir);
        let queues = [queue, &accepts].into_iter();
        let queues = queues.filter(|queue| queue_dir_is_private(queue));
        let entries = queues.filter_map(|queue| std::fs::read_dir(queue).ok());
        for entry in entries.flatten().filter_map(Result::ok) {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if !(name.ends_with(".done.json") || name.ends_with(".cancel")) {
                continue;
            }
            let old = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age >= QUEUE_RETAIN);
            if old {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    fn write_done(&self, path: &std::path::Path, done: &FetchDone) {
        if let Err(e) = write_queue_file(path, done) {
            self.log(&format!("fetch answer {} not written: {e}", path.display()));
        }
    }

    /// Whether `device` is admitted now. Fail closed: a poisoned admission admits nobody.
    fn admitted(&self, device: &str) -> bool {
        self.admission
            .read()
            .is_ok_and(|admission| admission.admits_device(device))
    }

    /// Abort the in-flight fold, and forget the waiting head, of every device admission no
    /// longer admits: a Contest stops what that device was still sending.
    fn drop_unadmitted_folds(&mut self) {
        let dropped: Vec<String> = self
            .in_flight
            .keys()
            .chain(self.waiting.keys())
            .filter(|device| !self.admitted(device))
            .cloned()
            .collect();
        for device in dropped {
            if let Some((seq, task)) = self.in_flight.remove(&device) {
                task.abort();
                self.log(&format!(
                    "fold of {device} seq {seq} stopped: the device is no longer admitted"
                ));
            }
            self.waiting.remove(&device);
            self.held.remove(&device);
            self.last_heard.remove(&device);
        }
    }

    /// Drop from the head table every device the roster no longer admits, and persist it: its
    /// last seq is no longer carried in this device's heads (spent of `MAX_HEAD_BYTES`) or kept.
    fn forget_unadmitted_heads(&mut self) -> Result<(), PeerError> {
        let admission = self.admission.clone();
        let admitted = |device: &str| {
            admission
                .read()
                .is_ok_and(|admission| admission.admits_device(device))
        };
        let forgotten = self.channel.forget_unadmitted(admitted);
        if forgotten.is_empty() {
            return Ok(());
        }
        self.log(&forgot(&forgotten));
        self.save()
    }

    /// Re-project the channel tree when the flow store changed. A failure is recorded where
    /// `epr peer status` reads it; the last good root stays served and announced.
    fn reproject(&mut self) -> Result<(), PeerError> {
        if self
            .config
            .binding
            .own
            .as_ref()
            .is_some_and(|slot| slot.take_dirty())
        {
            self.reproject = true;
        }
        let now = stamp(self.flow.log_path());
        if !self.reproject && now.is_some() && now == self.flow_stamp {
            return Ok(());
        }
        let rules = &self.config.rules;
        let state = (now, rules.digest(), rules.event_parts());
        if !self.retry.due(&state, Instant::now()) {
            return Ok(());
        }
        let nacks = self
            .channel
            .table()
            .nacks
            .iter()
            .map(|(device, state)| (device.clone(), state.leaf()))
            .collect();
        match project_bound(
            &self.flow,
            &self.config.rules,
            &nacks,
            self.config.binding.own.as_deref(),
            &self.tree,
            &self.config.device,
            &mut self.channel.counters_mut().event_lists,
        ) {
            Ok(tree) => {
                // Only a projection that succeeded settles this state of the log; a failed one
                // is retried after a growing wait, or at once when the log or the rules change.
                self.flow_stamp = state.0;
                self.reproject = false;
                self.retry.succeeded();
                self.store.install(&tree);
                let lost = !tree.holds(&self.channel.table().own_log);
                if lost {
                    self.serve_head(None);
                }
                if lost != std::mem::replace(&mut self.log_lost, lost) {
                    self.log(if lost {
                        "the flow log lacks records this device announced: it confirms no root to its siblings until that is put right; `epr flow halts` says how"
                    } else {
                        "the flow log holds what this device announced again"
                    });
                }
                self.channel.changed(tree.root().clone(), Instant::now());
                self.channel.covers(
                    tree.read(),
                    tree.last().map(ToString::to_string),
                    tree.digest(),
                );
                if self
                    .channel
                    .counters_mut()
                    .last_projection_error
                    .take()
                    .is_some()
                {
                    self.save()?;
                }
            }
            Err(e) => {
                self.serve_head(None);
                // The log that was projected last can come back with its length and time unchanged.
                self.flow_stamp = None;
                // Counted and saved once per state, though retried.
                if self.retry.failed(state, Instant::now()) {
                    self.log(&format!("channel not projected: {e}"));
                    let counters = self.channel.counters_mut();
                    counters.projection_failures += 1;
                    counters.last_projection_error = Some(e.to_string());
                    self.save()?;
                }
            }
        }
        Ok(())
    }

    /// Log each device's event list that is filling. It reads what is held in memory, so it costs
    /// nothing on a tick.
    fn warn_lists(&mut self, now: Instant) {
        let mut lines = Vec::new();
        for (device, list) in &self.channel.table().channel.event_lists {
            if self.list_warnings.due(device, list, now) {
                lines.push(format!(
                    "WARN {device}: {}. {}",
                    list.line(unix_ms()),
                    list.advice().unwrap_or_default()
                ));
            }
        }
        for line in lines {
            self.log(&line);
        }
    }

    fn heard(&mut self, bytes: &[u8], now: Instant) -> Result<Option<HeadVerdict>, PeerError> {
        let Ok(head) = ChannelHead::from_wire(bytes) else {
            self.channel.malformed();
            self.save()?;
            return Ok(None);
        };
        // Fail closed: a poisoned admission admits nobody.
        let admission = self.admission.read().map_or_else(
            |_| Admission::from_roster(&[], &self.config.chain_root, &*self.config.verifier),
            |admission| admission.clone(),
        );
        let verdict = self
            .channel
            .judge(&head, &admission, &*self.config.verifier);
        if matches!(
            verdict,
            HeadVerdict::Fold | HeadVerdict::Rollback | HeadVerdict::Replayed
        ) {
            self.heard_device(&head.device, now);
            if self.channel.names_another_root(&head) {
                self.unclean(&head.device);
            }
        }
        let device = head.device.clone();
        match verdict {
            HeadVerdict::Fold => {
                self.reset_probe_backoff(&head.device);
                // The table must say this head was heard before its rows reach the log. A reader
                // of both (`epr flow carry admit-update`) would otherwise take a half-folded
                // channel for a complete one.
                self.save()?;
                self.fold(head);
            }
            HeadVerdict::Own => return Ok(Some(verdict)),
            refused => self.log(&format!(
                "head from {} seq {} dropped: {refused:?}",
                head.device, head.seq
            )),
        }
        self.save()?;
        if !matches!(verdict, HeadVerdict::Unadmitted | HeadVerdict::Forged) {
            self.ask_if_marked(&device);
        }
        Ok(Some(verdict))
    }

    /// Fold `head` on a task of its own, or keep it as the device's next fold when one is in
    /// flight (only the newest waits).
    fn fold(&mut self, head: ChannelHead) {
        if let Some(&(in_flight, _)) = self.in_flight.get(&head.device) {
            let newer = head.seq > in_flight
                && self
                    .waiting
                    .get(&head.device)
                    .is_none_or(|waiting| head.seq > waiting.seq);
            if newer {
                self.waiting.insert(head.device.clone(), head);
            }
            return;
        }
        // The index of what is held from this device is built from the log again: after a start, or
        // after a fold that failed. The log may be another one by now, which is asked once: a
        // device that repeats an unchanged head builds no index.
        let rebuilt = !self.held.contains_key(&head.device);
        if rebuilt
            && !self.relist.contains(&head.device)
            && self.coverage_checked.insert(head.device.clone())
        {
            self.stats.coverage_checks.fetch_add(1, Ordering::Relaxed);
            let table = self.channel.table();
            let lost = siblings_not_covered(&self.flow, table, &mut self.own_lost);
            self.relist.extend(lost);
            if self.own_lost {
                self.relist.insert(head.device.clone());
            }
        }
        let relisted = self.relist.contains(&head.device);
        // Even an unchanged head needs one coverage check after restart if
        // a refusal survived the append of the corresponding event.
        let recheck = (relisted || rebuilt)
            && self
                .channel
                .table()
                .nacks
                .get(&head.device)
                .is_some_and(|n| !n.refused.is_empty());
        let unchanged = !relisted
            && !recheck
            && self
                .channel
                .last_folded(&head.device)
                .is_some_and(|(_, root)| root == &head.root);
        if unchanged {
            let nack = self
                .channel
                .last_peer_nack(&head.device)
                .cloned()
                .unwrap_or_default();
            self.channel
                .folded(&head, 0, None, nack, unix_ms(), Instant::now());
            return;
        }
        let node = self
            .admission
            .read()
            .ok()
            .and_then(|admission| admission.node_for(&head.device));
        let Some(node) = node else {
            return;
        };
        let peer = self.peers.get(&node).cloned().unwrap_or_else(|| {
            let addr = NodeAddr::new(node);
            match &self.config.relay {
                Some(relay) => addr.with_relay_url(relay.clone().into()),
                None => addr,
            }
        });
        // The last root vouches only for the index it was folded with. A rebuilt index may lack a
        // record that root held, so it is compared with everything the device offers.
        let since = if relisted || rebuilt {
            None
        } else {
            self.channel
                .last_folded(&head.device)
                .map(|(_, root)| root.clone())
        };
        let seq = head.seq;
        let device = head.device.clone();
        let admission = self.admission.clone();
        let endpoint = self.endpoint.clone();
        let flow_root = self.config.flow_root.clone();
        let reader = self.config.device.clone();
        let state_dir = self.config.state_dir.clone();
        let allow = self.config.rules.allow().clone();
        let rules_digest = self.config.rules.digest();
        let tree = self.tree;
        let done = self.folds_tx.clone();
        // A relist trusts nothing remembered: the index may count records the log has lost.
        let known = self.held.get(&device).filter(|_| !relisted).cloned();
        let pending = recheck.then(|| self.channel.table().nacks[&device].clone());
        self.stats.tasks.fetch_add(1, Ordering::Relaxed);
        if relisted {
            self.stats.relists.fetch_add(1, Ordering::Relaxed);
        }
        let task = tokio::spawn(async move {
            let folding = async {
                let store =
                    crate::open_transport_store(&flow_root).map_err(PeerError::FlowStore)?;
                let target = FoldTarget {
                    device: &head.device,
                    since: since.as_ref(),
                    root: &head.root,
                    // Re-checked under the append lock: a Contest folded meanwhile appends nothing.
                    admission: Some(&admission),
                    reader: FoldReader {
                        device: &reader,
                        state_dir: &state_dir,
                    },
                };
                // The fetch deliberately skips known CIDs. Reconstruct the sender's
                // original bytes and check today's policy instead of trusting the index.
                let mut admitted = Vec::new();
                let rebuilt = if let Some(nacks) = pending {
                    let index = crate::fold::recheck_held(
                        &store,
                        &head.device,
                        &nacks,
                        &allow,
                        &mut admitted,
                    )?;
                    Some(index)
                } else {
                    None
                };
                let mut report = fold_root_planned(
                    &endpoint,
                    peer,
                    target,
                    &store,
                    &allow,
                    &tree,
                    FoldPlan {
                        limits: FoldLimits::default(),
                        known: rebuilt.as_ref().or(known.as_deref()),
                        deadline: Some(tokio::time::Instant::now() + FOLD_DEADLINE),
                    },
                )
                .await?;
                report.store_parses += u64::from(rebuilt.is_some());
                if report.complete && report.coverage_offset.is_some() {
                    report
                        .outcome
                        .held_cids
                        .extend(admitted.into_iter().filter(|cid| {
                            !report.outcome.refused_cids.contains(cid)
                                && !report.quarantined.iter().any(|q| q.cid == *cid)
                        }));
                }
                Ok(report)
            };
            let result = folding.await;
            // The loop has stopped when nobody receives; nothing is left to record.
            let _ = done.send(FoldDone {
                head,
                relisted,
                rebuilt,
                rules_digest,
                result,
            });
        });
        self.in_flight.insert(device, (seq, task.abort_handle()));
    }

    /// Record a finished fold, then start the device's waiting head, if any.
    fn fold_done(
        &mut self,
        FoldDone {
            head,
            relisted,
            rebuilt,
            rules_digest,
            result,
        }: FoldDone,
    ) -> Result<(), PeerError> {
        self.in_flight.remove(&head.device);
        if !self.admitted(&head.device) {
            // Contested while the fold ran: no head is recorded and no acknowledgement advances.
            self.waiting.remove(&head.device);
            self.log(&format!(
                "fold of {} seq {} discarded: the device is no longer admitted",
                head.device, head.seq
            ));
            return Ok(());
        }
        // Read even from a fold that failed or stopped short: the whole list was verified before any
        // event was fetched. A head whose list was not listed leaves the last size and its time.
        if let Some((size, parts)) = verified_list_size(&head.root) {
            record_size(
                &mut self.channel.counters_mut().event_lists,
                &head.device,
                size,
                parts,
                &self.tree,
                unix_ms(),
            );
        }
        let whole = result.as_ref().is_ok_and(|report| report.complete);
        match result {
            Ok(report) => {
                fold_succeeded(self.channel.counters_mut(), &head.device);
                self.stats
                    .store_parses
                    .fetch_add(report.store_parses, Ordering::Relaxed);
                let counters = self.channel.counters_mut();
                counters.oversized_events += report.oversized;
                counters.over_budget_folds += u64::from(report.over_budget);
                let folded_at = unix_ms();
                if let Some((class, reason)) = &report.parts_unread {
                    counters.record_fold_failure(&head.device, head.seq, folded_at, *class, reason);
                    self.log(&format!(
                        "folded {} seq {} without all parts of its event list, tried again on \
                         its next head: {reason}",
                        head.device, head.seq
                    ));
                }
                let nack_changed = self.channel.nack(
                    rules_digest.as_str(),
                    &head.device,
                    &report.outcome.refused_cids,
                    &report.outcome.refused_crossings,
                    report.quarantined.iter().map(|entry| entry.cid.to_string()),
                    folded_at,
                );
                self.reproject |= nack_changed;
                if rules_digest == self.config.rules.digest() {
                    self.reproject |= self.channel.unnack(&head.device, &report.outcome.held_cids);
                }
                self.held
                    .insert(head.device.clone(), Arc::new(report.known.clone()));
                if rebuilt && !report.complete {
                    // What the log lost, and what was refused before, may be in the rest.
                    self.relist.insert(head.device.clone());
                }
                let coverage = if report.complete {
                    Some(FoldCoverage {
                        events: u64::try_from(report.known.len()).unwrap_or(u64::MAX),
                        log_offset: report.coverage_offset.ok_or_else(|| {
                            ended("a complete fold did not capture its flow-log coverage")
                        })?,
                    })
                } else {
                    None
                };
                let outcome = report.outcome;
                if report.complete {
                    if relisted && rules_digest == self.config.rules.digest() {
                        self.relist.remove(&head.device);
                        self.channel.listed_whole(&head.device);
                    }
                    if let (Some(sink), Some(bytes)) =
                        (&self.config.binding.sink, report.binding.as_deref())
                    {
                        sink(&BindingSeen {
                            device: &head.device,
                            seq: head.seq,
                            root: &head.root,
                            bytes,
                        });
                    }
                    if coverage.is_some() {
                        // An answer from before this fold does not speak for all it counts.
                        self.unclean(&head.device);
                    }
                    self.channel.folded(
                        &head,
                        outcome.appended,
                        coverage,
                        report.peer_nack,
                        folded_at,
                        Instant::now(),
                    );
                    if outcome.appended > 0 || outcome.refused > 0 {
                        self.log(&format!(
                            "folded {} seq {}: {} appended, {} already, {} refused",
                            head.device,
                            head.seq,
                            outcome.appended,
                            outcome.already,
                            outcome.refused
                        ));
                    }
                } else if report.quarantine_blocks {
                    self.log(&format!(
                        "folded {} seq {} in part ({} appended, {} quarantined); held at the \
                         prior head until that device's daemon reads nacks",
                        head.device,
                        head.seq,
                        outcome.appended,
                        report.quarantined.len()
                    ));
                } else if report.deadline_reached {
                    self.log(&format!(
                        "folded {} seq {} in part ({} appended, deadline reached); the rest \
                         on its next head",
                        head.device, head.seq, outcome.appended
                    ));
                } else if report.over_budget {
                    self.log(&format!(
                        "folded {} seq {} in part ({} appended, byte budget reached); the rest \
                         on its next head",
                        head.device, head.seq, outcome.appended
                    ));
                } else if report.parts_unread.is_none() {
                    self.log(&format!(
                        "folded {} seq {} in part ({} appended, event bound reached); the rest \
                         on its next head",
                        head.device, head.seq, outcome.appended
                    ));
                }
            }
            Err(e) => {
                self.held.remove(&head.device);
                self.coverage_checked.remove(&head.device);
                record_fold_failure(
                    self.channel.counters_mut(),
                    &head.device,
                    head.seq,
                    unix_ms(),
                    &e,
                );
                self.log(&format!(
                    "fold of {} seq {} failed, retried on its next head: {e}",
                    head.device, head.seq
                ));
            }
        }
        let folded = self
            .channel
            .last_folded(&head.device)
            .map_or(0, |(seq, _)| seq);
        let next = self.waiting.remove(&head.device);
        let waited = next.is_some();
        if let Some(next) = next {
            if next.seq > folded {
                self.fold(next);
            }
        }
        self.save()?;
        // Not after a fold that failed or was cut short: the answer would start the same fold again
        // at once. The device's next head does that.
        if whole || waited {
            self.ask_if_marked(&head.device);
        }
        Ok(())
    }
}

/// Ask the tier at `peer` for its latest head, within `within`.
async fn probe(
    endpoint: &Endpoint,
    peer: NodeAddr,
    tree: &TreeLimits,
    within: Duration,
) -> TierProbe {
    let deadline = tokio::time::Instant::now() + within;
    let connection =
        match tokio::time::timeout_at(deadline, endpoint.connect(peer, TIER_ALPN)).await {
            Ok(Ok(connection)) => connection,
            Ok(Err(error)) => {
                return TierProbe::Unreachable {
                    error: error.to_string(),
                    connection: None,
                }
            }
            Err(_) => {
                return TierProbe::Unreachable {
                    error: format!("no tier connection within {within:?}"),
                    connection: None,
                }
            }
        };
    match tokio::time::timeout_at(
        deadline,
        tier_request(&connection, &TierRequest::Head, tree),
    )
    .await
    {
        Ok(Ok(TierAnswer::Head { head })) => {
            connection.close(VarInt::from_u32(0), b"");
            TierProbe::Answered(head.map(|head| head.to_vec()))
        }
        Ok(Ok(_)) => TierProbe::Unreachable {
            error: "the tier answered the head probe with another answer".into(),
            connection: Some(connection),
        },
        Ok(Err(error)) if is_peer_stream_refusal(&error) => TierProbe::Unsupported(connection),
        Ok(Err(error)) => TierProbe::Unreachable {
            error: error.to_string(),
            connection: Some(connection),
        },
        Err(_) => TierProbe::Unreachable {
            error: format!("no tier answer within {within:?}"),
            connection: Some(connection),
        },
    }
}

fn record_fold_failure(
    counters: &mut crate::head_table::ChannelCounters,
    device: &str,
    seq: u64,
    at: u64,
    error: &PeerError,
) {
    let class = FoldFailureClass::of(error);
    counters.record_fold_failure(device, seq, at, class, &error.to_string());
}

fn fold_succeeded(counters: &mut crate::head_table::ChannelCounters, device: &str) {
    counters.clear_fold_failure(device);
}

/// Every node id a `PeerEndpoint` row of `chain_root`'s lineage names (64 lowercase hex), admitted
/// or not: the node ids whose refused connections are counted one by one. Bounded by the roster.
fn roster_named_nodes(rows: &[ParticipantRow], chain_root: &str) -> Vec<String> {
    rows.iter()
        .filter_map(|row| match row {
            ParticipantRow::PeerEndpoint {
                chain_root: root,
                node_id,
                ..
            } if root == chain_root => Some(node_id.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whichever log stands where the one that was folded into stood, it is asked for again unless
    /// it holds both what the siblings' folds recorded and what this device announced.
    #[test]
    fn a_log_that_is_not_the_one_folded_into_covers_no_sibling() {
        let dir = tempfile::tempdir().expect("tempdir");
        let flow = SidecarFlowStore::open(dir.path()).expect("store");
        let root = eprfs_core::BlobCid::compute(b"a root");
        let signer = |_: &[u8]| Vec::new();
        let mut table = HeadTable::default();
        table.devices.insert(
            "did:key:b".into(),
            crate::head_table::DeviceHead {
                seq: 1,
                root: root.clone(),
                at: 1,
                highest_at: None,
                folded: Default::default(),
                folded_at: 1,
                events_folded: 0,
                nack: Default::default(),
                coverage: Some(FoldCoverage {
                    events: 0,
                    log_offset: 0,
                }),
            },
        );
        let asked_again = |table: &HeadTable| siblings_not_covered(&flow, table, &mut false).len();
        assert_eq!(asked_again(&table), 0);

        // This device announced, and the table no longer says from which log.
        table.own = Some(
            ChannelHead::sign(
                "did:key:a".into(),
                root.clone(),
                1,
                1,
                Default::default(),
                &signer,
            )
            .expect("signs"),
        );
        assert_eq!(asked_again(&table), 1);
        let announced = |events, last| crate::head_table::OwnAnnounce {
            seq: 1,
            root: root.clone(),
            at: 1,
            events,
            last,
            digest: None,
        };
        table.own_log = vec![announced(0, None)];
        assert_eq!(asked_again(&table), 0);
        // It announced a record this log does not hold.
        table.own_log.push(announced(1, Some("lost".into())));
        assert_eq!(asked_again(&table), 1);
        // Found once, that asks again only for a device whose own records are not all there.
        let mut own_lost = false;
        for asked in [1, 0, 0] {
            let lost = siblings_not_covered(&flow, &table, &mut own_lost);
            assert_eq!((lost.len(), own_lost), (asked, true));
        }
        let covered = |events| {
            Some(FoldCoverage {
                events,
                log_offset: 0,
            })
        };
        table.devices.get_mut("did:key:b").expect("b").coverage = covered(1);
        assert_eq!(siblings_not_covered(&flow, &table, &mut own_lost).len(), 1);
        table.devices.get_mut("did:key:b").expect("b").coverage = covered(0);
        table.own_log.pop();
        assert!(siblings_not_covered(&flow, &table, &mut own_lost).is_empty());
        assert!(!own_lost);

        std::fs::write(flow.log_path(), "{not a record\n").expect("the log is damaged");
        assert_eq!(asked_again(&table), 1);
    }

    #[test]
    fn unreachable_fold_failure_records_ours_with_its_reason() {
        let mut counters = crate::head_table::ChannelCounters::default();
        let error = PeerError::FoldUnanswered {
            what: "root bafyfixture (timed out connecting)".into(),
        };

        record_fold_failure(&mut counters, "did:key:laptop", 7, 12_000, &error);

        assert_eq!(counters.fold_failures, 1);
        assert_eq!(counters.fold_failures_ours, 1);
        assert_eq!(counters.fold_failures_invalid, 0);
        let failure = counters.last_fold_failure_parts().expect("last failure");
        assert_eq!(failure.0, "did:key:laptop");
        assert_eq!(failure.1, 7);
        assert_eq!(failure.2, 12_000);
        assert_eq!(failure.3, "ours");
        assert_eq!(failure.4, error.to_string());
    }

    #[test]
    fn integrity_fold_failure_records_invalid_and_bounds_one_line_reason() {
        let mut counters = crate::head_table::ChannelCounters::default();
        let error = PeerError::FoldIntegrity {
            reason: format!("sender content\n{}", "x".repeat(500)),
        };

        record_fold_failure(&mut counters, "did:key:sender", 8, 13_000, &error);

        assert_eq!(counters.fold_failures, 1);
        assert_eq!(counters.fold_failures_ours, 0);
        assert_eq!(counters.fold_failures_invalid, 1);
        let failure = counters.last_fold_failure_parts().expect("last failure");
        assert_eq!(failure.3, "invalid");
        assert!(!failure.4.contains('\n'));
        assert!(
            failure.4.len() <= crate::head_table::MAX_FOLD_FAILURE_REASON_BYTES,
            "{} bytes",
            failure.4.len()
        );
    }

    #[test]
    fn successful_fold_clears_only_its_last_failure_and_keeps_totals() {
        let mut counters = crate::head_table::ChannelCounters::default();
        let error = PeerError::FoldUnanswered {
            what: "root bafyfixture".into(),
        };
        record_fold_failure(&mut counters, "did:key:laptop", 7, 12_000, &error);

        fold_succeeded(&mut counters, "did:key:another-device");
        assert!(counters.last_fold_failure_parts().is_some());
        fold_succeeded(&mut counters, "did:key:laptop");

        assert!(counters.last_fold_failure_parts().is_none());
        assert_eq!(counters.fold_failures, 1);
        assert_eq!(counters.fold_failures_ours, 1);
        assert_eq!(counters.fold_failures_invalid, 0);
    }

    #[test]
    fn unchanged_index_without_a_manifest_retry_never_becomes_due() {
        let now = Instant::now();
        assert!(!index_rebuild_due(true, true, None, false, false, now));
        assert!(!index_rebuild_due(
            true,
            true,
            None,
            false,
            false,
            now + Duration::from_secs(24 * 60 * 60)
        ));
    }

    #[test]
    fn failed_index_retry_backoff_wins_over_a_changed_stamp() {
        let now = Instant::now();
        let retry_at = now + INDEX_RETRY_FIRST;

        assert!(!index_rebuild_due(
            true,
            false,
            Some(retry_at),
            false,
            true,
            now
        ));
        assert!(index_rebuild_due(
            true,
            false,
            Some(retry_at),
            false,
            true,
            retry_at
        ));
        assert!(index_rebuild_due(
            true,
            false,
            Some(retry_at),
            false,
            false,
            now
        ));
    }

    #[test]
    fn a_private_copy_resumes_in_its_own_directory_and_cleans_dead_scratch() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().join("owned");
        let one = private_directory(&base, Some("update-a-42")).unwrap();
        std::fs::write(one.join("chunk"), b"verified").unwrap();
        let abandoned = base.join("epr-conformance-old");
        std::fs::create_dir(&abandoned).unwrap();
        let other = private_directory(&base, Some("update-b-42")).unwrap();
        assert!(!other.join("chunk").exists());
        assert!(!abandoned.exists());
        let resumed = private_directory(&base, Some("update-a-42")).unwrap();
        assert_eq!(std::fs::read(resumed.join("chunk")).unwrap(), b"verified");
        for n in 0..10 {
            private_directory(&base, Some(&format!("update-{n}"))).unwrap();
        }
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 4);
    }

    #[test]
    fn a_private_copy_leaves_room_on_the_disk() {
        assert_eq!(private_copy_room(0), 0);
        assert_eq!(private_copy_room(KEEP_FREE), 0);
        assert_eq!(private_copy_room(KEEP_FREE + 10), 5);
        assert_eq!(private_copy_room(u64::MAX), PRIVATE_COPY_MOST);
        let here = std::env::temp_dir();
        assert!(free_bytes(&here).is_ok());
        assert!(free_bytes(&here.join("not-made-yet").join("bin")).is_ok());
    }

    #[tokio::test]
    async fn cancelling_a_conformance_copy_removes_its_private_store() {
        let (send, receive) = oneshot::channel();
        let task = tokio::spawn(async move {
            let home = tempfile::tempdir().unwrap();
            let scratch = conformance_store(home.path()).unwrap();
            send.send(scratch._directory.path().to_path_buf()).unwrap();
            std::future::pending::<()>().await;
        });
        let dir = receive.await.unwrap();
        assert!(dir.join("payload").is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
        task.abort();
        assert!(task.await.unwrap_err().is_cancelled());
        assert!(!dir.exists());
    }

    #[tokio::test]
    async fn cancelling_wait_keeps_the_daemon_task_joinable() {
        let (release, held) = oneshot::channel();
        let mut task = Some(tokio::spawn(async move {
            let _ = held.await;
            Ok(())
        }));

        assert!(
            tokio::time::timeout(Duration::from_millis(1), wait_for_task(&mut task))
                .await
                .is_err(),
            "the first wait remains pending"
        );
        assert!(task.is_some(), "cancellation retains the join handle");

        release.send(()).expect("release daemon task");
        wait_for_task(&mut task).await.expect("join daemon task");
        assert!(task.is_none(), "a completed wait consumes the join handle");
    }

    #[tokio::test]
    async fn a_panicked_or_cancelled_index_rebuild_schedules_a_retry() {
        let panicked = tokio::spawn(async { panic!("forced index panic") }).await;
        let cancelled = tokio::spawn(std::future::pending::<()>());
        cancelled.abort();
        let cancelled = cancelled.await;
        let now = Instant::now();
        let earlier = now + INDEX_RETRY_FIRST / 2;

        for result in [panicked, cancelled] {
            assert!(result.is_err());
            assert_eq!(
                index_retry_after_rebuild(result.is_err(), now, None),
                Some(now + INDEX_RETRY_FIRST)
            );
            assert_eq!(
                index_retry_after_rebuild(result.is_err(), now, Some(earlier)),
                Some(now + INDEX_RETRY_FIRST)
            );
        }
    }

    fn delays(first: Duration) -> Vec<Duration> {
        let now = Instant::now();
        let mut retry = RetryBackoff::new(first, Duration::from_secs(60));
        (0..8).map(|_| retry.schedule(now)).collect()
    }

    #[test]
    fn retry_backoffs_double_to_sixty_seconds_and_reset() {
        assert_eq!(
            delays(REJOIN_RETRY_FIRST),
            [2, 4, 8, 16, 32, 60, 60, 60].map(Duration::from_secs)
        );
        assert_eq!(
            delays(STREAM_RETRY_FIRST),
            [1, 2, 4, 8, 16, 32, 60, 60].map(Duration::from_secs)
        );

        let now = Instant::now();
        let mut retry = RetryBackoff::new(REJOIN_RETRY_FIRST, REJOIN_RETRY_MAX);
        retry.schedule(now);
        retry.schedule(now);
        retry.reset();
        assert_eq!(retry.schedule(now), REJOIN_RETRY_FIRST);
    }

    #[test]
    fn topic_silence_probes_due_nodes_round_robin_and_skips_backing_off_nodes() {
        let node = |seed: u8| iroh::SecretKey::from_bytes(&[seed; 32]).public();
        let now = Instant::now();
        let nodes = [node(1), node(2), node(3)];
        let mut recovery: HashMap<NodeId, DeviceRecovery> = nodes
            .into_iter()
            .enumerate()
            .map(|(index, node)| (node, DeviceRecovery::new(format!("device-{index}"))))
            .collect();
        let mut ordered = nodes;
        ordered.sort_unstable();

        recovery
            .get_mut(&ordered[1])
            .expect("middle node")
            .probe_due = Some(now + Duration::from_secs(90));
        let first = next_due_silence_probe(&recovery, None, now).expect("first due node");
        assert_eq!(first, ordered[0]);
        let second = next_due_silence_probe(&recovery, Some(first), now).expect("next due node");
        assert_eq!(second, ordered[2]);
        let wrapped = next_due_silence_probe(&recovery, Some(second), now).expect("wrapped node");
        assert_eq!(wrapped, ordered[0]);

        for state in recovery.values_mut() {
            state.probe_due = Some(now + Duration::from_secs(90));
        }
        assert_eq!(
            next_due_silence_probe(&recovery, Some(wrapped), now),
            None,
            "the topic-wide rung is skipped while every node backs off"
        );
    }

    #[test]
    fn broken_gossip_streams_always_resubscribe_later() {
        let failed: Result<Event, ()> = Err(());
        let lagged: Result<Event, ()> = Ok(Event::Lagged);
        let ended: Option<&Result<Event, ()>> = None;
        assert_eq!(
            gossip_disposition(Some(&failed)),
            GossipDisposition::ResubscribeLater
        );
        assert_eq!(
            gossip_disposition(Some(&lagged)),
            GossipDisposition::ResubscribeLater
        );
        assert_eq!(
            gossip_disposition(ended),
            GossipDisposition::ResubscribeLater
        );
    }
}
