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
    Endpoint, NodeId,
};
use placement_core::live::{select, Host, DEFAULT_REPLICAS};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, oneshot, watch, Semaphore},
    task::JoinSet,
    time::timeout,
};

pub(crate) const ALPN: &[u8] = b"elohim/station-focus/1";
const MAX: usize = 16;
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
                envelope: None,
                source,
            },
            Publisher(tx),
        )
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Protocol {
    ingress: mpsc::Sender<(NodeId, SignedFocus, oneshot::Sender<bool>)>,
    admission: SharedAdmission,
    slots: Arc<Semaphore>,
}

impl ProtocolHandler for Protocol {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        let remote = connection.remote_node_id()?;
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
            reply.write_all(&[u8::from(rx.await.ok()?)]).await.ok()?;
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

struct Service {
    options: Options,
    room: SessionId,
    admission: SharedAdmission,
    device: String,
    dir: PathBuf,
    endpoint: Endpoint,
    sign: Arc<crate::HeadSigner>,
    verify: Arc<dyn elohim_epr_rea::SignatureVerifier + Send + Sync>,
    incoming: mpsc::Receiver<(NodeId, SignedFocus, oneshot::Sender<bool>)>,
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
    let limit = options
        .hosts
        .iter()
        .filter(|h| {
            h.device == config.device && h.room == room.0 && h.reader && h.expires_ms > now()
        })
        .map(|h| h.max_senders)
        .min()
        .unwrap_or(MAX)
        .clamp(1, MAX);
    let service = Service {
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
                max_senders: limit,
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
    let listener = service.listen()?;
    Ok((protocol, tokio::spawn(service.run(listener))))
}

impl Service {
    fn elapsed(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn hosts(&self) -> Vec<String> {
        let Ok(a) = self.admission.read() else {
            return vec![];
        };
        let eligible: Vec<_> = self
            .options
            .hosts
            .iter()
            .filter(|h| a.admits_device(&h.device))
            .cloned()
            .collect();
        select(&self.room.0, &eligible, DEFAULT_REPLICAS, now())
    }

    fn receive(&mut self, remote: NodeId, frame: SignedFocus) -> io::Result<bool> {
        let hosts = self.hosts();
        let wall = now();
        let tick = self.elapsed();
        let sender = &frame.focus.device;
        let Ok(a) = self.admission.read() else {
            return Ok(false);
        };
        let Some(via) = a.admits(&remote) else {
            return Ok(false);
        };
        if sender == &self.device
            || !a.admits_device(sender)
            || (via != sender && !hosts.iter().any(|d| d == via))
        {
            return Ok(false);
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
            return Ok(false);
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
        let forwarding = via == sender
            && !hosts.iter().any(|h| h == sender)
            && self.options.serve
            && hosts.contains(&self.device)
            && (self.pending.len() < MAX
                || self
                    .pending
                    .contains_key(&(sender.clone(), frame.focus.session.clone())))
            && self.options.envelope.as_ref().is_some_and(|check| check());
        if forwarding {
            self.pending
                .insert((sender.clone(), frame.focus.session.clone()), frame);
        }
        if changed {
            fs::write(self.dir.join("live-revision"), [])?;
        }
        Ok(forwarding)
    }

    fn dispatch(&mut self, frame: &SignedFocus, relaying: bool) {
        let Ok(bytes) = serde_json::to_vec(frame) else {
            return;
        };
        let hosts = self.hosts();
        if relaying
            && (!self.options.serve
                || !hosts.contains(&self.device)
                || self.options.envelope.as_ref().is_none_or(|check| !check()))
        {
            return;
        }
        let Ok(a) = self.admission.read() else { return };
        if !a.admits_device(&self.device) || !a.admits_device(&frame.focus.device) {
            return;
        }
        if self.sends.len() >= MAX * 2 {
            return;
        }
        let mut readers = Vec::new();
        let mut primary = Vec::new();
        let use_hosts = !relaying && !hosts.contains(&self.device);
        for did in a.devices() {
            if did == self.device || did == frame.focus.device {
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
        let ep = self.endpoint.clone();
        let admission = self.admission.clone();
        let slots = self.outgoing.clone();
        let origin = frame.focus.device.clone();
        let local = self.device.clone();
        self.sends.spawn(async move {
            // Only an authenticated host that queued the original under its
            // current envelope can displace direct delivery. No durable receipt.
            for targets in [primary, readers] {
                let mut batch = JoinSet::new();
                for node in targets {
                    let ep = ep.clone();
                    let data = bytes.clone();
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
                                a.admits(&node)?;
                                (a.admits_device(&origin) && a.admits_device(&local))
                                    .then_some(())?;
                            }
                            stream.write_all(&data).await.ok()?;
                            stream.finish().ok()?;
                            Some(reply.read_to_end(1).await.ok()? == [1])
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
    fn listen(&self) -> io::Result<tokio::net::UnixListener> {
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};
        let path = self.dir.join("live.sock");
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

    async fn run(mut self, listener: tokio::net::UnixListener) {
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
                _=interval.tick(), if dirty || !previous.is_empty() || !self.pending.is_empty() || expire_until.is_some()=>{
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
