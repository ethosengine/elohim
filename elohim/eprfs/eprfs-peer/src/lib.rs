//! A device's iroh peer: the key it answers on, the endpoint it binds, and which authenticated
//! peers it admits (spec `2026-10-23-workspaces-cooperate-as-devices-design.md` §3.1–§3.2).
//!
//! - [`PeerKey`] is the device's iroh secret key, generated once at
//!   `$XDG_CONFIG_HOME/epr/peer/iroh.key` (mode 0600) and never copied, sent, printed or logged.
//!   A rebuilt workspace mints a new key and writes a new `PeerEndpoint` row.
//! - [`bind`] opens the endpoint on that key with the protocols the caller serves.
//! - [`Admission`] maps an authenticated iroh node id to the device `did:key` whose valid
//!   `PeerEndpoint` row names it, read from the roster in this device's own checkout
//!   ([`roster_rows_from_file`]). Everyone else is refused.
//! - [`TierProtocol`] serves this device's eprfs store on [`TIER_ALPN`] behind
//!   [`StewardDevicesGate`], which answers only admitted devices; everyone else gets
//!   eprfs-serve's uniform refusal. [`tier_call`] and [`tier_request`] ask a peer's tier.
//! - The artifact mount (artifact-store design §1): [`BlobMount`] answers
//!   [`TierRequest::Manifest`] and [`TierRequest::Blob`] for the derivation artifacts this device
//!   holds custody of, indexed from its own flow store, to the devices [`ArtifactServeList`]
//!   grants by method name; the gate judges roots and objects by a [`ServeScope`]. Each serve is
//!   recorded as one `serve-blob` Use event that never crosses.
//!
//! - The sibling fetch (artifact-store design §3.b): [`fetch_artifact`] draws an artifact a
//!   sibling holds over one tier connection per holder, manifest first and capped, every chunk
//!   verified before it is stored and the manifest stored last; [`install_fetched`] is the
//!   whole-blob verified install read. Every other outcome is a typed [`FetchGap`]. The daemon
//!   runs the fetches `epr artifact fetch` queues ([`FetchRequest`]), because only it holds the
//!   device's peer key.
//!
//! - The steward channel (§3.3): [`project_channel`] places this device's crossing events (the
//!   [`CrossingAllowList`] from `pool-policy.json`) in a channel tree served from a
//!   [`ChannelStore`]; [`ChannelHead`] is the signed head a device gossips on [`topic_for`] its
//!   lineage, carrying its acknowledgement vector; [`Channel`] keeps the announce rhythm and judges
//!   the heads it hears; [`fold_root`] folds another device's events into this device's flow store
//!   `via` that device; [`HeadTable`] persists what was folded; [`PeerDaemon`] runs it all behind
//!   `epr peer serve`. [`Rules`] loads the crossing list and [`StewardScope`] together and gives
//!   the daemon-loaded pair one advisory digest for status readers.
//! - The steward lease view (§3.4): [`steward_lease_view`] reads, for each steward-scoped
//!   resource ([`StewardScope`]), whether this device's lease is effective, pending or
//!   unconfirmed, or another device's lease holds it, from the berth records ([`LeaseEvent`]) and
//!   the head table's acknowledgements. `epr peer leases --json` prints it for berth.
//!
//! **Admission at connect time is the possession proof.** iroh authenticates the remote node id
//! cryptographically on every connection: the TLS handshake carries the peer's raw ed25519
//! public key and proves it holds the matching secret, and `Connection::remote_id` reads
//! the id from that handshake. A node id [`Admission::admits`] for a connection's authenticated
//! remote is therefore held by the device the roster names. No further challenge is needed —
//! provided the caller passes only `remote_id`, never an id a peer merely claims.

