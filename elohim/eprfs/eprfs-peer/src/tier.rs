//! The tier ALPN: a device serves its own eprfs store to the person's other admitted devices
//! (spec §3.2), and asks theirs.
//!
//! One request per bidirectional stream. Each frame is a big-endian `u32` length and then that
//! many bytes of canonical DAG-CBOR (the codec eprfs-core encodes trees with): a [`TierRequest`]
//! one way, a [`TierAnswer`] back. A length past the cap is refused, and a body is read as it
//! arrives, so memory follows the bytes a peer actually sent, never the length it claimed.
//!
//! Serving work is bounded three ways ([`TierLimits`]): every frame must arrive (or leave) within
//! a deadline, one connection has at most a few streams answered at once, and every connection of
//! one [`TierProtocol`] shares a bound on streams in flight. That bound is two pools: the node id
//! iroh authenticated is classified when each stream is accepted, and admitted devices draw on
//! one pool, everyone else on a smaller other, so a stranger flood never sheds the person's own
//! devices. A stream finding its pool empty is reset at once, before any byte of it is read. The
//! request itself is still judged on decode, so a device dropped by a reload mid-connection gets
//! the uniform refusal, and a stranger's refusal is unchanged.
//!
//! Beside the tree endpoint, a tier may mount a [`BlobMount`]: [`TierRequest::Manifest`] and
//! [`TierRequest::Blob`] ask for a derivation artifact this device holds custody of, by its output
//! CID, on the same ALPN and framing. The gate judges them by the [`ServeScope`] the tier was
//! built with (artifact-store design §1.2–§1.3).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use bytes::Bytes;
use eprfs_core::{
    encode_tree, BatchOptions, BlobCid, DirListing, EprfsStorage, ItemAbsence, ReadLeaf, TierId,
    TreeChange, TreeError, TreeLimits, TreeNode, TreePath, TreeResult, View,
};
use eprfs_serve::TierEndpoint;
use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use iroh::protocol::{AcceptError, ProtocolHandler};
use iroh::{Endpoint, EndpointAddr as NodeAddr, EndpointId as NodeId};
use seam_contracts::Unanswered;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::blob_mount::{self, Answered, BlobMount};
use crate::error::PeerError;
use crate::gate::{ServeScope, SharedAdmission, StewardDevicesGate, WholeStoreScope};
use crate::head::ChannelHead;

/// The ALPN a device's tier answers on.
pub const TIER_ALPN: &[u8] = b"/elohim/eprfs-tier/1.0.0";

/// The default largest request frame, in bytes. A request names roots, paths and a view; a view
/// of 256 paths at `TreeLimits::max_path_bytes` (4096) fits.
pub const MAX_REQUEST_FRAME_BYTES: u32 = 1024 * 1024;

/// The largest answer frame, in bytes: four `TreeLimits::max_node_bytes` (4 MiB). The client
/// refuses an answer past it; a server never sends one larger, whatever its [`TierLimits`] say.
/// An answer past the server's cap (a leaf or a diff that large) is sent as
/// [`TierAnswer::Failed`], never truncated.
pub const MAX_ANSWER_FRAME_BYTES: u32 = 16 * 1024 * 1024;

/// The default number of streams of one connection answered at once. Further streams wait in
/// QUIC's own flow control until one finishes (RS-CON-02: bounded concurrent work).
pub const MAX_CONCURRENT_STREAMS: usize = 8;

/// The default number of admitted devices' streams in flight across every connection of one
/// [`TierProtocol`].
pub const MAX_IN_FLIGHT_STREAMS: usize = 64;

/// The default number of unadmitted streams in flight across every connection of one
/// [`TierProtocol`]: enough for a stranger to receive its refusal, too few to crowd anything.
pub const MAX_UNADMITTED_IN_FLIGHT_STREAMS: usize = 8;

/// The default time one frame may take to arrive or to leave.
pub const FRAME_DEADLINE: Duration = Duration::from_secs(10);

/// The QUIC error code a refused or timed-out frame resets its stream with.
const REFUSED_FRAME: u32 = 1;

/// The QUIC error code a stream shed at the in-flight bound is reset with.
const BUSY: u32 = 2;

