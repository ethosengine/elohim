//! Passing station focus on the existing admitted endpoint. The relay never signs
//! someone else's frame. Only bounded replay watermarks survive a restart.
use crate::{PeerConfig, SharedAdmission};
use elohim_live_session::{
    focus::{room, Board, Focus, Replay, SignedFocus},
    Limits, SessionId, EXPIRY_MS, RENEW_INTERVAL_MS,
};
use iroh::{
    endpoint::Connection,
    protocol::{AcceptError, ProtocolHandler},
    Endpoint, EndpointId as NodeId,
};
use placement_core::live::{select, Host, RelayBudget, DEFAULT_REPLICAS};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, oneshot, watch, Semaphore},
    task::JoinSet,
    time::timeout,
};

pub(crate) const ALPN: &[u8] = b"elohim/station-focus/1";
const MAX: usize = 16;
/// Frame storage floor for the entire device's relay offer.
pub const RELAY_FRAME_BUDGET: u64 = MAX as u64 * 4096;
const PERIOD: Duration = Duration::from_millis(250);
type Source = BTreeMap<String, (String, u64)>;

/// Explicit local station work qualified by its own live mooring deadline.
#[derive(Clone, Debug)]
pub struct Publisher(watch::Sender<Source>);
impl Publisher {
    pub fn update(&self, work: Source) {
        self.0.send_if_modified(|old| {
            if old == &work {
                return false;
            }
            *old = work;
            true
        });
    }
}

/// Only independently authorized reader-hosts may be supplied by the caller.
pub struct Options {
    pub repository: String,
    pub hosts: Vec<Host>,
    pub serve: bool,
    /// Signed recipient ceiling, intersected with the live roster.
    pub readers: Option<Arc<BTreeSet<String>>>,
    /// Share across all rooms on this device. A reservation is a sender slot,
    /// never an entitlement to alter another service's custody budget.
    budget: Arc<Mutex<RelayBudget>>,
    /// Re-read the local contribution at each draw and during reconciliation.
    pub contribution: Option<Arc<dyn Fn() -> usize + Send + Sync>>,
    pub envelope: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    source: watch::Receiver<Source>,
}