mod accept_doubt;
mod admission;
mod allow;
mod announce;
mod blob_mount;
mod channel;
mod connections;
mod daemon;
mod endpoint;
mod error;
mod event_list;
mod family;
mod fetch;
mod fold;
mod gate;
mod gossip;
mod head;
mod head_table;
mod key;
mod lease_view;
#[cfg(unix)]
pub mod live;
mod local_blob;
mod proof;
mod rules;
mod serve_decision;
mod serves;
mod shape;
mod steward_scope;
mod tier;
mod transport_store;

pub use accept_doubt::{
    accept_queue_dir, AcceptAnswer, AcceptRequest, ACCEPT_WITHIN_MS, DOUBT_ACCEPTED, DOUBT_ASKED,
};
pub use admission::{roster_rows_from_file, Admission};
pub use allow::{
    slots, via_device, CrossingAllowList, WithheldCrossing, KIND_SLOT, LANDING_MEASURE,
    LANDING_STOP_KINDS, MEASURE_SLOT, VIA_SLOT,
};
pub use announce::{
    topic_for, Channel, HeadVerdict, ANNOUNCE_DEBOUNCE, REANNOUNCE_EVERY, TOPIC_PREFIX,
};
pub use blob_mount::{
    artifact_gate_counts, open_payload_store, ArtifactGateCounts, ArtifactIndex, BlobMount,
    DeviceScope, DrawOutcome, Held, ServedDraw, SharedServePolicy, Unindexed, ARTIFACT_GATE_WINDOW,
    INDEX_RETRY_FIRST, INDEX_RETRY_MAX, RECORD_CACHE_CAPACITY, REFUSALS_PER_WINDOW, SERVED_QUEUE,
    SERVE_BLOB, SERVE_IDLE,
};
/// The byte buffer artifacts are put with, so a consumer needs no bytes dependency of its own.
pub use bytes::Bytes;
pub use channel::{
    channel_tier_id, project_channel, project_channel_with, project_channel_with_nacks,
    BindingSlot, ChannelStore, ChannelTree, CHANNEL_BINDING, CHANNEL_EVENTS, CHANNEL_NACKS,
    CHANNEL_PARTS, MAX_BINDING_BYTES, MAX_CHANNEL_PARTS, PART_EVENTS, RETAINED_ROOTS,
};
pub use connections::{ConnectionBook, NOT_ADMITTED, RECOVERY_RESET};
pub use daemon::{
    BindingHooks, BindingSeen, BindingSink, DeviceRecoveryStatus, FoldStats, PeerConfig,
    PeerDaemon, PeerRecoveryStatus, ProbeStatus, ProjectionRetry, RetryBackoff, FOLD_DEADLINE,
    PROJECTION_RETRY_FIRST, PROJECTION_RETRY_MAX, RECOVERY_STATUS_FILE, REJOIN_RETRY_FIRST,
    REJOIN_RETRY_MAX, STREAM_RETRY_FIRST, STREAM_RETRY_MAX, TICK,
};
pub use endpoint::{bind, bind_on, peer_from_arg, relay_from_env, relay_from_value, RELAY_ENV};
pub use eprfs_storage::{TierBlobChunk, TierBlobStreamDraw};
pub use error::PeerError;
pub use event_list::{EventList, Pace};
pub use family::{family_variants, Requires, RequiresClaim, Variant};
pub use fetch::{
    ensure_queue_dir, fetch_artifact, fetch_artifact_until, fetch_authorized_until,
    fetch_cancel_path, fetch_done_path, fetch_input_document, fetch_queue_dir, fetch_request_path,
    fold_holders, install_fetched, key_cid, put_input_document, put_method_record,
    queue_dir_is_private, read_queue_file, resolve_holders, resolve_output_holders,
    write_queue_file, FetchAuthority, FetchBudget, FetchDone, FetchFor, FetchGap, FetchRequest,
    FetchTransport, FetchedArtifact, Holder, HolderSelection, InstallScope, RequestedHolder,
    SiblingRecord, ARTIFACT_PRODUCE_KIND, ARTIFACT_PRODUCE_MEASURE, FETCH_IN_FLIGHT,
    FETCH_MANIFEST_CAP, FETCH_QUEUE, FETCH_STALL, FETCH_TOTAL, MAX_QUEUE_FILE_BYTES,
};
pub use fold::{
    fetch_channel, fold_events, fold_root, fold_root_planned, folded_from, quarantine_file,
    quarantine_reasons, ChannelEvent, Fetched, FoldLimits, FoldOutcome, FoldPlan, FoldReader,
    FoldReport, FoldTarget, Quarantined, RefusedCrossing, FOLD_BATCH_EVENTS, MAX_EVENT_BYTES,
    MAX_FOLD_BYTES, MAX_FOLD_EVENTS,
};
pub use gate::{
    serve_blob_standing, ServeScope, Served, SharedAdmission, StewardDevicesGate, WholeStoreScope,
};
pub use gossip::GatedGossip;
pub use head::{ChannelHead, HeadSigner, MAX_HEAD_BYTES};
pub use head_table::{
    AcceptedDoubt, ChannelCounters, CrossingDrop, CrossingDropGroups, CrossingDropOverflow,
    CrossingDrops, DeviceHead, DroppedHeads, EvictedCrossingDropTotal, FoldCoverage,
    FoldFailureClass, HeadTable, InDoubt, LastFoldFailure, LeaseRefusals, NackLeaf, NackState,
    OwnAnnounce, ShownDoubt, StorePlace, HEAD_TABLE_VERSION, MAX_CROSSING_DROP_ROWS_PER_RULE_GROUP,
    MAX_CROSSING_DROP_RULE_GROUPS, MAX_NACK_CIDS, OWN_LOG_LEN,
};
/// The iroh address types a dialer names peers with, so a consumer needs no iroh dependency of
/// its own.
pub use iroh::{EndpointAddr as NodeAddr, EndpointId as NodeId};
pub use key::PeerKey;
pub use lease_view::{
    lease_events, lease_view_with_presence, other_devices, rebuild_lease_events,
    steward_lease_view, FoldCoverageState, LanePresence, LeaseEvent, LeaseKind, LeaseRebuild,
    LeaseStore, LeaseVerdict, LeaseWait, OtherDevice, Resource, BERTH_EVENTS_MEASURE,
};
pub use local_blob::{
    put_local_blob, put_local_blob_with, read_local_blob, stream_local_blob,
    stream_local_blob_with, LocalBlobContext,
};
pub use rules::{Rules, RulesDigest, RulesState, GATE_SEMANTICS};
pub use serve_decision::{
    deny_reason, event_reach, parse_reach, reach_claims, serve_decision, wire_refusal, Basis,
    DeclaredReach, Deny, ObjectKind, ReachClaim, Relationship, ServePolicy, WireRefusal,
    GATE_REACH_SLOT, GATE_ROW_SLOT, LADDER_UNBUILT, REACH_LEVELS, REACH_SLOT,
};
pub use serves::{ArtifactServeList, CARRIER_AUDIENCE_PREFIX, STEWARD_AUDIENCE};
pub use shape::{designated_shape, is_shaped_only, ShapeRegistry, ShapeValidator, SHAPED_ONLY};
pub use steward_scope::{
    Settlement, StewardScope, DEFAULT_CONFIRM_WAIT_S, DEFAULT_FENCE_MARGIN_S, DEFAULT_MAX_SKEW_S,
};
pub use tier::{
    tier_call, tier_request, TierAnswer, TierCountersSnapshot, TierLimits, TierProtocol,
    TierRequest, FRAME_DEADLINE, MAX_ANSWER_FRAME_BYTES, MAX_CONCURRENT_STREAMS,
    MAX_IN_FLIGHT_STREAMS, MAX_REQUEST_FRAME_BYTES, MAX_UNADMITTED_IN_FLIGHT_STREAMS, TIER_ALPN,
};
// Crate-private: the CLI reads the store through its own local-ledger view, never this raw read.
pub(crate) use transport_store::open_transport_store;