/// Whether a tier stream error is the server's exact [`BUSY`] stream reset: the server sheds a
/// stream at its in-flight bound and leaves the connection up (see the accept loop). A
/// connection-level close is never BUSY, whatever its code: re-issuing reads on a closed
/// connection could only fail again.
pub(crate) fn is_busy(error: &PeerError) -> bool {
    let PeerError::TierStream(source) = error else {
        return false;
    };
    let busy = VarInt::from_u32(BUSY);
    matches!(
        source.downcast_ref::<iroh::endpoint::ReadError>(),
        Some(iroh::endpoint::ReadError::Reset(code)) if *code == busy
    ) || matches!(
        source.downcast_ref::<iroh::endpoint::ReadExactError>(),
        Some(iroh::endpoint::ReadExactError::ReadError(
            iroh::endpoint::ReadError::Reset(code)
        )) if *code == busy
    ) || matches!(
        source.downcast_ref::<iroh::endpoint::WriteError>(),
        Some(iroh::endpoint::WriteError::Stopped(code)) if *code == busy
    )
}

/// Whether a tier exchange reached an open stream that the peer then refused or closed.
///
/// This deliberately excludes connection loss: callers may use a peer reset or an answer-less
/// FIN as evidence that the peer is reachable even when it does not understand the request.
pub(crate) fn is_peer_stream_refusal(error: &PeerError) -> bool {
    let PeerError::TierStream(source) = error else {
        return false;
    };
    matches!(
        source.downcast_ref::<iroh::endpoint::ReadExactError>(),
        Some(iroh::endpoint::ReadExactError::FinishedEarly(_))
            | Some(iroh::endpoint::ReadExactError::ReadError(
                iroh::endpoint::ReadError::Reset(_) | iroh::endpoint::ReadError::ClosedStream
            ))
    ) || matches!(
        source.downcast_ref::<iroh::endpoint::ReadError>(),
        Some(iroh::endpoint::ReadError::Reset(_) | iroh::endpoint::ReadError::ClosedStream)
    ) || matches!(
        source.downcast_ref::<iroh::endpoint::WriteError>(),
        Some(iroh::endpoint::WriteError::Stopped(_) | iroh::endpoint::WriteError::ClosedStream)
    )
}

/// How a [`TierProtocol`] bounds its work. `Clone` shares the two in-flight pools: every protocol
/// cloned from one set of limits draws on the same bounds.
#[derive(Debug, Clone)]
pub struct TierLimits {
    /// The tree limits the endpoint reads under.
    pub tree: TreeLimits,
    /// A request frame past this is refused and its stream reset.
    pub max_request_frame_bytes: u32,
    /// An answer past this is sent as [`TierAnswer::Failed`]. Never above
    /// [`MAX_ANSWER_FRAME_BYTES`], the client's own cap.
    pub max_answer_frame_bytes: u32,
    /// Each request frame must arrive, and each answer frame leave, within this; a stream that
    /// stalls past it is reset and its permits returned.
    pub frame_deadline: Duration,
    /// Streams of one connection answered at once; at least one.
    pub max_streams_per_connection: usize,
    /// Admitted devices' streams in flight across every connection, from accept to answer. A
    /// stream that finds no permit is reset at once (shed), before any byte of it is read.
    pub admitted_in_flight: Arc<Semaphore>,
    /// Every other node id's streams in flight across every connection, shed alike. Strangers
    /// draw only on this pool, never on the admitted one.
    pub unadmitted_in_flight: Arc<Semaphore>,
}

impl Default for TierLimits {
    fn default() -> TierLimits {
        TierLimits {
            tree: TreeLimits::default(),
            max_request_frame_bytes: MAX_REQUEST_FRAME_BYTES,
            max_answer_frame_bytes: MAX_ANSWER_FRAME_BYTES,
            frame_deadline: FRAME_DEADLINE,
            max_streams_per_connection: MAX_CONCURRENT_STREAMS,
            admitted_in_flight: Arc::new(Semaphore::new(MAX_IN_FLIGHT_STREAMS)),
            unadmitted_in_flight: Arc::new(Semaphore::new(MAX_UNADMITTED_IN_FLIGHT_STREAMS)),
        }
    }
}