impl Options {
    pub fn new(repository: String) -> (Self, Publisher) {
        let (tx, source) = watch::channel(Source::new());
        (
            Self {
                repository,
                hosts: vec![],
                serve: false,
                readers: None,
                budget: Arc::new(Mutex::new(RelayBudget::new(MAX))),
                contribution: None,
                envelope: None,
                source,
            },
            Publisher(tx),
        )
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Protocol {
    ingress: mpsc::Sender<(NodeId, SignedFocus, oneshot::Sender<u8>)>,
    admission: SharedAdmission,
    slots: Arc<Semaphore>,
}

impl ProtocolHandler for Protocol {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let remote = connection.remote_id();
        let Ok(_permit) = self.slots.try_acquire() else {
            return Ok(());
        };
        if !self
            .admission
            .read()
            .is_ok_and(|a| a.admits(&remote).is_some())
        {
            return Ok(());
        }
        let _ = timeout(Duration::from_secs(3), async {
            let (mut reply, mut stream) = connection.accept_bi().await.ok()?;
            let bytes = stream
                .read_to_end(Limits::default().max_frame_bytes)
                .await
                .ok()?;
            let message = serde_json::from_slice(&bytes).ok()?;
            let (tx, rx) = oneshot::channel();
            self.ingress.try_send((remote, message, tx)).ok()?;
            reply.write_all(&[rx.await.ok()?]).await.ok()?;
            reply.finish().ok()?;
            reply.stopped().await.ok()
        })
        .await;
        Ok(())
    }
}

fn atomic(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let path = dir.join(name);
    let tmp = path.with_extension("new");
    let mut f = fs::File::create(&tmp)?;
    io::Write::write_all(&mut f, bytes)?;
    f.sync_all()?;
    fs::rename(tmp, path)?;
    fs::File::open(dir)?.sync_all()
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct Checkpoint {
    generation: u64,
    replay: Replay,
}

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Counters {
    queued: u64,
    received_via_relay: u64,
    received_direct: u64,
    refused: u64,
}

struct Service {
    counters: Counters,
    delivered: Arc<std::sync::atomic::AtomicU64>,
    direct: Arc<std::sync::atomic::AtomicU64>,
    accepted: Arc<std::sync::atomic::AtomicU64>,
    refusal: Option<placement_core::live::Refusal>,
    draws: BTreeSet<(String, String)>,
    leaving: BTreeMap<(String, String), std::sync::Weak<()>>,
    options: Options,
    room: SessionId,
    admission: SharedAdmission,
    device: String,
    dir: PathBuf,
    endpoint: Endpoint,
    sign: Arc<crate::HeadSigner>,
    verify: Arc<dyn elohim_epr_rea::SignatureVerifier + Send + Sync>,
    incoming: mpsc::Receiver<(NodeId, SignedFocus, oneshot::Sender<u8>)>,
    board: Board,
    started: Instant,
    generation: u64,
    seq: u64,
    pending: BTreeMap<(String, String), SignedFocus>,
    sends: JoinSet<()>,
    outgoing: Arc<Semaphore>,
}

fn now() -> u64 {
    crate::daemon::unix_ms()
}

pub(crate) fn start(
    config: &PeerConfig,
    admission: SharedAdmission,
    endpoint: Endpoint,
    options: Options,
) -> io::Result<(Protocol, tokio::task::JoinHandle<()>)> {
    let (ingress, incoming) = mpsc::channel(MAX * 2);
    let protocol = Protocol {
        admission: admission.clone(),
        ingress,
        slots: Arc::new(Semaphore::new(MAX)),
    };
    let room = room(&config.chain_root, &options.repository);
    let dir = config.state_dir.clone();
    let mut checkpoint: Checkpoint = match fs::read(dir.join("live-watermarks.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Checkpoint::default(),
        Err(e) => return Err(e),
    };
    checkpoint.generation = checkpoint
        .generation
        .checked_add(1)
        .ok_or_else(|| io::Error::other("generation exhausted"))?;
    atomic(
        &dir,
        "live-watermarks.json",
        &serde_json::to_vec(&checkpoint)?,
    )?;
    // One supervised peer per device. Every room on that peer draws from
    // the same pool. Weak entries never keep a stopped device alive.
    static POOLS: std::sync::LazyLock<
        Mutex<BTreeMap<String, std::sync::Weak<Mutex<RelayBudget>>>>,
    > = std::sync::LazyLock::new(Default::default);
    let mut options = options;
    {
        let mut pools = POOLS
            .lock()
            .map_err(|_| io::Error::other("relay budget unavailable"))?;
        pools.retain(|_, p| p.strong_count() > 0);
        if let Some(pool) = pools.get(&config.device).and_then(|p| p.upgrade()) {
            options.budget = pool;
        } else {
            pools.insert(config.device.clone(), Arc::downgrade(&options.budget));
        }
    }
    let service = Service {
        counters: Counters::default(),
        delivered: Default::default(),
        direct: Default::default(),
        accepted: Default::default(),
        refusal: None,
        draws: Default::default(),
        leaving: Default::default(),
        options,
        room,
        admission,
        device: config.device.clone(),
        dir,
        endpoint,
        sign: config.signer.clone(),
        verify: config.verifier.clone(),
        incoming,
        board: Board::new(
            room,
            Limits {
                max_senders: MAX,
                ..Limits::default()
            },
            checkpoint.replay,
        ),
        started: Instant::now(),
        generation: checkpoint.generation,
        seq: 0,
        pending: BTreeMap::new(),
        sends: JoinSet::new(),
        outgoing: Arc::new(Semaphore::new(MAX * 2)),
    };
    let listener = service.listen("live.sock")?;
    let diagnostics = service.listen("live-status.sock")?;
    Ok((protocol, tokio::spawn(service.run(listener, diagnostics))))
}

impl Drop for Service {
    fn drop(&mut self) {
        self.sends.abort_all();
        if let Ok(mut pool) = self.options.budget.lock() {
            let _ = pool.reconcile(self.room.0, None, 0, false, now());
        }
    }
}

impl Service {
    fn permitted(&self, did: &str) -> bool {
        self.options
            .readers
            .as_ref()
            .is_none_or(|r| r.contains(did))
    }
    fn elapsed(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn hosts(&self) -> Vec<String> {
        let Ok(a) = self.admission.read() else {
            return vec![];
        };
        if !a.admits_device(a.chain_root()) {
            return vec![];
        }
        let eligible: Vec<_> = self
            .options
            .hosts
            .iter()
            .filter(|h| a.admits_device(&h.device) && self.permitted(&h.device))
            .cloned()
            .collect();
        select(&self.room.0, &eligible, DEFAULT_REPLICAS, now())
    }

    fn reconcile(&mut self, request: Option<&SignedFocus>) -> bool {
        let wall = now();
        let tick = self.elapsed();
        let hosts = self.hosts();
        let Ok(a) = self.admission.read() else {
            return false;
        };
        let mut host = self
            .options
            .hosts
            .iter()
            .find(|h| h.device == self.device && h.room == self.room.0)
            .cloned();
        let active: BTreeSet<_> = self
            .board
            .current(wall, tick)
            .filter(|f| a.admits_device(&f.focus.device))
            .map(|f| (f.focus.device.clone(), f.focus.session.clone()))
            .collect();
        self.leaving
            .retain(|(did, _), send| send.strong_count() > 0 && a.admits_device(did));
        self.draws
            .retain(|key| active.contains(key) || self.leaving.contains_key(key));
        let key = request.map(|f| (f.focus.device.clone(), f.focus.session.clone()));

        let admitted =
            a.admits_device(&self.device) && self.options.serve && hosts.contains(&self.device);
        drop(a);
        if let Some(h) = &mut host {
            if let Some(limit) = &self.options.contribution {
                h.max_senders = h.max_senders.min(limit());
            }
        }
        let limit = host.as_ref().map_or(0, |h| h.max_senders);
        let mut desired = self.draws.clone();
        if let Some(k) = &key {
            desired.insert(k.clone());
        }
        let enforced = admitted
            && !desired.is_empty()
            && self.options.envelope.as_ref().is_some_and(|check| check());
        let Ok(mut pool) = self.options.budget.lock() else {
            return false;
        };
        let result = pool.reconcile(self.room.0, host.as_ref(), desired.len(), enforced, wall);
        if let Err(reason) = result {
            self.refusal = Some(reason);
            self.counters.refused = self.counters.refused.saturating_add(1);
            if pool.reserved(&self.room.0) == 0 {
                self.draws.clear();
                self.pending.clear();
            }
            return false;
        }
        if request.is_some() {
            self.refusal = None;
        }
        self.draws = desired;
        limit > 0 && admitted && enforced
    }

    fn diagnostics(&self) -> serde_json::Value {
        let pool = self.options.budget.lock().ok();
        serde_json::json!({
            "room":self.room.to_string(),"selected":self.hosts(), "relaySlots":self.draws.len(),
            "deviceSlots":pool.as_ref().map(|p|p.used()),
            "releasedSlots":pool.as_ref().map(|p|p.released()),
            "generation":self.generation,
            "delivered":self.delivered.load(std::sync::atomic::Ordering::Relaxed),
            "directReceipts":self.direct.load(std::sync::atomic::Ordering::Relaxed),
            "relayAcceptances":self.accepted.load(std::sync::atomic::Ordering::Relaxed),
            "hostCommitment":self.options.hosts.iter().find(|h|h.device==self.device).map(|h|&h.commitment),
            "pending":self.pending.len(), "inFlight":self.sends.len(),
            "lastRefusal":self.refusal, "counters":self.counters
        })
    }

    fn receive(&mut self, remote: NodeId, frame: SignedFocus) -> io::Result<u8> {
        let hosts = self.hosts();
        let wall = now();
        let tick = self.elapsed();
        let sender = &frame.focus.device;
        let Ok(a) = self.admission.read() else {
            return Ok(0);
        };
        let Some(via) = a.admits(&remote) else {
            return Ok(0);
        };
        if !self.permitted(sender)
            || !self.permitted(&self.device)
            || !a.admits_device(&self.device)
            || sender == &self.device
            || !a.admits_device(sender)
            || (via != sender && !hosts.iter().any(|d| d == via))
        {
            return Ok(0);
        }
        let changed = self
            .board
            .current(wall, tick)
            .find(|f| f.focus.device == *sender && f.focus.session == frame.focus.session)
            .is_none_or(|old| {
                old.focus.station != frame.focus.station
                    || old.focus.generation != frame.focus.generation
            });
        let mut next = self.board.clone();
        if next
            .receive(frame.clone(), wall, tick, |did, bytes, sig| {
                self.verify.verify(did, bytes, sig)
            })
            .is_err()
        {
            return Ok(0);
        }
        let checkpoint = Checkpoint {
            generation: self.generation,
            replay: next.replay().clone(),
        };
        atomic(
            &self.dir,
            "live-watermarks.json",
            &serde_json::to_vec(&checkpoint)?,
        )?;
        self.board = next;
        let direct = via == sender;
        drop(a);
        if direct {
            self.counters.received_direct = self.counters.received_direct.saturating_add(1);
        } else {
            self.counters.received_via_relay = self.counters.received_via_relay.saturating_add(1);
        }
        let forwarding = direct
            && !hosts.iter().any(|h| h == sender)
            && self.options.serve
            && hosts.contains(&self.device)
            && (self.pending.len() < MAX
                || self
                    .pending
                    .contains_key(&(sender.clone(), frame.focus.session.clone())))
            && self.reconcile(Some(&frame));
        if forwarding {
            self.counters.queued = self.counters.queued.saturating_add(1);
            self.pending
                .insert((sender.clone(), frame.focus.session.clone()), frame);
        }
        if changed {
            fs::write(self.dir.join("live-revision"), [])?;
        }
        // v1 senders suppress fallback only on 1. A 2 is a receipt for
        // accepted local delivery, never a promise to forward.
        Ok(if forwarding { 1 } else { 2 })
    }

    fn dispatch(&mut self, frame: &SignedFocus, relaying: bool) {
        let Ok(bytes) = serde_json::to_vec(frame) else {
            return;
        };
        let hosts = self.hosts();
        if relaying
            && (!self.options.serve
                || !hosts.contains(&self.device)
                || !self.reconcile(Some(frame)))
        {
            return;
        }
        let Ok(a) = self.admission.read() else { return };
        if !self.permitted(&self.device)
            || !a.admits_device(&self.device)
            || !a.admits_device(&frame.focus.device)
        {
            return;
        }
        if self.sends.len() >= MAX * 2 {
            return;
        }
        let mut readers = Vec::new();
        let mut primary = Vec::new();
        let use_hosts = !relaying && !hosts.contains(&self.device);
        for did in a.devices() {
            if !self.permitted(did) || did == self.device || did == frame.focus.device {
                continue;
            }
            let host = hosts.iter().any(|d| d == did);
            if relaying && host {
                continue;
            }
            if let Some(node) = a.node_for(did) {
                if use_hosts && host {
                    primary.push(node);
                } else if readers.len() < MAX {
                    readers.push(node);
                }
            }
        }
        let expires = frame.focus.issued_ms.saturating_add(EXPIRY_MS);
        let envelope = self.options.envelope.clone();
        let contribution = self.options.contribution.clone();
        let budget = self.options.budget.clone();
        let room = self.room.0;
        let deadline = self
            .options
            .hosts
            .iter()
            .filter(|h| h.device == self.device && h.room == room)
            .map(|h| h.expires_ms)
            .min()
            .unwrap_or(0);
        let sending = Arc::new(());
        if relaying && frame.focus.station.is_none() {
            self.leaving.insert(
                (frame.focus.device.clone(), frame.focus.session.clone()),
                Arc::downgrade(&sending),
            );
        }
        let ceiling = self.options.readers.clone();
        let delivered = if relaying {
            self.delivered.clone()
        } else {
            self.direct.clone()
        };
        let accepted = self.accepted.clone();
        let ep = self.endpoint.clone();
        let admission = self.admission.clone();
        let slots = self.outgoing.clone();
        let origin = frame.focus.device.clone();
        let local = self.device.clone();
        self.sends.spawn(async move {
            let _sending = sending;
            // Only an authenticated host that queued the original under its
            // current envelope can displace direct delivery. No durable receipt.
            for targets in [primary, readers] {
                let mut batch = JoinSet::new();
                for node in targets {
                    let ep = ep.clone();
                    let data = bytes.clone();
                    let ceiling = ceiling.clone();
                    let delivered = delivered.clone();
                    let accepted = accepted.clone();
                    let contribution = contribution.clone();
                    let envelope = envelope.clone();
                    let budget = budget.clone();
                    let admission = admission.clone();
                    let slots = slots.clone();
                    let origin = origin.clone();
                    let local = local.clone();
                    batch.spawn(async move {
                        timeout(Duration::from_secs(3), async {
                            let _permit = slots.acquire().await.ok()?;
                            let conn = ep.connect(node, ALPN).await.ok()?;
                            let (mut stream, mut reply) = conn.open_bi().await.ok()?;
                            {
                                let a = admission.read().ok()?;
                                let target = a.admits(&node)?;
                                if ceiling
                                    .as_ref()
                                    .is_some_and(|readers| !readers.contains(target))
                                {
                                    return None;
                                }
                                if relaying && !a.admits_device(a.chain_root()) {
                                    return None;
                                }
                                (a.admits_device(&origin) && a.admits_device(&local))
                                    .then_some(())?;
                            }
                            if relaying {
                                let reserved = budget.lock().ok()?.reserved(&room);
                                if reserved == 0
                                    || reserved > contribution.as_ref().map_or(MAX, |offer| offer())
                                    || !envelope.as_ref().is_some_and(|check| check())
                                    || deadline <= now()
                                {
                                    return None;
                                }
                            }
                            if expires <= now() {
                                return None;
                            }
                            stream.write_all(&data).await.ok()?;
                            stream.finish().ok()?;
                            let ack = reply.read_to_end(1).await.ok()?;
                            let receipt = match ack.as_slice() {
                                [2] => Some(delivered),
                                [1] if !relaying => Some(accepted),
                                _ => None,
                            };
                            if let Some(counter) = receipt {
                                let _ = counter.try_update(
                                    std::sync::atomic::Ordering::Relaxed,
                                    std::sync::atomic::Ordering::Relaxed,
                                    |v| Some(v.saturating_add(1)),
                                );
                            }
                            Some(ack == [1])
                        })
                        .await
                        .ok()
                        .flatten()
                        .unwrap_or(false)
                    });
                }
                let mut queued = false;
                while let Some(result) = batch.join_next().await {
                    queued |= result.unwrap_or(false);
                }
                if queued {
                    break;
                }
            }
        });
    }

    fn publish(&mut self, previous: &mut Source, renew: bool) {
        let wall = now();
        let next: Source = self
            .options
            .source
            .borrow_and_update()
            .iter()
            .filter(|(_, (_, end))| *end > wall)
            .take(MAX)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let sessions: BTreeSet<_> = previous.keys().chain(next.keys()).cloned().collect();
        for session in sessions {
            let station = next.get(&session).map(|(s, _)| s.clone());
            if !renew && previous.get(&session).map(|(s, _)| s) == station.as_ref() {
                continue;
            }
            self.seq += 1;
            let focus = Focus {
                room: self.room,
                device: self.device.clone(),
                session,
                generation: self.generation,
                seq: self.seq,
                issued_ms: wall,
                station,
            };
            if let Ok(frame) = focus.sign(|m| (self.sign)(m)) {
                self.dispatch(&frame, false);
            }
        }
        *previous = next;
    }
}

#[cfg(unix)]
impl Service {
    fn listen(&self, name: &str) -> io::Result<tokio::net::UnixListener> {
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};
        let path = self.dir.join(name);
        if path
            .symlink_metadata()
            .is_ok_and(|m| m.file_type().is_socket())
        {
            fs::remove_file(&path)?;
        }
        let socket = tokio::net::UnixListener::bind(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        fs::write(self.dir.join("live-revision"), [])?;
        Ok(socket)
    }

    fn snapshot(&mut self) -> io::Result<Vec<u8>> {
        let wall = now();
        let tick = self.elapsed();
        let a = self
            .admission
            .read()
            .map_err(|_| io::Error::other("admission unavailable"))?;
        if !a.admits_device(&self.device) {
            return Err(io::Error::other("device removed"));
        }
        self.board.retain(|d| a.admits_device(d));
        self.board.expire(wall, tick);
        let rows: Vec<_> = self.board.current(wall, tick).map(|f| &f.focus).collect();
        Ok(serde_json::to_vec(&rows)?)
    }

    async fn run(
        mut self,
        listener: tokio::net::UnixListener,
        diagnostics: tokio::net::UnixListener,
    ) {
        use tokio::io::AsyncWriteExt;
        let mut previous = Source::new();
        let mut last = Instant::now();
        let mut dirty = true;
        let mut expire_until = None;
        let mut visible = 0;
        let mut interval = tokio::time::interval(PERIOD);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                item=self.incoming.recv()=>match item {
                    Some((remote,msg,reply))=>{
                        match self.receive(remote,msg) {
                            Ok(queued) => {let _ = reply.send(queued);}
                            Err(e) => {eprintln!("live session stopped: {e}");break}
                        }
                        if self.board.latest(now(),self.elapsed()).next().is_some(){
                            expire_until=Some(Instant::now()+Duration::from_millis(EXPIRY_MS+1000));
                            visible=self.board.current(now(),self.elapsed()).count();
                        }
                    },
                    None=>break
                },
                changed=self.options.source.changed()=>{if changed.is_err(){break} dirty=true;},
                _=interval.tick(), if dirty || !previous.is_empty() || !self.pending.is_empty() || !self.draws.is_empty() || expire_until.is_some()=>{
                    if !self.draws.is_empty() && self.pending.is_empty() { self.reconcile(None); }
                    if let Some(until)=expire_until {
                        let wall=now();
                        let tick=self.elapsed();
                        if let Ok(a)=self.admission.read(){self.board.retain(|d|a.admits_device(d));}
                        self.board.expire(wall,tick);
                        let current=self.board.current(wall,tick).count();
                        if current!=visible{let _=fs::write(self.dir.join("live-revision"),[]);visible=current;}
                        if Instant::now()>=until{expire_until=None;}
                    }
                    let renew=last.elapsed()>=Duration::from_millis(RENEW_INTERVAL_MS);
                    if dirty || renew || previous.values().any(|(_,expires)|*expires<=now()){
                        self.publish(&mut previous,renew);
                        dirty=false;
                        if renew{last=Instant::now();}
                    }
                    for msg in std::mem::take(&mut self.pending).into_values(){
                        if msg.focus.issued_ms.saturating_add(EXPIRY_MS)>now(){self.dispatch(&msg,true);}
                    }
                },
                result=diagnostics.accept()=>{
                    let Ok((mut conn,_))=result else{break};
                    let bytes=self.diagnostics().to_string();
                    let _=timeout(Duration::from_millis(50),conn.write_all(bytes.as_bytes())).await;
                },
                result=listener.accept()=>{
                    let Ok((mut conn,_))=result else{break};
                    if let Ok(bytes)=self.snapshot(){
                        let _=timeout(Duration::from_millis(50),conn.write_all(&bytes)).await;
                    }
                },
                _=self.sends.join_next(), if !self.sends.is_empty()=>{}
            }
        }
    }
}

/// A read-only query of the current process. Never interpret an unavailable
/// socket as evidence that anyone left. No frame contents are cached on disk.
#[cfg(unix)]
pub fn snapshot(dir: &Path, chain: &str, repository: &str) -> io::Result<Vec<Focus>> {
    use std::io::Read;
    let stream = std::os::unix::net::UnixStream::connect(dir.join("live.sock"))?;
    stream.set_read_timeout(Some(Duration::from_millis(150)))?;
    let mut bytes = Vec::new();
    stream.take(64 * 1024).read_to_end(&mut bytes)?;
    let frames: Vec<Focus> = serde_json::from_slice(&bytes)?;
    let expected = room(chain, repository);
    Ok(frames
        .into_iter()
        .filter(|f| f.room == expected && f.issued_ms.saturating_add(EXPIRY_MS) > now())
        .collect())
}
pub use elohim_live_session::focus::room as station_room;
pub use elohim_live_session::EXPIRY_MS as TTL_MS;
pub use placement_core::live::Host as ReaderHost;

/// Aggregate, process-lifetime observations only. Missing on older peers.
#[cfg(unix)]
pub fn diagnostics(dir: &Path, chain: &str, repository: &str) -> io::Result<serde_json::Value> {
    use std::io::Read;
    let socket = std::os::unix::net::UnixStream::connect(dir.join("live-status.sock"))?;
    socket.set_read_timeout(Some(Duration::from_millis(200)))?;
    let status: serde_json::Value = serde_json::from_reader(socket.take(16384))?;
    if status["room"] != room(chain, repository).to_string() {
        return Err(io::Error::other("wrong station room"));
    }
    Ok(status)
}
