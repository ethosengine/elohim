//! Parallel iroh-based P2P stack — staged cutover from libp2p.
//!
//! Sibling to [`crate::p2p`]; gated by the `p2p-iroh` Cargo feature. The two
//! stacks are mutually exclusive at runtime — selected by
//! [`crate::config::TransportBackend`] at startup — but compile additively so
//! the parity test harness can exercise them in one binary.
//!
//! Phase 2 (current scope): blob plane via iroh-blobs.
//! Phases 3+: gossip, sync, shard, EPR, view federation, identity, discovery.
//!
//! See `genesis/docs/superpowers/plans/2026-05-07-iroh-parallel-stack.md`.
//!
//! Pinned to `iroh = "=1.7.0"` + `iroh-blobs = "=0.105.0"`. Custom-ALPN handlers in
//! later phases will reuse the existing wire types from [`crate::p2p`]
//! (`BlobFetchRequest`, `SyncRequest`, etc.) — already `pub`, no relocation
//! required. Cutover removes one transport, never two divergent message
//! schemas.

pub mod announce_change;
pub mod announcer;
pub mod auth;
pub mod auth_backends;
pub mod blob_store;
pub mod codec;
mod config;
pub mod doorway_bootstrap;
mod endpoint;
pub mod epr;
pub mod epr_atom_backend;
pub mod epr_backend;
mod gossip;
pub mod gossip_receive;
mod identity;
pub mod inventory_fetch;
pub mod multi_stack_fixture;
mod node;
pub mod observation_backend;
pub mod parity_harness;
pub mod path_observer;
pub mod peer_book;
pub mod peer_map;
pub mod pull_core; // pure-iroh pull leg (replication gaps + pin acquisition + /p2p/status.pull)
pub mod reconcile_peers; // ReconcilePeers over the iroh plane (projection-reconcile discovery + heal)
pub mod shard;
pub mod shard_backend;
pub mod sync;
pub mod sync_backend;
pub mod sync_driver;
pub mod view_fed;
pub mod view_fed_backend;

pub use announce_change::{
    announce_local_change, spawn_iroh_announce_bridge, AnnounceScope, IrohAnnounceInputs,
};
pub use announcer::{spawn_transport_manifest_announcer, AnnouncerInputs};
pub use auth::{
    IdentityHandshakeBackend, IrohIdentityHandshakeClient, IrohIdentityHandshakeProtocol,
    IrohTrustClient, IrohTrustProtocol, TrustBackend, IDENTITY_HANDSHAKE_ALPN, TRUST_ALPN,
};
pub use auth_backends::{IdentityHandshakeServiceBackend, TrustServiceBackend};
pub use blob_store::IrohBlobStore;
pub use config::{DiscoveryResolverConfig, DiscoveryResolverKind, IrohConfig};
pub use doorway_bootstrap::{
    doorway_base_url, spawn_doorway_bootstrap, verify_and_upsert, BootstrapOutcome,
    DoorwayBootstrapInputs,
};
pub use endpoint::{build_endpoint, build_endpoint_observed, BuildEndpointError};
pub use epr::{
    EprAtomBackend, EprBackend, IrohEprAtomClient, IrohEprAtomProtocol, IrohEprClient,
    IrohEprProtocol, EPR_ALPN, EPR_ATOM_ALPN,
};
pub use epr_atom_backend::EprAtomServiceBackend;
pub use epr_backend::EprServiceBackend;
pub use gossip::{FanoutGossipPublisher, GossipEvent, IrohGossip, IrohGossipPublisher};
pub use gossip_receive::{spawn_iroh_gossip_receive, IrohReceiveDeps};
pub use identity::load_or_generate as load_or_generate_secret_key;
pub use inventory_fetch::{InventoryFetchBridgeStats, IrohInventoryFetch};
pub use node::{
    fetch_blob_over_iroh, iroh_fetch_leg, register_iroh_fetch_leg, AlpnRegistration,
    IrohBlobFetchError, IrohFetchLeg, IrohNode,
};
pub use path_observer::{spawn_iroh_path_sampler, IrohPathObserver};
pub use peer_book::{IrohPeerBook, IrohPeerEntry};
pub use pull_core::{
    register_announce_row_fetch, IrohAnnounceRowFetch, IrohPullCore, IrohPullStatus,
};
pub use reconcile_peers::IrohReconcilePeers;
pub use shard::{IrohShardClient, IrohShardProtocol, ShardBackend, SHARD_ALPN};
pub use shard_backend::ShardServiceBackend;
pub use sync::{IrohSyncClient, IrohSyncProtocol, SyncBackend, SYNC_ALPN};
pub use sync_backend::SyncManagerBackend;
pub use sync_driver::{run_iroh_sync_round, spawn_iroh_sync_driver};
pub use view_fed::{
    IrohViewFederationClient, IrohViewFederationProtocol, ViewFederationBackend, VIEW_FED_ALPN,
};
pub use view_fed_backend::ViewFedServiceBackend;

// Re-export the iroh-blobs Hash type so callers don't have to depend on
// iroh-blobs directly when they live behind this module's API.
pub use iroh_blobs::Hash as BlobCid;