/// One question to a device's tier: [`TierEndpoint`]'s read, list and diff, or one object of a
/// derivation artifact from its mount.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum TierRequest {
    /// The signed channel head this device announced last in this run. It answers a liveness
    /// probe, and the question whether the caller has folded the latest root. The caller must apply
    /// the same signature, admission and ordering checks as gossip.
    Head,
    /// [`TierEndpoint::serve_read`]: one file or symlink and its bytes.
    Read { root: BlobCid, path: TreePath },
    /// [`TierEndpoint::serve_list`]: one directory's entries.
    List { root: BlobCid, path: TreePath },
    /// [`TierEndpoint::serve_diff`]: the changes from `old` to `new` under `view`.
    Diff {
        old: BlobCid,
        new: BlobCid,
        view: View,
    },
    /// The manifest of the artifact whose complete output is `artifact`. The answer names the
    /// manifest's own CID; decoding it and checking it names `artifact` is the fetcher's.
    Manifest { artifact: BlobCid },
    /// One exact custody record. `cid: None` asks for its manifest, otherwise for a member.
    /// A distinct wire variant makes older servers fail closed rather than ignore the binding.
    Record {
        artifact: BlobCid,
        manifest: BlobCid,
        key: Option<BlobCid>,
        cid: Option<BlobCid>,
    },
    /// The object `cid` (a chunk, or the manifest) of the artifact `artifact`. Asked under the
    /// artifact, never alone: an object is served only as part of an artifact granted here.
    Blob { artifact: BlobCid, cid: BlobCid },
}

/// A device tier's answer to one [`TierRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum TierAnswer {
    /// The latest signed head's canonical wire bytes. `None` is deliberately identical for an
    /// unadmitted requester, a device that has not announced since it started, and one that cannot
    /// project its log now.
    Head {
        head: Option<Bytes>,
    },
    Read(ReadLeaf),
    List(DirListing),
    Diff(Vec<TreeChange>),
    /// One object of an artifact: its bytes, which must hash to `cid`.
    Blob {
        cid: BlobCid,
        bytes: Bytes,
    },
    /// The endpoint did not answer for the object at `path` under `cid`, with ruling 7's three
    /// parts ([`TreeError::Unanswered`]). To a requester outside reach this is the uniform
    /// refusal, alike for a held root and an unknown one.
    Unanswered {
        cid: BlobCid,
        path: TreePath,
        why: Unanswered<ItemAbsence>,
    },
    /// Any other tree error, by its message, or an answer too large for one frame. Only an
    /// admitted device can receive one: the gate refuses everyone else first.
    Failed {
        reason: String,
    },
}

impl TierAnswer {
    fn from_tree<T>(answer: TreeResult<T>, wrap: impl FnOnce(T) -> TierAnswer) -> TierAnswer {
        match answer {
            Ok(value) => wrap(value),
            Err(TreeError::Unanswered { cid, path, why }) => TierAnswer::Unanswered {
                cid,
                path,
                why: *why,
            },
            Err(other) => TierAnswer::Failed {
                reason: other.to_string(),
            },
        }
    }
}

/// What a [`TierProtocol`] has seen. The answers keep apart less than this does: a stranger's
/// refusal and a missing root look the same to the stranger, not here.
#[derive(Debug, Default)]
struct TierCounters {
    requests: AtomicU64,
    unadmitted: AtomicU64,
    refused_frames: AtomicU64,
    timed_out_frames: AtomicU64,
    shed_streams: AtomicU64,
    oversized_answers: AtomicU64,
    served_manifests: AtomicU64,
    served_chunks: AtomicU64,
    refused_scope: AtomicU64,
}

/// A snapshot of a [`TierProtocol`]'s counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TierCountersSnapshot {
    /// Requests decoded and answered.
    pub requests: u64,
    /// Of those, requests from a node id admission did not map to a device.
    pub unadmitted: u64,
    /// Streams reset for a request frame past the cap, one that did not decode, or a stream that
    /// failed or closed before its frame was whole.
    pub refused_frames: u64,
    /// Streams reset because a frame did not arrive or leave within the deadline.
    pub timed_out_frames: u64,
    /// Streams reset unread because the in-flight bound was full.
    pub shed_streams: u64,
    /// Answers sent as [`TierAnswer::Failed`] for exceeding the answer frame cap.
    pub oversized_answers: u64,
    /// Artifact manifests served by the mount.
    pub served_manifests: u64,
    /// Artifact chunks served by the mount.
    pub served_chunks: u64,
    /// Artifact requests the gate refused, strangers' included (a stranger is only counted).
    pub refused_scope: u64,
}

impl TierCounters {
    fn bump(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    fn snapshot(&self) -> TierCountersSnapshot {
        let read = |c: &AtomicU64| c.load(Ordering::Relaxed);
        TierCountersSnapshot {
            requests: read(&self.requests),
            unadmitted: read(&self.unadmitted),
            refused_frames: read(&self.refused_frames),
            timed_out_frames: read(&self.timed_out_frames),
            shed_streams: read(&self.shed_streams),
            oversized_answers: read(&self.oversized_answers),
            served_manifests: read(&self.served_manifests),
            served_chunks: read(&self.served_chunks),
            refused_scope: read(&self.refused_scope),
        }
    }
}

/// The tier ALPN's [`ProtocolHandler`]: a [`TierEndpoint`] over this device's own store, gated by
/// [`StewardDevicesGate`]. Mount it on a router under [`TIER_ALPN`].
///
/// It serves this store only: no upstream chain, so it never forwards a miss on a peer's behalf.
#[derive(Clone)]
pub struct TierProtocol {
    inner: Arc<Inner>,
    book: crate::connections::ConnectionBook,
    /// The admission the gate reads, held here too so a connection is booked under the same read.
    admission: SharedAdmission,
}

struct Inner {
    gate: StewardDevicesGate,
    endpoint: TierEndpoint<StewardDevicesGate>,
    /// The identity the tier stamps on what it answers; the mount's refusals use the endpoint's.
    self_id: TierId,
    /// The artifact mount, when this tier serves artifacts.
    mount: Option<Arc<BlobMount>>,
    limits: TierLimits,
    counters: TierCounters,
    head: Arc<RwLock<Option<ChannelHead>>>,
}

impl std::fmt::Debug for TierProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TierProtocol")
            .field("self_id", self.inner.endpoint.self_id())
            .finish_non_exhaustive()
    }
}

impl TierProtocol {
    /// Serve `store` as `self_id`, answering only the devices `admission` admits. The gate and the
    /// node-id lookup share the one `admission`, so they cannot disagree. Work is bounded by
    /// `limits` ([`TierLimits::default`] for the defaults).
    ///
    /// # Errors
    ///
    /// The [`TierEndpoint::new`] refusals: an indexical `self_id`.
    pub fn new(
        self_id: TierId,
        store: Arc<dyn EprfsStorage>,
        admission: SharedAdmission,
        limits: TierLimits,
    ) -> eprfs_core::Result<TierProtocol> {
        TierProtocol::with_scope(
            self_id,
            store,
            admission,
            limits,
            Arc::new(WholeStoreScope),
            None,
        )
    }

    /// Serve `store` as `self_id` behind a gate judging roots and objects by `scope`, and answer
    /// artifact requests from `mount` (none when `None`: every artifact request is refused).
    ///
    /// # Errors
    ///
    /// The [`TierEndpoint::new`] refusals: an indexical `self_id`.
    pub fn with_scope(
        self_id: TierId,
        store: Arc<dyn EprfsStorage>,
        admission: SharedAdmission,
        limits: TierLimits,
        scope: Arc<dyn ServeScope>,
        mount: Option<Arc<BlobMount>>,
    ) -> eprfs_core::Result<TierProtocol> {
        let gate = StewardDevicesGate::with_scope(admission.clone(), scope);
        let endpoint = TierEndpoint::new(self_id.clone(), store, gate.clone(), None, limits.tree)?;
        Ok(TierProtocol {
            book: crate::connections::ConnectionBook::default(),
            admission,
            inner: Arc::new(Inner {
                gate,
                endpoint,
                self_id,
                mount,
                limits,
                counters: TierCounters::default(),
                head: Arc::new(RwLock::new(None)),
            }),
        })
    }

    /// Serve the signed head in `head`, if any, through [`TierRequest::Head`].
    pub fn with_head(mut self, head: Arc<RwLock<Option<ChannelHead>>>) -> TierProtocol {
        Arc::get_mut(&mut self.inner)
            .expect("a newly built tier protocol has one owner")
            .head = head;
        self
    }

    /// Record accepted connections in `book`, so a reload that drops a device can close what it
    /// holds open, and count there each connection accepted from a node id not admitted (it is
    /// still answered, with the uniform refusal).
    pub fn with_book(mut self, book: crate::connections::ConnectionBook) -> TierProtocol {
        self.book = book;
        self
    }

    pub fn counters(&self) -> TierCountersSnapshot {
        self.inner.counters.snapshot()
    }

    /// The endpoint's own serving counters.
    pub fn serve_counters(&self) -> eprfs_serve::ServeCountersSnapshot {
        self.inner.endpoint.counters()
    }
}

impl ProtocolHandler for TierProtocol {
    async fn accept(&self, connection: Connection) -> Result<(), AcceptError> {
        // The handshake proved the peer holds this node id's key; nothing it sends names it.
        let remote = connection.remote_id();
        // Booked under the same read of admission that admitted it, so a reload (which takes the
        // write lock, then closes what the book holds) cannot slip between the two. Fail closed.
        let admitted = match self.admission.read() {
            Ok(admission) if admission.admits(&remote).is_some() => {
                self.book.admitted(remote, &connection);
                true
            }
            _ => false,
        };
        if !admitted {
            self.book.refused(remote);
        }
        let connection_id = connection.stable_id();
        let per_connection = self.inner.limits.max_streams_per_connection.max(1);
        let mut streams = JoinSet::new();
        loop {
            while streams.try_join_next().is_some() {}
            while streams.len() >= per_connection {
                if streams.join_next().await.is_none() {
                    break;
                }
            }
            let Ok((mut send, mut recv)) = connection.accept_bi().await else {
                break;
            };
            // The pool is chosen by the authenticated node id's admission now, read once and fail
            // closed; the request is still judged on decode. The permit is taken before any byte
            // is read and held until the stream's task ends, on every path (a dropped or aborted
            // task drops its permit).
            let pool = if self.inner.gate.requester(&remote).agent().is_some() {
                &self.inner.limits.admitted_in_flight
            } else {
                &self.inner.limits.unadmitted_in_flight
            };
            let Ok(permit) = Arc::clone(pool).try_acquire_owned() else {
                TierCounters::bump(&self.inner.counters.shed_streams);
                // Best effort: the stream is being refused either way.
                let _ = recv.stop(VarInt::from_u32(BUSY));
                let _ = send.reset(VarInt::from_u32(BUSY));
                continue;
            };
            let inner = Arc::clone(&self.inner);
            streams.spawn(async move {
                inner.answer_stream(remote, connection_id, send, recv).await;
                drop(permit);
            });
        }
        while streams.join_next().await.is_some() {}
        // The requester went away: what it was drawing on this connection closes as partial.
        if let Some(mount) = &self.inner.mount {
            mount.connection_closed(connection_id);
        }
        Ok(())
    }
}

impl Inner {
    /// Answer one stream. Stream failures end it quietly: the peer sees its stream fail.
    async fn answer_stream(
        &self,
        remote: NodeId,
        connection: usize,
        mut send: SendStream,
        mut recv: RecvStream,
    ) {
        let deadline = self.limits.frame_deadline;
        let cap = self.limits.max_request_frame_bytes;
        let read = tokio::time::timeout(deadline, read_frame::<TierRequest>(&mut recv, cap)).await;
        let request = match read {
            Ok(Ok(request)) => request,
            Ok(Err(_)) | Err(_) => {
                let counter = if read.is_err() {
                    &self.counters.timed_out_frames
                } else {
                    &self.counters.refused_frames
                };
                TierCounters::bump(counter);
                // Best effort: the stream is being abandoned either way.
                let _ = recv.stop(VarInt::from_u32(REFUSED_FRAME));
                let _ = send.reset(VarInt::from_u32(REFUSED_FRAME));
                return;
            }
        };
        TierCounters::bump(&self.counters.requests);
        // Admission is read per request, so a reload reaches an already-open connection.
        let who = self.gate.requester(&remote);
        if who.agent().is_none() {
            TierCounters::bump(&self.counters.unadmitted);
        }
        let answer = self.answer(&who, connection, request).await;
        let cap = self
            .limits
            .max_answer_frame_bytes
            .min(MAX_ANSWER_FRAME_BYTES);
        let frame = match encode_frame(&answer, cap) {
            Ok(frame) => frame,
            Err(e) => {
                TierCounters::bump(&self.counters.oversized_answers);
                let failed = TierAnswer::Failed {
                    reason: e.to_string(),
                };
                // A failure names only the cap and the size; it fits the client's own cap.
                match encode_frame(&failed, MAX_ANSWER_FRAME_BYTES) {
                    Ok(frame) => frame,
                    Err(_) => return,
                }
            }
        };
        match tokio::time::timeout(deadline, send.write_all(&frame)).await {
            // Best effort: a peer that went away has nothing left to read.
            Ok(Ok(())) => {
                let _ = send.finish();
            }
            Ok(Err(_)) => {}
            Err(_) => {
                TierCounters::bump(&self.counters.timed_out_frames);
                let _ = send.reset(VarInt::from_u32(REFUSED_FRAME));
            }
        }
    }

    async fn answer(
        &self,
        who: &eprfs_core::Requester,
        connection: usize,
        request: TierRequest,
    ) -> TierAnswer {
        // No upstream: the endpoint reads its own store only, so a requester's options are moot.
        let opts = BatchOptions::default();
        let endpoint = &self.endpoint;
        match request {
            TierRequest::Head => {
                let head = who.agent().is_some().then(|| {
                    self.head
                        .read()
                        .ok()
                        .and_then(|head| head.as_ref().and_then(|head| head.to_wire().ok()))
                });
                TierAnswer::Head {
                    head: head.flatten().map(Bytes::from),
                }
            }
            TierRequest::Read { root, path } => TierAnswer::from_tree(
                endpoint.serve_read(who, &root, &path, &opts).await,
                TierAnswer::Read,
            ),
            TierRequest::List { root, path } => TierAnswer::from_tree(
                endpoint.serve_list(who, &root, &path, &opts).await,
                TierAnswer::List,
            ),
            TierRequest::Diff { old, new, view } => TierAnswer::from_tree(
                endpoint.serve_diff(who, &old, &new, &view, &opts).await,
                TierAnswer::Diff,
            ),
            TierRequest::Manifest { .. }
            | TierRequest::Blob { .. }
            | TierRequest::Record { .. } => {
                let (answer, answered) = blob_mount::answer(
                    self.mount.as_deref(),
                    &self.gate,
                    &self.self_id,
                    who,
                    connection,
                    &request,
                )
                .await;
                let counter = match answered {
                    Answered::Manifest => Some(&self.counters.served_manifests),
                    Answered::Chunk => Some(&self.counters.served_chunks),
                    Answered::Refused => Some(&self.counters.refused_scope),
                    Answered::Other => None,
                };
                if let Some(counter) = counter {
                    TierCounters::bump(counter);
                }
                answer
            }
        }
    }
}

/// Ask `peer`'s tier one question on a new connection, then close it.
///
/// The dialer builds `peer` itself (a relay URL or direct addresses): the roster carries node ids
/// only. The node id `peer` names is the one iroh authenticates, so the answer is from that
/// device.
///
/// # Errors
///
/// As [`tier_request`], and [`PeerError::TierConnect`] when the peer cannot be reached.
pub async fn tier_call(
    endpoint: &Endpoint,
    peer: NodeAddr,
    req: TierRequest,
    tree: &TreeLimits,
) -> Result<TierAnswer, PeerError> {
    let connection = endpoint
        .connect(peer, TIER_ALPN)
        .await
        .map_err(|e| PeerError::TierConnect(Box::new(e)))?;
    let answer = tier_request(&connection, &req, tree).await;
    connection.close(VarInt::from_u32(0), b"");
    answer
}

/// Ask one question on an open tier connection, on a stream of its own.
///
/// Read and List answers are checked here for self-consistency and for the path asked: a leaf
/// must be at the requested path and its bytes must hash to its CID; a listing must be at the
/// requested path and its entries must encode to its CID under `tree`, the caller's own tree
/// limits (a listing the caller would refuse to encode is refused here too). Anything else is an
/// error, never an answer. Membership under the requested root is not checked here: that would
/// need the spine. An artifact object must hash to the CID it is served under, and a
/// [`TierRequest::Blob`] answer must be the object asked; decoding a manifest and checking it
/// names the artifact asked is the fetcher's.
///
/// # Errors
///
/// - [`PeerError::TierStream`] when the stream fails or the peer resets it.
/// - [`PeerError::TierFrame`] when the request is past its cap or the answer does not decode;
///   [`PeerError::TierFrameTooLarge`] when the answer frame is past the client's cap.
/// - [`PeerError::TierLeafIntegrity`] when a served leaf, listing or artifact object fails its
///   address, answers another path, or is another object than the one asked.
pub async fn tier_request(
    connection: &Connection,
    req: &TierRequest,
    tree: &TreeLimits,
) -> Result<TierAnswer, PeerError> {
    tier_request_capped(connection, req, tree, MAX_ANSWER_FRAME_BYTES).await
}

/// [`tier_request`] with a smaller answer cap (never above [`MAX_ANSWER_FRAME_BYTES`]): an answer
/// past `answer_cap` is [`PeerError::TierFrameTooLarge`], refused before its body is read.
pub(crate) async fn tier_request_capped(
    connection: &Connection,
    req: &TierRequest,
    tree: &TreeLimits,
    answer_cap: u32,
) -> Result<TierAnswer, PeerError> {
    let frame = encode_frame(req, MAX_REQUEST_FRAME_BYTES)?;
    let (mut send, mut recv) = connection.open_bi().await.map_err(stream_error)?;
    send.write_all(&frame).await.map_err(stream_error)?;
    send.finish().map_err(stream_error)?;
    let cap = answer_cap.min(MAX_ANSWER_FRAME_BYTES);
    let answer: TierAnswer = read_frame(&mut recv, cap).await?;
    check_answer(req, &answer, tree)?;
    Ok(answer)
}

/// One artifact-object request on an open connection, its answer frame capped at `answer_cap`,
/// with every byte of the answer read so far added to `received` as it arrives, whether the
/// answer then decodes or not, and whether the caller's deadline drops this future mid-frame. The
/// fetcher meters discarded bytes from it. No [`check_answer`] here: the fetcher checks the answer
/// against the manifest itself.
pub(crate) async fn tier_request_counted(
    connection: &Connection,
    req: &TierRequest,
    answer_cap: u32,
    received: &AtomicU64,
) -> Result<TierAnswer, PeerError> {
    let frame = encode_frame(req, MAX_REQUEST_FRAME_BYTES)?;
    let (mut send, mut recv) = connection.open_bi().await.map_err(stream_error)?;
    send.write_all(&frame).await.map_err(stream_error)?;
    send.finish().map_err(stream_error)?;
    read_frame_counted(
        &mut recv,
        answer_cap.min(MAX_ANSWER_FRAME_BYTES),
        Some(received),
    )
    .await
}

/// The client's checks on a served leaf or listing (see [`tier_request`]).
fn check_answer(
    req: &TierRequest,
    answer: &TierAnswer,
    tree: &TreeLimits,
) -> Result<(), PeerError> {
    let (cid, consistent) = match (req, answer) {
        (TierRequest::Head, TierAnswer::Head { .. }) => return Ok(()),
        (TierRequest::Read { path, .. }, TierAnswer::Read(leaf)) => (
            &leaf.cid,
            leaf.path == *path && leaf.cid.verifies(&leaf.bytes),
        ),
        (TierRequest::List { path, .. }, TierAnswer::List(listing)) => (
            &listing.cid,
            listing.path == *path && listing_cid(listing, tree).as_ref() == Some(&listing.cid),
        ),
        (
            TierRequest::Manifest { .. } | TierRequest::Record { cid: None, .. },
            TierAnswer::Blob { cid, bytes },
        ) => (cid, cid.verifies(bytes)),
        (
            TierRequest::Blob { cid: asked, .. }
            | TierRequest::Record {
                cid: Some(asked), ..
            },
            TierAnswer::Blob { cid, bytes },
        ) => (cid, cid == asked && cid.verifies(bytes)),
        (TierRequest::Diff { .. }, TierAnswer::Diff(_))
        | (_, TierAnswer::Unanswered { .. } | TierAnswer::Failed { .. }) => return Ok(()),
        _ => return Err(frame_error("the answer is not of the kind asked")),
    };
    if consistent {
        Ok(())
    } else {
        Err(PeerError::TierLeafIntegrity { cid: cid.clone() })
    }
}

/// The CID a listing's entries encode to under `tree`, or `None` when they are not a valid tree
/// node within those limits.
fn listing_cid(listing: &DirListing, tree: &TreeLimits) -> Option<BlobCid> {
    let node = TreeNode::new(listing.entries.clone()).ok()?;
    encode_tree(&node, tree).ok().map(|(cid, _)| cid)
}

fn stream_error(e: impl std::error::Error + Send + Sync + 'static) -> PeerError {
    PeerError::TierStream(Box::new(e))
}

fn frame_error(reason: impl Into<String>) -> PeerError {
    PeerError::TierFrame {
        reason: reason.into(),
    }
}

/// The length prefix and DAG-CBOR body of `value`, refused past `cap` bytes of body.
fn encode_frame<T: Serialize>(value: &T, cap: u32) -> Result<Vec<u8>, PeerError> {
    let body = serde_ipld_dagcbor::to_vec(value).map_err(|e| frame_error(e.to_string()))?;
    let len = u32::try_from(body.len())
        .ok()
        .filter(|len| *len <= cap)
        .ok_or_else(|| {
            frame_error(format!(
                "a frame of {} bytes exceeds the {cap}-byte cap",
                body.len()
            ))
        })?;
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(&body);
    Ok(frame)
}

/// The most a frame body read reserves ahead of the bytes that arrived.
const READ_CHUNK: usize = 64 * 1024;

/// Read one frame, server request or client answer alike: its length first, refused past `cap`,
/// then its body chunk by chunk as it arrives, so memory follows the bytes received, never the
/// length claimed. The caller bounds the time it may take.
async fn read_frame<T: for<'de> Deserialize<'de>>(
    recv: &mut RecvStream,
    cap: u32,
) -> Result<T, PeerError> {
    read_frame_counted(recv, cap, None).await
}

/// [`read_frame`], adding each byte read to `received` when given.
async fn read_frame_counted<T: for<'de> Deserialize<'de>>(
    recv: &mut RecvStream,
    cap: u32,
    received: Option<&AtomicU64>,
) -> Result<T, PeerError> {
    let count = |n: usize| {
        if let Some(received) = received {
            received.fetch_add(n as u64, Ordering::Relaxed);
        }
    };
    let mut header = [0u8; 4];
    recv.read_exact(&mut header).await.map_err(stream_error)?;
    count(header.len());
    let len = u32::from_be_bytes(header);
    if len > cap {
        return Err(PeerError::TierFrameTooLarge { len, cap });
    }
    let len = usize::try_from(len).map_err(|e| frame_error(e.to_string()))?;
    let mut body = Vec::with_capacity(len.min(READ_CHUNK));
    while body.len() < len {
        let want = (len - body.len()).min(READ_CHUNK);
        let chunk = recv
            .read_chunk(want)
            .await
            .map_err(stream_error)?
            .ok_or_else(|| frame_error("the stream ended inside a frame"))?;
        count(chunk.len());
        body.extend_from_slice(&chunk);
    }
    serde_ipld_dagcbor::from_slice(&body).map_err(|e| frame_error(e.to_string()))
}
