//! Elohim Storage Daemon
//!
//! Runs alongside Holochain conductor to provide blob storage and import processing.
//!
//! ## Usage
//!
//! ```bash
//! # Start with defaults (HTTP server + import handler)
//! elohim-storage
//!
//! # Start with custom config
//! elohim-storage --config /path/to/config.toml
//!
//! # Start with custom HTTP port
//! elohim-storage --http-port 8091
//!
//! # Start with custom storage directory
//! elohim-storage --storage-dir /data/blobs
//!
//! # Connect to specific conductor
//! elohim-storage --admin-url ws://localhost:4444 --app-id elohim
//! ```
//!
//! ## HTTP API
//!
//! - `GET /health` - Health check
//! - `PUT /shard/{hash}` - Store a shard
//! - `GET /shard/{hash}` - Retrieve a shard
//! - `HEAD /shard/{hash}` - Check if shard exists
//! - `PUT /blob/{hash}` - Store blob (auto-creates manifest)
//! - `GET /blob/{hash}` - Reassemble blob from shards
//! - `GET /manifest/{hash}` - Get shard manifest
//!
//! ## Import Processing
//!
//! Listens for ImportBatchQueued signals and processes batches by:
//! 1. Reading blob from local storage
//! 2. Parsing items JSON
//! 3. Sending chunks to zome via process_import_chunk
//!
//! ## Runtime Isolation
//!
//! Uses dedicated tokio runtimes to prevent import processing from starving HTTP/WebSocket:
//! - **Server runtime (2 workers)**: HTTP/WebSocket server - always responsive for upgrades
//! - **Import runtime (4 workers)**: Zome call processing - can saturate without blocking server

use clap::Parser;
use elohim_storage::import_api::{ImportApi, ImportApiConfig};
use elohim_storage::{BlobStore, Config, HttpServer, ImportHandler, ImportHandlerConfig};
use elohim_storage::{ProgressHub, ProgressHubConfig, Services};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{broadcast, Mutex as TokioMutex, RwLock};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use elohim_storage::db::init_pool_from_dir;
use elohim_storage::reconcile::pubkey_timeline::PubkeyTimelineCache;
use elohim_storage::reconcile::{HolochainAppSignalStream, ReconcileController};

#[cfg(feature = "p2p")]
use elohim_storage::db::local_sessions;
#[cfg(feature = "p2p")]
use elohim_storage::identity::NodeIdentity;
#[cfg(feature = "p2p")]
use elohim_storage::p2p::{P2PConfig, P2PNode, RelayMode};

#[derive(Parser, Debug)]
#[command(name = "elohim-storage")]
#[command(about = "Blob storage sidecar for Elohim nodes")]
struct Args {
    /// Path to config file
    #[arg(short, long)]
    config: Option<PathBuf>,

    /// Storage directory (blobs + content.db). In k8s this MUST point at the
    /// storage-data PVC mount (/data) — the default (dirs::data_local_dir) is
    /// the container overlay, wiped on every pod restart: rows get reseeded
    /// but blob bytes don't, leaving dangling blobCid rows that 404 the
    /// projected EPR apps (2026-06-09 regression class).
    #[arg(long, env = "STORAGE_DIR")]
    storage_dir: Option<PathBuf>,

    /// HTTP API port for shard storage
    #[arg(long)]
    http_port: Option<u16>,

    /// Holochain conductor admin WebSocket URL (for signal-based import handler)
    #[arg(long, env = "HOLOCHAIN_ADMIN_URL")]
    admin_url: Option<String>,

    /// Holochain conductor app WebSocket URL (for ImportApi HTTP handler)
    /// Used by doorway to forward import requests
    #[arg(long, env = "HOLOCHAIN_APP_URL", default_value = "ws://localhost:4445")]
    app_url: String,

    /// Installed Holochain app ID
    #[arg(long, env = "HOLOCHAIN_APP_ID", default_value = "elohim")]
    app_id: String,

    /// Zome name for import calls
    #[arg(long, default_value = "content_store")]
    zome_name: String,

    // --- Embedded conductor mode ---
    /// Enable embedded conductor mode. When set, elohim-storage spawns and
    /// manages the holochain conductor as a child process instead of
    /// connecting to an external conductor.
    #[arg(long, env = "EMBEDDED_CONDUCTOR")]
    embedded_conductor: bool,

    /// Path to the holochain conductor binary.
    /// Only used when --embedded-conductor is set.
    #[arg(long, env = "CONDUCTOR_BINARY", default_value = "holochain")]
    conductor_binary: PathBuf,

    /// Path to the conductor configuration YAML file.
    /// Only used when --embedded-conductor is set.
    #[arg(
        long,
        env = "CONDUCTOR_CONFIG_PATH",
        default_value = "/etc/holochain/conductor-config.yaml"
    )]
    conductor_config_path: PathBuf,

    /// Conductor data root directory (lair keystore, chain data).
    /// Only used when --embedded-conductor is set.
    #[arg(
        long,
        env = "CONDUCTOR_DATA_DIR",
        default_value = "/var/local/lib/holochain"
    )]
    conductor_data_dir: PathBuf,

    /// Path to the hApp bundle file.
    /// Only used when --embedded-conductor is set.
    #[arg(long, env = "HAPP_PATH", default_value = "/opt/holochain/elohim.happ")]
    happ_path: PathBuf,

    /// Maximum retries waiting for conductor readiness (2s between retries).
    /// Only used when --embedded-conductor is set.
    #[arg(long, env = "CONDUCTOR_MAX_RETRIES", default_value_t = 60)]
    conductor_max_retries: u32,

    /// Admin-websocket request timeout (seconds) for the embedded conductor.
    /// Must cover the cold FIRST hApp install — a single-threaded wasm compile +
    /// genesis — which on slower per-core nodes (e.g. the shem apex) exceeds
    /// holochain_client's 60s default and yields `install_app failed: Websocket
    /// error: Timeout`, crash-looping the node forever (its wasm cache never
    /// warms). Warm-cache installs are sub-second, so this only bounds the first
    /// cold install; keep it well under the deploy rollout-status timeout (600s).
    /// Only used when --embedded-conductor is set.
    #[arg(long, env = "HAPP_INSTALL_TIMEOUT_SECS", default_value_t = 180)]
    happ_install_timeout_secs: u64,

    /// Installed app ID for the imagodei DNA (reconcile controller signal subscription).
    /// Defaults to "imagodei". The controller subscribes to this app's signals to
    /// project key-rotation, revocation, and agent-peer-binding events into SQLite.
    /// Set to empty string to disable reconcile controller startup even if --app-url
    /// is configured.
    #[arg(long, env = "IMAGODEI_APP_ID", default_value = "imagodei")]
    imagodei_app_id: String,

    /// Disable import handler (HTTP only mode)
    #[arg(long)]
    no_import: bool,

    /// Enable HTTP Import API (for doorway forwarding)
    /// When enabled, exposes /import/* endpoints for batch imports
    #[arg(long, env = "ENABLE_IMPORT_API")]
    enable_import_api: bool,

    /// Enable SQLite content database
    /// When enabled, exposes /db/* endpoints for content
    #[arg(long, env = "ENABLE_CONTENT_DB")]
    enable_content_db: bool,

    /// Import chunk size (items per chunk)
    #[arg(long, env = "IMPORT_CHUNK_SIZE", default_value = "30")]
    import_chunk_size: usize,

    /// Delay between import chunks in milliseconds (conductor breathing room)
    #[arg(long, env = "IMPORT_CHUNK_DELAY_MS", default_value = "300")]
    import_chunk_delay_ms: u64,

    /// Minimum chunk size (floor for adaptive reduction)
    #[arg(long, env = "IMPORT_MIN_CHUNK_SIZE", default_value = "10")]
    import_min_chunk_size: usize,

    /// Response time threshold (ms) to trigger chunk reduction
    #[arg(long, env = "IMPORT_SLOW_THRESHOLD_MS", default_value = "30000")]
    import_slow_threshold_ms: u64,

    // P2P options
    /// Enable P2P networking for shard transfer
    #[arg(long, env = "ENABLE_P2P")]
    #[cfg(feature = "p2p")]
    enable_p2p: bool,

    /// P2P listen port (0 for random)
    #[arg(long, env = "P2P_PORT", default_value = "0")]
    #[cfg(feature = "p2p")]
    p2p_port: u16,

    /// Agent public key for P2P identity (required for P2P)
    #[arg(long, env = "AGENT_PUBKEY")]
    #[cfg(feature = "p2p")]
    agent_pubkey: Option<String>,

    /// P2P bootstrap nodes (multiaddr format)
    /// Can be specified multiple times or comma-separated
    /// Format: /ip4/1.2.3.4/tcp/9876/p2p/12D3KooW...
    #[arg(long, env = "P2P_BOOTSTRAP_NODES", value_delimiter = ',')]
    #[cfg(feature = "p2p")]
    bootstrap_nodes: Vec<String>,

    /// Disable mDNS local network discovery
    #[arg(long, env = "DISABLE_MDNS")]
    #[cfg(feature = "p2p")]
    disable_mdns: bool,

    /// Load P2P bootstrap URL from active session in database
    /// Useful for Tauri apps where bootstrap URL comes from doorway handoff
    #[arg(long, env = "P2P_BOOTSTRAP_FROM_SESSION")]
    #[cfg(feature = "p2p")]
    bootstrap_from_session: bool,

    /// Relay mode: client (desktop steward), server (K8s pod), both (doorway host)
    /// Client: connect through relay servers for NAT traversal
    /// Server: accept relay reservations from NAT-ed peers
    /// Both: relay client + server
    #[arg(long, env = "RELAY_MODE", default_value = "client")]
    #[cfg(feature = "p2p")]
    relay_mode: String,

    /// Addresses to announce to the network (multiaddr format)
    /// Used by K8s pods to advertise stable DNS/IP addresses
    /// Format: /dns4/edgenode-0.headless.svc/tcp/9876
    #[arg(long, env = "ANNOUNCE_ADDRS", value_delimiter = ',')]
    #[cfg(feature = "p2p")]
    announce_addrs: Vec<String>,

    /// Max incoming connections still handshaking (0 = unlimited).
    #[arg(long, env = "P2P_MAX_PENDING_INCOMING", default_value_t = elohim_storage::p2p::DEFAULT_MAX_PENDING_INCOMING)]
    #[cfg(feature = "p2p")]
    p2p_max_pending_incoming: u32,

    /// Max outgoing dials still handshaking (0 = unlimited).
    #[arg(long, env = "P2P_MAX_PENDING_OUTGOING", default_value_t = elohim_storage::p2p::DEFAULT_MAX_PENDING_OUTGOING)]
    #[cfg(feature = "p2p")]
    p2p_max_pending_outgoing: u32,

    /// Max established incoming libp2p connections (0 = unlimited).
    #[arg(long, env = "P2P_MAX_ESTABLISHED_INCOMING", default_value_t = elohim_storage::p2p::DEFAULT_MAX_ESTABLISHED_INCOMING)]
    #[cfg(feature = "p2p")]
    p2p_max_established_incoming: u32,

    /// Max established outgoing libp2p connections (0 = unlimited).
    #[arg(long, env = "P2P_MAX_ESTABLISHED_OUTGOING", default_value_t = elohim_storage::p2p::DEFAULT_MAX_ESTABLISHED_OUTGOING)]
    #[cfg(feature = "p2p")]
    p2p_max_established_outgoing: u32,

    /// Max established libp2p connections in total (0 = unlimited).
    #[arg(long, env = "P2P_MAX_ESTABLISHED", default_value_t = elohim_storage::p2p::DEFAULT_MAX_ESTABLISHED)]
    #[cfg(feature = "p2p")]
    p2p_max_established: u32,

    /// Max established libp2p connections to one peer (0 = unlimited; 1 is raised to 2).
    #[arg(long, env = "P2P_MAX_ESTABLISHED_PER_PEER", default_value_t = elohim_storage::p2p::DEFAULT_MAX_ESTABLISHED_PER_PEER)]
    #[cfg(feature = "p2p")]
    p2p_max_established_per_peer: u32,

    /// Path to peer-stewarded availability policy TOML file
    /// Overrides `peer_policy_path` from the storage config file.
    #[arg(long, env = "ELOHIM_STORAGE_PEER_POLICY_PATH")]
    peer_policy_path: Option<PathBuf>,
}

fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // Initialize tracing BEFORE creating runtimes.
    // JSON output so Grafana Loki can `| json`-extract message/level/target/fields.
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            EnvFilter::from_default_env().add_directive("elohim_storage=info".parse()?),
        )
        .init();

    // Structured commit-bearing startup line — the Jenkins build <-> Loki log join key.
    let build_info = elohim_compute::BuildInfo::new("elohim-storage");
    tracing::info!(
        version = %build_info.version,
        commit = %build_info.commit,
        build_time = %build_info.build_time,
        "elohim-storage starting"
    );

    // Create dedicated server runtime - small, always responsive for HTTP/WebSocket
    let server_rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("http-server")
        .enable_all()
        .build()
        .expect("Failed to create server runtime");

    // Create dedicated import runtime - larger, for heavy zome call processing
    let import_rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_name("import-worker")
        .enable_all()
        .build()
        .expect("Failed to create import runtime");

    // Get handle to import runtime for spawning import tasks
    let import_handle = import_rt.handle().clone();

    info!(
        server_workers = 2,
        import_workers = 4,
        "Runtime isolation enabled: HTTP/WebSocket on server runtime, imports on dedicated runtime"
    );

    // Run the main async logic on server runtime
    server_rt.block_on(async_main(import_handle))
}

async fn async_main(
    import_runtime: tokio::runtime::Handle,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args = Args::parse();

    // Load config
    let mut config = if let Some(config_path) = &args.config {
        Config::load(config_path)?
    } else {
        Config::default()
    };

    // Apply CLI overrides
    if let Some(dir) = args.storage_dir {
        config.storage_dir = dir;
    }
    if let Some(port) = args.http_port {
        config.http_port = port;
    }
    if let Some(path) = args.peer_policy_path.clone() {
        config.peer_policy_path = path;
    }

    // Apply env-var overrides for node-shape self-registration (Task C7).
    // When all four are set, the node publishes its shape at boot.
    if let Ok(v) = std::env::var("DEVICE_ARCHETYPE") {
        config.device_archetype = Some(v);
    }
    if let Ok(v) = std::env::var("HOUSEHOLD_ID") {
        config.household_id = Some(v);
    }
    if let Ok(v) = std::env::var("NODE_ROLE") {
        config.node_role = Some(v);
    }
    if let Ok(v) = std::env::var("REGION") {
        config.region = Some(v);
    }
    if let Ok(v) = std::env::var("ELOHIM_ARK_SPOOL_PATH") {
        let path = v.trim();
        config.ark_spool_path = (!path.is_empty()).then(|| PathBuf::from(path));
    }
    if let Ok(v) = std::env::var("ELOHIM_ARK_SPOOL_POLL_SECONDS") {
        match v.trim().parse::<u64>() {
            Ok(seconds) if seconds > 0 => config.ark_spool_poll_seconds = seconds,
            _ => warn!(
                value = %v,
                "ELOHIM_ARK_SPOOL_POLL_SECONDS is not a positive integer — keeping configured value"
            ),
        }
    }
    if let Ok(v) = std::env::var("INVENTORY_BROADCAST_SECONDS") {
        if let Ok(n) = v.parse::<u64>() {
            config.inventory_broadcast_seconds = Some(n);
        }
    }
    if let Ok(v) = std::env::var("REPLICATION_INTERVAL_SECONDS") {
        match elohim_storage::config::parse_replication_interval_seconds_env(&v) {
            Some(seconds) => config.replication_interval_seconds = seconds,
            None => warn!(
                value = %v,
                "REPLICATION_INTERVAL_SECONDS is not an integer — keeping configured value"
            ),
        }
    }
    config.replication_interval_seconds =
        elohim_storage::config::clamp_replication_interval_seconds(
            config.replication_interval_seconds,
        );
    if let Ok(v) = std::env::var("CUSTODY_SWEEP_SECONDS") {
        if let Ok(n) = v.parse::<u64>() {
            config.custody_sweep_seconds = n;
        }
    }
    if let Ok(v) = std::env::var("PLACEMENT_GRACE_SECONDS") {
        if let Ok(n) = v.parse::<u64>() {
            config.placement_grace_seconds = n;
        }
    }
    if let Ok(v) = std::env::var("PLACEMENT_GAP_COOLDOWN_SECONDS") {
        if let Ok(n) = v.parse::<u64>() {
            config.placement_gap_cooldown_seconds = n;
        }
    }
    if let Ok(v) = std::env::var("KICK_FETCH_PER_PEER_PER_MINUTE") {
        if let Ok(n) = v.parse::<u32>() {
            config.kick_fetch_per_peer_per_minute = n;
        }
    }
    if let Ok(v) = std::env::var("INVENTORY_FRESHNESS_SECONDS") {
        if let Ok(n) = v.parse::<u64>() {
            config.inventory_freshness_seconds = n;
        }
    }
    if let Ok(v) = std::env::var("FETCH_BLOB_TIMEOUT_SECONDS") {
        if let Ok(n) = v.parse::<u64>() {
            config.fetch_blob_timeout_seconds = n;
        }
    }
    if let Ok(v) = std::env::var("FETCH_BLOB_PARALLELISM") {
        if let Ok(n) = v.parse::<usize>() {
            if n > 0 {
                config.fetch_blob_parallelism = n;
            }
        }
    }
    if let Ok(v) = std::env::var("HEAL_ON_READ_BUDGET_MS") {
        if let Ok(n) = v.parse::<u64>() {
            config.heal_on_read_budget_ms = n;
        }
    }
    if let Ok(v) = std::env::var("SELF_CID") {
        if !v.is_empty() {
            config.self_cid = Some(v);
        }
    }
    // GENESIS BOOTSTRAP STOPGAP (operator-authorized, default OFF). Gate +
    // target human for the self-heal-identity act wired into the
    // infrastructure-role block below. Superseded by the cross-signed
    // coherent-transport-identity-resolver.
    if let Ok(v) = std::env::var("GENESIS_SELF_HEAL_IDENTITY") {
        let v = v.trim();
        config.genesis_self_heal_identity = matches!(v, "1" | "true" | "TRUE" | "yes" | "on");
    }
    if let Ok(v) = std::env::var("SELF_HUMAN_ID") {
        if !v.is_empty() {
            config.self_human_id = Some(v);
        }
    }
    if let Ok(v) = std::env::var("SELF_HOUSEHOLD_ID") {
        if !v.is_empty() {
            config.self_household_id = Some(v);
        }
    }
    // P3 salvage knobs. `salvage_capacity_enabled` is the opt-in consent gate
    // (default OFF — a node is never conscripted; the imago-dei floor).
    if let Ok(v) = std::env::var("SALVAGE_CAPACITY_ENABLED") {
        let v = v.trim();
        config.salvage_capacity_enabled = matches!(v, "1" | "true" | "TRUE" | "yes" | "on");
    }
    if let Ok(v) = std::env::var("SALVAGE_TARGET_REPLICAS") {
        if let Ok(n) = v.parse::<usize>() {
            if n > 0 {
                config.salvage_target_replicas = n;
            }
        }
    }
    if let Ok(v) = std::env::var("SALVAGE_RECHECK_SECONDS") {
        if let Ok(n) = v.parse::<u64>() {
            config.salvage_recheck_seconds = n;
        }
    }
    // P3-8: diversity-aware salvage placement (default ON; never worse than XOR).
    // Case-insensitive so `True`/`On`/`Yes` aren't silently read as OFF.
    if let Ok(v) = std::env::var("SALVAGE_DIVERSITY_PLACEMENT") {
        config.salvage_diversity_placement = matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );
    }

    // Bounded sync-fetch window (default 32). A parse failure or a literal 0
    // both keep the default rather than silently issuing nothing — see
    // `p2p::sync_round::fetch_window`.
    if let Ok(v) = std::env::var("ELOHIM_SYNC_FETCH_WINDOW") {
        match v.trim().parse::<usize>() {
            Ok(n) if n > 0 => config.sync_fetch_window = n,
            _ => tracing::warn!(
                value = %v,
                "ELOHIM_SYNC_FETCH_WINDOW is not a positive integer — keeping the default"
            ),
        }
    }

    // Adopt-before-author CONTEST arm (default ON; the supply side of the
    // canonical election). Env DISABLES it: 0/false/off/no — turning it off
    // restores the prior `Hold`, which is safe but cannot converge a two-way
    // declared corpus.
    if let Ok(v) = std::env::var("CONTEST_TWO_WAY_DECLARED") {
        config.contest_two_way_declared = !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        );
    }
    // Publish it where the reconcile sweep can read it without an env lookup on
    // the hot path (see `config::set_contest_two_way_declared`).
    elohim_storage::config::set_contest_two_way_declared(config.contest_two_way_declared);

    // SPIN discharge (default ON; the undeclared sibling of the contest arm
    // above — an undeclared row spinning `Refreshed` against a peer-advertised
    // divergent anchor nominates its OWN head so the DHT election finally has a
    // candidate). Env DISABLES it: 0/false/off/no — off restores the prior
    // MissLedger spin, which is safe but cannot converge the class.
    if let Ok(v) = std::env::var("CONTEST_UNDECLARED_DIVERGENCE") {
        config.contest_undeclared_divergence = !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "no" | "off"
        );
    }
    elohim_storage::config::set_contest_undeclared_divergence(config.contest_undeclared_divergence);

    // ADOPT-BEFORE-AUTHOR (default OFF — operator-reserved). Env ENABLES it:
    // 1/true/yes/on. This is the both-sides-missing residual's only automated
    // exit, shipped dormant so the decision to participate is a flip, not a
    // build. Off, every call site sends the pre-flag conductor payload.
    if let Ok(v) = std::env::var("ELOHIM_ADOPT_BEFORE_AUTHOR") {
        config.adopt_before_author = matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );
    }
    if config.adopt_before_author {
        tracing::warn!(
            "ADOPT-BEFORE-AUTHOR is ENABLED — this node may declare a canonical head for a \
             content id it holds no local chain for, backed by a carried record the zome \
             proves in wasm (action-hash binding, author signature, entry↔action binding, \
             target-id gate). This is the both-sides-missing residual's exit; unset \
             ELOHIM_ADOPT_BEFORE_AUTHOR to return to the dormant default"
        );
    }
    elohim_storage::config::set_adopt_before_author(config.adopt_before_author);

    // CARRY-THE-ELECTION (default OFF — operator-reserved). Env ENABLES it:
    // 1/true/yes/on. The election-visibility wall's supply-side exit: with it
    // on, a divergent row whose OWN conductor sees no election may obey a
    // peer-carried canonical-head declaration link AFTER this node's conductor
    // re-derives it in wasm (self-binding, author signature, anchor binding,
    // link type + tier, merged against every locally-visible candidate under
    // the one shared ordering). Off performs no additional work of any kind.
    if let Ok(v) = std::env::var("ELOHIM_OBEY_CARRIED_ELECTION") {
        config.obey_carried_election = matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );
    }
    if config.obey_carried_election {
        tracing::warn!(
            "OBEY-CARRIED-ELECTION is ENABLED — this node may obey a canonical-head election \
             whose declaration link was carried from a peer, after its OWN conductor verifies \
             the link in wasm and the monotonic stamp guard prices the move. This is the \
             election-visibility wall's exit; unset ELOHIM_OBEY_CARRIED_ELECTION to return \
             to the dormant default"
        );
    }
    elohim_storage::config::set_obey_carried_election(config.obey_carried_election);

    // GHOST-DECLARATION DECAY (default OFF — operator-reserved). Env ENABLES
    // it: 1/true/yes/on. Lets the witness sweeps author a fresh head over a
    // declaration whose evidence has been POSITIVELY falsified twice over
    // (own conductor observed empty this sweep + the advertising peer's
    // responder stated no record exists, within the evidence-absent backoff
    // window). Off, the pre-flight decision table is the prior behaviour
    // byte-for-byte.
    if let Ok(v) = std::env::var("ELOHIM_GHOST_DECLARATION_DECAY") {
        config.ghost_declaration_decay = matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );
    }
    if config.ghost_declaration_decay {
        tracing::warn!(
            "GHOST-DECLARATION-DECAY is ENABLED — when a row's own declared head is observed \
             unresolvable by this conductor AND the advertising peer has stated no record \
             exists for its head (evidence-absent backoff), the witness sweeps may author a \
             fresh provable head instead of holding forever. A later real canonical \
             declaration still wins outright; unset ELOHIM_GHOST_DECLARATION_DECAY to return \
             to the dormant default"
        );
    }
    elohim_storage::config::set_ghost_declaration_decay(config.ghost_declaration_decay);
    // Ghost-decay dwell (seconds; default 3600). How long the advertiser's
    // stated-no-record verdict must have stood before decay may author —
    // one local-cache answer is never a fleet fact (post local-get semantics).
    if let Ok(v) = std::env::var("ELOHIM_GHOST_DECAY_MIN_DWELL_SECS") {
        match v.trim().parse::<u64>() {
            Ok(secs) => elohim_storage::config::set_ghost_decay_min_dwell_secs(secs),
            Err(_) => tracing::warn!(
                "ELOHIM_GHOST_DECAY_MIN_DWELL_SECS is not an integer — keeping the default"
            ),
        }
    }

    // T5 HEAD-CORPUS DIGEST REQUESTER (default OFF). The T4 responder field is
    // additive, but senders stay dormant until the fleet has that responder.
    // Even when enabled, projection-reconcile derives amber/readiness from the
    // local DHT-anchor relation and omits the field while witness work remains.
    if let Ok(v) = std::env::var("ELOHIM_HEAD_CORPUS_DIGEST") {
        config.head_corpus_digest_enabled = matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );
    }
    if config.head_corpus_digest_enabled {
        tracing::info!(
            "head-corpus digest requester is ENABLED; amber-window readiness still gates each request"
        );
    }
    elohim_storage::config::set_head_corpus_digest_enabled(config.head_corpus_digest_enabled);

    // T9 (head-plane trust-gradient program): verification-memo READS,
    // default OFF. Until T19 wires `invalidate_for_subject` to a real
    // standing-change signal, TTL is the only staleness bound a cached
    // `authorize_reach_for_human` ALLOW/DENY has — so this stays an explicit
    // operator opt-in, not a build-cycle flip. The store itself (T7) and its
    // LRU bound are unconditional; only CONSULTING it is gated here.
    if let Ok(v) = std::env::var("ELOHIM_TRUST_MEMO_READS") {
        config.trust_memo_reads_enabled = matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        );
    }
    if config.trust_memo_reads_enabled {
        tracing::info!(
            ttl_seconds = config.trust_memo_ttl_seconds,
            "trust-memo reads are ENABLED for authorize_reach_for_human's familiar tier; \
             TTL is the only staleness bound until T19 wires invalidate_for_subject"
        );
    }
    elohim_storage::config::set_trust_memo_reads_enabled(config.trust_memo_reads_enabled);

    if let Ok(v) = std::env::var("ELOHIM_TRUST_MEMO_TTL_SECONDS") {
        match v.trim().parse::<u64>() {
            Ok(n) => config.trust_memo_ttl_seconds = n,
            _ => tracing::warn!(
                value = %v,
                default = config.trust_memo_ttl_seconds,
                "ELOHIM_TRUST_MEMO_TTL_SECONDS is not a non-negative integer — keeping the default"
            ),
        }
    }
    elohim_storage::config::set_trust_memo_ttl_seconds(config.trust_memo_ttl_seconds);

    // F-B THROUGHPUT LEVER. Both knobs have an explicit OFF value that restores
    // the pre-F-B sweep exactly: fan-out 1 (sequential) and backoff 0 (contest
    // every candidate every sweep). An unparseable value leaves the default
    // rather than silently disabling the lever.
    if let Ok(v) = std::env::var("ADOPT_CONTEST_FANOUT") {
        match v.trim().parse::<usize>() {
            Ok(n) if n >= 1 => config.adopt_contest_fanout = n,
            _ => tracing::warn!(
                value = %v,
                default = config.adopt_contest_fanout,
                "ADOPT_CONTEST_FANOUT is not a positive integer — keeping the default"
            ),
        }
    }
    if let Ok(v) = std::env::var("CONTEST_BACKOFF_SECONDS") {
        match v.trim().parse::<u64>() {
            Ok(n) => config.contest_backoff_seconds = n,
            Err(_) => tracing::warn!(
                value = %v,
                default = config.contest_backoff_seconds,
                "CONTEST_BACKOFF_SECONDS is not an integer — keeping the default"
            ),
        }
    }
    // EVIDENCE-SUPPLY LEVER. Same OFF-value discipline as the two knobs above:
    // 0 does not mean "no backoff", it means "record the ordinary no-chain
    // backoff instead" — the pre-lever behaviour exactly. An unparseable value
    // keeps the default rather than silently disabling the lever.
    if let Ok(v) = std::env::var("ELOHIM_EVIDENCE_ABSENT_BACKOFF_SECS") {
        match v.trim().parse::<u64>() {
            Ok(n) => config.evidence_absent_backoff_seconds = n,
            Err(_) => tracing::warn!(
                value = %v,
                default = config.evidence_absent_backoff_seconds,
                "ELOHIM_EVIDENCE_ABSENT_BACKOFF_SECS is not an integer — keeping the default"
            ),
        }
    }
    // ADVERTISER-DIVERSITY LEVER. Default ON (a dark default-OFF lever that no
    // operator flips stays inert, and the hinted advertiser being a saturated
    // conductor is the live wall). Env DISABLES it: 0/false/off/no — which
    // restores the single-ask evidence path exactly.
    if let Ok(v) = std::env::var("ELOHIM_EVIDENCE_FALLBACK") {
        config.evidence_fallback_enabled = !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        );
    }
    if let Ok(v) = std::env::var("ELOHIM_EVIDENCE_FALLBACK_MAX_ALTERNATES") {
        match v.trim().parse::<usize>() {
            Ok(n) => config.evidence_fallback_max_alternates = n,
            Err(_) => tracing::warn!(
                value = %v,
                default = config.evidence_fallback_max_alternates,
                "ELOHIM_EVIDENCE_FALLBACK_MAX_ALTERNATES is not an integer — keeping the default"
            ),
        }
    }
    // CONTENT-HEAL DRAIN LEVER. The heal leg feeds the adopt arm: window 0
    // restores the pre-lever sequential leg's replay behaviour exactly (always
    // re-resolve). An unparseable value keeps the default rather than silently
    // disabling the lever (same discipline as the F-B knobs above).
    //
    // (The heal leg's own CONCURRENCY was a second knob here,
    // `HEAL_RESOLVE_FANOUT` — removed 2026-08-09, R1: the batch head-plane arms
    // replaced this leg's per-id resolve outright, so `heal_content` has read
    // `HealPacing::head_batch_fanout` ever since and this one was plumbed but
    // never consulted. Its historical default lives on only as
    // `config::DEFAULT_HEAL_RESOLVE_FANOUT`, the fixed baseline one test still
    // compares the batch fan-out against.)
    if let Ok(v) = std::env::var("HEAL_MISSING_BACKOFF_SECONDS") {
        match v.trim().parse::<u64>() {
            Ok(n) => config.heal_missing_backoff_seconds = n,
            Err(_) => tracing::warn!(
                value = %v,
                default = config.heal_missing_backoff_seconds,
                "HEAL_MISSING_BACKOFF_SECONDS is not an integer — keeping the default"
            ),
        }
    }
    elohim_storage::config::set_adopt_contest_fanout(config.adopt_contest_fanout);
    elohim_storage::config::set_heal_missing_backoff_seconds(config.heal_missing_backoff_seconds);
    elohim_storage::config::set_evidence_fallback_max_alternates(
        config.evidence_fallback_max_alternates,
    );
    // HARD INVARIANT (B2b): the courier ladder widening above must never let
    // `adopt_contest_fanout * evidence_fallback_max_alternates` exceed 24 — see
    // `assert_courier_ladder_budget`'s doc for the adam 2026-07-20 write-guard
    // melt this exists to prevent a repeat of. Fails fast at config load,
    // before either knob's value can reach a live sweep.
    elohim_storage::config::assert_courier_ladder_budget(
        config.adopt_contest_fanout,
        config.evidence_fallback_max_alternates,
    );
    tracing::info!(
        heal_missing_backoff_seconds = config.heal_missing_backoff_seconds,
        evidence_fallback_max_alternates = config.evidence_fallback_max_alternates,
        "content-heal drain levers: the heal leg replays a known conductor-missing answer for \
         the backoff window instead of re-paying for it (0 = always re-resolve), and the \
         adopt-evidence path probes up to N alternate advertisers per id (0 = single-ask). Both \
         are deferrals or bounds — neither excludes an id from a sweep"
    );
    elohim_storage::config::set_contest_backoff_seconds(config.contest_backoff_seconds);
    // The sweep-memory windows (serving-edge stories 1.1 / 1.2) plus the miss-ledger dormancy
    // schedule. Published here like every other boot value: an unparseable value keeps the
    // default rather than silently disabling the window, and 0 is each key's documented OFF
    // switch.
    for (name, default, publish) in [
        (
            "REANCHOR_HELD_BACKOFF_SECONDS",
            elohim_storage::config::DEFAULT_REANCHOR_HELD_BACKOFF_SECONDS,
            elohim_storage::config::set_reanchor_held_backoff_seconds as fn(u64),
        ),
        (
            "CONTEST_REMINT_WINDOW_SECONDS",
            elohim_storage::config::DEFAULT_CONTEST_REMINT_WINDOW_SECONDS,
            elohim_storage::config::set_contest_remint_window_seconds as fn(u64),
        ),
        (
            "MISS_DORMANCY_BASE_SECONDS",
            elohim_storage::config::DEFAULT_MISS_DORMANCY_BASE_SECONDS,
            elohim_storage::config::set_miss_dormancy_base_seconds as fn(u64),
        ),
        (
            "MISS_DORMANCY_CAP_SECONDS",
            elohim_storage::config::DEFAULT_MISS_DORMANCY_CAP_SECONDS,
            elohim_storage::config::set_miss_dormancy_cap_seconds as fn(u64),
        ),
    ] {
        let seconds = match std::env::var(name) {
            Ok(v) => v.trim().parse::<u64>().unwrap_or_else(|_| {
                tracing::warn!(value = %v, default, "{name} is not an integer — keeping the default");
                default
            }),
            Err(_) => default,
        };
        publish(seconds);
    }
    elohim_storage::config::set_evidence_absent_backoff_seconds(
        config.evidence_absent_backoff_seconds,
    );
    elohim_storage::config::set_evidence_fallback_enabled(config.evidence_fallback_enabled);
    tracing::info!(
        evidence_fallback_enabled = config.evidence_fallback_enabled,
        "advertiser diversity: when the hinted advertiser answers the adopt-evidence fetch \
         without bytes and without a stated no_record, the arm asks ONE alternative advertiser \
         of the same declaration (bounded at one extra fetch, never on a structural absence). \
         Set ELOHIM_EVIDENCE_FALLBACK=0 to restore the single-ask path"
    );
    // Stated at boot, not inferred from a metric: the operator flipping this
    // needs the effective value in the log next to the flag it modifies.
    tracing::info!(
        contest_backoff_seconds = config.contest_backoff_seconds,
        evidence_absent_backoff_seconds = config.evidence_absent_backoff_seconds,
        "contest backoff windows: an id whose advertising peer states it holds NO record for \
         the advertised head is held for the evidence-absent window (0 = the class is disabled \
         and records the ordinary no-chain backoff); every other predictable failure uses the \
         contest window. Both are deferrals with automatic re-admission on expiry, never \
         exclusions"
    );

    // …and PROVE it, rather than trusting the reading. Every `config::set_*`
    // above is supposed to have landed on its registry key; a publisher that
    // never ran leaves the key reading `boot-env` with the compile-time default
    // while the operator's env var is silently ignored — indistinguishable on
    // /admin/runtime-config from a correctly published value. Refuse the boot
    // instead, naming the lever. Fail-FAST, like assert_courier_ladder_budget.
    elohim_storage::runtime_config::assert_boot_published();

    // CONFIG AS A RUNTIME SURFACE (upgrade-velocity rung 4). Spawned here, AFTER
    // every `config::set_*` above has published its boot value, so the registry's
    // fallback targets are the real env-derived values before the first file read
    // can override any of them. Disabled and free unless
    // ELOHIM_RUNTIME_CONFIG_PATH names a file; when active, a flag flip lands on
    // this RUNNING node within one poll instead of costing a pod roll. Provenance
    // and the boot-only knobs are readable at GET /admin/runtime-config.
    // A declared fleet node renders from its mounted committed base into its private PVC.
    // Local route/config-release acts and boot repair share exactly the same writer.
    let runtime_base = std::env::var_os("ELOHIM_RUNTIME_MANIFEST_PATH")
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from);
    let runtime_path = elohim_storage::runtime_config::config_path();
    let seed = std::env::var("ELOHIM_RUNTIME_CONFIG_SEED_PATH")
        .ok()
        .map(std::fs::read_to_string)
        .transpose()?;
    elohim_device_runtime::manifest_store::boot_runtime_config(
        runtime_path.as_deref(),
        runtime_base.as_deref(),
        seed.as_deref(),
    )?;
    elohim_storage::runtime_config_watch::spawn_watcher();

    // BACKOFF LEDGER PERSISTENCE. Restore before any sweep runs, then snapshot
    // periodically. The ledger is process-local operational state (Category C,
    // no table, no migration), but losing it on every deploy re-churned the
    // whole corpus from zero — the evidence-absent classifications the node
    // spent hours of conductor round-trips learning were wiped by a restart.
    // Every failure mode here degrades to that pre-snapshot behaviour, never to
    // a failed boot.
    {
        let snapshot_path = config.contest_backoff_snapshot_path();
        elohim_storage::services::contest_backoff::load_from_path(&snapshot_path);
        elohim_storage::services::contest_backoff::spawn_snapshot_task(snapshot_path);
    }

    // Demand-driven auto-pin (self-healing opportunity map row 15). Default ON
    // (demand-driven, not blanket backfill; consent floor preserved downstream
    // by the provide-eligibility gate). Env DISABLES it: 0/false/off/no.
    if let Ok(v) = std::env::var("DEMAND_AUTOPIN_ENABLED") {
        config.demand_autopin_enabled = !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        );
    }
    if let Ok(v) = std::env::var("DEMAND_AUTOPIN_THROTTLE_SECONDS") {
        if let Ok(n) = v.parse::<u64>() {
            config.demand_autopin_throttle_seconds = n;
        }
    }

    // Custody manifest + self-held evidence backfill (reconciliation of bytes
    // already held — NOT gated behind the salvage opt-in consent floor). Default
    // ON; env DISABLES it: 0/false/off/no.
    if let Ok(v) = std::env::var("MANIFEST_BACKFILL_ENABLED") {
        config.manifest_backfill_enabled = !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        );
    }

    // Custody-commitment rotation (re-states a promise this node already made
    // over bytes it already holds — reconciliation, NOT the salvage consent
    // floor's conscription). Default ON; env DISABLES it: 0/false/off/no.
    if let Ok(v) = std::env::var("CUSTODY_ROTATION_ENABLED") {
        config.custody_rotation_enabled = !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        );
    }

    // Pointer-audit sweep (story 1.4d — heal an already-torn declared row
    // through the same guarded T7 path `adopt_local` already runs; never
    // authors, declares, contests, or moves a head). Reconciliation over
    // bytes/pointers this node's own conductor can already verify, NOT
    // conscription — same posture as `CUSTODY_ROTATION_ENABLED`. Default ON;
    // env DISABLES it: 0/false/off/no.
    if let Ok(v) = std::env::var("ELOHIM_POINTER_AUDIT") {
        config.pointer_audit_enabled = !matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        );
    }

    // Iroh parallel-stack toggle (see plan
    // genesis/docs/superpowers/plans/2026-05-07-iroh-parallel-stack.md).
    // Default `Libp2p` — existing deployments unaffected. `iroh` selects
    // the parallel iroh-blobs path; mutually exclusive at runtime.
    if let Ok(v) = std::env::var("ELOHIM_TRANSPORT_BACKEND") {
        match v.parse::<elohim_storage::config::TransportBackend>() {
            Ok(backend) => config.transport_backend = backend,
            Err(e) => warn!("ignoring ELOHIM_TRANSPORT_BACKEND: {}", e),
        }
    }

    info!(
        storage_dir = %config.storage_dir.display(),
        http_port = config.http_port,
        device_archetype = ?config.device_archetype,
        household_id = ?config.household_id,
        replication_interval_seconds = config.replication_interval_seconds,
        "Starting elohim-storage"
    );

    // Ensure storage directory exists
    tokio::fs::create_dir_all(&config.storage_dir).await?;

    // ── The post-close write fence (Task 32) ─────────────────────────────────
    //
    // Armed HERE, before anything dials a conductor, because the first thing a
    // conductor connect does is `authorize_signing_credentials` — which commits
    // a `CapGrant` on the cell's source chain. On a chain the network has seen
    // closed, that one action is warranted by every neighbour into a permanent
    // cell block holochain 0.7 cannot lift; it is how the household mesh
    // partitioned itself on 2026-09-05 (Task 30, `6968baf1e`).
    //
    // The fence persists credentials per cell (so a restart re-mints nothing)
    // and carries the durable closed-cell ledger (so a restart still knows what
    // the in-memory `LineageRoles` map forgot). A fence armed after the first
    // connect would be a fence that misses the write it exists to stop.
    elohim_storage::closed_chain_fence::init(&config.storage_dir);
    // Arm the last-applied coordinator bundle store (gap 1 of
    // hosted-app-coordinator-coverage-gaps) BEFORE the embedded conductor's
    // boot sweep, which is the first path that can record into it.
    elohim_storage::coordinator_standing::init(&config.storage_dir);

    // Provide-loop / re-anchor observability holder. Created here in the
    // composition root so the boot path (self_cid derive + loop spawn) and the
    // re-anchor backfill can write it, and `/p2p/status` can read it via a clone
    // handed to the P2P node below. Mirrors `ProjectionReconcileState`.
    let provide_loop_state = elohim_storage::services::provide_loop_status::ProvideLoopState::new();

    // ── Transport-identity seam + self_cid derivation (Workstream D) ──────────
    //
    // `self_cid` is the node's own steward identity. It is the JOIN KEY three
    // ways: the custody sweep matches `commitment.provider == self_cid`
    // (reconcile/custody.rs), the provide-loop authors with it as `provider`,
    // and the seeder resolves provider/receiver from `GET /p2p/status .peerId`
    // (genesis/seeder/src/peer-id.ts). All three must agree or the snapshot's
    // joins silently empty (project_resilience_snapshot_humans_junction).
    //
    // Both transports answer "what is my self identity / status peerId?" through
    // the `NodeTransport` seam, so the (already transport-neutral) provide-loop
    // below spawns for WHICHEVER backend is active — no branching, no duplicated
    // transport logic. Before the seam, `self_cid` was derived ONLY in libp2p
    // mode, so iroh mode left it `None` → the loop stayed dormant → the
    // resilience card read all zeros.
    //
    // libp2p: `Libp2pTransport` wraps `NodeIdentity::peer_id_string()` read from
    // the SAME `identity.key` the P2P node loads below. `peer_id` depends only on
    // the keypair (not `agent_pubkey`) and `load_or_generate` is idempotent, so
    // the early read here and the node's later read yield byte-identical ids —
    // the libp2p path is behavior-preserving.
    //
    // iroh: `IrohTransport` wraps `secret.public().to_string()` from the SAME
    // `iroh.key` (via the same `load_or_generate_secret_key`) the iroh boot block
    // loads — idempotent (same file ⇒ same id), and equal to the iroh view-fed
    // service's local agent CID, so the resilience join is consistent.
    // Dual policy: `self_cid` is derived from the libp2p identity for fleet
    // continuity (legacy/status fields keep reporting the libp2p PeerId — see
    // `TransportBackend::Dual` docs). So the libp2p branch handles both
    // `Libp2p` and `Dual`; only pure `Iroh` derives self_cid from the iroh
    // NodeId. The iroh NodeId is surfaced ADDITIONALLY on `/p2p/status` in
    // Dual mode, never as the canonical self_cid.
    let node_transport: Option<Arc<dyn elohim_storage::node_transport::NodeTransport>> = if args
        .enable_p2p
        && config.transport_backend != elohim_storage::config::TransportBackend::Iroh
    {
        let identity_path = config.storage_dir.join("identity.key");
        // agent_pubkey does not affect peer_id; mirror the P2P node's hint
        // so a first-run generate writes the same file the node will load.
        let agent_pubkey = args.agent_pubkey.clone().unwrap_or_else(|| {
            format!(
                "uhCAk_{}",
                &uuid::Uuid::new_v4().to_string().replace('-', "")[..32]
            )
        });
        match NodeIdentity::load_or_generate(&identity_path, agent_pubkey) {
            Ok(identity) => {
                let peer_id = identity.peer_id_string();
                info!(
                    self_cid = %peer_id,
                    "NodeTransport=libp2p — self_cid is the libp2p peer id (matches \
                     /p2p/status peerId join key)"
                );
                Some(Arc::new(
                    elohim_storage::node_transport::Libp2pTransport::new(peer_id),
                ))
            }
            Err(e) => {
                warn!(
                    error = %e,
                    "libp2p transport identity load failed (identity.key unreadable) — \
                     provide-loop stays dormant; resilience card will read zeros"
                );
                None
            }
        }
    } else if args.enable_p2p
        && config.transport_backend == elohim_storage::config::TransportBackend::Iroh
    {
        #[cfg(feature = "p2p-iroh")]
        {
            let iroh_cfg =
                elohim_storage::p2p_iroh::IrohConfig::from_storage_dir_and_env(&config.storage_dir);
            match elohim_storage::p2p_iroh::load_or_generate_secret_key(&iroh_cfg.secret_key_path) {
                Ok(secret) => {
                    let node_id = secret.public().to_string();
                    info!(
                        self_cid = %node_id,
                        "NodeTransport=iroh — self_cid is the iroh NodeId (matches the \
                         iroh view-fed agent CID; provide-loop will spawn)"
                    );
                    Some(Arc::new(
                        elohim_storage::node_transport::IrohTransport::new(node_id),
                    ))
                }
                Err(e) => {
                    warn!(
                        error = %e,
                        path = %iroh_cfg.secret_key_path.display(),
                        "iroh transport identity load failed (iroh.key unreadable) — \
                         provide-loop stays dormant; resilience card will read zeros"
                    );
                    None
                }
            }
        }
        #[cfg(not(feature = "p2p-iroh"))]
        {
            warn!(
                "transport_backend=iroh but the p2p-iroh feature is not compiled in — \
                     no transport identity; provide-loop stays dormant"
            );
            None
        }
    } else {
        None
    };

    // Env arm stays highest priority; the transport-derived value only fills a
    // gap when SELF_CID is unset (the dark-card root cause: set in no manifest).
    let self_cid_source = if config.self_cid.is_some() {
        elohim_storage::services::provide_loop_status::SelfCidSource::Env
    } else if let Some(cid) = node_transport.as_ref().and_then(|t| t.self_cid()) {
        config.self_cid = Some(cid);
        elohim_storage::services::provide_loop_status::SelfCidSource::DerivedFromTransport
    } else {
        elohim_storage::services::provide_loop_status::SelfCidSource::Unset
    };
    provide_loop_state
        .set_self_cid_source(self_cid_source)
        .await;

    // Save default config if it doesn't exist
    let config_path = config.config_path();
    if !config_path.exists() {
        config.save(&config_path)?;
        info!(path = %config_path.display(), "Created default config");
    }

    // Initialize the process-wide Diesel pool up front so every consumer
    // (HTTP /db/*, /session, P2P EPR resolution, PeerStatus signal
    // projection, bootstrap-from-session lookup) shares one pool. Previously
    // the pool was created in up to three separate sites, which multiplied
    // SQLite file handles and made /db/stats blind to subscriber activity.
    // Un-gated from --enable-content-db: the pool is a process-wide fixture
    // and the marginal cost of an extra SQLite open is trivial; the content
    // DB flag now only gates HTTP route registration below, not pool init.
    let db_pool = match init_pool_from_dir(&config.storage_dir) {
        Ok(pool) => Some(pool),
        Err(e) => {
            warn!(
                "Failed to initialize database pool: {} (database + session APIs disabled)",
                e
            );
            None
        }
    };

    // Task C7: self-register this node's durable shape from DEVICE_ARCHETYPE
    // + HOUSEHOLD_ID + NODE_ROLE + REGION env vars. No-op when any is unset.
    if let Some(pool) = db_pool.as_ref() {
        // Use the config storage_dir as an agent-pubkey hint until the
        // conductor connection provides the real pubkey (later path).
        let agent_hint = format!("{}-boot", config.storage_dir.display());
        if let Err(e) = elohim_storage::services::boot_registration::register_at_boot(
            pool,
            &config,
            &agent_hint,
        ) {
            warn!(error = %e, "node-shape self-registration failed (non-fatal)");
        }
    }

    // T20: Bootstrap manifest seeding — seed standing-policy and tending-policy
    // manifests on first run. Idempotent: subsequent runs skip kinds already
    // present (peer-authored or previously bootstrapped). Fail-fast: these are
    // foundational protocol manifests; a cold-start system without them cannot
    // apply standing-policy debit weights correctly.
    if let Some(pool) = db_pool.as_ref() {
        match pool.get() {
            Ok(mut conn) => {
                let report =
                    elohim_storage::services::bootstrap_manifests::seed_if_empty(&mut conn)
                        .expect("bootstrap manifests seed must succeed at startup");
                if report.standing_policy_seeded || report.tending_policy_seeded {
                    info!(
                        standing_policy = report.standing_policy_seeded,
                        tending_policy = report.tending_policy_seeded,
                        "Bootstrap manifests seeded on first run"
                    );
                } else {
                    info!("Bootstrap manifests already present — seed skipped");
                }
            }
            Err(e) => {
                // Pool available but connection failed — non-fatal for startup
                // (matching the pool-init warning pattern above), but warn loudly
                // since standing-policy will be absent and fan-out will degrade.
                warn!(error = %e, "Failed to acquire DB connection for bootstrap manifest seeding (non-fatal, fan-out degraded)");
            }
        }
    }

    // One-shot household_id backfill is wired below, AFTER the HcClientRegistry
    // is connected (the replayer reads DHT household memberships via the
    // imagodei conductor client, which is not yet available at this point in
    // boot). See the "household_id backfill" block after the registry wiring.

    // --- Embedded conductor mode ---
    // When enabled, spawn the holochain conductor as a child process and
    // install the hApp before starting storage services. The manager is held
    // in scope as a lifecycle anchor — Drop kills the conductor on exit.
    // Step-zero substrate gossip — agent_info publisher and subscriber both
    // need an `Arc<AdminWebsocket>` that outlives the conductor-ready block.
    // Populated inside the embedded-conductor branch below; consumed downstream
    // where p2p_node is constructed and we wire the publisher/subscriber tasks
    // (gated by ENABLE_CONDUCTOR_AGENT_INFO_GOSSIP).
    let mut agent_info_admin_ws: Option<Arc<holochain_client::AdminWebsocket>> = None;

    let conductor_manager = if args.embedded_conductor {
        use elohim_storage::conductor::ConductorManager;
        use elohim_storage::happ_manager;

        info!("Embedded conductor mode enabled");

        let mut manager = ConductorManager::new(
            args.conductor_binary.clone(),
            args.conductor_config_path.clone(),
            args.conductor_data_dir.clone(),
            4444, // admin port — must match conductor config
            std::time::Duration::from_secs(args.happ_install_timeout_secs),
        );

        // Bring the conductor up + reconcile its installed DNA to the assigned
        // bundle — the node DRIVING ITS OWN genesis repair (P1 reconciliation
        // controller for the conductor's DNA lifecycle), not an operator kubectl-
        // wiping the pod.
        //
        // Failure this heals (alpha CellWithoutGenesis, 2026-06-22): a hApp DNA
        // fetched by a floating tag drifted under the installed cell, leaving it
        // genesis-less. The conductor briefly readies, then dies initialising the
        // dead cell — either BEFORE wait_for_ready connects, OR mid
        // ensure_happ_installed (the drift-reinstall's uninstall_app loses the race
        // to the dying conductor). Wrapping BOTH catches either ordering.
        //
        // If the node's OWN policy says it is re-seedable (GENESIS_SELF_HEAL_IDENTITY
        // — not an operator flag), clear the conductor data dir ONCE and re-run: a
        // clean boot has no cell → install_fresh → genesis against the assigned
        // bundle. RE-KEYS (the lair keystore lives under the data dir), hence gated
        // to the re-seedable policy; a lineage-bearing node must migrate, not wipe.
        // Same primitive a human steward will drive from a peer-menu "Repair" button.
        let reseedable = config.genesis_self_heal_identity;
        let mut genesis_healed = false;
        let admin_ws = loop {
            manager.start()?;
            let outcome: anyhow::Result<holochain_client::AdminWebsocket> = match manager
                .wait_for_ready(args.conductor_max_retries)
                .await
            {
                Ok(ws) => happ_manager::ensure_happ_installed(&ws, &args.happ_path, &args.app_id)
                    .await
                    .map(|()| ws),
                Err(e) => Err(anyhow::Error::from(e)),
            };
            match outcome {
                Ok(ws) => break ws,
                Err(e) => {
                    // Repair ONLY a genuine conductor death (child exited), ONLY when
                    // the node's policy says it is re-seedable, and ONLY once. A
                    // still-running conductor that merely failed the install is left
                    // alone — clearing its data dir would be a destructive false
                    // positive.
                    if reseedable && !genesis_healed && !manager.is_running() {
                        warn!(
                            error = %e,
                            data_dir = %args.conductor_data_dir.display(),
                            "Conductor died during boot/install on a re-seedable node \
                             (likely a genesis-less / DNA-drifted cell) — clearing the \
                             conductor data dir and re-genesising once (peer-driven self-repair)."
                        );
                        let _ = manager.stop().await; // best-effort; child likely already dead
                        ConductorManager::clear_conductor_state(&args.conductor_data_dir)?;
                        genesis_healed = true;
                        continue;
                    }
                    return Err(e.into());
                }
            }
        };

        info!("Embedded conductor ready, hApp installed");

        // The boot sweep above healed the node's OWN app. Every other app on
        // this conductor — one per hosted person — is swept here, off the
        // readiness path.
        {
            let ws = admin_ws.clone();
            let happ_path = args.happ_path.clone();
            let own_app = args.app_id.clone();
            tokio::spawn(async move {
                happ_manager::sweep_other_apps_at_boot(&ws, &happ_path, &own_app).await;
            });
        }

        // Capture an Arc<AdminWebsocket> for downstream use by the step-zero
        // substrate agent_info publisher + subscriber (wired below when the
        // feature flag is on). AdminWebsocket is Clone (its internal state is
        // refcounted), so this clone is cheap.
        agent_info_admin_ws = Some(Arc::new(admin_ws.clone()));

        // Shared (Arc<Mutex>) so the authority-arc actuation endpoint can rewrite
        // the conductor-config + restart it. Held in main for the process
        // lifetime (kill_on_drop on shutdown).
        Some(Arc::new(tokio::sync::Mutex::new(manager)))
    } else {
        None
    };

    // Durable Prometheus app-metrics surface (design-decision toolkit P0): register
    // the toolkit collectors once, unconditionally, so GET /metrics serves them even
    // without an embedded conductor (e.g. the identity-namespace violation counter).
    elohim_storage::metrics::register_all();

    // CONDUCTOR ADMISSION — size the capacity gate before anything can call the
    // conductor. Unconditional and early on purpose: the gate is what makes the
    // conductor's read pool a represented resource rather than one discovered by
    // timing out against it, and a call path that reaches the conductor ahead of
    // boot wiring must be gated, never silently ungated.
    {
        use elohim_storage::conductor_admission as admission;
        let cpus = elohim_storage::services::system_metrics::cpu_count().unwrap_or(0);
        let db_max_readers = admission::conductor_db_max_readers(cpus);
        let capacity = admission::configure(admission::default_capacity());
        info!(
            target: "elohim_storage::conductor_admission",
            event = "boot",
            cpu_count = cpus,
            db_max_readers,
            conductor_reserve = admission::CONDUCTOR_RESERVE,
            admission_capacity = capacity,
            "conductor admission gate sized (mirrors incoming_request_concurrency_limit = \
             db_max_readers - reserve); override with ELOHIM_CONDUCTOR_PERMITS"
        );
    }

    // Memory-attribution sampler — the leak-vs-cache discriminator (P-ARC §B gate).
    // The fused `elohim-node` cgroup hides whether the OOM climb is the conductor
    // child's heap, the storage parent's heap, or the SQLite kernel page cache. Every
    // 60s it emits BOTH a structured `tracing` line (Loki) AND sets Prometheus gauges
    // (the durable, graphable surface): a cgroup memory.stat breakdown (the VERDICT:
    // anon=heap/leak, file=page-cache) plus a per-process RSS split (the ATTRIBUTION:
    // conductor child vs storage parent).
    // Plan: genesis/docs/superpowers/plans/2026-06-16-conductor-memory-attribution-instrument-plan.md
    if let Some(cm) = &conductor_manager {
        let cm = Arc::clone(cm);
        let parent_pid = std::process::id();
        let corpus_pool = db_pool.clone();
        tokio::spawn(async move {
            use elohim_storage::metrics;
            use elohim_storage::services::system_metrics as sm;
            use std::collections::HashMap;
            // Cross-tick state for conductor anon-VMA growth localization: the prior
            // sample's resident anon keyed by mapping start address, plus the pid it
            // belonged to (cleared on conductor restart — addresses are then meaningless).
            let mut prev_anon_by_addr: HashMap<u64, u64> = HashMap::new();
            let mut prev_smaps_pid: Option<u32> = None;
            let cpus = sm::cpu_count().unwrap_or(0);
            // The conductor's own default: calculate_default_db_max_readers = max(2*cpus, 8).
            // One rule, one home — the admission gate sizes itself from the same
            // function, so the exported tunable and the gate cannot drift.
            let db_max_readers =
                elohim_storage::conductor_admission::conductor_db_max_readers(cpus);
            let cpu_quota = sm::cgroup_cpu_quota_cores();
            metrics::set_boot_tunables(db_max_readers, cpu_quota);
            info!(
                target: "elohim_storage::memory_attribution",
                event = "boot",
                cpu_count = cpus,
                db_max_readers = db_max_readers,
                cgroup_cpu_quota_cores = ?cpu_quota,
                cgroup_mem_limit_bytes = ?sm::container_memory_limit_bytes(),
                "memory-attribution sampler started"
            );
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(60));
            loop {
                tick.tick().await;
                if let Some(b) = sm::cgroup_memory_breakdown() {
                    let swap = sm::cgroup_swap_current_bytes();
                    metrics::set_cgroup_mem(b.anon, b.file, b.slab, swap);
                    info!(
                        target: "elohim_storage::memory_attribution",
                        scope = "cgroup",
                        anon_bytes = b.anon,
                        file_bytes = b.file,
                        slab_bytes = b.slab,
                        swap_bytes = ?swap,
                        "cgroup memory breakdown (VERDICT: anon=heap/leak, file=page-cache)"
                    );
                }
                // Read the live child pid under a brief lock, then release before sampling.
                let child_pid = { cm.lock().await.child_pid() };
                for (name, pid) in [
                    ("holochain", child_pid),
                    ("elohim-storage", Some(parent_pid)),
                ] {
                    if let Some(pid) = pid {
                        if let Some(r) = sm::proc_rss(pid) {
                            metrics::set_proc_rss(name, r.rss_anon, r.rss_file, r.threads);
                            info!(
                                target: "elohim_storage::memory_attribution",
                                scope = "proc",
                                proc = name,
                                pid = pid,
                                rss_anon_bytes = r.rss_anon,
                                rss_file_bytes = r.rss_file,
                                vm_rss_bytes = r.vm_rss,
                                threads = r.threads,
                                "per-process rss split (attribution)"
                            );
                        }
                        // Conductor child: deeper anon attribution (heap vs malloc
                        // arenas vs stacks) via smaps — the leak lives here. smaps is
                        // heavier, so only the leak target is sampled this deeply. One
                        // read feeds the scalar breakdown AND two localizers added
                        // 2026-06-18 (the leak grows at FLAT mapping-count / FLAT-largest,
                        // so the scalars can't say WHERE: the size-bucket histogram gives
                        // shape, the per-VMA growth delta gives the exact ranges).
                        if name == "holochain" {
                            let vmas = sm::proc_smaps_vmas(pid);
                            if let Some(s) = sm::SmapsAnonBreakdown::from_vmas(&vmas) {
                                metrics::set_conductor_smaps(
                                    s.heap_bytes,
                                    s.stack_bytes,
                                    s.other_anon_bytes,
                                    s.anon_mapping_count,
                                    s.largest_anon_bytes,
                                );
                                info!(
                                    target: "elohim_storage::memory_attribution",
                                    scope = "smaps",
                                    proc = "holochain",
                                    heap_bytes = s.heap_bytes,
                                    stack_bytes = s.stack_bytes,
                                    other_anon_bytes = s.other_anon_bytes,
                                    anon_mapping_count = s.anon_mapping_count,
                                    largest_anon_bytes = s.largest_anon_bytes,
                                    "conductor anon smaps breakdown (leak locus: heap vs arenas)"
                                );

                                // Size-bucket histogram (SHAPE): Go-arena vs stack vs
                                // small-buffer bands. Durable gauges + one Loki summary.
                                let hist = sm::anon_size_histogram(&vmas);
                                metrics::set_conductor_anon_buckets(&hist);
                                let hist_str = hist
                                    .iter()
                                    .map(|(l, c, by)| {
                                        format!("{l}={c}/{:.0}MB", (*by as f64) / 1_048_576.0)
                                    })
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                info!(
                                    target: "elohim_storage::memory_attribution",
                                    scope = "smaps_hist",
                                    proc = "holochain",
                                    histogram = %hist_str,
                                    "conductor anon size-bucket histogram (arena vs stack vs small-buffer)"
                                );

                                // Growth localization (WHERE): top anon VMAs by
                                // resident-anon delta vs the prior sample. Only meaningful
                                // within one conductor lifetime — reset on restart.
                                if prev_smaps_pid == Some(pid) && !prev_anon_by_addr.is_empty() {
                                    let grow = sm::top_growing_vmas(&prev_anon_by_addr, &vmas, 8);
                                    if !grow.is_empty() {
                                        info!(
                                            target: "elohim_storage::memory_attribution",
                                            scope = "smaps_growth",
                                            proc = "holochain",
                                            growing_vmas = %sm::fmt_vma_deltas(&grow),
                                            "top growing conductor anon VMAs since last sample (leak localization)"
                                        );
                                    }
                                }
                                prev_anon_by_addr = sm::snapshot_anon_by_addr(&vmas);
                                prev_smaps_pid = Some(pid);
                            }
                        }
                    }
                }
                // Corpus size (toolkit P2): content rows held, by app scope —
                // pairs with the conductor RSS gauges to confirm (durably) the
                // heap leak is NOT corpus-proportional (jessica, arc=0, holds
                // ~no corpus, yet leaks). RCA §4.5.
                if let Some(pool) = corpus_pool.as_ref() {
                    if let Ok(mut conn) = pool.get() {
                        for ctx in [
                            elohim_storage::db::AppContext::default_lamad(),
                            elohim_storage::db::AppContext::default_elohim(),
                        ] {
                            if let Ok(n) =
                                elohim_storage::db::content_diesel::content_count(&mut conn, &ctx)
                            {
                                metrics::set_corpus_docs(ctx.h_app_id(), n.max(0) as u64);
                            }
                        }
                    }
                }
            }
        });
    }

    // Persisted-footprint sampler: what this node holds on disk, by file class.
    // The conductor directory is read only where it is mounted (the conductor
    // pod, or a co-located conductor); a storage-only peer reports storage alone.
    {
        use elohim_storage::services::store_footprint as fp;
        let storage_dir = config.storage_dir.clone();
        let conductor_dir = args.conductor_data_dir.clone();
        let holder_pool = db_pool.clone();
        tokio::spawn(async move {
            let mut seen_storage = std::collections::BTreeSet::new();
            let mut seen_conductor = std::collections::BTreeSet::new();
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(300));
            loop {
                tick.tick().await;
                let (s, c) = (storage_dir.clone(), conductor_dir.clone());
                let pool = holder_pool.clone();
                let walked = tokio::task::spawn_blocking(move || {
                    // Content rows are counted here, on the pod that holds the
                    // content database: the memory-attribution sampler runs only
                    // beside an embedded conductor, where that database is empty.
                    let mut docs = Vec::new();
                    let holders = pool.and_then(|p| p.get().ok()).and_then(|mut conn| {
                        for ctx in [
                            elohim_storage::db::AppContext::default_lamad(),
                            elohim_storage::db::AppContext::default_elohim(),
                        ] {
                            if let Ok(n) =
                                elohim_storage::db::content_diesel::content_count(&mut conn, &ctx)
                            {
                                docs.push((ctx.h_app_id().to_string(), n.max(0) as u64));
                            }
                        }
                        fp::known_holder_distribution(&mut conn).ok()
                    });
                    (
                        fp::walk(&s, fp::classify_storage),
                        fp::walk(&c, fp::classify_conductor),
                        holders,
                        docs,
                    )
                })
                .await;
                if let Ok((storage, conductor, holders, docs)) = walked {
                    if let Some(h) = holders {
                        elohim_storage::metrics::set_shard_known_holders(&h);
                    }
                    for (app, n) in docs {
                        elohim_storage::metrics::set_corpus_docs(&app, n);
                    }
                    elohim_storage::metrics::set_store_footprint(
                        "storage",
                        &storage,
                        &mut seen_storage,
                    );
                    elohim_storage::metrics::set_store_footprint(
                        "conductor",
                        &conductor,
                        &mut seen_conductor,
                    );
                }
            }
        });
    }

    // Initialize blob store
    let blob_store = Arc::new(BlobStore::new(config.blobs_dir()).await?);
    // The device payload store as this process's tier (artifact-store E4): composed, shared,
    // only when EPR_PAYLOAD_STORE names a root whose marker is `blob-store-v1` and that does not
    // overlap the `/blob` root above; unset composes nothing. Held for the process's life;
    // nothing reads it yet beyond `eprfs_tier`'s exports.
    let _payload_tier =
        elohim_storage::eprfs_tier::compose_payload_tier_from_env(&config.blobs_dir()).await;
    // The head-adoption trigger's courier (see `services::courier_obey`): the
    // trigger starts before the peer plane exists, so it gets a slot that is
    // filled once the reconcile peers are built.
    let trigger_courier_slot: elohim_storage::services::head_adoption_trigger::CourierSlot =
        Arc::new(std::sync::OnceLock::new());

    // One-shot shard-manifest backfill (no-p2p build). The p2p build runs the
    // distribution-capable variant later, once the p2p handle exists; here we
    // only record manifests so legacy content stops reading as "unmeasured".
    #[cfg(not(feature = "p2p"))]
    {
        let backfill_pool = db_pool.clone();
        let backfill_blob_store = blob_store.clone();
        tokio::spawn(async move {
            if let Some(pool) = backfill_pool {
                let config =
                    elohim_storage::services::shard_manifest_backfill::BackfillConfig::default();
                if let Err(e) = elohim_storage::services::shard_manifest_backfill::run_once(
                    &pool,
                    &backfill_blob_store,
                    "lamad",
                    &config,
                )
                .await
                {
                    warn!(error = %e, "shard_manifest_backfill failed (non-fatal)");
                }
            }
        });
    }

    // Graceful-shutdown broadcast channel — shared by the import handler,
    // the PeerStatus heartbeat, and any other task that needs to react to
    // ctrl-c. Created here (before the tasks that subscribe) so a single
    // send fans out to every consumer.
    let (shutdown_tx, _shutdown_rx_root) = broadcast::channel::<()>(1);

    // Peer-Stewarded Availability — spawn the PeerStatus heartbeat task.
    //
    // Connects a dedicated HcClient to the `infrastructure` role so we can
    // issue signed `record_peer_status` zome calls on a 60s cadence and
    // publish one final `leaving` snapshot at shutdown. Failure to connect
    // (e.g. embedded conductor not ready in some dev flows) is logged and
    // does NOT abort startup — the node still serves HTTP/blobs.
    //
    let peer_policy_path = config.peer_policy_path.clone();
    // Task 6 (Holochain Evolution Epic MVP): the ONE per-role authoring app
    // id resolver every `HcRegistryInputs` construction site below shares.
    // Declared unconditionally (doesn't depend on `admin_url`) and BEFORE
    // `hc_registry_for_http` so it's in scope for the whole function,
    // including the several spawned-task construction sites further down
    // that build their own `HcRegistryInputs` for a late-connect. With no
    // lineage window ever opened, `lineage_roles.app_id_for(role)` always
    // returns `args.app_id` — byte-for-byte the value every one of those
    // sites hard-coded before this change.
    let lineage_roles = std::sync::Arc::new(elohim_storage::lineage_roles::LineageRoles::new(
        &args.app_id,
        &elohim_storage::hc_client_registry::SUPERVISED_ROLES,
    ));
    // Populated below; read by HTTP layer in Task 5.
    let mut hc_registry_for_http: Option<
        std::sync::Arc<elohim_storage::hc_client_registry::HcClientRegistry>,
    > = None;
    // The presence driver's handle, awaited at shutdown so its drain of offered
    // cell probes completes before the runtime is torn down.
    let mut presence_drain: Option<tokio::task::JoinHandle<()>> = None;
    if let Some(admin_url) = &args.admin_url {
        // Registry connect + the bridge supervisor depend on NOTHING from
        // PolicyConfig — hoisted above the policy-load branch below on
        // purpose. Before this fix both lived inside PolicyConfig::load's
        // Ok(..) arm, so a peer started without ELOHIM_STORAGE_PEER_POLICY_PATH
        // (or pointed at a missing/malformed file — the common shape for a
        // throwaway or fresh dev conductor) got NO conductor bridges and NO
        // supervision at all: reproduced 2026-08-21 on a throwaway storage,
        // it hit the ORIGINAL 77dd6b7b6 stale-token defect exactly (a
        // restarted conductor stayed dead forever, nothing watching it) even
        // though the fix for that defect was sitting a few hundred lines
        // below, unreachable. `spawn_bridge_supervisor`'s own signature never
        // took a PolicyConfig; only the network-forwarder wiring below
        // genuinely needs `policy_cfg.network`.
        let registry = elohim_storage::hc_client_registry::HcClientRegistry::connect(
            &elohim_storage::hc_client_registry::HcRegistryInputs {
                admin_url: admin_url.clone(),
                app_url: args.app_url.clone(),
                app_id: args.app_id.clone(),
                lineage: std::sync::Arc::clone(&lineage_roles),
            },
        )
        .await;
        let registry = std::sync::Arc::new(registry);

        // Keep every role's bridge ALIVE for the life of the process — see
        // `spawn_bridge_supervisor`'s own doc comment for the why. Runs
        // whenever a conductor is configured (admin_url is set), independent
        // of whether the peer-policy file loaded.
        presence_drain = Some(std::sync::Arc::clone(&registry).spawn_bridge_supervisor(
            elohim_storage::hc_client_registry::HcRegistryInputs {
                admin_url: admin_url.clone(),
                app_url: args.app_url.clone(),
                app_id: args.app_id.clone(),
                lineage: std::sync::Arc::clone(&lineage_roles),
            },
            shutdown_tx.clone(),
        ));

        // Stash the registry in shared state for HTTP handlers.
        hc_registry_for_http = Some(registry.clone());
        // The content chrome's witness reading asks this conductor — only with
        // the content chrome on (ELOHIM_CONTENT_CHROME; off by default).
        if elohim_storage::services::content_chrome_facing::content_chrome_enabled() {
            elohim_storage::services::content_witness::register_conductor(registry.clone());
        }

        // A missing or unreadable policy file must not take the conductor
        // signal subscribers down with it: everything below (heartbeat,
        // genesis self-heal, every projection subscriber) used to sit in the
        // `Ok` arm of this load, so a hand-launched node with no
        // `./config/peer-policy.toml` projected nothing its own cell signalled
        // and said only "PeerStatus heartbeat disabled" (mesh 2026-08-16, Che
        // 2026-10-05). The built-in policy exposes nothing externally.
        {
            let policy_cfg =
                elohim_storage::policy::PolicyConfig::load_or_builtin(&peer_policy_path);
            {
                // Peer-Stewarded Availability — conditionally spawn the
                // conductor forwarder so remote peers can reach this node's
                // internal conductor port. Failure to bind is non-fatal,
                // consistent with the heartbeat startup pattern above: we
                // continue serving HTTP even if peer-status is unavailable.
                if policy_cfg.network.expose_conductor_externally {
                    // App WS forwarder — zome calls from peers (and doorway's
                    // TypedAppClient / conductor-normalizer path).
                    if let Err(e) = elohim_storage::forwarder::spawn_forwarder(
                        &policy_cfg.network.conductor_external_bind,
                        policy_cfg.network.conductor_internal_port,
                    )
                    .await
                    {
                        warn!("conductor app forwarder failed to start: {e}");
                    }

                    // Admin WS forwarder — register agents, install hApps,
                    // list cells. Doorway calls this on /auth/register.
                    if let Err(e) = elohim_storage::forwarder::spawn_forwarder(
                        &policy_cfg.network.conductor_admin_external_bind,
                        policy_cfg.network.conductor_admin_internal_port,
                    )
                    .await
                    {
                        warn!("conductor admin forwarder failed to start: {e}");
                    }
                }

                // registry already connected + supervised above (neither
                // depends on policy_cfg) — reuse it.

                // Heartbeat path + infrastructure-role signal subscribers.
                //
                // genesis #1122 pattern (same as the lamad heal-sweep below):
                // do NOT gate this wiring on a boot-time client. The registry's
                // bounded boot ramp connects `infrastructure` FIRST — the
                // coldest window after a pod restart, while the conductor's
                // cells are still CellDisabled — so on a slow boot it is the
                // role most likely to be None-stamped (matthew/jessica failed
                // 5/5 on alpha, 2026-06-11; imagodei, attempted next, landed on
                // attempt 4 ten seconds later). Boot-gating meant the
                // PeerStatus heartbeat AND all the signal subscribers wired in
                // this block (Infrastructure→peer_statuses, REA, ElohimContent,
                // Mishpat, CommitmentByState drain) stayed dead for the pod's
                // lifetime: resilience peer counts dark, projections dark.
                // Acquire the bridge INSIDE the task via connect_role_forever
                // instead — a late connection is exactly as good as a boot one.
                {
                    let infra_boot = registry.infrastructure_client();
                    let late_inputs = elohim_storage::hc_client_registry::HcRegistryInputs {
                        admin_url: admin_url.clone(),
                        app_url: args.app_url.clone(),
                        app_id: args.app_id.clone(),
                        lineage: std::sync::Arc::clone(&lineage_roles),
                    };
                    let shutdown_tx = shutdown_tx.clone();
                    let blob_store = blob_store.clone();
                    let db_pool = db_pool.clone();
                    // The heartbeat's Publisher/Probe resolve their client
                    // THROUGH this registry slot on every tick (see below) —
                    // this clone is what lets a supervisor re-mint reach them.
                    let registry = registry.clone();
                    let peer_policy_path = peer_policy_path.clone();
                    let device_archetype = config.device_archetype.clone();
                    // GENESIS BOOTSTRAP STOPGAP captures (operator-authorized,
                    // default OFF). Cloned out of `config` here because the
                    // spawned task is `async move` and must not move all of
                    // `config` (used later for self_cid / p2p config). The
                    // household falls back to HOUSEHOLD_ID when SELF_HOUSEHOLD_ID
                    // is unset — both project onto the same humans.household_id
                    // resilience junction.
                    let genesis_self_heal = config.genesis_self_heal_identity;
                    let self_human_id = config.self_human_id.clone();
                    let self_household_id = config
                        .self_household_id
                        .clone()
                        .or_else(|| config.household_id.clone());
                    tokio::spawn(async move {
                        let hc = match infra_boot {
                            Some(hc) => hc,
                            None => {
                                info!(
                                    "infrastructure bridge not up at boot — awaiting late connect \
                                 (heartbeat + signal subscribers start once it lands)"
                                );
                                match elohim_storage::hc_client_registry::HcClientRegistry::connect_role_forever(
                                &late_inputs,
                                "infrastructure",
                                shutdown_tx.subscribe(),
                            )
                            .await
                            {
                                Some(hc) => {
                                    info!(
                                        "infrastructure bridge connected (late) — wiring \
                                         heartbeat + signal subscribers"
                                    );
                                    hc
                                }
                                None => return, // only None on shutdown
                            }
                            }
                        };
                        let agent = hc.cell_id().agent_pubkey().clone();

                        // Write the connection back into the registry's
                        // `infrastructure` slot. `infra_boot` already came
                        // from there, but the LATE-connect arm above did not
                        // — before this fix, a late-connected heartbeat client
                        // was held ONLY in this task's local `hc` binding and
                        // never reached the registry at all, so (a) the bridge
                        // supervisor — which reads `registry.client(role)` to
                        // decide whether a role is up to probe — never saw it
                        // and never supervised it, and (b) nothing else on the
                        // process (dna-hash reporting, other consumers of
                        // `registry.infrastructure_client()`) did either.
                        // Idempotent when it's already the boot-time value.
                        registry.set_client("infrastructure", Some(hc.clone()));

                        // GENESIS BOOTSTRAP STOPGAP (operator-authorized, default
                        // OFF). Fill the configured human's NULL agent_pub_key
                        // (+ household_id) from THIS pod's own conductor cell key
                        // — the truthful uhCAk… the resilience snapshot join
                        // compares against — and mint a local session so the
                        // provide-rows seeder's /auth/me clears its 401. NULL-only
                        // and idempotent (never clobbers a set key), so a later
                        // cross-signed key rotation is not blocked. Runs here
                        // because this is the post-cell-ready block that holds a
                        // connected HcClient + the db pool. Superseded by the
                        // coherent-transport-identity-resolver.
                        if genesis_self_heal {
                            if let Some(hid) = self_human_id.as_deref() {
                                let uhcak = hc.agent_key_uhcak();
                                match db_pool.as_ref().map(|p| p.get()) {
                                    Some(Ok(mut conn)) => {
                                        if let Err(e) = elohim_storage::services::genesis_self_heal::genesis_self_heal_identity(
                                            &mut conn,
                                            hid,
                                            &uhcak,
                                            self_household_id.as_deref(),
                                        ) {
                                            warn!(error = %e, human_id = hid, "genesis self-heal failed (non-fatal)");
                                        }
                                    }
                                    Some(Err(e)) => warn!(error = %e, "genesis self-heal: DB connection unavailable"),
                                    None => warn!("genesis self-heal: shared DB pool unavailable"),
                                }
                            } else {
                                warn!("GENESIS_SELF_HEAL_IDENTITY set but SELF_HUMAN_ID is empty — skipping");
                            }
                        }

                        // Resolve through the registry's `infrastructure`
                        // slot on every publish/probe call, rather than
                        // holding this task's own `hc` handle for the life of
                        // the process. That handle-holding was the actual
                        // defect: a conductor restart invalidates the
                        // websocket + auth token, the supervisor re-mints a
                        // FRESH HcClient into the registry slot, but a task
                        // still clutching its own private Arc<HcClient> never
                        // sees the swap and calls a corpse forever (60s
                        // "conductor ping failed" / "heartbeat tick failed"
                        // log lines, unboundedly — the fourth, unsupervised
                        // client documented in the backlog). Going through the
                        // registry makes the heartbeat automatically pick up
                        // every re-mint the same way every other registry
                        // reader already does.
                        let publisher = elohim_storage::heartbeat::ZomeCallPublisher::new(
                            registry.clone(),
                            "infrastructure",
                            agent,
                        );
                        let probe = elohim_storage::heartbeat::DefaultProbe::new(
                            blob_store.clone(),
                            registry.clone(),
                            "infrastructure",
                        );
                        let mut heartbeat = elohim_storage::heartbeat::HeartbeatTask::new(
                            policy_cfg, publisher, probe,
                        );
                        // Task C8: pipe DEVICE_ARCHETYPE through to PeerStatus
                        // so consumers (/shefa/devices, /shefa/dashboard) can
                        // correlate peer vitals with hardware archetype.
                        if let Some(archetype) = device_archetype.clone() {
                            heartbeat = heartbeat.with_archetype_class(archetype);
                        }
                        let hb_shutdown = shutdown_tx.subscribe();
                        tokio::spawn(async move {
                            heartbeat.run(hb_shutdown).await;
                        });
                        info!(
                            policy_path = %peer_policy_path.display(),
                            "PeerStatus heartbeat task started (infrastructure role)"
                        );

                        // Peer-Stewarded Availability — subscribe to the conductor's
                        // signal stream and project `InfrastructureSignal::PeerStatusRecorded`
                        // into the SQLite `peer_statuses` table via `signals::handle_signal`.
                        //
                        // Shares the process-wide Diesel pool (created once at startup)
                        // so subscriber activity is visible via /db/stats and we don't
                        // multiply SQLite file handles. Non-fatal: if the pool is
                        // unavailable we log and the node keeps serving HTTP
                        // (consistent with the heartbeat startup precedent).
                        if let Some(subscriber_pool) = db_pool.clone() {
                            let hc_sub = hc.clone();
                            tokio::spawn(async move {
                                let pool = subscriber_pool;
                                let handle_id = hc_sub
                                .subscribe_infrastructure_signals(
                                    move |signal: elohim_storage::signals::InfrastructureSignal| {
                                        match pool.get() {
                                            Ok(mut conn) => {
                                                if let Err(e) =
                                                    elohim_storage::signals::handle_signal(
                                                        &mut conn, signal,
                                                    )
                                                {
                                                    warn!(
                                                        error = %e,
                                                        "InfrastructureSignal projection failed"
                                                    );
                                                }
                                            }
                                            Err(e) => warn!(
                                                error = %e,
                                                "Failed to acquire DB connection for signal projection"
                                            ),
                                        }
                                    },
                                )
                                .await;
                                info!(
                                    subscription_id = %handle_id,
                                    "InfrastructureSignal subscriber registered (projects PeerStatusRecorded → SQLite)"
                                );
                            });
                        } else {
                            warn!(
                            "InfrastructureSignal subscriber disabled: shared DB pool unavailable"
                        );
                        }

                        // ── Cross-agent PeerStatus fan-in ────────────────────────
                        //
                        // `peer_statuses` is otherwise STRUCTURALLY self-only: its
                        // sole writer is the InfrastructureSignal projection above,
                        // which fires only for THIS conductor's own
                        // `record_peer_status`. That capped `peer_selection` at
                        // nominating self, and the resilience card's
                        // `stewardingCollectives` at 1. This periodic task fans in
                        // OTHER agents' latest DHT PeerStatus snapshots (via the
                        // infrastructure zome `get_latest_peer_status_for_agent`),
                        // writing them monotone-by-timestamp so peer selection /
                        // resilience see the whole pool. Self is excluded (its rows
                        // arrive fresher via the signal projection). Consumers apply
                        // the staleness honesty window; the fan-in just records.
                        if let Some(fanout_pool) = db_pool.clone() {
                            let fanout_secs = std::env::var("PEER_STATUS_FANOUT_SECS")
                                .ok()
                                .and_then(|v| v.parse::<u64>().ok())
                                .unwrap_or(
                                    elohim_storage::services::peer_status_fanout::DEFAULT_FANOUT_SECS,
                                );
                            if fanout_secs == 0 {
                                info!("peer_status fan-in disabled (PEER_STATUS_FANOUT_SECS=0)");
                            } else {
                                let self_cid = hc.agent_key_uhcak();
                                let fetcher = std::sync::Arc::new(
                                    elohim_storage::services::peer_status_fanout::ConductorPeerStatusFetcher::new(
                                        hc.clone(),
                                    ),
                                );
                                let fanout_shutdown = shutdown_tx.subscribe();
                                tokio::spawn(async move {
                                    elohim_storage::services::peer_status_fanout::run_fanout_loop(
                                        fanout_pool,
                                        fetcher,
                                        self_cid,
                                        fanout_secs,
                                        elohim_storage::services::peer_status_fanout::DEFAULT_SETTLE_SECS,
                                        fanout_shutdown,
                                    )
                                    .await;
                                });
                                info!(
                                    fanout_secs,
                                    "peer_status fan-in task started (cross-agent PeerStatus projection)"
                                );
                            }
                        } else {
                            warn!("peer_status fan-in disabled: shared DB pool unavailable");
                        }

                        // ── Periodic local capacity reporter ─────────────────────
                        //
                        // `elohim_custodian_{free,used,stewarded}_bytes` (the
                        // `/metrics` gauges) were only ever set from
                        // `GET /api/v1/weave`, whose input table
                        // (`custodian_metrics`) has been permanently empty (its
                        // only writer was a browser service that was never
                        // started). This periodic task measures this node's real
                        // storage numbers and (a) sets the gauges directly from
                        // local truth every tick, and (b) upserts a
                        // `custodian_metrics` row under this node's resolved
                        // `agent_cid` so the cluster-aggregate fold has real data.
                        if let Some(capacity_pool) = db_pool.clone() {
                            let report_secs = std::env::var("CAPACITY_REPORT_SECS")
                                .ok()
                                .and_then(|v| v.parse::<u64>().ok())
                                .unwrap_or(
                                    elohim_storage::services::capacity_reporter::DEFAULT_REPORT_SECS,
                                );
                            if report_secs == 0 {
                                info!("capacity_reporter disabled (CAPACITY_REPORT_SECS=0)");
                            } else {
                                let capacity_hc = hc.clone();
                                let capacity_blob_path = blob_store.root_dir().to_path_buf();
                                let capacity_h_app_id =
                                    elohim_storage::db::AppContext::default_lamad().h_app_id;
                                let capacity_shutdown = shutdown_tx.subscribe();
                                tokio::spawn(async move {
                                    elohim_storage::services::capacity_reporter::run_report_loop(
                                        capacity_pool,
                                        capacity_hc,
                                        capacity_blob_path,
                                        capacity_h_app_id,
                                        report_secs,
                                        elohim_storage::services::capacity_reporter::DEFAULT_SETTLE_SECS,
                                        capacity_shutdown,
                                    )
                                    .await;
                                });
                                info!(
                                    report_secs,
                                    "capacity_reporter task started (local capacity measurement + custodian_metrics upsert)"
                                );
                            }
                        } else {
                            warn!("capacity_reporter disabled: shared DB pool unavailable");
                        }

                        // 2026-05-26-substrate-rea-replication-fix Task 6.5 — subscribe to
                        // ReaProjectionSignals (REA commitments, agreements, economic events)
                        // and project them into the local SQL via rea_projection::handle_rea_signal.
                        //
                        // Without this subscriber, the conductor-first HTTP write path in
                        // ReaCommitmentService::create_via_conductor would create the DHT entry
                        // but the bounded SQL-projection poll would time out at 1s — visible to
                        // the operator as "REA commitment X written via conductor but projection
                        // did not land". Same shape that affected /lamad on alpha pre-fix.
                        // Slice-2b T11 — CommitmentByState link author drain.
                        //
                        // The graduation projection (`handle_rea_signal`, sync) flips the
                        // SQL `state` cache proposed→active on a provide event; the DHT
                        // TRUTH is a `CommitmentByState` link, authored async via the
                        // mishpat coordinator. `handle_rea_signal` has no HcClient, so it
                        // pushes the transition onto an mpsc sink; THIS task (which holds
                        // `hc`) drains it and authors the link. Wired here, beside the REA
                        // subscriber, because this is the composition where the HcClient is
                        // available. Without it the SQL cache flip stands alone (honest,
                        // but the lifecycle is not yet DHT-observable).
                        {
                            let hc_link = hc.clone();
                            let (link_tx, mut link_rx) = tokio::sync::mpsc::unbounded_channel::<
                                elohim_storage::rea_projection::PendingStateLink,
                            >();
                            elohim_storage::rea_projection::install_state_link_sink(link_tx);
                            tokio::spawn(async move {
                                while let Some(pending) = link_rx.recv().await {
                                    let input = elohim_storage::services::conductor_writes::CreateCommitmentStateLinkInput {
                                    commitment_cid: pending.commitment_cid.clone(),
                                    state: pending.state.clone(),
                                    event_hash: pending.event_hash.clone(),
                                    signed_at: pending.signed_at.clone(),
                                };
                                    // The node speaks because a commitment moved
                                    // state (proposed → active on a provide event).
                                    if let Err(e) = elohim_storage::chain_write_gate::as_writer(
                                        elohim_storage::chain_write_gate::WriterKind::ReaSignal,
                                        elohim_storage::services::conductor_writes::call_create_commitment_state_link(
                                    &hc_link, input,
                                ))
                                .await
                                {
                                    // Best-effort: the SQL cache flip already stands.
                                    warn!(
                                        error = %e,
                                        cid = %pending.commitment_cid,
                                        state = %pending.state,
                                        "CommitmentByState link author failed (SQL state cache flip stands)"
                                    );
                                }
                                }
                            });
                            info!(
                                "CommitmentByState link-author drain registered (graduation \
                             proposed→active authors a notarized lifecycle link; SQL state \
                             is a write-through cache)"
                            );
                        }

                        if let Some(subscriber_pool) = db_pool.clone() {
                            let hc_sub = hc.clone();
                            let registry_sub = Arc::clone(&registry);
                            let ctx_sub = elohim_storage::db::AppContext::default_lamad();
                            tokio::spawn(async move {
                                let pool = subscriber_pool;
                                let ctx = ctx_sub;
                                // Same bounded queue capacity as the imagodei signal stream.
                                // One worker awaits exact authority reads; other signal families
                                // keep their existing synchronous projection path.
                                let (authority_tx, mut authority_rx) =
                                    tokio::sync::mpsc::channel(256);
                                let worker_registry = Arc::clone(&registry_sub);
                                let worker_pool = pool.clone();
                                let worker_ctx = ctx.clone();
                                tokio::spawn(async move {
                                    while let Some(signal) = authority_rx.recv().await {
                                        let result = if elohim_storage::rea_projection::requires_authenticated_head_projection(&signal) {
                                            elohim_storage::rea_projection::handle_authenticated_content_head_signal_with_retry(
                                                signal, Arc::clone(&worker_registry), worker_pool.clone(), worker_ctx.clone(),
                                            ).await
                                        } else {
                                            elohim_storage::rea_projection::handle_authenticated_commitment_signal(
                                                signal, &worker_registry, &worker_pool, &worker_ctx,
                                            ).await
                                        };
                                        if let Err(e) = result {
                                            warn!(error = %e, "authenticated REA/content signal deferred");
                                        }
                                    }
                                });
                                let handle_id = hc_sub
                                .subscribe_rea_projection_signals(
                                    move |signal: elohim_storage::rea_projection::ReaProjectionSignal| {
                                        if matches!(signal, elohim_storage::rea_projection::ReaProjectionSignal::ReaCommitmentCommitted { .. })
                                            || elohim_storage::rea_projection::requires_authenticated_head_projection(&signal)
                                        {
                                            if let Err(e) = authority_tx.try_send(signal) {
                                                warn!(error = %e, "authenticated REA/content queue full or closed; deferred to reconciliation");
                                            }
                                            return;
                                        }
                                        if let Err(e) =
                                            elohim_storage::rea_projection::handle_rea_signal(
                                                signal, &pool, &ctx,
                                            )
                                        {
                                            warn!(
                                                error = %e,
                                                "ReaProjectionSignal projection failed"
                                            );
                                        }
                                    },
                                )
                                .await;
                                info!(
                                    subscription_id = %handle_id,
                                    "ReaProjectionSignal subscriber registered (projects \
                                     ReaCommitmentCommitted + AgreementCommitted + \
                                     ReaEconomicEventCommitted → SQLite with dht_anchor_hash)"
                                );
                            });
                        } else {
                            warn!(
                            "ReaProjectionSignal subscriber disabled: shared DB pool unavailable \
                             — conductor-first HTTP write path will time out at 1s polling for \
                             SQL projection"
                        );
                        }

                        // Recovery M4 — subscribe to ElohimContentSignals (attestation:* and
                        // governance-action:* Content entries) and fan them through the central
                        // elohim_content_dispatcher to both AttestationProjector + RecoveryFlowProjector.
                        if let Some(subscriber_pool) = db_pool.clone() {
                            let hc_sub = hc.clone();
                            tokio::spawn(async move {
                                let pool = subscriber_pool;
                                let handle_id = hc_sub
                                .subscribe_elohim_content_signals(
                                    move |signal: elohim_storage::signals::ElohimContentSignal| {
                                        match pool.get() {
                                            Ok(mut conn) => {
                                                if let Err(e) =
                                                    elohim_storage::services::elohim_content_dispatcher::dispatch(
                                                        &mut conn, &signal,
                                                    )
                                                {
                                                    warn!(
                                                        kind = %signal.content_type,
                                                        error = %e,
                                                        "ElohimContentSignal dispatch failed"
                                                    );
                                                }
                                            }
                                            Err(e) => warn!(
                                                error = %e,
                                                "Failed to acquire DB connection for elohim content dispatch"
                                            ),
                                        }
                                    },
                                )
                                .await;
                                info!(
                                    subscription_id = %handle_id,
                                    "ElohimContentSignal subscriber registered (dispatches to AttestationProjector + RecoveryFlowProjector)"
                                );
                            });
                        } else {
                            warn!(
                            "ElohimContentSignal subscriber disabled: shared DB pool unavailable"
                        );
                        }

                        // Slice-2b code-review fix — subscribe to MishpatSignals
                        // (CommitmentCommitted + gate-decision/challenge variants) and
                        // project them via signals::handle_mishpat_signal, which parses
                        // the commitment payload and upserts into `mishpat_commitments`
                        // with dht_anchor_hash = action_hash (or sets revoked_at for a
                        // revokes-commitment).
                        //
                        // `on_signal` is app-wide: the mishpat zome lives in the mishpat
                        // role cell (a different DNA), but its post-commit signal still
                        // arrives on THIS client's app websocket because the conductor
                        // delivers every Signal::App from any cell in the installed app.
                        //
                        // Without this, live authoring (the provide-loop tick + HTTP
                        // commitment writes) creates the DHT entry but the projection
                        // never lands. Consequence: the reconciler's
                        // `live_commons_provides_for_provider` dedup stays empty →
                        // re-authors every 60s → unbounded commitment proliferation;
                        // and rea graduation never fires. (Pre-existing 2a gap: the
                        // projection was only ever exercised by direct-row test
                        // fixtures, never a live signal subscriber. Wired here.)
                        //
                        // `app_id` here is the PROJECTION NAMESPACE (the
                        // `h_app_id` scoping column on `rea_commitments` /
                        // `gate_decision_challenges` / `challenge_outcomes`) —
                        // NOT the conductor's installed-hApp id. Passing
                        // `infra_app_id` (`HOLOCHAIN_APP_ID`, "elohim" on every
                        // deployed node) stamped rows into a namespace NO reader
                        // scopes to: `api::extract_app_context` defaults to
                        // "lamad" and nothing in the tree sends `X-App-Id`, and
                        // every in-process reader uses `default_lamad()`. The
                        // rows landed correctly shaped and correctly anchored,
                        // and were invisible to `GET /api/v1/commitments`, to the
                        // resilience snapshot's `commitment_backed_collectives`
                        // join, and to every distribution view. `id` is the sole
                        // PK on `rea_commitments`, so a mis-filed row also BLOCKS
                        // the correct insert — see
                        // `services::mishpat_mirror_backfill`, the level-triggered
                        // half that heals commitments notarized before this fix.
                        if let Some(subscriber_pool) = db_pool.clone() {
                            let hc_sub = hc.clone();
                            let mishpat_app_id =
                                elohim_storage::db::AppContext::default_lamad().h_app_id;
                            tokio::spawn(async move {
                                let pool = subscriber_pool;
                                let app_id = mishpat_app_id;
                                let handle_id = hc_sub
                                .subscribe_mishpat_signals(
                                    move |signal: elohim_storage::signals::MishpatSignal| {
                                        match pool.get() {
                                            Ok(mut conn) => {
                                                if let Err(e) =
                                                    elohim_storage::signals::handle_mishpat_signal(
                                                        &mut conn, &app_id, signal,
                                                    )
                                                {
                                                    warn!(
                                                        error = %e,
                                                        "MishpatSignal projection failed"
                                                    );
                                                }
                                            }
                                            Err(e) => warn!(
                                                error = %e,
                                                "Failed to acquire DB connection for mishpat signal projection"
                                            ),
                                        }
                                    },
                                )
                                .await;
                                info!(
                                    subscription_id = %handle_id,
                                    "MishpatSignal subscriber registered (projects CommitmentCommitted → mishpat_commitments with dht_anchor_hash)"
                                );
                            });
                        } else {
                            warn!(
                                "MishpatSignal subscriber disabled: shared DB pool unavailable \
                             — live-authored commitments will create DHT entries but never \
                             project to mishpat_commitments (provide-loop dedup stays empty)"
                            );
                        }

                        // ── Level-triggered half: heal history ───────────────
                        //
                        // The namespace fix above is EDGE-triggered — it only
                        // helps commitments notarized after it ships. A
                        // commitment already in the notarized ledger never
                        // re-signals, so its mis-filed (or missing) mirror would
                        // stay dark forever. This one-shot sweep diffs the live
                        // `replicates-*` rows of `mishpat_commitments` against
                        // `rea_commitments` at the canonical namespace and
                        // re-files or inserts each derived id. Idempotent (a
                        // clean node's second run is a pure no-op), bounded by
                        // the notarized ledger, and non-fatal.
                        if let Some(backfill_pool) = db_pool.clone() {
                            tokio::spawn(async move {
                                let canonical =
                                    elohim_storage::db::AppContext::default_lamad().h_app_id;
                                match backfill_pool.get() {
                                    Ok(mut conn) => {
                                        match elohim_storage::services::mishpat_mirror_backfill::run_once(
                                            &mut conn, &canonical,
                                        ) {
                                            Ok(report) if report.healed_anything() => info!(
                                                candidates = report.candidates,
                                                mirrors_inserted = report.mirrors_inserted,
                                                mirrors_refiled = report.mirrors_refiled,
                                                provides_inserted = report.provides_inserted,
                                                provides_refiled = report.provides_refiled,
                                                "mishpat_mirror_backfill: replication mirrors healed into the canonical projection namespace"
                                            ),
                                            Ok(report) => info!(
                                                candidates = report.candidates,
                                                "mishpat_mirror_backfill: replication mirrors already coherent (no-op)"
                                            ),
                                            Err(e) => warn!(
                                                error = %e,
                                                "mishpat_mirror_backfill failed (non-fatal; retries next boot)"
                                            ),
                                        }

                                        // Same defect class, two more tables.
                                        // The SAME mis-supplied app_id was
                                        // stamped onto `gate_decision_challenges`
                                        // and `challenge_outcomes`, whose readers
                                        // (`/db/gate-decision-challenges`,
                                        // `/db/challenge-outcomes`) scope
                                        // `ctx.h_app_id` = "lamad". Those two
                                        // tables key on `(app_id, <id>)`, so a
                                        // mis-filed row is invisible but NOT
                                        // insert-blocking, and there is no local
                                        // desired-state ledger to insert from —
                                        // hence a re-file-only sweep (see the
                                        // module doc). Runs on the same boot
                                        // tick, same pool, same canonical value.
                                        match elohim_storage::services::gate_challenge_namespace_backfill::run_once(
                                            &mut conn, &canonical,
                                        ) {
                                            Ok(report) if report.healed_anything() => info!(
                                                challenges_examined = report.challenges_examined,
                                                challenges_refiled = report.challenges_refiled,
                                                challenges_shadowed = report.challenges_shadowed,
                                                outcomes_examined = report.outcomes_examined,
                                                outcomes_refiled = report.outcomes_refiled,
                                                outcomes_shadowed = report.outcomes_shadowed,
                                                "gate_challenge_namespace_backfill: gate-challenge projections re-filed into the canonical projection namespace"
                                            ),
                                            Ok(report) if report.saw_anything() => info!(
                                                challenges_shadowed = report.challenges_shadowed,
                                                outcomes_shadowed = report.outcomes_shadowed,
                                                "gate_challenge_namespace_backfill: mis-filed rows observed but all shadowed by canonical twins (left in place)"
                                            ),
                                            Ok(_) => info!(
                                                "gate_challenge_namespace_backfill: gate-challenge projections already coherent (no-op)"
                                            ),
                                            Err(e) => warn!(
                                                error = %e,
                                                "gate_challenge_namespace_backfill failed (non-fatal; retries next boot)"
                                            ),
                                        }
                                    }
                                    Err(e) => warn!(
                                        error = %e,
                                        "namespace heal sweeps skipped: db pool unavailable"
                                    ),
                                }
                            });
                        }
                    });
                }

                // ── Slice-2b provide-loop AUTHORING tick ─────────────────────
                //
                // The P1 reconciliation controller's WRITE half: every ~60s,
                // derive the caught-up commons pin set and author the
                // `replicates-commons` Commitment + ProvideAnnounce for any
                // desired key with no live actual row. Logical-key dedup against
                // the live projection is the author-once guarantee (restart-safe).
                //
                // This lives here (not in P2PNode) because the conductor author
                // seam (`registry.lamad`) is only available in this composition
                // scope — P2PNode::run_provide_reconcile keeps calling observe()
                // for latch hydration only. Requires lamad HcClient + db pool +
                // self_cid; absent any, the loop is not spawned.
                //
                // Caught-up proxy: for an `item` pin, local content presence IS
                // the durable, DB-queryable signal that byte arrival completed
                // (`content_ids_present`, reach-agnostic). The provide-eligibility
                // gate is SEPARATE: a reach-aware classifier pass that admits
                // commons openly and non-commons only with embodied responsibility
                // for the scope. The two sets were previously conflated (commons
                // presence doubled as both proxy and gate); they are now distinct.
                match (
                    registry.lamad_client(),
                    db_pool.clone(),
                    config.self_cid.clone(),
                ) {
                    (Some(lamad_hc), Some(provide_pool), Some(self_cid))
                        if !self_cid.is_empty() =>
                    {
                        let author = std::sync::Arc::new(
                            elohim_storage::services::conductor_commitment_author::ConductorCommitmentAuthor::new(
                                lamad_hc,
                                self_cid.clone(),
                                provide_pool.clone(),
                            ),
                        );
                        // The removed-pin revoke arm's mode is read here, once
                        // (ELOHIM_PROVIDE_REVOKE_ARM=off|dry-run|apply, default
                        // off), logged, and carried by the reconciler itself.
                        let reconciler = std::sync::Arc::new(
                            elohim_storage::services::provide_reconcile::ProvideReconciler::from_revoke_env(
                                std::env::var(
                                    elohim_storage::services::provide_reconcile::REVOKE_ARM_ENV,
                                )
                                .ok()
                                .as_deref(),
                            ),
                        );
                        // Reach-aware provide-eligibility resolver (lamad pillar).
                        // Commons is openly providable; non-commons requires
                        // embodied responsibility for the scope (classify_pre_authorization).
                        let eligibility = std::sync::Arc::new(
                            elohim_storage::services::provide_reconcile::ClassifierEligibility::new(
                                std::sync::Arc::new(provide_pool.clone()),
                                "lamad",
                            ),
                        );
                        let self_cid_for_log = self_cid.clone();
                        let mut provide_shutdown = shutdown_tx.subscribe();
                        tokio::spawn(async move {
                            use tokio::time::{interval, Duration, MissedTickBehavior};
                            let mut ticker = interval(Duration::from_secs(60));
                            ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                            let app_ctx = elohim_storage::db::AppContext::default_lamad();
                            loop {
                                tokio::select! {
                                    _ = ticker.tick() => {
                                        // Removed-pin revoke arm. It runs before,
                                        // and apart from, the desired set: it
                                        // reads pin state itself, so an empty or
                                        // unreadable desired set neither feeds
                                        // nor skips it. Does nothing when off.
                                        reconciler.revoke_withdrawn(&provide_pool, &*author).await;
                                        // Derive desired set: active `item` pins
                                        // whose content is locally present AND
                                        // commons-reach (the caught-up proxy).
                                        let desired = {
                                            let mut conn = match provide_pool.get() {
                                                Ok(c) => c,
                                                Err(e) => {
                                                    tracing::warn!(error = %e, "provide author tick: db conn failed (retry next tick)");
                                                    continue;
                                                }
                                            };
                                            let pins = match elohim_storage::db::acquisition_pins::list_active_pins(&mut conn) {
                                                Ok(p) => p,
                                                Err(e) => {
                                                    tracing::warn!(error = %e, "provide author tick: pin load failed (retry next tick)");
                                                    continue;
                                                }
                                            };
                                            use elohim_storage::services::provide_reconcile::ProvideEligibility;
                                            // Pins carry `epr:`-prefixed head_refs while the content
                                            // table keys bare ids — query by the bare id but keep every
                                            // derived set keyed by the pin's OWN head_ref form, because
                                            // derive_desired matches sets against `p.head_ref` verbatim.
                                            // (Raw head_refs here made `present` empty for every pin,
                                            // so the author tick never fired for anything.)
                                            let id_for = |h: &str| {
                                                elohim_storage::services::provide_reconcile::scope_key(h).to_string()
                                            };
                                            let bare_ids: Vec<String> =
                                                pins.iter().map(|p| id_for(&p.head_ref)).collect();
                                            // Caught-up proxy: reach-agnostic local presence.
                                            let present_ids = elohim_storage::db::content_diesel::content_ids_present(
                                                &mut conn, &app_ctx, &bare_ids,
                                            )
                                            .unwrap_or_default();
                                            let present: std::collections::HashSet<String> = pins
                                                .iter()
                                                .filter(|p| present_ids.contains(&id_for(&p.head_ref)))
                                                .map(|p| p.head_ref.clone())
                                                .collect();
                                            // Eligibility gate: per-content (head_ref, reach)
                                            // for present content, classified reach-aware.
                                            let candidates_by_id: Vec<(String, String)> = elohim_storage::db::content_diesel::content_reaches_for_ids(
                                                &mut conn, &app_ctx, &bare_ids,
                                            )
                                            .unwrap_or_default();
                                            let reach_by_id: std::collections::HashMap<String, String> =
                                                candidates_by_id.iter().cloned().collect();
                                            let candidates: Vec<(String, String)> = pins
                                                .iter()
                                                .filter_map(|p| {
                                                    reach_by_id
                                                        .get(&id_for(&p.head_ref))
                                                        .map(|r| (p.head_ref.clone(), r.clone()))
                                                })
                                                .collect();
                                            let eligible = eligibility.eligible_head_refs(&candidates);
                                            // Stage B: content reach per head_ref → threaded onto
                                            // the desired provide so the author declares the
                                            // content's own reach (not a hardcoded commons).
                                            let reach_by_head_ref: std::collections::HashMap<String, String> =
                                                candidates.iter().cloned().collect();
                                            elohim_storage::services::provide_reconcile::ProvideReconciler::derive_desired(
                                                &pins, &present, &eligible, &reach_by_head_ref,
                                            )
                                        };
                                        if desired.is_empty() {
                                            continue;
                                        }
                                        match reconciler.reconcile_provides(&provide_pool, &*author, &self_cid, &desired).await {
                                            Ok(authored) if authored > 0 => {
                                                tracing::info!(
                                                    target: "elohim_storage::provide",
                                                    authored,
                                                    desired = desired.len(),
                                                    "provide author tick: authored new replicates-commons commitments"
                                                );
                                            }
                                            Ok(_) => {}
                                            Err(e) => {
                                                tracing::warn!(error = %e, "provide author tick: reconcile failed (retry next tick)");
                                            }
                                        }
                                    }
                                    _ = provide_shutdown.recv() => {
                                        tracing::debug!("provide author tick: shutdown signal received, exiting");
                                        break;
                                    }
                                }
                            }
                        });
                        info!(
                            self_cid = %self_cid_for_log,
                            "Slice-2b provide-loop authoring tick started (60s interval, shutdown-aware)"
                        );
                        provide_loop_state.set_active(true).await;
                    }
                    _ => {
                        info!(
                            "Slice-2b provide-loop authoring tick disabled: requires lamad HcClient + db pool + non-empty self_cid"
                        );
                        provide_loop_state.set_active(false).await;
                    }
                }

                // ── P3-6: salvage pass authoring tick ────────────────────────
                //
                // Good-Samaritan salvage: when a custody-blob blob is
                // under-replicated and this node is opt-in + among the
                // deterministic closest-N holders (XOR placement seam), author a
                // NOTARIZED custody-blob commitment naming self. Lives HERE (not in
                // P2PNode) because the production `SalvageCommitmentAuthor` needs
                // the lamad HcClient — the same place the provide author is wired.
                // The P2PNode side broadcasts the capacity ad + projects peers'
                // ads into `salvage_capacity`; this tick reads that pool and
                // authors intent. The custody reconcile sweep then moves the bytes
                // (salvage authors intent; reconcile moves bytes — no new fetch).
                //
                // Opt-in default OFF (imago-dei floor): a node is never conscripted.
                // Safe no-op when disabled, pool empty, or prerequisites absent.
                match (
                    config.salvage_capacity_enabled,
                    registry.lamad_client(),
                    db_pool.clone(),
                    config.self_cid.clone(),
                ) {
                    (true, Some(salvage_hc), Some(salvage_pool), Some(salvage_self_cid))
                        if !salvage_self_cid.is_empty() =>
                    {
                        let salvage_author = std::sync::Arc::new(
                            elohim_storage::services::salvage_commitment_author::SalvageCommitmentAuthor::new(
                                salvage_hc,
                            ),
                        );
                        let salvage_target_replicas = config.salvage_target_replicas;
                        let salvage_freshness = config.inventory_freshness_seconds;
                        let salvage_recheck_seconds = config.salvage_recheck_seconds.max(1);
                        let salvage_diversity = config.salvage_diversity_placement;
                        let mut salvage_shutdown = shutdown_tx.subscribe();
                        tokio::spawn(async move {
                            use tokio::time::{interval, Duration, MissedTickBehavior};
                            let mut ticker = interval(Duration::from_secs(salvage_recheck_seconds));
                            ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                            loop {
                                tokio::select! {
                                    _ = ticker.tick() => {
                                        let mut conn = match salvage_pool.get() {
                                            Ok(c) => c,
                                            Err(e) => {
                                                tracing::warn!(error = %e, "salvage tick: db conn failed (retry next tick)");
                                                continue;
                                            }
                                        };
                                        // Resolve THIS node's canonical agent_cid to
                                        // WRITE as `provider` (session key → own cell
                                        // key, agent_cid-gated). `None` → the pass skips
                                        // authoring this tick rather than write a
                                        // transport id. Re-resolved per tick so a session
                                        // that logs in after boot is picked up.
                                        let salvage_self_agent_cid =
                                            salvage_author.resolve_self_agent_cid(&mut conn);
                                        match elohim_storage::services::salvage_commitment_author::run_salvage_pass(
                                            &mut conn,
                                            &salvage_self_cid,
                                            salvage_self_agent_cid.as_deref(),
                                            salvage_author.as_ref(),
                                            true, // enabled (gated by the match arm above)
                                            salvage_target_replicas,
                                            salvage_freshness,
                                            salvage_diversity,
                                            chrono::Utc::now(),
                                        ) {
                                            Ok(outcome) => {
                                                tracing::info!(
                                                    target: "elohim_storage::salvage",
                                                    blobs_examined = outcome.blobs_examined,
                                                    under_replicated = outcome.under_replicated,
                                                    commitments_authored = outcome.commitments_authored,
                                                    skipped_not_closest = outcome.skipped_not_closest,
                                                    skipped_opted_out = outcome.skipped_opted_out,
                                                    "P3: salvage pass completed"
                                                );
                                            }
                                            Err(e) => {
                                                tracing::warn!(error = %e, "salvage tick: salvage_pass failed (retry next tick)");
                                            }
                                        }
                                    }
                                    _ = salvage_shutdown.recv() => {
                                        tracing::debug!("salvage tick: shutdown signal received, exiting");
                                        break;
                                    }
                                }
                            }
                        });
                        info!(
                            recheck_seconds = salvage_recheck_seconds,
                            "P3: salvage authoring tick started (opt-in, shutdown-aware)"
                        );
                    }
                    (false, _, _, _) => {
                        info!("P3: salvage authoring tick disabled (salvage_capacity_enabled=false; opt-in floor)");
                    }
                    _ => {
                        info!("P3: salvage authoring tick disabled: requires lamad HcClient + db pool + non-empty self_cid");
                    }
                }

                // ── Station 2: spool-custody expansion tick ───────────────────
                //
                // A ward's conductor is the thing that died, so the ward cannot
                // author. THIS peer holds a standing `custody-spool` commitment it
                // authored on its OWN conductor (authorship IS the
                // counter-signature); this tick expands that consent into one
                // `custody-blob` per death witness the ward advertises. The custody
                // reconcile sweep then moves the bytes — spool custody authors
                // intent; reconcile moves bytes (no new fetch path).
                //
                // NOT gated behind `salvage_capacity_enabled`: the `custody-spool`
                // row IS the consent, and a peer holding none is a safe no-op (the
                // pass returns before touching the conductor). Runs on the custody
                // sweep cadence so the per-tick atom budget the pass derives from
                // `bounds.atomsPerHour` matches the sweep that fetches the bytes.
                match (registry.lamad_client(), db_pool.clone()) {
                    (Some(spool_hc), Some(spool_pool)) => {
                        let spool_author = std::sync::Arc::new(
                            elohim_storage::services::spool_custody_author::SpoolCustodyAuthor::new(
                                spool_hc,
                            ),
                        );
                        let spool_cfg =
                            elohim_storage::services::spool_custody_author::SpoolCustodyConfig {
                                tick_seconds: config.custody_sweep_seconds.max(1),
                            };
                        let mut spool_shutdown = shutdown_tx.subscribe();
                        tokio::spawn(async move {
                            use tokio::time::{interval, Duration, MissedTickBehavior};
                            let mut ticker = interval(Duration::from_secs(spool_cfg.tick_seconds));
                            ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                            loop {
                                tokio::select! {
                                    _ = ticker.tick() => {
                                        let mut conn = match spool_pool.get() {
                                            Ok(c) => c,
                                            Err(e) => {
                                                tracing::warn!(error = %e, "spool custody tick: db conn failed (retry next tick)");
                                                continue;
                                            }
                                        };
                                        // The pass re-resolves this peer's agent_cid per
                                        // tick and skips authoring when it is not
                                        // resolvable — never a transport-id provider.
                                        match spool_author.run_once(&mut conn, spool_cfg, chrono::Utc::now()) {
                                            Ok(pass) => {
                                                if !pass.authored.is_empty()
                                                    || !pass.skipped.is_empty()
                                                    || pass.skipped_no_self
                                                {
                                                    tracing::info!(
                                                        target: "elohim_storage::spool_custody",
                                                        authored = pass.authored.len(),
                                                        already = pass.already,
                                                        skipped = pass.skipped.len(),
                                                        skipped_no_self = pass.skipped_no_self,
                                                        "Station 2: spool custody expansion pass completed"
                                                    );
                                                }
                                            }
                                            Err(e) => {
                                                tracing::warn!(error = %e, "spool custody tick: pass failed (retry next tick)");
                                            }
                                        }
                                    }
                                    _ = spool_shutdown.recv() => {
                                        tracing::debug!("spool custody tick: shutdown signal received, exiting");
                                        break;
                                    }
                                }
                            }
                        });
                        info!(
                            tick_seconds = spool_cfg.tick_seconds,
                            "Station 2: spool custody expansion tick started (no-op without a custody-spool pledge)"
                        );
                    }
                    _ => {
                        info!("Station 2: spool custody expansion tick disabled: requires lamad HcClient + db pool");
                    }
                }

                // ── Custody-commitment rotation tick ──────────────────────────
                //
                // A redeploy mints new bundle bytes, so the content row points at
                // a new blob — but the `custody-blob` pledges this node PROVIDES
                // keep naming the OLD one. Every other station already handles
                // the rotation (the manifest re-stamps, self-held evidence
                // records the new shard, the fold looks for an ACTIVE pledge
                // naming the new blob); nothing authored the successor. This tick
                // does: author over bytes we verifiably hold, then supersede the
                // stale predecessor.
                //
                // NOT gated behind `salvage_capacity_enabled`. Rotation re-states
                // a promise this node ALREADY made, over bytes it ALREADY holds —
                // reconciliation, not conscription — which is the same line
                // `manifest_backfill_enabled` draws. Safe no-op when disabled,
                // when nothing has drifted, when no agent_cid self-provider is
                // resolvable, or when the current bytes are absent locally.
                match (
                    config.custody_rotation_enabled,
                    registry.lamad_client(),
                    db_pool.clone(),
                ) {
                    (true, Some(rotation_hc), Some(rotation_pool)) => {
                        let rotation_blob_store = blob_store.clone();
                        let rotation_author = std::sync::Arc::new(
                            elohim_storage::services::custody_rotation::ConductorRotationAuthor::new(
                                rotation_hc.clone(),
                            ),
                        );
                        let mut rotation_shutdown = shutdown_tx.subscribe();
                        tokio::spawn(async move {
                            use tokio::time::{interval, Duration, MissedTickBehavior};
                            let ctx = elohim_storage::db::AppContext::default_lamad();
                            let mut ticker = interval(Duration::from_secs(
                                elohim_storage::services::custody_rotation::ROTATION_TICK_SECONDS,
                            ));
                            ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                            loop {
                                tokio::select! {
                                    _ = ticker.tick() => {
                                        let mut conn = match rotation_pool.get() {
                                            Ok(c) => c,
                                            Err(e) => {
                                                tracing::warn!(error = %e, "custody rotation tick: db conn failed (retry next tick)");
                                                continue;
                                            }
                                        };
                                        // Same per-tick identity contract the salvage author
                                        // applies: the provider we WRITE must be a truthful
                                        // agent_cid, never a transport id — a junk provider
                                        // could never join the custody fold's holder key.
                                        // Re-resolved each tick so a session that logs in
                                        // after boot is picked up.
                                        let Some(self_agent_cid) =
                                            elohim_storage::services::salvage_commitment_author::resolve_self_agent_cid(
                                                &mut conn,
                                                &rotation_hc,
                                            )
                                        else {
                                            tracing::debug!(
                                                target: "custody_rotation",
                                                "custody rotation tick: no agent_cid self-provider resolvable — skipping this tick"
                                            );
                                            continue;
                                        };
                                        // A verified pantry: the pledge is authored only over bytes that read
                                        // back verified, never over a name `blobs/` lists.
                                        let pantry = elohim_storage::reconcile::custody::VerifiedPantry::new(
                                            &rotation_blob_store,
                                        );
                                        match elohim_storage::services::custody_rotation::run_rotation_pass(
                                            &mut conn,
                                            &ctx,
                                            std::slice::from_ref(&self_agent_cid),
                                            &pantry,
                                            rotation_author.as_ref(),
                                        ) {
                                            Ok(outcome) if outcome.rotated > 0 || outcome.author_failed > 0 || outcome.supersede_failed > 0 => {
                                                tracing::info!(
                                                    target: "custody_rotation",
                                                    examined = outcome.examined,
                                                    rotated = outcome.rotated,
                                                    bytes_absent = outcome.bytes_absent,
                                                    author_failed = outcome.author_failed,
                                                    supersede_failed = outcome.supersede_failed,
                                                    "custody rotation pass completed"
                                                );
                                            }
                                            Ok(_) => {}
                                            Err(e) => {
                                                tracing::warn!(error = %e, "custody rotation tick: pass failed (retry next tick)");
                                            }
                                        }
                                    }
                                    _ = rotation_shutdown.recv() => {
                                        tracing::debug!("custody rotation tick: shutdown signal received, exiting");
                                        break;
                                    }
                                }
                            }
                        });
                        info!(
                            recheck_seconds =
                                elohim_storage::services::custody_rotation::ROTATION_TICK_SECONDS,
                            "custody rotation tick started (shutdown-aware)"
                        );
                    }
                    (false, _, _) => {
                        info!("custody rotation tick disabled (custody_rotation_enabled=false)");
                    }
                    _ => {
                        info!("custody rotation tick disabled: requires lamad HcClient + db pool");
                    }
                }

                // ── Re-anchor backfill (Workstream D — cold-seed recovery) ────
                //
                // Heal content rows the cold-conductor seed left provenance-only
                // (`dht_anchor_hash IS NULL`). Spawned here so `registry.lamad`
                // is in scope; acquires the bridge via the late-connect pattern
                // (same as the infrastructure block above) so a slow conductor
                // that enables its cells AFTER boot still heals — instead of the
                // seeder's circuit latching the card dark forever. One-shot per
                // boot: re-authoring is idempotent, so the next boot's sweep
                // picks up anything this one capped or failed.
                {
                    let reanchor_pool = db_pool.clone();
                    let reanchor_state = provide_loop_state.clone();
                    let reanchor_lamad_boot = registry.lamad_client();
                    let reanchor_registry = registry.clone();
                    let reanchor_shutdown = shutdown_tx.subscribe();
                    tokio::spawn(async move {
                        let Some(pool) = reanchor_pool else {
                            info!("reanchor_backfill skipped: db pool unavailable");
                            return;
                        };
                        // Acquire the lamad bridge — late-connect so a cold
                        // conductor (cells CellDisabled at boot) still heals once
                        // its cells enable.
                        let hc = match reanchor_lamad_boot {
                            Some(hc) => hc,
                            None => {
                                info!(
                                    "reanchor_backfill: lamad bridge not up at boot — awaiting late connect"
                                );
                                match reanchor_registry
                                    .supervised_client("lamad", reanchor_shutdown)
                                    .await
                                {
                                    Some(hc) => hc,
                                    None => {
                                        info!("reanchor_backfill: lamad bridge never came up (shutdown) — skipping");
                                        return;
                                    }
                                }
                            }
                        };
                        // A ContentService scoped to lamad to drive the canonical
                        // re-anchor path (update_via_conductor null-anchor branch).
                        // A throwaway EventBus: the only event this path emits is
                        // ContentUpdated (cache invalidation), and the HTTP cache
                        // does not exist yet at this boot phase — re-anchoring is a
                        // projection write, not a user-visible mutation.
                        let content_service = elohim_storage::services::ContentService::new(
                            pool.clone(),
                            elohim_storage::db::AppContext::default_lamad(),
                            std::sync::Arc::new(elohim_storage::services::events::EventBus::new()),
                        );
                        let cfg =
                            elohim_storage::services::reanchor_backfill::ReanchorConfig::default();
                        // The BOOT pass runs before P2P discovery, so the
                        // adopt-before-author pre-flight has no peer hints and no
                        // transport to fetch a head Record with. That degrades it
                        // to the local-DHT arm alone — which is the arm that
                        // matters here, since a restarting peer's own conductor is
                        // exactly what may already hold the canonical head this
                        // sweep was about to re-author over.
                        let adopt = elohim_storage::services::head_adoption::AdoptContext::none();
                        match elohim_storage::services::reanchor_backfill::run_once(
                            &pool,
                            &content_service,
                            &hc,
                            &reanchor_state,
                            &cfg,
                            &adopt,
                        )
                        .await
                        {
                            Ok(report) if report.candidates > 0 => {
                                info!(
                                    candidates = report.candidates,
                                    reanchored = report.reanchored,
                                    already_anchored = report.already_anchored,
                                    adopted = report.adopted,
                                    held = report.held,
                                    failed = report.failed,
                                    remaining = report.remaining,
                                    "reanchor_backfill: cold-seed recovery sweep done"
                                );
                            }
                            Ok(_) => {
                                info!(
                                    "reanchor_backfill: no NULL-anchor content (nothing to heal)"
                                );
                            }
                            Err(e) => {
                                reanchor_state.note_reanchor_sweep_abandoned().await;
                                warn!(error = %e, "reanchor_backfill failed (non-fatal)");
                            }
                        }
                    });
                }

                // Attestation rows stored before the projection compared the named
                // issuer with the author of the action are checked once per boot.
                if let Some(pool) = db_pool.clone() {
                    let lamad_boot = registry.lamad_client();
                    let recheck_registry = registry.clone();
                    let recheck_shutdown = shutdown_tx.subscribe();
                    tokio::spawn(async move {
                        let hc = match lamad_boot {
                            Some(hc) => Some(hc),
                            None => {
                                recheck_registry
                                    .supervised_client("lamad", recheck_shutdown)
                                    .await
                            }
                        };
                        let Some(hc) = hc else {
                            return;
                        };
                        match elohim_storage::services::attestation_author_recheck::run_once(
                            &hc, &pool,
                        )
                        .await
                        {
                            Ok(report) => info!(?report, "attestation_author_recheck done"),
                            Err(e) => {
                                warn!(error = %e, "attestation_author_recheck failed (non-fatal; retries next boot)")
                            }
                        }
                    });
                }

                // ── Pointer-audit sweep (story 1.4d — heal an already-torn
                // declared row) ────────────────────────────────────────────
                //
                // A row whose declared head is intact but whose blob_cid no
                // longer names the same blob as that head's OWN notarized
                // record reads `InSync` to `classify_content_gap` (it
                // compares anchors, not bytes) — nothing else re-selects it.
                // This sweep walks declared+pointer-bearing rows on a keyset
                // cursor and runs the SAME guarded T7 heal
                // (`pointer_heal_patch` + `stamp_declared_head_mode(..,
                // StampMode::HealCanonical, ..)`) that
                // `head_adoption::adopt_local` already applies to a row some
                // OTHER path selected. It never authors, declares, contests,
                // or moves a head. Gated by `pointer_audit_enabled` (env
                // ELOHIM_POINTER_AUDIT=0 to disable; default ON — same
                // reconciliation-not-conscription posture as custody
                // rotation above). Uses the SAME late-connect guard as the
                // re-anchor backfill above: a slow conductor whose cells
                // enable AFTER boot still gets swept.
                if config.pointer_audit_enabled {
                    let pa_pool = db_pool.clone();
                    let pa_lamad_boot = registry.lamad_client();
                    // The sweep holds its handle for the life of the process,
                    // so a late one is taken through the registry: that is the
                    // handle a conductor restart re-mints.
                    let pa_registry = registry.clone();
                    let pa_connect_shutdown = shutdown_tx.subscribe();
                    let mut pa_shutdown = shutdown_tx.subscribe();
                    tokio::spawn(async move {
                        let Some(pool) = pa_pool else {
                            info!("pointer_audit sweep skipped: db pool unavailable");
                            return;
                        };
                        let hc = match pa_lamad_boot {
                            Some(hc) => hc,
                            None => {
                                info!(
                                    "pointer_audit: lamad bridge not up at boot — awaiting late connect"
                                );
                                match pa_registry
                                    .supervised_client("lamad", pa_connect_shutdown)
                                    .await
                                {
                                    Some(hc) => hc,
                                    None => {
                                        info!(
                                            "pointer_audit: lamad bridge never came up (shutdown) — skipping"
                                        );
                                        return;
                                    }
                                }
                            }
                        };
                        let ctx = elohim_storage::db::AppContext::default_lamad();
                        use tokio::time::{interval, Duration, MissedTickBehavior};
                        let mut ticker = interval(Duration::from_secs(
                            elohim_storage::services::pointer_audit::POINTER_AUDIT_TICK_SECONDS,
                        ));
                        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                        let mut cursor: Option<String> = None;
                        loop {
                            tokio::select! {
                                _ = ticker.tick() => {
                                    match elohim_storage::services::pointer_audit::run_once(
                                        &pool,
                                        &hc,
                                        &ctx,
                                        cursor.as_deref(),
                                        elohim_storage::services::pointer_audit::POINTER_AUDIT_BATCH,
                                    )
                                    .await
                                    {
                                        Ok((stats, next)) => {
                                            if stats.healed > 0 || stats.error > 0 {
                                                info!(
                                                    scanned = stats.scanned,
                                                    healed = stats.healed,
                                                    in_step = stats.in_step,
                                                    not_canonical = stats.not_canonical,
                                                    unreadable = stats.unreadable,
                                                    error = stats.error,
                                                    "pointer_audit: sweep slice complete"
                                                );
                                            } else {
                                                tracing::debug!(
                                                    scanned = stats.scanned,
                                                    "pointer_audit: nothing to heal in this slice"
                                                );
                                            }
                                            cursor = next;
                                        }
                                        Err(e) => {
                                            warn!(
                                                error = %e,
                                                "pointer_audit sweep slice failed (retried next tick)"
                                            );
                                            cursor = None;
                                        }
                                    }
                                }
                                _ = pa_shutdown.recv() => {
                                    tracing::debug!(
                                        "pointer_audit sweep: shutdown signal received, exiting"
                                    );
                                    break;
                                }
                            }
                        }
                    });
                    info!(
                        tick_seconds = elohim_storage::services::pointer_audit::POINTER_AUDIT_TICK_SECONDS,
                        "pointer_audit sweep started (heals an already-torn declared row; story 1.4d)"
                    );
                } else {
                    info!("pointer_audit sweep disabled (pointer_audit_enabled=false)");
                }

                // genesis #1122 (HTTP re-notarize leg): the bounded boot ramp
                // `None`-stamps `lamad` when the conductor's cells take minutes
                // to enable, permanently 503ing the PATCH /db/content re-notarize
                // path. Spawn a forever-retry that STORES the late connection into
                // the shared registry the HTTP server reads -- wiring the notarize
                // path identically to the boot-success path. `supervised_client`
                // does the storing, and shares one connection with every other
                // task waiting on the same role.
                if registry.lamad_client().is_none() {
                    let lamad_reg = registry.clone();
                    let lamad_late_shutdown = shutdown_tx.subscribe();
                    tokio::spawn(async move {
                        if lamad_reg
                            .supervised_client("lamad", lamad_late_shutdown)
                            .await
                            .is_some()
                        {
                            info!(
                                "registry.lamad populated via late connect -- HTTP re-notarize path now live"
                            );
                        }
                    });
                }

                // The bridge supervisor (keeps every role's connection alive
                // for the life of the process — see its own doc comment) and
                // the `hc_registry_for_http` stash were already done above,
                // unconditionally on admin_url, before this policy-load
                // branch even runs.
            }
        }
    } else {
        info!("PeerStatus heartbeat disabled: no --admin-url / HOLOCHAIN_ADMIN_URL set");
    }

    // Start ark-spool ingest only after the conductor registry is available so
    // an unlabelled mesh berth can stamp its witness row with this peer's real
    // agent CID. The fallback remains the passport node/None; never substitute
    // a libp2p or iroh transport identity.
    match config.ark_spool_path.clone() {
        Some(spool_root) => {
            if let Some(pool) = db_pool.clone() {
                let self_agent_pool = pool.clone();
                let self_agent_registry = hc_registry_for_http.clone();
                let self_agent_resolver: Arc<dyn Fn() -> Option<String> + Send + Sync> =
                    Arc::new(move || {
                        let hc = self_agent_registry.as_ref()?.lamad_client()?;
                        let mut conn = self_agent_pool.get().ok()?;
                        elohim_storage::services::salvage_commitment_author::resolve_self_agent_cid(
                            &mut conn, &hc,
                        )
                    });
                let content = Arc::new(elohim_storage::services::ContentService::new(
                    pool,
                    elohim_storage::db::AppContext::default_lamad(),
                    Arc::new(elohim_storage::services::events::EventBus::new()),
                ));
                let poll = std::time::Duration::from_secs(config.ark_spool_poll_seconds);
                info!(
                    spool_root = %spool_root.display(),
                    poll_secs = config.ark_spool_poll_seconds,
                    self_agent_resolved = self_agent_resolver().is_some(),
                    "spool-ingest: watcher ACTIVE"
                );
                elohim_storage::services::spool_ingest::SpoolIngest::new(
                    elohim_storage::services::spool_ingest::SpoolIngestConfig { spool_root, poll },
                    content,
                    Arc::clone(&blob_store),
                    None,
                )
                .with_self_agent_resolver(self_agent_resolver)
                .spawn();
            } else {
                warn!(
                    spool_root = %spool_root.display(),
                    "spool-ingest: watcher DISABLED because the content database is unavailable"
                );
            }
        }
        None => info!(
            env = "ELOHIM_ARK_SPOOL_PATH",
            "spool-ingest: watcher DISABLED (no path configured)"
        ),
    }

    // Create progress hub for WebSocket streaming
    let progress_hub = Arc::new(ProgressHub::new(ProgressHubConfig::default()));
    info!("Progress hub initialized for WebSocket streaming");

    // P1 projection-reconcile stream status. Created here so the node can hold
    // a surfacing-only clone (`/p2p/status`) while the reconcile task (spawned
    // after node construction, where the lamad HcClient is in scope) drives it.
    #[cfg(feature = "p2p")]
    let projection_reconcile_state =
        elohim_storage::p2p::projection_reconcile::ProjectionReconcileState::new();

    // Graph engine init (graph-native feature). Opens CozoDB sled instance at
    // storage_dir/graph.db, applies core schema, then applies any graph extensions
    // declared in pillar manifest.json files. Failures are non-fatal — projection
    // is skipped gracefully and the node continues serving relational views.
    //
    // Constructed here (outer scope, BEFORE P2PNode / iroh EprService / HttpServer)
    // so all three EPR read paths share the SAME engine Arc and the
    // prerequisite-mastery access gate enforces identically on every transport.
    #[cfg(feature = "graph-native")]
    let graph_engine_arc: Option<std::sync::Arc<elohim_storage::graph::engine::GraphEngine>> = {
        use elohim_storage::graph::engine::GraphEngine;
        use elohim_storage::graph::registry::{apply_graph_extension, GraphExtension};
        use elohim_storage::graph::schema::apply_core_schema;

        let graph_db_path = config.storage_dir.join("graph.db");
        match GraphEngine::open(&graph_db_path) {
            Ok(eng) => {
                if let Err(e) = apply_core_schema(&eng) {
                    tracing::warn!(
                        error = %e,
                        "graph schema apply failed; graph projection disabled"
                    );
                    None
                } else {
                    // Apply graph extensions from pillar manifests on disk.
                    // Same manifest_dir as write-through layer-1 loader.
                    let manifest_dir = std::env::var("ELOHIM_PILLAR_MANIFEST_DIR")
                        .map(std::path::PathBuf::from)
                        .unwrap_or_else(|_| std::path::PathBuf::from("elohim/sdk/domains"));

                    if let Ok(entries) = std::fs::read_dir(&manifest_dir) {
                        for entry in entries.flatten() {
                            let pillar_name = entry.file_name().to_string_lossy().to_string();
                            let manifest_path = entry.path().join("manifest.json");
                            if !manifest_path.exists() {
                                continue;
                            }
                            let Ok(body) = std::fs::read_to_string(&manifest_path) else {
                                continue;
                            };
                            let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) else {
                                continue;
                            };
                            if let Some(graph_val) = json.get("graph") {
                                match serde_json::from_value::<GraphExtension>(graph_val.clone()) {
                                    Ok(ext) => {
                                        if let Err(e) =
                                            apply_graph_extension(&eng, &pillar_name, &ext)
                                        {
                                            tracing::warn!(
                                                pillar = %pillar_name,
                                                error = %e,
                                                "graph extension apply failed; pillar rules skipped"
                                            );
                                        } else {
                                            info!(
                                                pillar = %pillar_name,
                                                "graph extension applied from manifest"
                                            );
                                        }
                                    }
                                    Err(e) => {
                                        tracing::warn!(
                                            pillar = %pillar_name,
                                            error = %e,
                                            "graph extension parse failed; pillar rules skipped"
                                        );
                                    }
                                }
                            }
                        }
                    }

                    info!(
                        path = ?graph_db_path,
                        "graph-native: GraphEngine opened + core schema applied"
                    );
                    Some(std::sync::Arc::new(eng))
                }
            }
            Err(e) => {
                tracing::warn!(
                    path = ?graph_db_path,
                    error = %e,
                    "graph engine open failed; graph projection disabled"
                );
                None
            }
        }
    };

    // T7 (head-plane trust-gradient program): the verification-memo store
    // must be process-lifetime, not re-created per request/per-transport —
    // constructed here (outer scope, BEFORE P2PNode / iroh EprService /
    // HttpServer, same placement rationale as `graph_engine_arc` above) so
    // every `EprService` on every transport shares the SAME store instance.
    // Not feature-gated: `trust` is always compiled in. Still consulted by
    // NOBODY — `TrustGradient::inert()` keeps passing `memo: None` at every
    // call site until T9 wires reads/writes into `authorize_reach_for_human`.
    let verification_memo_store: std::sync::Arc<dyn elohim_storage::trust::VerificationMemoStore> =
        std::sync::Arc::new(elohim_storage::trust::memo::InMemoryVerificationMemoStore::new());

    // Station 3b: one process-lifetime custody resolver and one ShardService
    // are shared by libp2p and iroh. The resolver owns the positive/negative
    // TTL cache and per-key single-flight, so rebuilding it per request would
    // silently remove the conductor-call bound.
    #[cfg(feature = "p2p")]
    let shard_identity_map: Option<
        Arc<dyn elohim_storage::p2p::identity_map::PeerIdentityMap>,
    > = if args.enable_content_db {
        db_pool.clone().map(|pool| {
            Arc::new(elohim_storage::p2p::identity_map::HolochainBackedPeerIdentityMap::new(pool))
                as Arc<dyn elohim_storage::p2p::identity_map::PeerIdentityMap>
        })
    } else {
        None
    };
    #[cfg(any(feature = "p2p", feature = "p2p-iroh"))]
    let custody_standing = if args.enable_content_db {
        db_pool.clone().map(|pool| {
            let resolver =
                elohim_storage::services::custody_standing::ProjectionCustodyStanding::new(pool);
            let resolver = match hc_registry_for_http.as_ref() {
                Some(registry) => resolver.with_conductor_registry(Arc::clone(registry)),
                None => resolver,
            };
            let resolver = resolver.with_spool_ingest(config.ark_spool_path.is_some());
            #[cfg(feature = "p2p")]
            let resolver = match shard_identity_map.as_ref() {
                Some(identity_map) => resolver.with_libp2p_identity_map(identity_map.clone()),
                None => resolver,
            };
            Arc::new(resolver)
        })
    } else {
        None
    };
    #[cfg(any(feature = "p2p", feature = "p2p-iroh"))]
    let mut shared_shard_service = elohim_storage::shard_service::ShardService::new(
        blob_store.clone(),
        if args.enable_content_db {
            db_pool.clone()
        } else {
            None
        },
    );
    #[cfg(any(feature = "p2p", feature = "p2p-iroh"))]
    if let Some(resolver) = custody_standing.as_ref() {
        shared_shard_service = shared_shard_service.with_custody_standing(resolver.clone());
    }
    #[cfg(any(feature = "p2p", feature = "p2p-iroh"))]
    let shared_shard_service = Arc::new(shared_shard_service);

    // The mint must not outrun the imagodei signal subscriber that projects it.
    #[cfg(feature = "p2p")]
    let (binding_subscription_ready_tx, binding_subscription_ready_rx) =
        tokio::sync::oneshot::channel();

    // Initialize P2P node if enabled.
    // Built when the backend is anything other than pure `Iroh` — i.e. for
    // `Libp2p` AND `Dual`. In `Dual` the iroh node is built alongside (below);
    // the two share one `sync.sled` DocStore and one `DedupLru`.
    // The head-adoption trigger, built ONCE for whichever plane applies content:
    // the libp2p node below when it exists (Libp2p and Dual), else the iroh
    // sync plane (pure Iroh). Both planes offer into the same gate, so a Dual
    // node never runs two workers against one DocStore.
    #[cfg(feature = "p2p-iroh")]
    #[allow(
        unused_mut,
        reason = "only libp2p/dual builds assign the optional head adoption gate before iroh setup"
    )]
    let mut head_adoption_gate: Option<
        Arc<elohim_storage::services::head_adoption_trigger::TriggerGate>,
    > = None;

    #[cfg(feature = "p2p")]
    let mut p2p_node = if args.enable_p2p
        && config.transport_backend != elohim_storage::config::TransportBackend::Iroh
    {
        // Identity coherence — the advertised agent_cid MUST be a real Holochain
        // agent key, never a per-boot random.
        //
        // This value is what the libp2p identity handshake broadcasts as its
        // `agent_cid`, and receiving peers persist it into
        // `peer_identity_bindings`. The shard push path resolves a selected
        // holder's agent_cid → libp2p peer id through that table
        // (`services::transport_resolve::resolve_agent_cid_to_libp2p`). A random
        // placeholder can NEVER equal a real `uhCAk…` key, so the resolver
        // returns None for every push, `distribute_shards` silently skips every
        // shard (metric `elohim_shard_push_peer_unresolved_total`),
        // `shard_locations` stays empty, and the resilience card reads all zeros.
        //
        // Preference: operator override → REAL conductor cell key → placeholder.
        // `hc_registry_for_http` is assigned above (conductor boot), so the cell
        // key is available here; the same accessor is used for the custody
        // reconcile snapshot below.
        //
        // Safe for the libp2p peer id: `NodeIdentity::load_or_generate` persists
        // ONLY the libp2p keypair into `identity.key` — `agent_pubkey` is a fresh
        // per-boot parameter threaded through `load()`/`from_keypair()` and is
        // never written to disk. Correcting it leaves `peer_id` byte-identical.
        let conductor_cell_key: Option<String> = hc_registry_for_http
            .as_ref()
            .and_then(|r| r.lamad_client())
            .map(|hc| hc.agent_key_uhcak());
        let (agent_pubkey, agent_pubkey_source) = elohim_storage::identity::resolve_agent_pubkey(
            args.agent_pubkey.clone(),
            conductor_cell_key,
        );
        match agent_pubkey_source {
            elohim_storage::identity::AgentPubkeySource::RandomPlaceholder => {
                warn!(
                    agent_cid = %agent_pubkey,
                    source = agent_pubkey_source.as_str(),
                    "P2P identity: NO real agent key at boot (no --agent-pubkey/AGENT_PUBKEY and \
                     no conductor cell key) — advertising a random per-boot placeholder. Peers \
                     will record an agent_cid that matches no real agent, so transport bindings \
                     are unresolvable and outbound shard pushes will be skipped."
                );
            }
            source => {
                info!(
                    agent_cid = %agent_pubkey,
                    source = source.as_str(),
                    "P2P identity: advertising a real agent_cid (transport bindings resolvable)"
                );
            }
        }

        // Load or create P2P identity
        let identity_path = config.storage_dir.join("identity.key");
        let identity = NodeIdentity::load_or_generate(&identity_path, agent_pubkey)?;

        info!(peer_id = %identity.peer_id(), "P2P identity loaded");

        // C2-S2 binding mint — capture the two identity halves BEFORE `identity`
        // moves into `P2PNode::new`. `agent_cid` here is the SAME value the
        // libp2p identity handshake claims for this node (`agent_pubkey()`), and
        // reusing it is load-bearing: minting under a parallel notion of self is
        // exactly how the `peer_identity_bindings.agent_cid` namespaces fragment.
        let mint_transport_keypair = identity.keypair().clone();
        let mint_agent_cid = identity.agent_pubkey().to_string();

        // Collect bootstrap nodes from CLI args
        let mut bootstrap_nodes = args.bootstrap_nodes.clone();

        // Optionally load bootstrap URL from active session (stored in SQLite).
        // Uses the shared process-wide pool initialized at startup.
        if args.bootstrap_from_session {
            if let Some(ref pool) = db_pool {
                match pool.get() {
                    Ok(mut conn) => match local_sessions::get_active_session(&mut conn) {
                        Ok(Some(session)) => {
                            if let Some(bootstrap_url) = session.bootstrap_url {
                                info!("  Loading bootstrap from session: {}", bootstrap_url);
                                // Bootstrap URL from doorway handoff (libp2p multiaddr format)
                                bootstrap_nodes.push(bootstrap_url);
                            }
                        }
                        Ok(None) => {
                            info!("  No active session found for bootstrap");
                        }
                        Err(e) => {
                            warn!("  Failed to load session for bootstrap: {}", e);
                        }
                    },
                    Err(e) => {
                        warn!("  Failed to get DB connection for bootstrap lookup: {}", e);
                    }
                }
            } else {
                warn!("  Bootstrap-from-session disabled: shared DB pool unavailable");
            }
        }

        // Configure P2P
        let enable_mdns = !args.disable_mdns;
        let relay_mode: RelayMode = args.relay_mode.parse().unwrap_or_else(|e| {
            warn!("Invalid relay mode: {}, defaulting to client", e);
            RelayMode::Client
        });

        // Identity-coherence: capture THIS node's boot-time conductor cell-key
        // agent_cid (uhCAk…) as the STABLE fallback for the custody reconcile pass's
        // read-side self-matching. Salvage authors `provider = agent_cid`, so
        // reconcile must recognise the node's own agent_cid rows (not just the
        // transport self_cid) or the fetch never fires. The cell key is a stable
        // per-process identity; the ACTIVE-SESSION arm is re-resolved from the DB on
        // EVERY pass inside `reconcile::custody::resolve_self_agent_cid`, so a session
        // that logs in AFTER P2P boot is picked up without a restart — keeping the
        // read side in lockstep with the salvage author's per-tick write identity.
        // `None` here (no conductor cell key at boot) still matches transport self_cid
        // + any per-pass session agent_cid (no regression).
        let self_cellkey_agent_cid: Option<String> = hc_registry_for_http
            .as_ref()
            .and_then(|r| r.lamad_client())
            .map(|hc| hc.agent_key_uhcak());
        if let Some(ref acid) = self_cellkey_agent_cid {
            info!(self_cellkey_agent_cid = %acid, "P2P custody reconcile: cell-key agent_cid snapshot for own-row matching (session arm re-resolved per pass)");
        } else {
            info!("P2P custody reconcile: no conductor cell key at boot — reconcile matches transport self_cid + any active-session agent_cid (re-resolved per pass)");
        }

        let p2p_config = P2PConfig {
            listen_addresses: if args.p2p_port == 0 {
                vec!["/ip4/0.0.0.0/tcp/0".to_string()]
            } else {
                vec![format!("/ip4/0.0.0.0/tcp/{}", args.p2p_port)]
            },
            bootstrap_nodes: bootstrap_nodes.clone(),
            enable_mdns,
            storage_dir: config.storage_dir.clone(),
            relay_mode,
            announce_addresses: args.announce_addrs.clone(),
            // T22: wire archetype + cadence override from top-level Config so
            // the broadcaster timer in P2PNode::run can resolve cadence.
            device_archetype: config.device_archetype.clone(),
            inventory_broadcast_seconds: config.inventory_broadcast_seconds,
            replication_interval_seconds: config.replication_interval_seconds,
            // T23: wire custody reconcile sweep parameters from top-level
            // Config so the timer + ConnectionEstablished trigger in
            // P2PNode::run_custody_reconcile see the same values used by the
            // HTTP-side race-fetch path (config.rs defaults).
            self_cid: config.self_cid.clone(),
            self_cellkey_agent_cid,
            custody_sweep_seconds: Some(config.custody_sweep_seconds),
            placement_grace_seconds: config.placement_grace_seconds,
            placement_gap_cooldown_seconds: config.placement_gap_cooldown_seconds,
            inventory_freshness_seconds: config.inventory_freshness_seconds,
            fetch_blob_timeout_seconds: config.fetch_blob_timeout_seconds,
            fetch_blob_parallelism: config.fetch_blob_parallelism,
            // P3 salvage: thread the salvage knobs (opt-in gate, target replicas,
            // recheck/advertise cadence) from top-level Config.
            salvage_capacity_enabled: config.salvage_capacity_enabled,
            salvage_target_replicas: config.salvage_target_replicas,
            salvage_recheck_seconds: config.salvage_recheck_seconds,
            // Sync round cadence — Config::sync_interval_secs existed and was read
            // by nothing until now (the tick in P2PNode::run was hardcoded 60s).
            sync_interval_secs: Some(config.sync_interval_secs),
            sync_fetch_window: Some(config.sync_fetch_window),
            // Acquisition/provide reconcile cadence — the mesh's dev-tier pacing
            // profile declares it (hc-mesh.sh); unset keeps the 60s default.
            acquisition_reconcile_secs: std::env::var("ACQUISITION_RECONCILE_SECS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok()),
            // Advertised to peers via Identify `agent_version` so they can
            // populate the real `httpPort` on their `DeliveryPeer` row for
            // this node instead of guessing 8090.
            http_port: config.http_port,
            // Declared on the same Identify string: this node serves
            // extracted files iff it runs an extraction cache (built below
            // from the same flag and attached via `set_extraction_cache`).
            serves_extracted: config.extraction_cache.enabled,
            // Ping cadence knobs; a failed ping closes the connection.
            ping_interval_secs: std::env::var("P2P_PING_INTERVAL_SECS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(elohim_storage::p2p::DEFAULT_PING_INTERVAL_SECS),
            autonat_server: !std::env::var("P2P_AUTONAT_SERVER").is_ok_and(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "0" | "false" | "off" | "no"
                )
            }),
            ping_timeout_secs: std::env::var("P2P_PING_TIMEOUT_SECS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(elohim_storage::p2p::DEFAULT_PING_TIMEOUT_SECS),
            connection_limits: elohim_storage::p2p::ConnectionCeilings::from_raw(
                args.p2p_max_pending_incoming,
                args.p2p_max_pending_outgoing,
                args.p2p_max_established_incoming,
                args.p2p_max_established_outgoing,
                args.p2p_max_established,
                args.p2p_max_established_per_peer,
            ),
            ..Default::default()
        };
        // `P2PNode::new` moves the config; keep the validated ceilings for the startup log.
        let connection_ceilings = p2p_config.connection_limits.validated().0;

        // Create P2P node with blob store access
        let mut p2p_node = P2PNode::new(identity, p2p_config, blob_store.clone()).await?;
        p2p_node = p2p_node.with_shard_service(shared_shard_service.clone());

        // Adopt-before-author, responder half: this node must be able to serve a
        // peer the serialized head Record behind its declared head, so the peer
        // can declare a head its own conductor cannot retrieve. `lamad_client()`
        // is interior-mutable, so a bridge that connects LATE is picked up here
        // without re-plumbing.
        if let Some(registry) = hc_registry_for_http.as_ref() {
            p2p_node = p2p_node.with_hc_registry(registry.clone());
        }

        // Wire DB pool for EPR Head resolution (if content DB is available).
        // Reuses the shared process-wide pool.
        if args.enable_content_db {
            if let Some(pool) = db_pool.clone() {
                p2p_node = p2p_node.with_db_pool(pool.clone());
                // Wire policy enforcement for content filtering on P2P path
                let policy_cache = elohim_storage::db::policy_cache::PolicyCache::new(pool);
                let enforcement = Arc::new(
                    elohim_storage::db::policy_cache::PolicyEnforcement::new(policy_cache),
                );
                p2p_node = p2p_node.with_policy_enforcement(enforcement);
                info!("  P2P EPR resolution: DB pool + policy enforcement wired");
            }
        }
        if let Some(identity_map) = shard_identity_map.as_ref() {
            p2p_node = p2p_node.with_identity_map(identity_map.clone());
        }

        // Wire the content graph engine so the libp2p EPR read path enforces the
        // prerequisite-mastery gate (via PREREQUISITE edges) identically to the
        // iroh + HTTP paths. Shares the one process-wide engine Arc.
        #[cfg(feature = "graph-native")]
        {
            p2p_node = p2p_node.with_graph_engine(graph_engine_arc.clone());
        }

        // T7: wire the process-lifetime verification-memo store so the
        // libp2p-side per-request `EprService` snapshot (`P2PNode::epr_service`)
        // shares the same store instance as the HTTP and iroh paths.
        p2p_node = p2p_node.with_memo_store(Some(verification_memo_store.clone()));

        // Surface the P1 projection-reconcile status on /p2p/status. The sweep
        // itself runs in a task spawned after this block (it needs the lamad
        // HcClient author seam); the node only publishes the shared snapshot.
        p2p_node = p2p_node.with_projection_reconcile_state(projection_reconcile_state.clone());

        // Surface the provide-loop / re-anchor-backfill status on /p2p/status
        // (Workstream D). The holder was written earlier (self_cid derive + loop
        // spawn) and is written by the re-anchor backfill; the node only
        // publishes the shared snapshot.
        p2p_node = p2p_node.with_provide_loop_state(provide_loop_state.clone());

        // EVENT-DRIVEN HEAD-ADOPTION TRIGGER.
        //
        // Deliberately spawned HERE, not inside the projection-reconcile arm
        // below: the measured defect is that adoption was sweep-bound, so the
        // cure must not inherit the sweep's lifecycle, its single-flight flag,
        // or its `PROJECTION_RECONCILE_SECS=0` disable switch. It needs only a
        // conductor (resolved lazily — `lamad_client()` is interior-mutable, so
        // a late bridge is picked up without re-plumbing), the SQL pool, and
        // this node's `SyncManager`.
        //
        // Requires both a pool and a conductor registry; without either there is
        // nothing to adopt into and the node keeps its pre-trigger behaviour.
        if let (Some(pool), Some(registry)) = (db_pool.clone(), hc_registry_for_http.clone()) {
            use elohim_storage::services::head_adoption_trigger as hat;
            let (gate, rx) = hat::TriggerGate::new(hat::DEFAULT_TRIGGER_COOLDOWN);
            p2p_node = p2p_node.with_head_adoption_trigger(gate.clone());
            #[cfg(feature = "p2p-iroh")]
            {
                head_adoption_gate = Some(gate.clone());
            }
            let trigger_sync = p2p_node.sync_manager().clone();
            let trigger_shutdown = shutdown_tx.subscribe();
            tokio::spawn(hat::run_head_adoption_trigger_worker(
                rx,
                gate,
                registry,
                pool,
                trigger_sync,
                trigger_courier_slot.clone(),
                trigger_shutdown,
            ));
        } else {
            info!(
                "head-adoption trigger: not wired (needs the content DB pool and a conductor \
                 registry) — head adoption stays sweep-bound"
            );
        }

        info!("P2P networking enabled");
        info!("  Peer ID: {}", p2p_node.peer_id());
        info!("  Relay mode: {}", relay_mode);
        info!("  Connection limits: {:?}", connection_ceilings);
        info!(
            "  mDNS discovery: {}",
            if enable_mdns { "enabled" } else { "disabled" }
        );
        info!(
            "  Bootstrap nodes: {}",
            if bootstrap_nodes.is_empty() {
                "none".to_string()
            } else {
                bootstrap_nodes.len().to_string()
            }
        );
        if !args.announce_addrs.is_empty() {
            info!("  Announce addresses: {}", args.announce_addrs.join(", "));
        }
        info!("  Protocols: /elohim/shard/1.0.0, /elohim/storage-sync/1.0.0, /elohim/epr/1.0.0, /elohim/id/1.0.0");

        // Step-zero substrate gossip — wire conductor agent_info propagation
        // across the libp2p mesh so each pod's conductor peer cache survives
        // the Phase 1 doorway-A / doorway-B signal partition. Behind
        // ENABLE_CONDUCTOR_AGENT_INFO_GOSSIP so initial rollout can enable
        // matthew + adam first, verify metrics, then expand cluster-wide.
        //
        // Both publisher and subscriber are spawned here (after p2p_node is
        // constructed so the publisher has a command_sender to the swarm).
        // JoinHandles are intentionally let-bound to keep the tasks alive
        // until shutdown_tx fires; tokio tasks survive handle drop, the
        // bindings just keep the handles in scope for the lifetime of main().
        let enable_agent_info_gossip = std::env::var("ENABLE_CONDUCTOR_AGENT_INFO_GOSSIP")
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);
        if enable_agent_info_gossip {
            if let Some(admin_ws_arc) = agent_info_admin_ws.clone() {
                use elohim_storage::p2p::conductor_agent_info_gossip::{
                    spawn_agent_info_publisher, spawn_agent_info_subscriber_worker,
                    ConductorAgentInfo, SubscriberConfig,
                };
                let cfg = SubscriberConfig::from_env();
                let (ai_tx, ai_rx) =
                    tokio::sync::mpsc::channel::<ConductorAgentInfo>(cfg.queue_capacity);
                p2p_node.set_agent_info_inbound_tx(ai_tx);
                let _subscriber_task = spawn_agent_info_subscriber_worker(
                    admin_ws_arc.clone(),
                    ai_rx,
                    cfg,
                    shutdown_tx.subscribe(),
                );
                let _publisher_task = spawn_agent_info_publisher(
                    admin_ws_arc,
                    p2p_node.handle().command_sender(),
                    std::time::Duration::from_secs(60),
                    shutdown_tx.subscribe(),
                );
                info!(
                    target: "elohim_storage::agent_info",
                    "step-zero substrate agent_info gossip ENABLED (feature flag on)"
                );
            } else {
                warn!(
                    target: "elohim_storage::agent_info",
                    "ENABLE_CONDUCTOR_AGENT_INFO_GOSSIP=true but no embedded conductor — skipping"
                );
            }
        } else {
            info!(
                target: "elohim_storage::agent_info",
                "step-zero substrate agent_info gossip disabled (feature flag off)"
            );
        }

        // C2-S2: mint this node's OWN cross-signed AgentPeerBinding.
        //
        // Runs here because both preconditions are now met: the swarm identity is
        // loaded (transport half signs locally) and the conductor registry is
        // connected (agent half is signed by imagodei's `sign_for_agent`). The
        // task is idempotent — it no-ops when the projection already holds a
        // current cross-signed row — and every failure path emits NOTHING, so a
        // node that cannot mint keeps its honest self-asserted binding rather
        // than publishing something unverifiable.
        //
        // `ELOHIM_BINDING_MINT=off` is the fleet kill switch; the env is read
        // exactly ONCE, here, and threaded as a bool.
        //
        // The imagodei bridge may not be connected yet: on a cold fleet storage
        // boots before its conductor has installed the app (alpha, 2026-11-08 —
        // matthew's and adam's storage never minted, because this read a
        // boot-time `None` once and gave up). With a registry the mint WAITS
        // for the supervised handle instead; "no conductor bridge" is reserved
        // for a node with no registry at all.
        {
            let mint_enabled = elohim_storage::p2p::binding_mint::mint_enabled_from_env();
            let mint_registry = hc_registry_for_http.clone();
            match (mint_enabled, mint_registry, db_pool.clone()) {
                (true, Some(registry), Some(pool)) => {
                    // The zome accepts only these four archetypes; anything else
                    // is a hard Guest error, so normalise rather than fail.
                    let archetype = match config.device_archetype.as_deref() {
                        Some(a @ ("node" | "desktop" | "mobile" | "steward")) => a.to_string(),
                        _ => "node".to_string(),
                    };
                    let schedule = move |hc| {
                        info!(
                            agent_cid = %mint_agent_cid,
                            device_archetype = %archetype,
                            "binding mint: scheduling own cross-signed AgentPeerBinding"
                        );
                        elohim_storage::p2p::binding_mint::spawn_binding_mint_task(
                            hc,
                            pool,
                            mint_agent_cid,
                            mint_transport_keypair,
                            archetype,
                            binding_subscription_ready_rx,
                        );
                    };
                    match registry.imagodei_client() {
                        Some(hc) => schedule(hc),
                        None => {
                            info!(
                                "binding mint: imagodei conductor bridge not connected yet — \
                                 waiting for it; the binding stays self-asserted until it lands"
                            );
                            let mint_shutdown = shutdown_tx.subscribe();
                            tokio::spawn(async move {
                                // `None` only on shutdown.
                                if let Some(hc) =
                                    registry.supervised_client("imagodei", mint_shutdown).await
                                {
                                    info!("binding mint: imagodei conductor bridge acquired");
                                    schedule(hc);
                                }
                            });
                        }
                    }
                }
                (false, _, _) => info!(
                    "binding mint: disabled by {}",
                    elohim_storage::p2p::binding_mint::MINT_ENABLED_ENV
                ),
                (true, None, _) => info!(
                    "binding mint: no imagodei conductor bridge — binding stays self-asserted"
                ),
                (true, _, None) => {
                    info!("binding mint: no DB pool — cannot check idempotency, skipping")
                }
            }
        }

        Some(p2p_node)
    } else if args.enable_p2p
        && config.transport_backend == elohim_storage::config::TransportBackend::Iroh
    {
        info!("P2P transport_backend=iroh — libp2p path skipped (iroh init below)");
        None
    } else {
        info!("P2P networking disabled (use --enable-p2p or ENABLE_P2P=true)");
        None
    };

    #[cfg(not(feature = "p2p"))]
    let p2p_node: Option<()> = None;

    // Initialize extraction cache if enabled. Built before the iroh
    // branch so the iroh-mode `EprServiceBackend` can register it for
    // QueryDelivery cache-tier reporting; the libp2p path picks it up
    // post-hoc via `P2PNode::set_extraction_cache` lower down.
    let extraction_cache = if config.extraction_cache.enabled {
        let cache_dir = config.extraction_cache_dir();
        // The cache's index lives in memory, so nothing on disk from an earlier
        // run can be served or counted against the budget: the first request
        // for an app extracts it again. Clearing here is what keeps those
        // unreachable files from accumulating across restarts.
        // Only a cache inside this peer's own storage directory is cleared; an
        // operator-set path elsewhere is left as it is.
        if !cache_dir.starts_with(&config.storage_dir) {
            info!(
                cache_dir = %cache_dir.display(),
                "extraction cache is outside the storage directory; not cleared at boot"
            );
        } else if let Err(e) = tokio::fs::remove_dir_all(&cache_dir).await {
            if e.kind() != std::io::ErrorKind::NotFound {
                warn!(
                    cache_dir = %cache_dir.display(),
                    error = %e,
                    "could not clear the extraction cache left by an earlier run"
                );
            }
        }
        tokio::fs::create_dir_all(&cache_dir).await?;

        match elohim_cache_core::extraction::DiskBackend::new(cache_dir.clone()).await {
            Ok(backend) => {
                let mut cache_config = config.extraction_cache.clone();
                cache_config.cache_dir = cache_dir;
                let cache = Arc::new(elohim_cache_core::extraction::ExtractionCache::new(
                    Box::new(backend),
                    cache_config,
                ));
                info!(
                    budget_mb = config.extraction_cache.budget_bytes / (1024 * 1024),
                    ttl_secs = config.extraction_cache.ttl_secs,
                    "Extraction cache enabled"
                );
                Some(cache)
            }
            Err(e) => {
                warn!(
                    "Failed to create extraction cache backend: {} (continuing without cache)",
                    e
                );
                None
            }
        }
    } else {
        info!("Extraction cache disabled");
        None
    };

    // Phase 11 iroh parallel-stack init — production backends wired in.
    // Per plan genesis/docs/superpowers/plans/2026-05-07-iroh-parallel-stack.md
    // and spec genesis/docs/content/elohim-protocol/architecture/2026-05-08-iroh-libp2p-complementarity.md:
    // each plane's backend dispatches into the same daemon services as the
    // libp2p side. Modes are mutually exclusive at runtime, so the iroh
    // branch constructs its own SyncManager pointing at the same on-disk
    // sled DB the libp2p path would use; only one branch ever opens it.
    #[cfg(feature = "p2p-iroh")]
    #[allow(
        clippy::type_complexity,
        reason = "one-shot boot destructure of the iroh branch's four handles; a named type adds nothing"
    )]
    let (_iroh_node, iroh_blob_store_for_http, iroh_sync_manager, iroh_sync_backend): (
        Option<elohim_storage::p2p_iroh::IrohNode>,
        Option<Arc<elohim_storage::p2p_iroh::IrohBlobStore>>,
        Option<Arc<elohim_storage::sync::SyncManager>>,
        // The CONCRETE sync backend, kept alongside the `dyn` handler copy so
        // the announce arm can be given its pull-back wiring (endpoint + peer
        // book) once those exist — see `set_pull_back` below.
        Option<Arc<elohim_storage::p2p_iroh::SyncManagerBackend>>,
    ) = if args.enable_p2p
        && config.transport_backend != elohim_storage::config::TransportBackend::Libp2p
    {
        use elohim_storage::epr_atom_service::EprAtomService;
        use elohim_storage::epr_service::EprService;
        use elohim_storage::identity_handshake_service::IdentityHandshakeService;
        use elohim_storage::p2p::dedup::DedupLru;
        use elohim_storage::p2p::trust_cache::PeerTrustCache;
        use elohim_storage::p2p_iroh::{
            AlpnRegistration, EprAtomServiceBackend, EprServiceBackend,
            IdentityHandshakeServiceBackend, IrohConfig, IrohEprAtomProtocol, IrohEprProtocol,
            IrohIdentityHandshakeProtocol, IrohNode, IrohShardProtocol, IrohSyncProtocol,
            IrohTrustProtocol, IrohViewFederationProtocol, ShardServiceBackend, SyncManagerBackend,
            TrustServiceBackend, ViewFedServiceBackend, EPR_ALPN, EPR_ATOM_ALPN,
            IDENTITY_HANDSHAKE_ALPN, SHARD_ALPN, SYNC_ALPN, TRUST_ALPN, VIEW_FED_ALPN,
        };
        use elohim_storage::sync::{DocStore, StreamTracker, SyncManager};
        use elohim_storage::trust_service::TrustService;
        use elohim_storage::view_fed_service::{libp2p_keypair_from_ed25519_bytes, ViewFedService};

        let iroh_cfg = IrohConfig::from_storage_dir_and_env(&config.storage_dir);

        // Sync backend — Automerge doc state is ONE truth (decision 1).
        //
        // `sync.sled` takes an exclusive sled lock, so it may be opened exactly
        // once per process. In `Dual` mode the libp2p `P2PNode` (built above)
        // already opened it inside `P2PNode::new`; the iroh sync path REUSES
        // that node's `SyncManager` Arc rather than opening a second lock (which
        // would fail). In pure `Iroh` mode no libp2p node exists, so the iroh
        // path opens its own DocStore.
        #[cfg(feature = "p2p")]
        let shared_sync_manager: Option<Arc<SyncManager>> =
            p2p_node.as_ref().map(|n| n.sync_manager().clone());
        #[cfg(not(feature = "p2p"))]
        let shared_sync_manager: Option<Arc<SyncManager>> = None;

        let sync_manager = match shared_sync_manager {
            Some(sm) => {
                info!(
                    "iroh: Dual mode — reusing libp2p node's SyncManager (single sync.sled owner)"
                );
                sm
            }
            None => {
                let sync_sled_path = config.storage_dir.join("sync.sled");
                let opened = elohim_storage::sync::sled_reclaim::open_sync_sled_async(
                    sync_sled_path.clone(),
                    elohim_storage::sync::sled_reclaim::SYNC_SLED_CACHE_BYTES,
                    elohim_storage::sync::sled_reclaim::ReclaimPolicy::from_env(),
                )
                .await;
                let doc_store = match opened.and_then(DocStore::from_db) {
                    Ok(store) => Arc::new(store),
                    Err(e) => {
                        error!(error = %e, path = %sync_sled_path.display(), "iroh: failed to open sync DocStore");
                        return Err(Box::new(e));
                    }
                };
                let stream_tracker = Arc::new(StreamTracker::new());
                Arc::new(SyncManager::new(doc_store, stream_tracker))
            }
        };
        // Clone a handle for the content-projection producer (wired below at the
        // services co-scope) BEFORE the Arc is moved into the SyncBackend. This
        // is the iroh-mode equivalent of the libp2p `node.sync_manager()` handle;
        // the producer is transport-neutral and lights whichever DocStore is live.
        let sync_manager_for_projector = sync_manager.clone();
        // Two handles to ONE backend: the `dyn` copy the ALPN handler dispatches
        // into, and the concrete copy that outlives this block so the doorbell's
        // receive arm can be handed its pull-back endpoint after the node starts.
        let sync_backend_concrete = Arc::new(SyncManagerBackend::new(sync_manager));
        let sync_backend: Arc<dyn elohim_storage::p2p_iroh::SyncBackend> =
            sync_backend_concrete.clone();
        let sync_handler = IrohSyncProtocol::new(sync_backend);

        // EPR backend — transport-neutral service shared with the libp2p
        // path. Read-side only in iroh mode for now: Announce (Kademlia
        // put_record on libp2p) is stubbed pending pkarr / iroh-gossip
        // identity-binding per the complementarity spec n0 mitigation
        // roadmap. PeerTrustCache starts empty in iroh mode (trust
        // handshake is libp2p-canonical per the spec); the slow-path
        // reach-auth still runs correctly via DB lookups.
        let epr_db_pool = if args.enable_content_db {
            db_pool.clone()
        } else {
            None
        };
        let epr_policy = epr_db_pool.as_ref().map(|pool| {
            let policy_cache = elohim_storage::db::policy_cache::PolicyCache::new(pool.clone());
            Arc::new(elohim_storage::db::policy_cache::PolicyEnforcement::new(
                policy_cache,
            ))
        });
        let epr_service = EprService::new(
            epr_db_pool,
            epr_policy,
            extraction_cache.clone(),
            PeerTrustCache::new(),
        );
        // Share the one process-wide graph engine Arc so the iroh EPR read path
        // enforces the prerequisite-mastery gate identically to libp2p + HTTP.
        #[cfg(feature = "graph-native")]
        let epr_service = epr_service.with_graph_engine(graph_engine_arc.clone());
        // T7: share the SAME process-lifetime verification-memo store as the
        // libp2p and HTTP paths (this `EprService` is itself already
        // constructed once and held via `Arc` for the process lifetime —
        // unlike the per-request HTTP construction, no restructuring needed
        // here beyond wiring the store in).
        let epr_service = epr_service.with_memo_store(Some(verification_memo_store.clone()));
        let epr_service = Arc::new(epr_service);
        let epr_backend: Arc<dyn elohim_storage::p2p_iroh::EprBackend> =
            Arc::new(EprServiceBackend::new(epr_service));
        let epr_handler = IrohEprProtocol::new(epr_backend);

        // EPR-atom backend — transport-neutral service shared with the
        // libp2p path. Caller identity defaults to Anonymous in iroh
        // mode pending the cross-stack peer-map graduation; serves
        // Commons/Public atoms correctly and falls through to NotFound
        // for tighter reach tiers (leak-free, matches libp2p semantics
        // for unauthenticated callers).
        let dedup = Arc::new(DedupLru::new());
        let epr_atom_service = {
            let service = EprAtomService::new(
                if args.enable_content_db {
                    db_pool.clone()
                } else {
                    None
                },
                dedup,
            );
            // This node's OWN content-cell DNA hash (accountable-correction
            // §1/§4) — the same binding the libp2p `epr_atom_service()` makes,
            // so both stacks scope an incoming act reference identically. `None`
            // on a node with no content cell, which REFUSES rather than guesses.
            match hc_registry_for_http
                .as_ref()
                .and_then(|r| r.lamad_client())
                .map(|c| c.cell_id().dna_hash().to_string())
            {
                Some(dna) => Arc::new(service.with_origin_dna_hash(dna)),
                None => Arc::new(service),
            }
        };
        let epr_atom_backend: Arc<dyn elohim_storage::p2p_iroh::EprAtomBackend> =
            Arc::new(EprAtomServiceBackend::new(epr_atom_service));
        let epr_atom_handler = IrohEprAtomProtocol::new(epr_atom_backend);

        // Shard backend — transport-neutral service shared with the
        // libp2p path. Wraps the same BlobStore the libp2p path uses;
        // mode-exclusive at runtime so no contention. Note: this is the
        // legacy SHA-256 sharded fetch plane, NOT the iroh-blobs
        // BLAKE3-streamed plane (the latter mounts on the Router
        // automatically under iroh_blobs::ALPN). Per spec, the shard
        // ALPN exists for libp2p-fallback peers that can't use
        // iroh-blobs.
        let shard_service = shared_shard_service.clone();
        let shard_backend: Arc<dyn elohim_storage::p2p_iroh::ShardBackend> =
            Arc::new(ShardServiceBackend::new(shard_service.clone()));
        let shard_handler = IrohShardProtocol::new(shard_backend);

        // View-federation backend — transport-neutral service that
        // bundles this node's identity, keypair, and DB pool. The
        // signing keypair is derived from the iroh SecretKey's
        // ed25519 bytes and rebuilt as a libp2p::identity::Keypair so
        // the same `build_response_slice` path runs identically (the
        // service still expects a libp2p Keypair pending signer-trait
        // refactor; both wrap the same ed25519 crypto so signatures
        // are byte-identical).
        let iroh_secret =
            elohim_storage::p2p_iroh::load_or_generate_secret_key(&iroh_cfg.secret_key_path)
                .map_err(|e| {
                    error!(error = %e, path = %iroh_cfg.secret_key_path.display(),
                           "iroh: failed to load secret key for view-fed signer");
                    e
                })?;
        let mut iroh_secret_bytes = iroh_secret.to_bytes();
        let view_fed_signer =
            libp2p_keypair_from_ed25519_bytes(&mut iroh_secret_bytes).map_err(|e| {
                error!(error = %e, "iroh: failed to derive libp2p keypair from iroh secret");
                std::io::Error::other(format!("iroh keypair derivation: {e}"))
            })?;
        let iroh_node_id_str = iroh_secret.public().to_string();
        // Local agent CID in iroh mode mirrors the iroh NodeId until
        // the cross-stack peer-map graduates DHT-anchored identity
        // into a unified handle. View-fed responses are verifiable by
        // the receiver against the agent CID's public key (which is
        // the same ed25519 key in both transport modes).
        let mut view_fed_service_inner = ViewFedService::new(
            iroh_node_id_str.clone(),
            iroh_node_id_str.clone(),
            view_fed_signer,
            if args.enable_content_db {
                db_pool.clone()
            } else {
                None
            },
        );
        // Adopt-before-author, responder half on the iroh stack — parity with the
        // libp2p node's `with_hc_registry` above, so the same request gets the
        // same answer whichever transport carried it.
        if let Some(registry) = hc_registry_for_http.as_ref() {
            view_fed_service_inner = view_fed_service_inner.with_hc_registry(registry.clone());
        }
        let view_fed_service = Arc::new(view_fed_service_inner);
        let view_fed_backend: Arc<dyn elohim_storage::p2p_iroh::ViewFederationBackend> = Arc::new(
            ViewFedServiceBackend::new(view_fed_service, iroh_node_id_str.clone()),
        );
        let view_fed_handler = IrohViewFederationProtocol::new(view_fed_backend);

        // Identity-handshake backend — transport-neutral service
        // sharing the libp2p path's verify+persist sequence. Per spec
        // dual-stack permanent; integrity via DHT-anchored signed
        // wire frames (Track 1), not transport-level security.
        let identity_handshake_service =
            Arc::new(IdentityHandshakeService::new(if args.enable_content_db {
                db_pool.clone()
            } else {
                None
            }));
        let identity_handshake_backend: Arc<
            dyn elohim_storage::p2p_iroh::IdentityHandshakeBackend,
        > = Arc::new(IdentityHandshakeServiceBackend::new(
            identity_handshake_service,
            iroh_node_id_str.clone(),
        ));
        let identity_handshake_handler =
            IrohIdentityHandshakeProtocol::new(identity_handshake_backend);

        // Trust backend — transport-neutral response builder. Cache
        // insertion (libp2p-keyed peer_trust_cache) is intentionally
        // skipped in iroh mode pending Phase 12 cross-stack peer-map
        // graduation; iroh-mode reach-auth fast path falls through to
        // slow-path DB lookups (correct, just not ambient-cached).
        let trust_service = Arc::new(TrustService::new());
        let trust_backend: Arc<dyn elohim_storage::p2p_iroh::TrustBackend> =
            Arc::new(TrustServiceBackend::new(trust_service));
        let trust_handler = IrohTrustProtocol::new(trust_backend);

        let extras: Vec<AlpnRegistration> = vec![
            (SYNC_ALPN.to_vec(), Box::new(sync_handler)),
            (EPR_ALPN.to_vec(), Box::new(epr_handler)),
            (EPR_ATOM_ALPN.to_vec(), Box::new(epr_atom_handler)),
            (SHARD_ALPN.to_vec(), Box::new(shard_handler)),
            (VIEW_FED_ALPN.to_vec(), Box::new(view_fed_handler)),
            (
                IDENTITY_HANDSHAKE_ALPN.to_vec(),
                Box::new(identity_handshake_handler),
            ),
            (TRUST_ALPN.to_vec(), Box::new(trust_handler)),
        ];

        match IrohNode::start_with_protocols(iroh_cfg, extras).await {
            Ok(node) => {
                info!(
                    "Iroh parallel-stack node started (Phase 11 — sync + EPR + EPR-atom \
                     + shard + view-fed + identity-handshake + trust backends wired)"
                );
                info!("  Node ID: {}", node.node_id());
                info!(
                    "  ALPNs: iroh-blobs, iroh-gossip, /elohim/sync/2.0.0, \
                     /elohim/epr/2.0.0, /elohim/epr-atom/2.0.0, /elohim/shard/2.0.0, \
                     /elohim/view-federation/2.0.0, /elohim/identity-handshake/2.0.0, \
                     /elohim/trust/2.0.0"
                );
                // Cutover gate #2 (Plan 2): clone blob store for HTTP server wiring.
                let iroh_blob_store_for_http = Arc::new(node.store().clone());
                (
                    Some(node),
                    Some(iroh_blob_store_for_http),
                    Some(sync_manager_for_projector),
                    Some(sync_backend_concrete),
                )
            }
            Err(e) => {
                error!(error = %e, "Failed to start iroh node");
                return Err(Box::new(e));
            }
        }
    } else {
        (None, None, None, None)
    };

    #[cfg(not(feature = "p2p-iroh"))]
    let (_iroh_node, _iroh_blob_store_for_http): (Option<()>, Option<()>) = (None, None);

    // The iroh peer book — "who can I dial over iroh". Filled by verified
    // `elohim/transport/manifest` announcements (received over EITHER plane),
    // read by the gossip joiner, the iroh sync-round driver and blob/shard
    // fetch. Created whenever an iroh node exists; handed to the libp2p node
    // as the manifest sink so gossipsub-delivered manifests land in it too.
    #[cfg(feature = "p2p-iroh")]
    let mut iroh_pull_core: Option<Arc<elohim_storage::p2p_iroh::IrohPullCore>> = None;
    #[cfg(feature = "p2p-iroh")]
    let iroh_peer_book: Option<elohim_storage::p2p_iroh::IrohPeerBook> = _iroh_node
        .as_ref()
        .map(|_| elohim_storage::p2p_iroh::IrohPeerBook::new());
    #[cfg(all(feature = "p2p", feature = "p2p-iroh"))]
    if let (Some(book), Some(libp2p_n)) = (iroh_peer_book.as_ref(), p2p_node.as_mut()) {
        libp2p_n.set_transport_manifest_sink(std::sync::Arc::new(book.clone()));
    }

    // Dual-stack gossip wiring — publish fan-out + RECEIVE loop.
    //
    // Must happen after iroh node creation, before `P2PNode::run()`. This is
    // the SINGLE construction site for the iroh gossip publisher: ONE
    // `IrohGossipPublisher` background task (one subscribe-on-demand sender map)
    // is built here and shared by (a) the node's internal broadcaster via
    // `set_gossip_publisher` and (b) the services co-scope publisher below (it
    // reuses `shared_iroh_gossip_publisher`). The old second construction site
    // at the services scope is gone.
    //
    // The iroh RECEIVE loop keeps the `GossipReceiver` the publisher drops, so
    // the iroh plane actually consumes inbound inventory / identity-binding /
    // recovery-revocation gossip — dispatched through the same transport-neutral
    // handler as libp2p. In Dual mode it shares the libp2p node's `DedupLru`
    // (cross-plane dedup); in pure-iroh mode it uses a fresh cache.
    #[cfg(all(feature = "p2p", feature = "p2p-iroh"))]
    let shared_iroh_gossip_publisher: Option<
        Arc<dyn elohim_storage::services::gossip_flood::GossipPublisher>,
    > = if let Some(iroh_n) = _iroh_node.as_ref() {
        let iroh_pub: Arc<dyn elohim_storage::services::gossip_flood::GossipPublisher> = Arc::new(
            elohim_storage::p2p_iroh::IrohGossipPublisher::spawn(iroh_n.gossip().clone()),
        );

        // Dual mode: fan the node's internal broadcaster out to both stacks.
        if let Some(libp2p_n) = p2p_node.as_mut() {
            let libp2p_tx = libp2p_n.handle().command_sender();
            let libp2p_pub: Arc<dyn elohim_storage::services::gossip_flood::GossipPublisher> =
                Arc::new(elohim_storage::p2p::adapters::LibP2PGossipPublisher::new(
                    libp2p_tx,
                ));
            let dual: Arc<dyn elohim_storage::services::gossip_flood::GossipPublisher> =
                Arc::new(elohim_storage::p2p_iroh::FanoutGossipPublisher::new(
                    Some(libp2p_pub),
                    Some(iroh_pub.clone()),
                ));
            libp2p_n.set_gossip_publisher(dual);
            // Dual-stack observability: surface the co-resident iroh NodeId on
            // /p2p/status (the setter mutates the live watch value; the periodic
            // libp2p status rebuild preserves it — see P2PNode::set_iroh_node_id).
            libp2p_n.set_iroh_node_id(iroh_n.node_id().to_string());
            // Custody claims are signed with the iroh key: `peer_transport_manifest`
            // binds the iroh NodeId (from the signed transport manifest), so an iroh
            // receiver can bind the claim's holder to its signer (C1).
            match elohim_epr::proof::AgentKeypair::from_secret(
                &iroh_n.endpoint().secret_key().to_bytes(),
            ) {
                Ok(signer) => {
                    libp2p_n.set_custody_signer(Arc::new(signer), iroh_n.node_id().to_string())
                }
                Err(e) => warn!(
                    error = ?e,
                    "Dual: iroh key unusable as custody signer — claims stay libp2p-signed"
                ),
            }
            info!(
                "Dual: FanoutGossipPublisher wired into P2PNode — gossip fans out to both stacks"
            );
        }

        // Spawn the iroh gossip receive loop. Shares the libp2p node's DedupLru
        // in Dual mode (cross-plane dedup); fresh cache in pure-iroh mode.
        let (dedup, agent_info_tx) = match p2p_node.as_ref() {
            Some(n) => (n.dedup(), n.agent_info_inbound_tx()),
            None => (Arc::new(elohim_storage::p2p::dedup::DedupLru::new()), None),
        };
        let receive_pool = if args.enable_content_db {
            db_pool.clone()
        } else {
            None
        };
        let book = iroh_peer_book
            .clone()
            .expect("iroh node exists => peer book exists");
        // An operator-supplied signed introduction can seed a cold native peer.
        // It grants no application standing and does not require a web endpoint.
        if let Some(path) = std::env::var_os("ELOHIM_IROH_INTRODUCTION") {
            let bytes = tokio::fs::read(path).await?;
            elohim_storage::p2p_iroh::doorway_bootstrap::introduce(
                &book,
                &iroh_n.node_id().to_string(),
                &bytes,
            )?;
        }
        let inventory_fetch = elohim_storage::p2p_iroh::IrohInventoryFetch::new(
            p2p_node.as_ref().map(|node| node.handle().command_sender()),
        );
        elohim_storage::p2p_iroh::spawn_iroh_gossip_receive(
            elohim_storage::p2p_iroh::IrohReceiveDeps {
                gossip: iroh_n.gossip().clone(),
                endpoint: iroh_n.endpoint().clone(),
                book: book.clone(),
                db_pool: receive_pool.clone(),
                dedup,
                agent_info_tx,
                inventory_fetch,
            },
        );

        // Pure-iroh pull leg. In dual mode the libp2p node owns replication +
        // acquisition (and dispatches its iroh targets itself); with no libp2p
        // node this core is the only thing that turns a peer's inventory into
        // rows and settles `pull.caughtUp` — see p2p_iroh::pull_core.
        if p2p_node.is_none() {
            // Station 3b (M9): the SAME process-lifetime custody resolver
            // `shared_shard_service` gates serving with — never a second one.
            let iroh_pull_custody_standing: Option<
                Arc<dyn elohim_storage::services::custody_standing::CustodyStanding>,
            > = custody_standing.clone().map(|resolver| {
                resolver as Arc<dyn elohim_storage::services::custody_standing::CustodyStanding>
            });
            let core = elohim_storage::p2p_iroh::IrohPullCore::new(
                receive_pool.clone(),
                blob_store.clone(),
                config.self_cid.clone().unwrap_or_default(),
                iroh_pull_custody_standing,
            );
            core.clone().spawn(
                std::time::Duration::from_secs(60),
                std::time::Duration::from_secs(30),
            );
            iroh_pull_core = Some(core);
        }

        // Announce this node's iroh NodeAddr on the gossip fan-out. Published
        // through the DUAL publisher when libp2p is co-resident (that is the
        // leg with peers at boot — it is how the first iroh dial ever happens);
        // in pure-iroh mode it rides iroh-gossip only, which needs a seeded
        // book (pkarr/doorway discovery — not wired yet) to reach anyone.
        let announce_publisher: Arc<dyn elohim_storage::services::gossip_flood::GossipPublisher> =
            match p2p_node.as_ref() {
                Some(libp2p_n) => {
                    let libp2p_pub: Arc<
                        dyn elohim_storage::services::gossip_flood::GossipPublisher,
                    > = Arc::new(elohim_storage::p2p::adapters::LibP2PGossipPublisher::new(
                        libp2p_n.handle().command_sender(),
                    ));
                    Arc::new(elohim_storage::p2p_iroh::FanoutGossipPublisher::new(
                        Some(libp2p_pub),
                        Some(iroh_pub.clone()),
                    ))
                }
                None => iroh_pub.clone(),
            };
        // agent_cid = the DHT cell key when a conductor is attached (the
        // manifest table is keyed by it); never a transport id.
        let announce_agent_cid: Option<String> = hc_registry_for_http
            .as_ref()
            .and_then(|r| r.infrastructure_client())
            .map(|hc| hc.agent_key_uhcak());
        let announce_libp2p_peer_id = p2p_node.as_ref().map(|n| n.handle().local_peer_id());
        // Same persisted key the endpoint was built from — the signature is
        // what makes the announced NodeAddr self-certifying on the wire.
        let announce_cfg =
            elohim_storage::p2p_iroh::IrohConfig::from_storage_dir_and_env(&config.storage_dir);
        let iroh_announce_secret: [u8; 32] =
            elohim_storage::p2p_iroh::load_or_generate_secret_key(&announce_cfg.secret_key_path)
                .map_err(|e| {
                    error!(error = %e, "iroh: failed to load secret key for the announcer");
                    e
                })?
                .to_bytes();
        // The two-key transport link: on a dual node the libp2p identity key (whose
        // PeerId this node's AgentPeerBinding cross-signs) and the iroh key each sign
        // the pair, so receivers can resolve this node's iroh-signed claims to its
        // agent (`p2p::transport_authority`). Signed once; both keys live for the
        // process. A pure-iroh node has no libp2p identity and carries none.
        let announce_transport_link = if p2p_node.is_some() {
            let link = elohim_storage::identity::NodeIdentity::load(
                &config.storage_dir.join("identity.key"),
                String::new(),
            )
            .ok()
            .and_then(|identity| identity.keypair().clone().try_into_ed25519().ok())
            .and_then(|ed| elohim_epr::proof::AgentKeypair::from_secret(ed.secret().as_ref()).ok())
            .zip(elohim_epr::proof::AgentKeypair::from_secret(&iroh_announce_secret).ok())
            .and_then(|(libp2p_key, iroh_key)| {
                elohim_storage::p2p::transport_link::TransportLink::sign(
                    &libp2p_key,
                    &iroh_key,
                    chrono::Utc::now().timestamp_millis(),
                )
            });
            if link.is_none() {
                warn!("iroh: no transport link signed — this node's iroh-signed claims bind to no agent");
            }
            link
        } else {
            None
        };
        // One resolution, two consumers (the announcer's POST leg and the
        // bootstrap joiner's GET leg) — they must agree on the same doorway.
        let doorway_base_url = elohim_storage::p2p_iroh::doorway_base_url();
        elohim_storage::p2p_iroh::spawn_transport_manifest_announcer(
            elohim_storage::p2p_iroh::AnnouncerInputs {
                endpoint: iroh_n.endpoint().clone(),
                secret: iroh_announce_secret,
                agent_cid: announce_agent_cid,
                libp2p_peer_id: announce_libp2p_peer_id,
                planes: [
                    elohim_storage::p2p_iroh::peer_map::Plane::Blob,
                    elohim_storage::p2p_iroh::peer_map::Plane::Gossip,
                    elohim_storage::p2p_iroh::peer_map::Plane::Sync,
                    elohim_storage::p2p_iroh::peer_map::Plane::Epr,
                    elohim_storage::p2p_iroh::peer_map::Plane::EprAtom,
                    elohim_storage::p2p_iroh::peer_map::Plane::Shard,
                    elohim_storage::p2p_iroh::peer_map::Plane::ViewFed,
                    elohim_storage::p2p_iroh::peer_map::Plane::IdentityHandshake,
                    elohim_storage::p2p_iroh::peer_map::Plane::Trust,
                ]
                .iter()
                .map(|p| p.as_str().to_string())
                .collect(),
                publisher: announce_publisher,
                doorway_url: doorway_base_url.clone(),
                transport_link: announce_transport_link,
            },
            elohim_storage::p2p_iroh::announcer::announce_interval(),
        );

        // T0' — pure-iroh bootstrap. Gossip cannot seed a book it needs a
        // seeded book to reach; the doorway's bounded manifest board breaks
        // that circle. Signatures are verified CLIENT-side (see
        // `p2p_iroh::doorway_bootstrap`), so the book's "entries only from a
        // manifest that signed for its own NodeId" invariant survives the web2
        // concession — a lying doorway costs availability, never redirection.
        //
        // Spawned whenever a doorway is configured, with no mode flag: ONE
        // boot seed while the book is empty (this is what releases the pull
        // leg's first drain — `acquisition::first_drain` — before the 30 s
        // manifest round can), then the joiner acts only while the book is
        // EMPTY, so a dual-mode node pays exactly one GET per boot and a
        // pure-iroh node — or one a partition emptied — re-bootstraps on its
        // own. Inert entirely when no doorway URL resolves.
        match doorway_base_url.clone() {
            Some(base_url) => {
                elohim_storage::p2p_iroh::spawn_doorway_bootstrap(
                    elohim_storage::p2p_iroh::DoorwayBootstrapInputs {
                        base_url,
                        book: book.clone(),
                        self_node_id: iroh_n.node_id().to_string(),
                    },
                    // Grace: gossip gets first refusal on filling the book.
                    elohim_storage::p2p_iroh::announcer::announce_interval(),
                    elohim_storage::p2p_iroh::announcer::announce_interval(),
                );
            }
            None => info!(
                "iroh: no doorway URL (set ELOHIM_DOORWAY_URL or DOORWAY_CAPABILITY_URL) — \
                 pure-iroh bootstrap inert, the book fills from gossip only"
            ),
        }
        // The iroh sync-round driver — the initiator the plane never had
        // (`main.rs` used to say so in a comment). Same cadence as the libp2p
        // round; walks the book, so it does nothing until a manifest lands.
        // The iroh plane offers content applies to the head-adoption trigger as
        // the libp2p plane does. Dual reuses the libp2p node's gate (one worker,
        // one DocStore); pure Iroh builds it here, where its SyncManager first
        // exists. Without it an iroh-only peer's head stayed sweep-bound.
        let iroh_head_adoption = head_adoption_gate.clone().or_else(|| {
            let (Some(pool), Some(registry), Some(sync)) = (
                db_pool.clone(),
                hc_registry_for_http.clone(),
                iroh_sync_manager.clone(),
            ) else {
                info!(
                    "head-adoption trigger: not wired on the iroh plane (needs the content DB \
                     pool, a conductor registry and a sync manager)"
                );
                return None;
            };
            use elohim_storage::services::head_adoption_trigger as hat;
            let (gate, rx) = hat::TriggerGate::new(hat::DEFAULT_TRIGGER_COOLDOWN);
            tokio::spawn(hat::run_head_adoption_trigger_worker(
                rx,
                gate.clone(),
                registry,
                pool,
                sync,
                trigger_courier_slot.clone(),
                shutdown_tx.subscribe(),
            ));
            info!("head-adoption trigger: pure iroh — the iroh sync plane raises it");
            Some(gate)
        });
        if let (Some(backend), Some(gate)) =
            (iroh_sync_backend.as_ref(), iroh_head_adoption.clone())
        {
            backend.set_head_adoption_trigger(gate);
        }
        // A row the pure-iroh pull leg stores is offered to the same gate.
        if let (Some(core), Some(gate)) = (iroh_pull_core.as_ref(), iroh_head_adoption.clone()) {
            core.set_head_adoption_trigger(gate);
        }
        if let Some(sync_mgr) = iroh_sync_manager.as_ref() {
            elohim_storage::p2p_iroh::spawn_iroh_sync_driver(
                iroh_n.endpoint().clone(),
                book.clone(),
                sync_mgr.clone(),
                receive_pool.clone(),
                iroh_head_adoption,
                elohim_storage::p2p::sync_round::round_interval(Some(config.sync_interval_secs)),
            );
        } else {
            warn!("iroh: no sync manager — iroh sync-round driver NOT started");
        }

        // The doorbell's RECEIVE arm needs a way to ring back. An announce that
        // carries no usable bytes (oversized, or a change whose dependencies we
        // lack — Automerge QUEUES those and `apply_changes` still returns Ok)
        // is answered by pulling that one doc FROM the announcer; without the
        // endpoint + book the arm degrades to a bare ack and the change waits
        // for the next round. Set once, here, because this is the first point
        // where the backend, the endpoint and the book all exist.
        if let Some(backend) = iroh_sync_backend.as_ref() {
            if backend.set_pull_back(
                iroh_n.endpoint().clone(),
                book.clone(),
                receive_pool.clone(),
            ) {
                info!("iroh: announce pull-back wired — a doorbell with missing deps now pulls");
            } else {
                warn!("iroh: announce pull-back already set — ignoring the second wiring");
            }
        }

        info!(
            peers_known = book.len(),
            "iroh: transport-manifest announcer + gossip joiner + sync-round driver wired (the plane can now learn peers and sync)"
        );

        Some(iroh_pub)
    } else {
        None
    };

    // Start HTTP server for shard API
    let http_addr: SocketAddr = format!("0.0.0.0:{}", config.http_port).parse()?;

    // Load operator-configured elohim capability once at startup (Category C — operational).
    // None = no ELOHIM_CAPABILITY_CONFIG_FILE set, or file unreadable/invalid.
    // Warnings are emitted by load_elohim_capability_from_env() so operators see diagnostics.
    let elohim_capability = elohim_storage::load_elohim_capability_from_env();
    if elohim_capability.is_some() {
        info!("Elohim capability profile loaded from ELOHIM_CAPABILITY_CONFIG_FILE");
    } else {
        info!("No elohim capability profile — node operates as storage/relay only (set ELOHIM_CAPABILITY_CONFIG_FILE to enable)");
    }

    let render_capability = elohim_storage::load_render_capability_from_url().await;
    if render_capability.is_some() {
        tracing::info!("render_capability loaded from DOORWAY_CAPABILITY_URL");
    } else if std::env::var("DOORWAY_CAPABILITY_URL").is_ok() {
        tracing::warn!("DOORWAY_CAPABILITY_URL set but capability could not be loaded — peer-status will show null");
    }

    // Tier-2 extensions are not yet populated by any source; leave None for now.
    // (Future: registered capability owners populate this map at startup.)
    let extensions: Option<elohim_storage::CapabilityExtensions> = None;

    // EPR Phase 2B Task C.6 — compose the 4-layer write-through state.
    //
    // Layer 1 (manifest defaults) — loaded from pillar manifest files on disk.
    // ELOHIM_PILLAR_MANIFEST_DIR overrides the crate-relative default path.
    // Failure degrades gracefully to an empty layer (same as before Phase 4 T12).
    //
    // Layer 2 (policy.toml) — read from PolicyConfig::write_through if present.
    //
    // Layer 3 (env vars) — `ELOHIM_WRITE_THROUGH_<PILLAR>=on|off|true|false|1|0`.
    //
    // Layer 4 (admin override) — mutated live via `POST /admin/write-through`.
    let write_through_state = {
        let manifest_dir = elohim_storage::services::manifest_registry::pillar_manifest_dir();
        let manifest_layer =
            elohim_storage::services::manifest_registry::load_pillar_manifest_layer1(&manifest_dir)
                .unwrap_or_else(|e| {
                    tracing::warn!(
                        target = "phase4::manifest_layer1",
                        error = %e,
                        "failed to load pillar manifest layer-1; layer stays empty"
                    );
                    std::collections::HashMap::new()
                });
        let mut state =
            elohim_storage::write_through::WriteThroughState::from_manifest(manifest_layer);
        // Layer 2 — policy.toml. Try to load; failures are warned, not fatal.
        if let Ok(policy_cfg) = elohim_storage::policy::PolicyConfig::load(&config.peer_policy_path)
        {
            if let Some(policy_override) =
                elohim_storage::policy::write_through_override_from_policy(
                    &policy_cfg.write_through,
                )
            {
                info!(
                    pillars = policy_override.pillars.len(),
                    "write-through layer 2 (policy.toml) applied"
                );
                state = state.with_policy_override(policy_override);
            }
        }
        // Layer 3 — env vars.
        let env_override = elohim_storage::write_through::WriteThroughOverride::from_env();
        if !env_override.is_empty() {
            info!(
                pillars = env_override.pillars.len(),
                "write-through layer 3 (env) applied"
            );
            state = state.with_env_override(env_override);
        }
        Arc::new(state)
    };

    // Operator-runtime-surface slice 1: capacity-1 kick channel from the
    // commitment-gated `POST /api/v1/operator/reconcile` verb into the
    // projection-reconcile loop. Capacity 1 = an authorized flood coalesces
    // into at most one queued extra sweep. The receiver is consumed by the
    // reconcile loop below; in the arms where that loop never spawns the
    // receiver drops and the verb honestly answers 503 (kick channel closed).
    let (reconcile_kick_tx, reconcile_kick_rx) = tokio::sync::mpsc::channel::<()>(1);

    let mut http_server = HttpServer::new(blob_store.clone(), http_addr)
        .with_progress_hub(Arc::clone(&progress_hub))
        .with_elohim_capability(elohim_capability)
        .with_render_capability(render_capability)
        .with_extensions(extensions)
        .with_write_through_state(write_through_state.clone())
        .with_reconcile_kick(reconcile_kick_tx)
        // T17: race-fetch parameters (timeout, parallelism, self-CID).
        .with_fetch_config(&config);
    // Content chrome (chrome-trust-edge): OFF unless ELOHIM_CONTENT_CHROME is
    // switched on. Off, /manifest and the epr routes answer as before.
    let content_chrome = elohim_storage::services::content_chrome_facing::content_chrome_enabled();
    if content_chrome {
        info!("content chrome ON (ELOHIM_CONTENT_CHROME): /api/v1/epr/{{id}}/chrome and /signals");
    }
    http_server = http_server.with_content_chrome(content_chrome);

    // Wire the content graph engine so the HTTP prerequisite-mastery gate
    // enforces via PREREQUISITE edges — the SAME shared gate the P2P paths use.
    // Dedicated wiring (not via fan_out_ctx) so the gate enforces even in
    // direct/Tauri single-user mode where no P2P swarm exists.
    #[cfg(feature = "graph-native")]
    {
        http_server = http_server.with_graph_engine(graph_engine_arc.clone());
    }

    // T7 (head-plane trust-gradient program): wire the SAME process-lifetime
    // verification-memo store the P2P/iroh paths use, so the per-request
    // `EprService` constructed at the HTTP reach-authorization gate
    // (`http.rs`'s `resolve` handler) is backed by a store with correct
    // (process, not per-request) lifetime.
    http_server = http_server.with_memo_store(verification_memo_store.clone());

    // Transport-identity seam — lets `/p2p/status` report the active transport's
    // peerId (iroh mode) instead of 503, so the resilience join works on iroh.
    // No effect on libp2p, where `p2p_handle.status()` stays authoritative.
    if let Some(ref transport) = node_transport {
        http_server = http_server.with_node_transport(transport.clone());
    }
    #[cfg(feature = "p2p-iroh")]
    if let Some(core) = iroh_pull_core.clone() {
        http_server = http_server.with_iroh_pull(core);
    }

    if args.embedded_conductor {
        http_server = http_server.with_embedded_conductor();
    }
    // Wire the conductor manager so POST /admin/arc-policy/actuate can rewrite
    // the conductor-config + restart it (authority-arc actuation, spec §5).
    if let Some(ref cm) = conductor_manager {
        http_server = http_server.with_conductor_manager(Arc::clone(cm));
    }
    // Wire the conductor admin websocket so GET /db/p2p/conductor-diagnostics
    // can read the peer store + transport/fetch state (dht-unity T3 — the
    // seam-visibility handle for cross-conductor fetch failures).
    if let Some(ref admin_ws) = agent_info_admin_ws {
        http_server = http_server.with_admin_websocket(Arc::clone(admin_ws));
    }
    // Wire the installed app id so POST /admin/coordinators/sync (rung 1 of the
    // upgrade-velocity debt snowball — the coordinator hot-swap vehicle) can
    // default its target app without the caller naming it.
    http_server = http_server.with_happ_app_id(args.app_id.clone());
    // Task 8 (Holochain Evolution Epic MVP): the SAME per-role lineage
    // resolver built above (line ~1382) so `GET /version` can render a
    // role's dual-cell state. The passport only ever snapshots this Arc —
    // it never holds it live.
    http_server = http_server.with_lineage_roles(Arc::clone(&lineage_roles));
    // Station 6 (Task 12): the trailing bridge sweep. CONSTRUCTED here, where
    // `http_server` is still owned, so `/version` can snapshot it and
    // `POST /admin/lineage/reset` can clear it; the ticker itself is SPAWNED
    // further down, after the apply vehicles are registered — see the "Station
    // 6" block below for why it is spawned there and outside them.
    let lineage_bridge = hc_registry_for_http.as_ref().map(|registry| {
        Arc::new(
            elohim_storage::services::lineage_bridge::LineageBridge::new(
                Arc::clone(&lineage_roles),
                Arc::clone(registry),
            ),
        )
    });
    if let Some(ref bridge) = lineage_bridge {
        // The SAME Arc the ticker will hold, so `/version` reads the live sweep
        // and the reset route clears the one being written.
        http_server = http_server.with_lineage_bridge(Arc::clone(bridge));
    }
    // Task 32: the per-space partition probe. CONSTRUCTED here for the same
    // reason as the bridge above — `http_server` is still owned, so `/version`
    // can snapshot the SAME Arc the ticker writes; the ticker is SPAWNED beside
    // the bridge's, further down. Resolved the way every other admin-plane leg
    // resolves its connection: the embedded conductor's handle, else any live
    // external-conductor bridge (the local mesh's only route).
    let partition_probe = agent_info_admin_ws
        .as_deref()
        .cloned()
        .or_else(|| {
            hc_registry_for_http
                .as_ref()
                .and_then(|r| r.any_admin_websocket())
        })
        .map(|admin| {
            Arc::new(elohim_storage::lineage_partition::LineagePartitionProbe::new(admin))
        });
    if let Some(ref probe) = partition_probe {
        http_server = http_server.with_lineage_partition(Arc::clone(probe));
    }

    // Cutover gate #2 (Plan 2 Task 3): wire iroh blob store into HTTP server.
    // When the iroh node started successfully, thread its blob store so that
    // GET /blob/{hash} can serve BLAKE3-addressed blobs from iroh for
    // iroh-capable callers. Absent store → every request degrades to legacy SHA256 path.
    #[cfg(feature = "p2p-iroh")]
    if let Some(iroh_blobs) = iroh_blob_store_for_http.clone() {
        http_server = http_server.with_iroh_blob_store(iroh_blobs);
        info!(
            "Iroh blob store wired into HTTP server (cutover gate #2 — iroh-first for BLAKE3-capable callers)"
        );
    }

    if let Some(ref cache) = extraction_cache {
        http_server = http_server.with_extraction_cache(Arc::clone(cache));
    }

    // Wire extraction cache into P2P node for delivery capability queries
    #[cfg(feature = "p2p")]
    if let (Some(ref mut node), Some(ref cache)) = (&mut p2p_node, &extraction_cache) {
        node.set_extraction_cache(Arc::clone(cache));
        info!("  P2P delivery capability: extraction cache wired");
    }

    info!("HTTP API available at http://{}", http_addr);
    info!("Endpoints:");
    info!("  GET  /health           - Health check");
    info!("  PUT  /shard/{{hash}}     - Store a shard");
    info!("  GET  /shard/{{hash}}     - Retrieve a shard");
    info!("  HEAD /shard/{{hash}}     - Check if shard exists");
    info!("  PUT  /blob/{{hash}}      - Store blob (auto-sharding)");
    info!("  GET  /blob/{{hash}}      - Reassemble blob from shards");
    info!("  GET  /manifest/{{hash}}  - Get shard manifest");

    // Initialize Import API if enabled
    let import_api: Option<Arc<RwLock<ImportApi>>> = if args.enable_import_api {
        info!("Import API enabled");
        info!("  POST /import/queue           - Queue import batch");
        info!("  GET  /import/status/{{batch}} - Get import status");
        info!("  WS   /import/progress        - WebSocket progress stream");
        info!("  Conductor app URL: {}", args.app_url);
        info!(
            "  Chunk size: {} items (min: {})",
            args.import_chunk_size, args.import_min_chunk_size
        );
        info!("  Chunk delay: {}ms", args.import_chunk_delay_ms);
        info!(
            "  Slow threshold: {}ms (triggers chunk reduction)",
            args.import_slow_threshold_ms
        );
        info!("  Import processing on dedicated runtime (4 workers)");

        // HcClient handles cell discovery and signing internally
        // No need for manual cell_id discovery - it happens on connect
        let mut import_api = ImportApi::new(
            ImportApiConfig {
                admin_url: args
                    .admin_url
                    .clone()
                    .unwrap_or_else(|| "ws://localhost:4444".to_string()),
                app_url: args.app_url.clone(),
                app_id: args.app_id.clone(),
                role: Some(
                    std::env::var("SEED_CELL_TARGET").unwrap_or_else(|_| "lamad".to_string()),
                ),
                zome_name: args.zome_name.clone(),
                chunk_size: args.import_chunk_size,
                chunk_delay: std::time::Duration::from_millis(args.import_chunk_delay_ms),
                min_chunk_size: args.import_min_chunk_size,
                slow_response_threshold_ms: args.import_slow_threshold_ms,
                ..Default::default()
            },
            blob_store.clone(),
        )
        .with_progress_hub(Arc::clone(&progress_hub))
        .with_import_runtime(import_runtime.clone());

        // Connect to conductor
        match import_api.connect_conductor().await {
            Ok(_) => {
                info!("  ✅ Conductor connected");
            }
            Err(e) => {
                warn!(
                    "  ⚠️ Conductor connection failed: {} (imports will queue locally)",
                    e
                );
            }
        }

        Some(Arc::new(RwLock::new(import_api)))
    } else {
        info!("Import API disabled (use --enable-import-api or ENABLE_IMPORT_API=true)");
        None
    };

    // Attach ImportApi to HttpServer if enabled
    if let Some(ref api) = import_api {
        http_server = http_server.with_import_api(Arc::clone(api));
    }

    // Initialize and attach Node Registry API — registry-backed (Task 6,
    // Holochain Evolution Epic MVP). `"node_registry"` is one of
    // `HcClientRegistry::SUPERVISED_ROLES`, so the shared registry already
    // attempted the bounded boot-ramp connect and armed the
    // forever-reconnect supervisor for it above; this constructor never
    // connects or blocks, it only wraps the shared handle. No registry
    // (admin_url unset) means no conductor bridges at all — Node Registry
    // API is simply unavailable, same as every other role in that shape.
    match hc_registry_for_http.as_ref() {
        Some(registry) => {
            let api = elohim_storage::NodeRegistryApi::new(Arc::clone(registry));
            http_server = http_server.with_node_registry_api(Arc::new(api));
            info!("  ✅ Node Registry API wired to the shared conductor registry");
        }
        None => {
            warn!("  ⚠️ Node Registry API disabled: no conductor registry (admin_url unset)");
        }
    }

    // The content EventBus the HTTP content service emits on, kept for the
    // release-adoption controller wired at the end of boot: the app-bundle
    // vehicle announces each slug it moves on the SAME bus (SSE + the sync
    // producer read it), so a doorway re-projects without waiting for a tick.
    let mut content_events_for_adoption: Option<Arc<elohim_storage::services::events::EventBus>> =
        None;

    // Wire the shared Diesel pool into the HTTP server. Pool creation happens
    // once at startup (see `db_pool` above); this section only gates which
    // route groups register against it. `/db/*` requires --enable-content-db;
    // `/session` is always on so long as the pool initialized.
    if let Some(pool) = db_pool.clone() {
        if args.enable_content_db {
            // Create services with the shared pool
            let services = Arc::new(Services::new(pool.clone()));
            content_events_for_adoption = Some(services.events.clone());

            // Content search at the peer (Lane S, rulings R-S2/R-S3): the content-lexical-index
            // fold under `<storage_dir>/index/<measure-cid>/fold.sqlite` — derived, rebuilt on
            // corruption, never synced. The declarations are compiled in and checked here; a
            // refused declaration or an unopenable store leaves search unlit, never the node down.
            match elohim_storage::search::Declared::load().and_then(|declared| {
                elohim_storage::search::SearchIndex::open(
                    &config.storage_dir,
                    declared,
                    elohim_storage::search::fold::UNCLAIMED,
                )
            }) {
                Ok(index) => {
                    let index = Arc::new(index);
                    info!(
                        measure = %index.declared().measure_cid,
                        recipe = %index.declared().recipe.cid,
                        store = %index.store_path().display(),
                        opened = %index.opened(),
                        "content search: fold store open"
                    );
                    services.attach_search_index(index.clone());
                    http_server = http_server.with_search_index(index.clone());
                    tokio::spawn(
                        index.run_loop(pool.clone(), elohim_storage::search::fold::SWEEP_PERIOD),
                    );
                }
                Err(why) => warn!(error = %why, "content search: fold disabled"),
            }
            http_server = http_server.with_services(services.clone());

            // Light the Automerge content-sync plane: subscribe the
            // content-projection producer to the SAME EventBus the content
            // service emits on, so each content write becomes an Automerge doc
            // in the DocStore under the "elohim" sync namespace (the only
            // namespace `initiate_sync_round` lists). Without this organ the
            // sync engine is fully wired but inert. libp2p path only — the iroh
            // branch's SyncManager is moved into SyncManagerBackend (its
            // producer wiring is a separate, p2p-iroh-gated follow-up).
            #[cfg(feature = "p2p")]
            if let Some(ref node) = p2p_node {
                // Announce-on-change bridge (spine node `sync-scale-honesty`).
                // The projector reports locally-authored changes as plain
                // `LocalChange` values; this task translates them into the p2p
                // command, so `sync/` never depends on p2p types. Bounded and
                // lossy BY DESIGN: the projector uses `try_send`, and the 60s
                // round stays the reconciliation backstop, so a saturated queue
                // costs propagation latency and never correctness.
                let (announce_tx, mut announce_rx) =
                    tokio::sync::mpsc::channel::<elohim_storage::sync::projector::LocalChange>(256);
                let announce_cmd_tx = node.handle().command_sender();
                // Dual mode: the same forwarder also rings iroh, scoped to book
                // peers with no libp2p leg (a dual peer is already rung above).
                // One projection, two announcers — no second producer races the
                // shared SyncManager.
                #[cfg(feature = "p2p-iroh")]
                let dual_iroh_announce_tx: Option<
                    tokio::sync::mpsc::Sender<elohim_storage::sync::projector::LocalChange>,
                > = match (_iroh_node.as_ref(), iroh_peer_book.as_ref()) {
                    (Some(iroh_n), Some(book)) => {
                        let (tx, rx) = tokio::sync::mpsc::channel::<
                            elohim_storage::sync::projector::LocalChange,
                        >(256);
                        elohim_storage::p2p_iroh::spawn_iroh_announce_bridge(
                            elohim_storage::p2p_iroh::IrohAnnounceInputs {
                                endpoint: iroh_n.endpoint().clone(),
                                book: book.clone(),
                                sync_manager: node.sync_manager().clone(),
                                scope: elohim_storage::p2p_iroh::AnnounceScope::IrohOnlyPeers,
                            },
                            rx,
                        );
                        info!("dual announce: iroh bridge spawned for iroh-only book peers");
                        Some(tx)
                    }
                    _ => None,
                };
                tokio::spawn(async move {
                    while let Some(change) = announce_rx.recv().await {
                        #[cfg(feature = "p2p-iroh")]
                        if let Some(ref iroh_tx) = dual_iroh_announce_tx {
                            if iroh_tx.try_send(change.clone()).is_err() {
                                tracing::debug!(
                                    "dual announce: iroh bridge queue full, the sync round will carry the change"
                                );
                            }
                        }
                        if announce_cmd_tx
                            .try_send(elohim_storage::p2p::P2PCommand::AnnounceLocalChange {
                                doc_id: change.doc_id,
                                change_hash: change.change_hash,
                            })
                            .is_err()
                        {
                            tracing::debug!(
                                "announce bridge: p2p command queue full, the sync round will carry the change"
                            );
                        }
                    }
                });

                // DHT-signal content writes (`rea_projection`) have no bus in
                // reach; they push touched ids here and this forwarder turns them
                // into ContentUpdated so the producer re-projects the doc.
                {
                    let (touch_tx, mut touch_rx) = tokio::sync::mpsc::channel::<String>(
                        elohim_storage::rea_projection::CONTENT_TOUCH_CAPACITY,
                    );
                    if elohim_storage::rea_projection::install_content_touch_sink(touch_tx) {
                        let touch_events = services.events.clone();
                        tokio::spawn(async move {
                            while let Some(id) = touch_rx.recv().await {
                                touch_events.emit(
                                    elohim_storage::services::events::StorageEvent::ContentUpdated { id },
                                );
                            }
                        });
                        info!("content-touch forwarder spawned — DHT-signal row writes now re-project their sync docs");
                    }
                }
                elohim_storage::sync::projector::spawn_content_projection_listener(
                    services.events.clone(),
                    node.sync_manager().clone(),
                    pool.clone(),
                    Some(announce_tx),
                );
                info!("Content-projection producer spawned — Automerge content-sync plane lit, announce-on-change wired");

                // Corpus back-fill (default ON, idempotent — reconciliation-
                // controller leg, eager reconcile). The go-forward producer above
                // only projects content written AFTER startup; on a fresh deploy
                // or a sled DocStore reset the already-seeded corpus never
                // converges until each row is re-written — so a degraded peer that
                // lost a row's blobCid can't re-derive it from a healthy peer,
                // and a healthy peer never OFFERS its pre-producer corpus to the
                // sync plane at all (the elohim.host `App not found` stranding:
                // the landing row predated the producer on every peer, so no
                // DocStore ever held the doc and every 60s round listed nothing).
                // Runs on every cold start; `project_content_doc` skips matched
                // docs so re-runs append no history. ELOHIM_DOCSTORE_BACKFILL=0
                // is the explicit opt-out. Spawned (not awaited) so it never
                // delays serving readiness; batched + yielding internally so it
                // doesn't starve the write path.
                // Level-triggered twin of the reverse heal: half rows (declared
                // blob_cid, no blob_hash) are re-read against their converged
                // docs, one bounded slice per sync round. The edge-triggered heal
                // no-ops when the doc lands before the row (measured 2026-08-29:
                // 134 rows stayed blobCid:null for a whole recovery while the
                // doc held the hash). Spawned ONCE — the SyncManager is shared.
                elohim_storage::sync::projector::spawn_half_row_heal_sweep(
                    node.sync_manager().clone(),
                    pool.clone(),
                    elohim_storage::p2p::sync_round::round_interval(Some(
                        config.sync_interval_secs,
                    )),
                );
                info!("Half-row heal sweep spawned — half rows re-read against their docs each sync round");
                let backfill_env = std::env::var("ELOHIM_DOCSTORE_BACKFILL").ok();
                if elohim_storage::sync::projector::backfill_enabled(backfill_env.as_deref()) {
                    let backfill_sync = node.sync_manager().clone();
                    let backfill_pool = pool.clone();
                    tokio::spawn(async move {
                        match elohim_storage::sync::projector::backfill_content_docs(
                            &backfill_sync,
                            &backfill_pool,
                            200,
                        )
                        .await
                        {
                            Ok(stats) => info!(
                                scanned = stats.scanned,
                                projected = stats.projected,
                                skipped = stats.skipped,
                                failed = stats.failed,
                                "Automerge DocStore corpus back-fill complete"
                            ),
                            Err(e) => {
                                error!(error = %e, "Automerge DocStore corpus back-fill failed")
                            }
                        }
                    });
                } else {
                    // Loud opt-out: a silent missing back-fill cost a full
                    // forensic sweep to diagnose (evidence-absence ≠ evidence).
                    info!(
                        "Automerge DocStore corpus back-fill DISABLED via ELOHIM_DOCSTORE_BACKFILL — pre-existing rows will not enter the sync plane until rewritten"
                    );
                }
            }
            // iroh transport path: the iroh SyncManager (built at the iroh
            // co-scope above and moved into SyncManagerBackend) exposes a
            // clonable handle here. The producer is transport-neutral, so the
            // same listener fills the iroh DocStore.
            //
            // DUAL MODE FIRES BOTH BLOCKS. The older comment here claimed "only
            // one transport is active at runtime, so the libp2p block above and
            // this block never both fire" — that is FALSE for
            // `TransportBackend::Dual`, where `p2p_node` is Some AND
            // `iroh_sync_manager` is Some. Worse, in dual mode they are the SAME
            // `Arc<SyncManager>`: the iroh co-scope REUSES the libp2p node's
            // manager because `sync.sled` takes an exclusive sled lock and may be
            // opened exactly once per process (`shared_sync_manager`, above).
            // Anything spawned unguarded here therefore runs TWICE against ONE
            // DocStore. Only pure-`Iroh` mode has `p2p_node` None.
            //
            // NOTE: this fills the iroh DocStore on each content write, but iroh
            // currently has no periodic sync-round DRIVER — the 60s
            // `initiate_sync_round` scheduler is libp2p-only (p2p/mod.rs:2401);
            // `IrohSyncClient` exists but is invoked only from tests/benches.
            // iroh content sync will not FLOW peer-to-peer until an iroh-side
            // round driver listing h_app_id="elohim" is added (bounded follow-up).
            // PURE-IROH ONLY (`p2p_node.is_none()`): in dual mode the libp2p arm
            // above already spawned this exact listener against this exact
            // `Arc<SyncManager>` (shared_sync_manager reuse) — a second listener
            // on the same EventBus races the projection read-modify-write on
            // EVERY content write, same class as the back-fill race below.
            #[cfg(feature = "p2p-iroh")]
            if p2p_node.is_none() {
                if let Some(ref iroh_sync) = iroh_sync_manager {
                    // The doorbell rings on the iroh plane too. The round driver
                    // landed (see the iroh co-scope above), so the eager announce
                    // now has the backstop the older comment here was waiting for:
                    // a push that fails, times out, or lands on a peer missing the
                    // change's dependencies costs latency, never correctness.
                    //
                    // This arm is pure-iroh (`p2p_node.is_none()`) and rings every
                    // book peer. In Dual mode the libp2p arm above owns the one
                    // producer and rings iroh-only peers from its own forwarder.
                    // See `p2p_iroh::announce_change`.
                    let iroh_announce_tx = match (_iroh_node.as_ref(), iroh_peer_book.as_ref()) {
                        (Some(iroh_n), Some(book)) => {
                            let (tx, rx) = tokio::sync::mpsc::channel::<
                                elohim_storage::sync::projector::LocalChange,
                            >(256);
                            elohim_storage::p2p_iroh::spawn_iroh_announce_bridge(
                                elohim_storage::p2p_iroh::IrohAnnounceInputs {
                                    endpoint: iroh_n.endpoint().clone(),
                                    book: book.clone(),
                                    sync_manager: iroh_sync.clone(),
                                    scope: elohim_storage::p2p_iroh::AnnounceScope::AllBookPeers,
                                },
                                rx,
                            );
                            info!("iroh announce bridge spawned — local changes now ring the doorbell on the iroh plane");
                            Some(tx)
                        }
                        _ => {
                            warn!("iroh: no endpoint or peer book — announce bridge NOT wired, the round is the only propagation path");
                            None
                        }
                    };
                    // DHT-signal content writes (`rea_projection`) have no bus in
                    // reach; they push touched ids here and this forwarder turns them
                    // into ContentUpdated so the producer re-projects the doc.
                    {
                        let (touch_tx, mut touch_rx) = tokio::sync::mpsc::channel::<String>(
                            elohim_storage::rea_projection::CONTENT_TOUCH_CAPACITY,
                        );
                        if elohim_storage::rea_projection::install_content_touch_sink(touch_tx) {
                            let touch_events = services.events.clone();
                            tokio::spawn(async move {
                                while let Some(id) = touch_rx.recv().await {
                                    touch_events.emit(
                                    elohim_storage::services::events::StorageEvent::ContentUpdated { id },
                                );
                                }
                            });
                            info!("content-touch forwarder spawned — DHT-signal row writes now re-project their sync docs");
                        }
                    }
                    elohim_storage::sync::projector::spawn_content_projection_listener(
                        services.events.clone(),
                        iroh_sync.clone(),
                        pool.clone(),
                        iroh_announce_tx,
                    );
                    info!(
                        "Content-projection producer spawned on iroh transport — \
                     Automerge content-sync DocStore now filled (iroh)"
                    );

                    // Corpus back-fill, iroh-mode counterpart of the libp2p arm above.
                    // `backfill_content_docs` only needs the SyncManager + DB pool (no
                    // libp2p node), so pure-iroh mode gets the same reconciliation-
                    // controller back-fill the libp2p path has always had — without it
                    // a fresh iroh-only deploy's pre-existing corpus never enters the
                    // DocStore until each row is rewritten (same gap the libp2p arm's
                    // comment describes). Same env opt-out, same spawn-not-await shape.
                    //
                    // PURE-IROH ONLY: the enclosing `p2p_node.is_none()` guard is what
                    // keeps dual mode out of this whole block — in dual the libp2p arm
                    // above already spawned this exact back-fill against this exact
                    // `Arc<SyncManager>`, and a second one races it read-modify-write
                    // per doc (`get_or_create_doc` → transact → save, with no per-doc
                    // lock or CAS), so the later save silently discards the earlier
                    // projection — including a live producer projection that landed
                    // between a racer's load and its save, whose announce has already
                    // gone out on the wire. No mode check is needed (or possible) here.
                    // Same sweep for the pure-iroh shape (the guard above keeps
                    // this from double-spawning in dual mode).
                    elohim_storage::sync::projector::spawn_half_row_heal_sweep(
                        iroh_sync.clone(),
                        pool.clone(),
                        elohim_storage::p2p::sync_round::round_interval(Some(
                            config.sync_interval_secs,
                        )),
                    );
                    info!("Half-row heal sweep spawned (iroh) — half rows re-read against their docs each sync round");
                    let iroh_backfill_env = std::env::var("ELOHIM_DOCSTORE_BACKFILL").ok();
                    if elohim_storage::sync::projector::backfill_enabled(
                        iroh_backfill_env.as_deref(),
                    ) {
                        let backfill_sync = iroh_sync.clone();
                        let backfill_pool = pool.clone();
                        tokio::spawn(async move {
                            match elohim_storage::sync::projector::backfill_content_docs(
                                &backfill_sync,
                                &backfill_pool,
                                200,
                            )
                            .await
                            {
                                Ok(stats) => info!(
                                    scanned = stats.scanned,
                                    projected = stats.projected,
                                    skipped = stats.skipped,
                                    failed = stats.failed,
                                    "Automerge DocStore corpus back-fill complete (iroh)"
                                ),
                                Err(e) => {
                                    error!(error = %e, "Automerge DocStore corpus back-fill failed (iroh)")
                                }
                            }
                        });
                    } else {
                        info!(
                        "Automerge DocStore corpus back-fill DISABLED via ELOHIM_DOCSTORE_BACKFILL (iroh) — pre-existing rows will not enter the sync plane until rewritten"
                    );
                    }
                }
            }
            // Wire policy enforcement for content filtering
            let policy_cache = elohim_storage::db::policy_cache::PolicyCache::new(pool.clone());
            let enforcement = Arc::new(elohim_storage::db::policy_cache::PolicyEnforcement::new(
                policy_cache,
            ));
            http_server = http_server.with_policy_enforcement(enforcement);
            http_server = http_server.with_db_pool(pool);

            info!("Database API:");
            info!("  GET  /db/stats           - Database statistics");
            info!("  GET  /db/content         - List content");
            info!("  GET  /db/content/{{id}}    - Get content by ID");
            info!("  POST /db/content         - Create content");
            info!("  POST /db/content/bulk    - Bulk create content");
            info!("Session API:");
            info!("  GET    /session       - Get active session");
            info!("  POST   /session       - Create session");
            info!("  DELETE /session       - Delete session");
            info!("  GET    /session/all   - List all sessions");
        } else {
            http_server = http_server.with_db_pool(pool);
            info!("Session API:");
            info!("  GET    /session       - Get active session");
            info!("  POST   /session       - Create session");
            info!("  DELETE /session       - Delete session");
            info!("  GET    /session/all   - List all sessions");
            info!("Content database disabled (use --enable-content-db or ENABLE_CONTENT_DB=true)");
        }
    } else {
        error!("Database + session APIs disabled: shared pool unavailable");
    }

    // Wire P2P services into HTTP server
    #[cfg(feature = "p2p")]
    if let Some(ref node) = p2p_node {
        http_server = http_server.with_sync_manager(node.sync_manager().clone());
        http_server = http_server.with_p2p_handle(node.handle());
        info!("P2P node wired to HTTP server — Sync API and /p2p/status active");
    }

    // Pure-iroh mode: `p2p_node` is None (main.rs's `TransportBackend::Iroh`
    // arm above never constructs a libp2p node), so the libp2p wiring block
    // just above never fires and `/sync/v1/{hApp}/docs/{doc}/heads` 503s
    // ("Sync API not enabled", server/http.rs) even though the iroh content
    // projector spawned above is actively filling the Automerge DocStore.
    // `with_sync_manager` had a single call site (the libp2p block above);
    // this is the missing iroh-mode counterpart, mirroring the
    // `with_node_transport` / `with_iroh_blob_store` hoists already done for
    // iroh mode elsewhere in this function.
    //
    // In Dual mode this arm is inert: `iroh_sync_manager` there is the SAME
    // Arc as the libp2p node's SyncManager (see `shared_sync_manager` reuse
    // in the iroh co-scope above — dual mode never opens a second sync.sled
    // lock), and `p2p_node` is Some, so the `is_none()` guard below skips this
    // arm entirely and the libp2p block above remains the sole wiring site —
    // Dual-mode behavior is unchanged.
    #[cfg(feature = "p2p-iroh")]
    if p2p_node.is_none() {
        if let Some(ref iroh_sync) = iroh_sync_manager {
            http_server = http_server.with_sync_manager(iroh_sync.clone());
            info!("Iroh sync manager wired to HTTP server — Sync API active (iroh)");
        }
    }

    // The sync sled's live per-tree contents, beside the file-size reading of
    // the same directory (store_footprint above). One owner per process: the
    // libp2p node's SyncManager when it exists, else the iroh one (in Dual
    // mode they are the same Arc).
    {
        #[cfg(feature = "p2p")]
        let libp2p_sync: Option<Arc<elohim_storage::sync::SyncManager>> =
            p2p_node.as_ref().map(|n| n.sync_manager().clone());
        #[cfg(not(feature = "p2p"))]
        let libp2p_sync: Option<Arc<elohim_storage::sync::SyncManager>> = None;
        #[cfg(feature = "p2p-iroh")]
        let sled_sync = libp2p_sync.or_else(|| iroh_sync_manager.clone());
        #[cfg(not(feature = "p2p-iroh"))]
        let sled_sync = libp2p_sync;
        if let Some(sync) = sled_sync {
            elohim_storage::sync::spawn_sled_tree_sampler(sync);
        }
    }

    // T22: Construct EprFanOutCtx and inject into HTTP layer.
    //
    // The fan-out context activates the FeedbackSignal arrival pipeline:
    //   1. project_signal  — debit-weighted standing update
    //   2. back_prop_one_hop — forward signal one hop upstream (unseals predecessor records)
    //   3. flood_feedback  — gossip-flood to content reach topic
    //
    // Construction is gated on db_pool being available. P2P adapters are wired
    // from the swarm command channel; without P2P the outbound_sink and
    // gossip_publisher remain None and those two steps are skipped gracefully.
    //
    // Sealing keys: generated ephemerally here for dev/test. These keys are used
    // to seal predecessor records in SQLite. In production, they should be loaded
    // from a persisted node-key file so predecessor records survive process
    // restart. See TODO(T22-followup) in api/epr.rs::UnsealingKeyBundle.
    // Q7: the boot-resolved declared-stakes resolver, hoisted OUT of the
    // `db_pool` block below so the projection-reconcile loop (spawned much
    // later, outside that block) can borrow the SAME instance the HTTP layer
    // gets. One env read, one registry cache — a route and a heal sweep must
    // never disagree about the declared stage.
    let mut reconcile_stakes_resolver: Option<Arc<elohim_storage::trust::ManifestStakesResolver>> =
        None;
    if let Some(ref pool) = db_pool {
        use dryoc::classic::crypto_box::crypto_box_seed_keypair;
        use elohim_storage::api::epr::{EprFanOutCtx, SealingKeyPair, UnsealingKeyBundle};
        use elohim_storage::services::sealed_against_self::{
            ImagodeiPubKey, ImagodeiSecretKey, MishpatQuorumPubKey, MishpatQuorumSecretKey,
        };

        // Load (or generate) manifest registry from DB for standing-policy debit weights.
        let manifest_registry = match pool.get() {
            Ok(mut conn) => {
                let registry = elohim_storage::services::manifest_registry::ManifestRegistry::new();
                match registry.load_from_db(&mut conn) {
                    Ok(count) => {
                        info!(
                            pillar_mappings = count,
                            "T22: ManifestRegistry loaded from DB (standing-policy debit weights active)"
                        );
                    }
                    Err(e) => {
                        warn!(
                            error = %e,
                            "T22: ManifestRegistry load failed (debit weights will use defaults)"
                        );
                    }
                }
                Some(Arc::new(registry))
            }
            Err(e) => {
                warn!(error = %e, "T22: DB connection failed for ManifestRegistry (fan-out degraded)");
                None
            }
        };

        // T10 (head-plane trust-gradient program §3 L5 / minutes-quiesce §3 W2
        // task Q6): construct the declared-stakes resolver on the SAME
        // ManifestRegistry Arc as `fan_out_ctx.manifest_registry` below (clone
        // before the move into EprFanOutCtx's field-init shorthand). Reads
        // ELOHIM_NETWORK_STAKES exactly once here (construction time), never on
        // a hot path. Behavior-neutral landing: the resolved stage is COMPUTED
        // and LOGGED for the default scope only — nothing consumes it for a
        // pricing decision yet (`TrustGradient::inert()` is unchanged; Q7 wires
        // consumption). "lamad" is the default scope: the h_app_id every
        // unheadered request in this HTTP layer already falls back to
        // (`extract_app_context`, `api/mod.rs`).
        let network_stakes_resolver = manifest_registry.clone().map(|registry| {
            let resolver = Arc::new(elohim_storage::trust::ManifestStakesResolver::new(registry));
            let (stage, provenance) =
                elohim_storage::trust::StakesResolver::stage_for(resolver.as_ref(), "lamad");
            info!(
                scope = "lamad",
                stage = ?stage,
                provenance = ?provenance,
                "T10: declared-stakes resolver constructed (observed only — no pricing \
                 decision consults this yet)"
            );
            resolver
        });
        // Q7: the projection-reconcile heal leg is the FIRST consumer of the
        // resolved stage — it borrows this same Arc per sweep to build a
        // `TrustGradient`. Published to the hoisted binding because
        // `network_stakes_resolver` is moved into the HTTP server below.
        reconcile_stakes_resolver = network_stakes_resolver.clone();

        // Ephemeral 2-of-2 sealing keys for local dev.
        // TODO(T22-followup): load from persisted node-key file so predecessor
        // records survive process restart. Ephemeral keys are acceptable for dev
        // since back_prop_one_hop only needs them to read records written in the
        // same process lifetime.
        let mishpat_seed = [0xA0u8; 32]; // dev-only deterministic seed
        let imagodei_seed = [0xB0u8; 32]; // dev-only deterministic seed
        let (mishpat_pk_raw, mishpat_sk_raw) = crypto_box_seed_keypair(&mishpat_seed);
        let (imagodei_pk_raw, imagodei_sk_raw) = crypto_box_seed_keypair(&imagodei_seed);

        let mishpat_pk = MishpatQuorumPubKey(mishpat_pk_raw);
        let mishpat_sk = MishpatQuorumSecretKey(mishpat_sk_raw);
        let imagodei_pk = ImagodeiPubKey(imagodei_pk_raw);
        let imagodei_sk = ImagodeiSecretKey(imagodei_sk_raw);

        let sealing_keys = Arc::new(SealingKeyPair {
            mishpat_pk: MishpatQuorumPubKey(mishpat_pk.0),
            imagodei_pk: ImagodeiPubKey(imagodei_pk.0),
        });
        let unsealing_keys = Arc::new(UnsealingKeyBundle {
            mishpat_pk,
            mishpat_sk,
            imagodei_pk,
            imagodei_sk,
        });

        // W2A: inject sealing keys into the libp2p P2PNode so that
        // handle_epr_atom_request can call record_predecessor on Content-kind
        // Announce ingests. The same SealingKeyPair is also passed to
        // EprFanOutCtx below for the HTTP fan-out path.
        #[cfg(feature = "p2p")]
        if let Some(ref mut node) = p2p_node {
            node.set_sealing_keys(sealing_keys.clone());
            info!("W2A: sealing keys wired into P2PNode — record_predecessor active on Content-kind Announce");
        }

        // P2P adapters — only wired when a live swarm is available.
        #[cfg(all(feature = "p2p", feature = "p2p-iroh"))]
        let (outbound_sink, gossip_publisher, local_peer_id_opt) = if let Some(ref node) = p2p_node
        {
            let tx = node.handle().command_sender();
            let sink: Arc<dyn elohim_storage::services::back_prop::OutboundSink> = Arc::new(
                elohim_storage::p2p::adapters::LibP2POutboundSink::new(tx.clone()),
            );
            let libp2p_publisher: Arc<dyn elohim_storage::services::gossip_flood::GossipPublisher> =
                Arc::new(elohim_storage::p2p::adapters::LibP2PGossipPublisher::new(
                    tx,
                ));

            // Wrap in FanoutGossipPublisher — fans out to iroh when the iroh node
            // is running, degrades to libp2p-only when it is absent (None).
            // REUSES the single `shared_iroh_gossip_publisher` built above at the
            // dual-stack wiring site — no second IrohGossipPublisher task.
            let publisher: Arc<dyn elohim_storage::services::gossip_flood::GossipPublisher> =
                Arc::new(elohim_storage::p2p_iroh::FanoutGossipPublisher::new(
                    Some(libp2p_publisher),
                    shared_iroh_gossip_publisher.clone(),
                ));

            let peer_id = node.handle().local_peer_id();
            (Some(sink), Some(publisher), Some(peer_id))
        } else {
            (None, None, None)
        };

        // p2p without iroh: use LibP2PGossipPublisher directly (no dual fan-out).
        #[cfg(all(feature = "p2p", not(feature = "p2p-iroh")))]
        let (outbound_sink, gossip_publisher, local_peer_id_opt) = if let Some(ref node) = p2p_node
        {
            let tx = node.handle().command_sender();
            let sink: Arc<dyn elohim_storage::services::back_prop::OutboundSink> = Arc::new(
                elohim_storage::p2p::adapters::LibP2POutboundSink::new(tx.clone()),
            );
            let publisher: Arc<dyn elohim_storage::services::gossip_flood::GossipPublisher> =
                Arc::new(elohim_storage::p2p::adapters::LibP2PGossipPublisher::new(
                    tx,
                ));
            let peer_id = node.handle().local_peer_id();
            (Some(sink), Some(publisher), Some(peer_id))
        } else {
            (None, None, None)
        };

        #[cfg(not(feature = "p2p"))]
        let (outbound_sink, gossip_publisher, local_peer_id_opt) = (
            None::<Arc<dyn elohim_storage::services::back_prop::OutboundSink>>,
            None::<Arc<dyn elohim_storage::services::gossip_flood::GossipPublisher>>,
            None::<String>,
        );

        // Derive the standing-policy CID from the bootstrap manifest constant.
        // Phase 4 will expose a way to discover the highest-revision policy CID
        // from the ManifestRegistry; for now we hardcode the bootstrap CID.
        let standing_policy_cid = Some("bootstrap:standing-policy:v1".to_string());

        // Local pubkey: use the agent pubkey from config (a placeholder in dev;
        // Phase 4 / conductor connection will provide the real ed25519 pubkey).
        // project_signal uses this to scope the standing_view evaluator column.
        // For now we derive 32 placeholder bytes from the storage dir path hash.
        let local_pubkey = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            config.storage_dir.hash(&mut hasher);
            let h = hasher.finish();
            let mut bytes = vec![0u8; 32];
            bytes[..8].copy_from_slice(&h.to_le_bytes());
            Some(bytes)
        };

        // Graph engine constructed earlier at outer scope (see
        // `graph_engine_arc` near the P2P-node init) so the libp2p P2PNode, the
        // iroh EprService, and the HttpServer prerequisite gate all share the
        // SAME engine Arc. Re-clone here for the fan-out projection context.

        // This node's OWN content-cell DNA hash (accountable-correction §1).
        // A feedback act reference naming a different DNA hash is refused —
        // cross-context evidence is not slice 1. `None` on a node with no
        // content cell, which admits nothing rather than guessing.
        let local_content_dna_hash = hc_registry_for_http
            .as_ref()
            .and_then(|r| r.lamad_client())
            .map(|c| c.cell_id().dna_hash().to_string());

        let fan_out_ctx = Arc::new(EprFanOutCtx {
            manifest_registry,
            outbound_sink,
            gossip_publisher,
            sealing_keys: Some(sealing_keys),
            unsealing_keys: Some(unsealing_keys),
            local_peer_id: local_peer_id_opt,
            local_pubkey,
            standing_policy_cid,
            local_content_dna_hash,
            #[cfg(feature = "graph-native")]
            graph_engine: graph_engine_arc.clone(),
        });

        http_server = http_server.with_fan_out_ctx(fan_out_ctx);
        info!("T22: EprFanOutCtx constructed and injected — FeedbackSignal fan-out active");

        if let Some(resolver) = network_stakes_resolver {
            http_server = http_server.with_network_stakes_resolver(resolver);
        }
    }

    // Wire HcClientRegistry into HTTP server for zome forwarding (Phase 11 Task 5).
    if let Some(registry) = hc_registry_for_http.as_ref() {
        http_server = http_server.with_hc_registry(registry.clone());
    }

    // Membership-truth reconcile: boot pass + periodic key-supersede (NULL-only
    // household_id backfill, then the agent-key SUPERSEDE + rekey cascade).
    // Cadence from MEMBERSHIP_RECONCILE_SECS (default 300; `0` = boot-only).
    // Best-effort: no imagodei client degrades to a debug line, never a startup
    // failure. The loop itself lives with the pass it drives.
    if let (Some(pool), Some(imagodei)) = (
        db_pool.as_ref(),
        hc_registry_for_http
            .as_ref()
            .and_then(|r| r.imagodei_client()),
    ) {
        elohim_storage::services::membership_identity_reconcile::spawn_periodic(
            pool.clone(),
            imagodei,
            shutdown_tx.subscribe(),
            elohim_storage::services::membership_identity_reconcile::reconcile_secs_from_env(),
        );
    } else {
        tracing::debug!(
            "membership_identity_reconcile skipped: db pool or imagodei conductor client unavailable"
        );
    }

    // Load slug index for HTML5 app caching
    http_server.load_slug_index().await;

    let http_server = Arc::new(http_server);

    // Save admin_url before the import handler moves it out of args.
    // The reconcile controller startup (below) needs this value after args.admin_url
    // is potentially moved into the import config.
    let saved_admin_url: Option<String> = args.admin_url.clone();

    // ── Periodic identity fill (NULL agent_pub_key + create-missing members) ──
    //
    // The boot backfill above fills household_id NULLs and SUPERSEDES stale keys,
    // but never fills a NULL `humans.agent_pub_key` and never CREATES a missing
    // member row. So a pod that boots with a peer's row absent or key-NULL (adam
    // renders `commitmentBacked 0` while matthew renders 4) stays dark until a
    // fresh live membership signal arrives — which, for a peer's row, it may
    // never. This periodic pass reads the pod's OWN imagodei cell for DHT-shared
    // membership truth and fills-never-moves: create if absent, fill NULL keys,
    // never overwrite a set key (supersede stays the boot reconcile's job).
    // Gated on IDENTITY_FILL_SECS (default 300; `0` disables). The imagodei
    // bridge is acquired INSIDE the task — a late connect is as good as a boot
    // one — and THROUGH the registry (`supervised_client`), because this loop
    // holds the handle for the life of the process: only the registry's handle
    // is re-minted when the conductor restarts under a running storage.
    if let (Some(pool), Some(admin_url)) = (db_pool.as_ref(), saved_admin_url.clone()) {
        let fill_secs = std::env::var("IDENTITY_FILL_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(elohim_storage::services::identity_fill::DEFAULT_FILL_SECS);
        if fill_secs == 0 {
            info!("identity_fill disabled (IDENTITY_FILL_SECS=0)");
        } else {
            let fill_pool = pool.clone();
            let fill_inputs = elohim_storage::hc_client_registry::HcRegistryInputs {
                admin_url,
                app_url: args.app_url.clone(),
                app_id: args.app_id.clone(),
                lineage: std::sync::Arc::clone(&lineage_roles),
            };
            let fill_registry = hc_registry_for_http.clone();
            let connect_shutdown = shutdown_tx.subscribe();
            let fill_shutdown = shutdown_tx.subscribe();
            tokio::spawn(async move {
                let hc = match fill_registry {
                    Some(registry) => {
                        registry
                            .supervised_client("imagodei", connect_shutdown)
                            .await
                    }
                    // No registry was built: nothing supervises any bridge on
                    // this node, so a client of the loop's own is all there is.
                    None => {
                        elohim_storage::hc_client_registry::HcClientRegistry::connect_role_forever(
                            &fill_inputs,
                            "imagodei",
                            connect_shutdown,
                        )
                        .await
                    }
                };
                let Some(hc) = hc else {
                    return; // only None on shutdown
                };
                let source = std::sync::Arc::new(
                    elohim_storage::services::identity_fill::ConductorMembershipKeySource::new(
                        fill_pool.clone(),
                        hc,
                    ),
                );
                elohim_storage::services::identity_fill::run_fill_loop(
                    fill_pool,
                    source,
                    fill_secs,
                    elohim_storage::services::identity_fill::DEFAULT_SETTLE_SECS,
                    fill_shutdown,
                )
                .await;
            });
            info!(
                fill_secs,
                "identity_fill task started (membership-truth agent-key fill + create-missing)"
            );
        }
    } else {
        tracing::debug!("identity_fill skipped: db pool or admin_url unavailable");
    }

    // Start import handler if enabled
    let import_handle = if !args.no_import {
        if let Some(admin_url) = args.admin_url {
            let import_config = ImportHandlerConfig {
                admin_url,
                // The same reachable app URL `HcClient` dials; the conductor-listed
                // port is a loopback bind when the conductor runs in its own pod.
                app_url: Some(args.app_url.clone()),
                installed_app_id: args.app_id.clone(),
                zome_name: args.zome_name.clone(),
                ..ImportHandlerConfig::default()
            };

            let mut import_handler = ImportHandler::new(import_config, blob_store.clone());

            // Subscribe to the shared graceful-shutdown broadcast created
            // earlier in main(). The outer `shutdown_tx.send(())` call in the
            // ctrl-c handler fans out to this receiver and to the heartbeat.
            import_handler.set_shutdown(shutdown_tx.subscribe());

            info!("Import handler enabled");
            info!("  App ID: {}", args.app_id);
            info!("  Zome: {}", args.zome_name);

            let handle = tokio::spawn(async move {
                if let Err(e) = import_handler.run().await {
                    error!(error = %e, "Import handler failed");
                }
            });

            Some(handle)
        } else {
            warn!("Import handler disabled: no --admin-url or HOLOCHAIN_ADMIN_URL set");
            info!("  To enable import processing, set HOLOCHAIN_ADMIN_URL or use --admin-url");
            None
        }
    } else {
        info!("Import handler disabled via --no-import");
        None
    };

    // ---------------------------------------------------------------------------
    // Reconcile controller startup (Task A.11)
    //
    // Connects to the imagodei conductor app interface and subscribes to signals.
    // The controller is spawned as a background tokio task. Non-fatal: if the
    // imagodei conductor is not yet reachable, we log a warning and continue
    // serving HTTP + blob storage without reconciliation.
    //
    // The controller requires:
    //   1. --app-url / HOLOCHAIN_APP_URL (already used for ImportApi)
    //   2. --admin-url / HOLOCHAIN_ADMIN_URL (for signing credentials)
    //   3. --imagodei-app-id / IMAGODEI_APP_ID (default "imagodei")
    //   4. --enable-content-db (for db_pool and compromise_at derivation; optional)
    //
    // In production all four are set via the elohim-node Helm chart / systemd unit.
    // In dev / blob-only mode any of 1-3 may be absent; the no-op path is correct.
    // ---------------------------------------------------------------------------
    if !args.imagodei_app_id.is_empty() {
        if let Some(admin_url) = saved_admin_url.clone() {
            let app_url_clone = args.app_url.clone();
            let admin_url_clone = admin_url;
            // genesis #1123 root-cause: this used to be passed as the INSTALLED
            // APP ID. No manifest sets IMAGODEI_APP_ID, so the default literal
            // "imagodei" was asked of a conductor whose installed app is the
            // elohim happ (with imagodei as a ROLE inside it) — the controller
            // failed "app 'imagodei' not found" on every boot since inception
            // and the forever-retry would have retried the wrong id forever.
            // The registry's working connect uses (app_id=args.app_id,
            // role="imagodei"); mirror it: imagodei_app_id is the ROLE name.
            let installed_app_id_clone = args.app_id.clone();
            let imagodei_role_clone = args.imagodei_app_id.clone();
            let reconcile_pool = db_pool.clone().map(Arc::new);

            // Pubkey cache is shared between the controller and the EPR verify
            // path (Task A.7). Created here with a generous capacity so the
            // controller and concurrent verifications never contend on a small LRU.
            let pubkey_cache = Arc::new(TokioMutex::new(PubkeyTimelineCache::with_capacity(512)));

            // Capture a P2P command sender if the p2p feature is enabled and the
            // node is running. The controller uses this to gossip new AgentPeerBinding
            // entries to subscribed peers (Task A.10).
            //
            // When p2p feature is disabled, the controller runs without a swarm_tx
            // and gossip publish is silently skipped (logged at debug level per the
            // no-swarm-path in on_agent_peer_binding).
            #[cfg(feature = "p2p")]
            let swarm_tx_opt = p2p_node.as_ref().map(|n| n.handle().command_sender());
            // This node's own agent: its own binding signals are DHT confirmation as they
            // stand; any other agent's are routed through the confirmer.
            #[cfg(feature = "p2p")]
            let own_agent_opt = p2p_node
                .as_ref()
                .map(|n| n.handle().agent_pubkey().to_string());
            #[cfg(not(feature = "p2p"))]
            let own_agent_opt: Option<String> = None;
            // DHT confirmation of cross-signed bindings learned by gossip or handshake:
            // only a binding the DHT confirms is authority (`p2p::transport_authority`).
            // Started even when the imagodei bridge is not up yet: the client is
            // acquired through the registry on every attempt, and the startup and
            // periodic sweeps re-request unconfirmed rows.
            #[cfg(feature = "p2p")]
            if let Some(pool) = db_pool.clone() {
                let registry = hc_registry_for_http.clone();
                elohim_storage::p2p::transport_authority::confirm::spawn_binding_confirmer(
                    pool,
                    elohim_storage::p2p::transport_authority::confirm::conductor_reader(
                        std::sync::Arc::new(move || {
                            registry.as_ref().and_then(|r| r.imagodei_client())
                        }),
                    ),
                );
            }

            // genesis #1122 fix: the imagodei conductor needs 6+ minutes to
            // enable its cells after a rolling restart. The old code connected
            // ONCE and, on failure ("app 'imagodei' not found" / CellDisabled),
            // permanently disabled the reconcile controller for the pod's whole
            // lifetime — so MembershipProjected → humans-junction stamps never
            // landed and projection-reconcile heals reported conductor_missing
            // on every non-genesis pod until the next pod delete.
            //
            // Now: retry the signal-stream connect FOREVER with capped
            // exponential backoff (`hc_client_registry::reconnect_backoff`,
            // the same policy the registry late-connect uses). When it lands —
            // early OR late — the controller is built and run_loop started with
            // EXACTLY the same wiring the boot-success path used (the whole
            // build-controller + run_loop is self-contained in this task, so
            // late success is byte-for-byte as good as early success). If the
            // conductor later disconnects mid-loop, we fall back into the same
            // reconnect loop rather than giving up.
            #[cfg(feature = "p2p")]
            let mut binding_subscription_ready_tx = Some(binding_subscription_ready_tx);
            #[cfg(feature = "p2p")]
            let mut binding_projection: Option<
                elohim_storage::p2p::binding_recovery::OwnBindingProjection,
            > = None;
            let mut reconcile_shutdown = shutdown_tx.subscribe();
            tokio::spawn(async move {
                use elohim_storage::hc_client_registry::{
                    reconnect_backoff, should_warn_still_down,
                };
                loop {
                    let mut attempt: u32 = 0;
                    let stream = loop {
                        attempt = attempt.saturating_add(1);
                        match HolochainAppSignalStream::connect(
                            &admin_url_clone,
                            &app_url_clone,
                            &installed_app_id_clone,
                            &imagodei_role_clone, // role within the installed happ
                            reconcile_pool.clone(),
                        )
                        .await
                        {
                            Ok(stream) => {
                                if attempt == 1 {
                                    info!(
                                        app_id = %installed_app_id_clone,
                                        "Reconcile controller connected to imagodei conductor — starting loop"
                                    );
                                } else {
                                    info!(
                                        app_id = %installed_app_id_clone,
                                        attempt,
                                        "Reconcile controller connected to imagodei conductor (late) — \
                                         starting loop with same wiring as boot-success path"
                                    );
                                }
                                break stream;
                            }
                            Err(e) => {
                                let delay = reconnect_backoff(attempt);
                                if should_warn_still_down(attempt) {
                                    warn!(
                                        error = %e,
                                        app_id = %installed_app_id_clone,
                                        attempt,
                                        delay_secs = delay.as_secs(),
                                        "Reconcile controller bridge still down — retrying forever \
                                         (conductor cells may still be CellDisabled after a rolling \
                                         restart; storage keeps serving blobs/HTTP meanwhile)"
                                    );
                                } else {
                                    info!(
                                        error = %e,
                                        app_id = %installed_app_id_clone,
                                        attempt,
                                        delay_secs = delay.as_secs(),
                                        "Reconcile controller bridge reconnect: retrying"
                                    );
                                }
                                tokio::select! {
                                    _ = tokio::time::sleep(delay) => {}
                                    _ = reconcile_shutdown.recv() => {
                                        info!(
                                            app_id = %installed_app_id_clone,
                                            "Reconcile controller reconnect loop exiting (shutdown)"
                                        );
                                        return;
                                    }
                                }
                            }
                        }
                    };

                    // connect() returns only after on_signal registration. The
                    // retained stream queues arrivals before run_loop starts.
                    // Consume once: reconnect must never schedule another mint.
                    #[cfg(feature = "p2p")]
                    if let Some(projection) = stream.own_binding_projection() {
                        if let Some(current) = binding_projection.as_ref() {
                            if let Err(error) = current.use_connected_stream(&projection) {
                                warn!(%error, "binding recovery stream refresh deferred");
                            }
                        } else if let Some(ready) = binding_subscription_ready_tx.take() {
                            binding_projection = Some(projection.clone());
                            let _ = ready.send(projection);
                        }
                    }

                    // The conductor app answers (boot, or a reconnect after a cold
                    // fleet installs it): wake the binding mint and sweep unconfirmed
                    // bindings into the DHT confirmer now, not after a backoff timer.
                    #[cfg(feature = "p2p")]
                    elohim_storage::p2p::binding_mint::conductor_app_available();

                    // Build controller. new_with_storage when db_pool available
                    // (enables sweep + compromise_at derivation); new() otherwise.
                    let mut controller = match reconcile_pool.clone() {
                        Some(pool) => {
                            let c = ReconcileController::new_with_storage(
                                stream,
                                pool,
                                Arc::clone(&pubkey_cache),
                            )
                            .with_own_agent_cid(own_agent_opt.clone());
                            #[cfg(feature = "p2p")]
                            let c = match swarm_tx_opt.clone() {
                                Some(tx) => c.with_swarm_tx(tx),
                                None => c,
                            };
                            c
                        }
                        None => {
                            // No db_pool — sweep ops will be no-ops (logged by controller).
                            let c = ReconcileController::new(stream);
                            #[cfg(feature = "p2p")]
                            let c = match swarm_tx_opt.clone() {
                                Some(tx) => c.with_swarm_tx(tx),
                                None => c,
                            };
                            c
                        }
                    };

                    if let Err(e) = controller.run_loop().await {
                        warn!(error = %e, "Reconcile controller run_loop exited with error — re-entering reconnect loop");
                    } else {
                        info!(
                            "Reconcile controller run_loop exited cleanly (conductor disconnected) — re-entering reconnect loop"
                        );
                    }

                    // The conductor dropped (clean or error). Rather than
                    // giving up for the pod's lifetime, fall back into the
                    // reconnect loop — the same forever-survival guarantee.
                    tokio::select! {
                        _ = tokio::time::sleep(reconnect_backoff(1)) => {}
                        _ = reconcile_shutdown.recv() => {
                            info!("Reconcile controller exiting after disconnect (shutdown)");
                            return;
                        }
                    }
                }
            });
        } else {
            info!(
                "Reconcile controller disabled: no --admin-url / HOLOCHAIN_ADMIN_URL set \
                 (set it to enable imagodei signal subscription)"
            );
        }
    } else {
        info!("Reconcile controller disabled: --imagodei-app-id is empty");
    }

    // P1 projection-reconcile stream — REA commitments converge from THIS node's
    // OWN conductor, with peers used as discovery only. Cures the edge-triggered
    // projection gap (a missed ReaProjectionSignal left adam divergent for 10
    // days; reseeds collapse to 409 on the originator so the signal never
    // re-fires). See `.claude/deliver/journal-resilient-dual-doorway.md` rc #2
    // and `p2p::projection_reconcile`.
    //
    // Lives here (not in P2PNode) for the same reason as the provide-loop: the
    // lamad HcClient author/read seam (`registry.lamad`) is only in this
    // composition scope. Requires the libp2p P2P handle + lamad HcClient + db
    // pool; absent any, the task is not spawned (the node still surfaces a null
    // projectionReconcile on /p2p/status).
    //
    // Cadence: boot sweep after a 30s settle (peers + conductor up), then every
    // PROJECTION_RECONCILE_SECS (default 300; 0 disables). Read once here, never
    // on the hot path.
    #[cfg(feature = "p2p")]
    {
        let reconcile_secs: u64 = std::env::var("PROJECTION_RECONCILE_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(300);
        // Publish the boot value into the runtime-config registry so the running
        // loop can re-source its cadence from a watched file (rung 4). This does
        // NOT change the boot behaviour: with no runtime-config file, the
        // registry answers with exactly this value forever. The DISABLED case
        // (0) stays boot-only — at 0 the loop below is never spawned, so there
        // is nothing for a live cadence change to reach.
        elohim_storage::runtime_config::publish_boot_secs(
            elohim_storage::runtime_config::Key::ProjectionReconcileSecs,
            reconcile_secs,
        );
        let p2p_handle = p2p_node.as_ref().map(|n| n.handle());

        // One-shot shard-manifest backfill — gives legacy content (seeded
        // before distribute-at-ingest existed) a shard manifest + distribution
        // so the resilience snapshot stops reading it as "unmeasured" and
        // shard_locations can populate. Non-fatal, paced, skip-and-warn on
        // missing blobs. Distributes when a p2p handle is present.
        {
            let backfill_pool = db_pool.clone();
            let backfill_blob_store = blob_store.clone();
            let backfill_handle = p2p_handle.clone();
            tokio::spawn(async move {
                if let Some(pool) = backfill_pool {
                    let config =
                        elohim_storage::services::shard_manifest_backfill::BackfillConfig::default(
                        );
                    if let Err(e) = elohim_storage::services::shard_manifest_backfill::run_once(
                        &pool,
                        &backfill_blob_store,
                        "lamad",
                        &config,
                        backfill_handle,
                    )
                    .await
                    {
                        warn!(error = %e, "shard_manifest_backfill failed (non-fatal)");
                    }
                }
            });
        }

        // Custody manifest + self-held evidence backfill (periodic) — the
        // companion to the one-shot content-anchored backfill just above. That
        // pass walks the `content` table for a `blob_hash` with no manifest;
        // THIS pass instead enumerates the BLOB STORE directly
        // (`reconcile::custody::manifest_backfill_pass`), so it also catches
        // blobs stored via the raw blob-plane ingest path (`PUT /blob/{hash}`)
        // that predate the manifest producer (commit 123fd4bd5) and have NO
        // content row to anchor on at all. For each such blob it persists a
        // `shard_manifests` row (same derivation `put_blob_bytes` uses) and —
        // new — self-held `shard_locations` evidence for shards this node
        // verifiably holds, flipping the custody fold's `unknown` class to a
        // real class without a fresh PUT or a `distribute_shards` round.
        //
        // Deliberately its OWN gate (`manifest_backfill_enabled`, default ON)
        // — NEVER `salvage_capacity_enabled`. That flag is the opt-in consent
        // gate for volunteering to take on NEW custody (a node is never
        // conscripted); this pass only projects bytes the node ALREADY holds,
        // which is reconciliation, not conscription.
        //
        // Identity mirrors the self-held call site in `distribute_shards`
        // exactly (`p2p/mod.rs`'s self-stewardship seam,
        // `P2PHandle::agent_pubkey()` resolved through
        // `reconcile::custody::resolve_self_agent_cid` fresh every tick, so a
        // session that logs in after boot is picked up without a restart).
        // `tokio::time::interval`'s first tick fires immediately, so the pass
        // also runs once shortly after boot — not only after the first long
        // interval.
        if config.manifest_backfill_enabled {
            let backfill_pool = db_pool.clone();
            let backfill_blob_store = blob_store.clone();
            let backfill_handle = p2p_handle.clone();
            let backfill_seconds: u64 = std::env::var("MANIFEST_BACKFILL_SECONDS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(300);
            let mut manifest_backfill_shutdown = shutdown_tx.subscribe();
            tokio::spawn(async move {
                use tokio::time::{interval, Duration, MissedTickBehavior};
                let mut ticker = interval(Duration::from_secs(backfill_seconds.max(1)));
                ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                loop {
                    tokio::select! {
                        _ = ticker.tick() => {
                            let Some(pool) = backfill_pool.clone() else { continue };
                            let mut conn = match pool.get() {
                                Ok(c) => c,
                                Err(e) => {
                                    warn!(error = %e, "custody-backfill: db conn failed (retry next tick)");
                                    continue;
                                }
                            };
                            // Mirrors `distribute_shards`' self-stewardship seam
                            // (`p2p/mod.rs`) EXACTLY: the node's transport handle's
                            // `agent_pubkey()` is the cellkey-snapshot candidate,
                            // re-resolved against the active session on every tick.
                            let self_agent_cid: Option<String> = backfill_handle
                                .as_ref()
                                .and_then(|h| {
                                    elohim_storage::reconcile::custody::resolve_self_agent_cid(
                                        &mut conn,
                                        Some(h.agent_pubkey()),
                                    )
                                });
                            if let Err(e) = elohim_storage::reconcile::custody::manifest_backfill_pass(
                                &mut conn,
                                &backfill_blob_store,
                                self_agent_cid.as_deref(),
                                "lamad",
                                elohim_storage::reconcile::custody::MANIFEST_BACKFILL_BATCH_CAP,
                            )
                            .await
                            {
                                warn!(error = %e, "custody-backfill: pass failed (retry next tick)");
                            }
                        }
                        _ = manifest_backfill_shutdown.recv() => {
                            tracing::debug!("custody-backfill: shutdown signal received, exiting");
                            break;
                        }
                    }
                }
            });
            info!(
                recheck_seconds = backfill_seconds,
                "custody-backfill: manifest + self-held evidence backfill tick started"
            );
        } else {
            info!("custody-backfill: manifest + self-held evidence backfill tick disabled (manifest_backfill_enabled=false)");
        }

        // genesis #1122 fix (lamad heal leg): DON'T gate task spawn on a
        // boot-time lamad HcClient. If the registry's bounded boot ramp
        // None-stamped lamad (conductor cells still CellDisabled), the
        // projection-reconcile heal sweep — the leg that asks the LOCAL
        // conductor and was reporting conductor_missing on every non-genesis
        // pod — would never spawn. Instead we acquire the lamad bridge INSIDE
        // the task via `connect_role_forever`, so the heal sweep starts the
        // moment lamad lands, late or early.
        let lamad_hc_boot = hc_registry_for_http.as_ref().and_then(|r| r.lamad_client());
        let late_inputs = saved_admin_url.clone().map(|admin_url| {
            elohim_storage::hc_client_registry::HcRegistryInputs {
                admin_url,
                app_url: args.app_url.clone(),
                app_id: args.app_id.clone(),
                lineage: std::sync::Arc::clone(&lineage_roles),
            }
        });
        // The reconcile arms ask peers through `ReconcilePeers`; a libp2p handle
        // is one source, the iroh peer book + view-federation ALPN is the other.
        // With neither there is no discovery and no heal — declared below.
        // BOTH planes feed the reconcile stream (2026-08-31 cure). The prior
        // selection was libp2p-if-present-ELSE-iroh, so a DUAL fleet polled
        // only its libp2p peers and an iroh-only peer was invisible to every
        // inventory poll, hint, and head-record fetch by construction —
        // measured live as the workspace supplier W2 that no fleet peer ever
        // asked, across two full fleet reboots. Dual now means dual: the legs
        // compose (union of peers, transport-shaped fallthrough) via
        // `CompositeReconcilePeers`.
        let trigger_command_tx = p2p_handle.as_ref().map(|h| h.command_sender());
        let libp2p_leg: Option<Arc<dyn elohim_storage::p2p::reconcile_peers::ReconcilePeers>> =
            match p2p_handle {
                Some(handle) => Some(Arc::new(handle)),
                None => None,
            };
        #[cfg(feature = "p2p-iroh")]
        let iroh_leg: Option<
            Arc<dyn elohim_storage::p2p::reconcile_peers::ReconcilePeers>,
        > = if elohim_storage::p2p_iroh::iroh_fetch_leg().is_some() {
            // Same preference as the libp2p identity: operator
            // override → the REAL conductor cell key → empty.
            let iroh_agent_cid = args
                .agent_pubkey
                .clone()
                .or_else(|| {
                    hc_registry_for_http
                        .as_ref()
                        .and_then(|r| r.lamad_client())
                        .map(|hc| hc.agent_key_uhcak())
                })
                .unwrap_or_default();
            Some(Arc::new(elohim_storage::p2p_iroh::IrohReconcilePeers::new(
                iroh_agent_cid,
            )))
        } else {
            None
        };
        #[cfg(not(feature = "p2p-iroh"))]
        let iroh_leg: Option<
            Arc<dyn elohim_storage::p2p::reconcile_peers::ReconcilePeers>,
        > = None;
        let reconcile_peers: Option<Arc<dyn elohim_storage::p2p::reconcile_peers::ReconcilePeers>> =
            match (libp2p_leg, iroh_leg) {
                (Some(a), Some(b)) => {
                    info!(
                        "projection-reconcile: DUAL peer source — libp2p + iroh legs composed \
                         (iroh-only peers are now discoverable)"
                    );
                    let agent = a.agent_pubkey().to_string();
                    Some(Arc::new(
                        elohim_storage::p2p::reconcile_peers::CompositeReconcilePeers::new(
                            vec![a, b],
                            agent,
                        ),
                    ))
                }
                (Some(a), None) => Some(a),
                (None, Some(b)) => {
                    info!(
                        "projection-reconcile: no libp2p node — discovery + heal ride the iroh plane"
                    );
                    Some(b)
                }
                (None, None) => None,
            };
        // The adoption trigger's courier: the same peer source the reconcile
        // arms ask, and byte presence over this node's blob store. Filled here
        // because this is where the peer plane first exists; the trigger runs
        // without it until then.
        // `command_tx` is `None` on a pure-iroh node; byte requests then go
        // over the iroh fetch leg (`NodeBytePresence::request`).
        // The content chrome's witness reading asks ONE of these peers whether
        // it holds a record this node authored and has no receipt for yet.
        if let Some(peers) = reconcile_peers
            .clone()
            .filter(|_| elohim_storage::services::content_chrome_facing::content_chrome_enabled())
        {
            elohim_storage::services::content_witness::register_peers(peers);
        }
        if let (Some(peers), Some(pool)) = (reconcile_peers.clone(), db_pool.clone()) {
            let bytes: Arc<dyn elohim_storage::services::courier_obey::BytePresence> =
                Arc::new(elohim_storage::p2p::trigger_courier::NodeBytePresence {
                    blob_store: blob_store.clone(),
                    pool,
                    command_tx: trigger_command_tx,
                    self_cid: config.self_cid.clone().unwrap_or_default(),
                });
            // The sweep's obey arm holds the same bytes-before-the-move rule.
            elohim_storage::services::courier_obey::register_node_byte_presence(bytes.clone());
            let _ = trigger_courier_slot.set(
                elohim_storage::services::head_adoption_trigger::TriggerCourier {
                    peers: peers.clone(),
                    events: content_events_for_adoption.clone(),
                    fetcher: Arc::new(
                        elohim_storage::p2p::trigger_courier::OwnedPeerHeadRecordFetcher(peers),
                    ),
                    bytes,
                },
            );
        }
        match (reconcile_secs, reconcile_peers, db_pool.clone()) {
            (0, _, _) => {
                info!("projection-reconcile: disabled (PROJECTION_RECONCILE_SECS=0)");
                // Close the operator-verb kick channel so
                // POST /api/v1/operator/reconcile answers 503 honestly
                // (loop unavailable) instead of queueing a kick nobody drains.
                drop(reconcile_kick_rx);
            }
            (secs, Some(handle), Some(pool)) => {
                use std::sync::atomic::AtomicBool;
                use std::sync::{Arc as StdArc, OnceLock};
                type LamadCell = StdArc<OnceLock<StdArc<elohim_storage::hc_client::HcClient>>>;

                let state = projection_reconcile_state.clone();
                // Witness-bootstrap (GAP 1.5) publishes its sweep progress to the
                // provide-loop status surface, same as the one-shot boot pass.
                let provide_for_reconcile = provide_loop_state.clone();
                let mut reconcile_shutdown = shutdown_tx.subscribe();

                // Shared conductor slot. The heal leg reads it per-tick; DISCOVERY
                // never waits on it. The lamad bridge is acquired OFF the ticker's
                // critical path so the conductor-free discovery asks (view-federate,
                // inventory) fire from boot+30s — not 7.5–15.6 min later once the
                // bridge finally connects.
                let hc_cell: LamadCell = StdArc::new(OnceLock::new());
                if let Some(hc) = lamad_hc_boot {
                    // Fast path: boot-connect already landed lamad — seed the slot.
                    let _ = hc_cell.set(hc);
                } else if let Some(inputs) = late_inputs {
                    // Late path: acquire off-ticker with forever-retry.
                    let cell = hc_cell.clone();
                    let acq_shutdown = shutdown_tx.subscribe();
                    // The heal leg reads this handle on every tick for the life
                    // of the process, so it is taken through the registry: that
                    // is the handle a conductor restart re-mints.
                    let acq_registry = hc_registry_for_http.clone();
                    tokio::spawn(async move {
                        info!(
                            "projection-reconcile: lamad bridge not up at boot — acquiring \
                             off-ticker (discovery runs meanwhile, heal enables once it lands)"
                        );
                        let late = match acq_registry {
                            Some(registry) => {
                                registry.supervised_client("lamad", acq_shutdown).await
                            }
                            None => {
                                elohim_storage::hc_client_registry::HcClientRegistry::connect_role_forever(
                                    &inputs,
                                    "lamad",
                                    acq_shutdown,
                                )
                                .await
                            }
                        };
                        match late {
                            Some(hc) => {
                                let _ = cell.set(hc);
                                info!("projection-reconcile: lamad bridge connected (late) — heal leg enabled");
                            }
                            None => {
                                // Only None on shutdown.
                                tracing::debug!("projection-reconcile: shutdown while awaiting lamad late connect");
                            }
                        }
                    });
                } else {
                    info!(
                        "projection-reconcile: no admin-url for lamad late connect — \
                         heal leg disabled (discovery still runs)"
                    );
                }

                // Single-flight guard: at most ONE heal leg runs at a time. A
                // multi-hour heal on a saturated conductor must never block the
                // next discovery tick, so the heal is spawned separately and this
                // flag skips a fresh spawn while one is still in flight.
                let heal_inflight = StdArc::new(AtomicBool::new(false));

                // Q7: moved into the reconcile loop so every heal sweep can
                // borrow the boot-resolved declared-stakes resolver.
                let reconcile_stakes = reconcile_stakes_resolver.clone();

                tokio::spawn(async move {
                    use elohim_storage::p2p::projection_reconcile::{
                        heal_decision, run_discovery, run_heal, HealAction, InventoryWindow,
                        MissLedger,
                    };
                    use std::sync::atomic::Ordering;
                    use tokio::time::{interval, Duration, MissedTickBehavior};

                    // Boot settle: let peers connect before the first ask (other
                    // boot tasks behave likewise). Does NOT wait for lamad.
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(30)) => {}
                        _ = reconcile_shutdown.recv() => {
                            tracing::debug!("projection-reconcile: shutdown during boot settle");
                            return;
                        }
                    }

                    let mut ticker = interval(Duration::from_secs(secs));
                    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                    // Cadence currently in force. Compared against the
                    // runtime-config registry at the top of every wake so an
                    // operator can re-pace a saturated conductor's sweep without
                    // a pod roll (rung 4). Only the interval SOURCE changes here
                    // — the sweep body, the kick arm and the shutdown arm are
                    // untouched.
                    let mut ticker_secs = secs;
                    // Rotating inventory window, owned by this single discovery
                    // loop (no locking). Carries the per-table offset across sweeps
                    // so a corpus larger than the responder's page cap is windowed
                    // over successive sweeps instead of re-diffing only the hot set.
                    let mut inventory_window = InventoryWindow::new();
                    // Cross-sweep miss counts, owned by this SAME single loop —
                    // one owner, no lock. The per-sweep GapTracker cannot carry
                    // a retry budget across sweeps (it is rebuilt every tick), so
                    // without this the arms re-ask the conductor about the same
                    // unresolvable rows forever and the exhausted gauge reads 0
                    // while the whole backlog is, in fact, being abandoned and
                    // retried. Re-admission (new peer evidence, or a cooldown)
                    // keeps exhaustion from becoming a black hole.
                    let mut miss_ledger = MissLedger::new();
                    // Operator kick (operator-runtime-surface slice 1): a queued
                    // kick from the commitment-gated POST /api/v1/operator/reconcile
                    // wakes the loop immediately; the sweep body below is identical
                    // for tick- and kick-wakes. If the sender side disappears the
                    // arm disarms and the ticker cadence continues alone.
                    let mut kick_rx = reconcile_kick_rx;
                    let mut kick_open = true;
                    loop {
                        // Re-source the cadence from the runtime-config registry
                        // (no-op without a runtime-config file). Built with
                        // `interval_at` so a re-source does NOT fire an immediate
                        // extra sweep — the next tick is one full new period out.
                        let want =
                            elohim_storage::runtime_config::projection_reconcile_secs_running(secs);
                        if want != ticker_secs {
                            tracing::warn!(
                                old_secs = ticker_secs,
                                new_secs = want,
                                "projection-reconcile: cadence re-sourced from runtime-config \
                                 on a RUNNING node"
                            );
                            ticker = tokio::time::interval_at(
                                tokio::time::Instant::now() + Duration::from_secs(want),
                                Duration::from_secs(want),
                            );
                            ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
                            ticker_secs = want;
                        }
                        tokio::select! {
                            _ = ticker.tick() => {}
                            kick = kick_rx.recv(), if kick_open => {
                                match kick {
                                    Some(()) => tracing::info!(
                                        "projection-reconcile: operator kick — running immediate sweep"
                                    ),
                                    None => {
                                        kick_open = false;
                                        continue;
                                    }
                                }
                            }
                            _ = reconcile_shutdown.recv() => {
                                tracing::debug!("projection-reconcile: shutdown signal received, exiting");
                                break;
                            }
                        }
                        {
                            // Discovery is conductor-free and bounded (peer
                            // asks capped by PEER_TIMEOUT) — runs EVERY wake.
                            let plan = run_discovery(
                                handle.as_ref(),
                                &pool,
                                &mut inventory_window,
                                &mut miss_ledger,
                            )
                            .await;

                            let bridge_up = hc_cell.get().is_some();
                            let in_flight = heal_inflight.load(Ordering::Acquire);
                            match heal_decision(bridge_up, in_flight) {
                                HealAction::Spawn => {
                                    // Claim the single-flight slot (CAS is the
                                    // authoritative guard; the load above only
                                    // shapes the log branch).
                                    if heal_inflight
                                        .compare_exchange(
                                            false,
                                            true,
                                            Ordering::AcqRel,
                                            Ordering::Acquire,
                                        )
                                        .is_ok()
                                    {
                                        let hc =
                                            hc_cell.get().expect("bridge_up implies Some").clone();
                                        let heal_pool = pool.clone();
                                        let heal_state = state.clone();
                                        let heal_provide = provide_for_reconcile.clone();
                                        // The heal leg's adopt-before-author
                                        // pre-flight fetches head Records from
                                        // the peers that advertised a
                                        // declaration, so it needs the same
                                        // handle discovery just used.
                                        let heal_p2p = handle.clone();
                                        // Q7: the declared-stakes resolver,
                                        // per-spawn clone of the ONE boot
                                        // instance (see
                                        // `reconcile_stakes_resolver`).
                                        let heal_stakes = reconcile_stakes.clone();
                                        let flag = heal_inflight.clone();
                                        tokio::spawn(async move {
                                            // RAII release: the guard's Drop
                                            // clears the single-flight flag on
                                            // normal exit, panic-unwind, AND
                                            // task cancellation. A manual store
                                            // after the `.await` would leak the
                                            // flag (stick `true` for the process
                                            // lifetime) if run_heal panicked at
                                            // any await — silently freezing every
                                            // future heal tick fleet-wide.
                                            let _guard = HealFlag(flag);
                                            // Q7: build the borrowed trust
                                            // seam for THIS sweep. No
                                            // resolver (no DB at boot) ⇒
                                            // inert ⇒ today's behavior; a
                                            // resolver ⇒ the declared
                                            // pricer, which is still
                                            // FullChain at every stage but
                                            // an explicit Simulacra
                                            // declaration.
                                            let trust = match heal_stakes.as_ref() {
                                                Some(r) => {
                                                    elohim_storage::trust::TrustGradient::declared(
                                                        r.as_ref(),
                                                    )
                                                }
                                                None => {
                                                    elohim_storage::trust::TrustGradient::inert()
                                                }
                                            };
                                            run_heal(
                                                plan,
                                                &hc,
                                                &heal_pool,
                                                &heal_state,
                                                &heal_provide,
                                                heal_p2p.as_ref(),
                                                &trust,
                                            )
                                            .await;
                                        });
                                    }
                                }
                                HealAction::SkipInFlight => {
                                    tracing::info!(
                                        "projection-reconcile: heal leg still in flight — \
                                             discovery ran, heal skipped this tick"
                                    );
                                }
                                HealAction::SkipNoBridge => {
                                    tracing::info!(
                                        "projection-reconcile: lamad bridge not up — \
                                             discovery ran, heal deferred"
                                    );
                                }
                            }
                        }
                    }
                });
                info!(
                    interval_secs = secs,
                    "projection-reconcile stream started (discovery from boot+30s every tick, \
                     lamad bridge acquired off-ticker, heal spawned single-flight)"
                );
            }
            _ => {
                info!("projection-reconcile: disabled (requires libp2p P2P handle + db pool)");
                // Close the operator-verb kick channel so
                // POST /api/v1/operator/reconcile answers 503 honestly.
                drop(reconcile_kick_rx);
            }
        }
    }

    // T21: Tending TTL sweep task — 5-minute interval, shutdown-aware.
    //
    // Deletes expired non-Safety attention_tending rows. Safety classification
    // is never swept (§2.8 constitutional floor protection). Errors are logged
    // at warn level; sweep failure is recoverable on next tick.
    if let Some(pool) = db_pool.clone() {
        let mut sweep_shutdown = shutdown_tx.subscribe();
        tokio::spawn(async move {
            use tokio::time::{interval, MissedTickBehavior};
            let mut ticker = interval(std::time::Duration::from_secs(300));
            ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = ticker.tick() => {
                        match pool.get() {
                            Ok(mut conn) => {
                                match elohim_storage::services::tending::sweep_expired(&mut conn) {
                                    Ok(deleted) => {
                                        if deleted > 0 {
                                            tracing::info!(
                                                deleted,
                                                "tending TTL sweep: removed expired rows"
                                            );
                                        }
                                    }
                                    Err(e) => {
                                        tracing::warn!(
                                            error = %e,
                                            "tending TTL sweep failed (recoverable next tick)"
                                        );
                                    }
                                }
                            }
                            Err(e) => {
                                tracing::warn!(
                                    error = %e,
                                    "tending TTL sweep: failed to acquire DB connection (recoverable next tick)"
                                );
                            }
                        }
                    }
                    _ = sweep_shutdown.recv() => {
                        tracing::debug!("tending TTL sweep task: shutdown signal received, exiting");
                        break;
                    }
                }
            }
        });
        info!("Tending TTL sweep task started (5-min interval, shutdown-aware)");
    }

    // ── Rung 5: the release-adoption controller ───────────────────────────────
    //
    // Spec §6 (`2026-09-01-runtime-artifacts-elected-content-design.md`). The
    // controller resolves each followed channel's canonical head through THIS
    // node's own conductor (I1), verifies the release against this node's
    // installed reality, and — for a channel whose runtime-config mode says
    // `apply` — routes it to the vehicle its artifact class names.
    //
    // Wired LAST on purpose: every dependency it takes is something an earlier
    // stage established (the blob store, the conductor bridges, the admin
    // websocket, the declared-stakes resolver), and it must never be the reason
    // one of them is constructed. `watch::spawn` is a no-op when
    // the declared follow set names nothing, which is the default — so a node
    // that follows no channel pays exactly nothing for this block.
    {
        use elohim_storage::services::release_adoption::{apply, watch};

        // Staging root for verified artifact bytes and the exe slot: the node's
        // OWN storage dir, which is already per-node and already durable. On the
        // local mesh `hc-mesh.sh` sets `STORAGE_DIR=$MESH_DIR/<peer>`, so this
        // resolves to `$MESH_DIR/<peer>/release-adoption/slot/…` — per-peer by
        // construction rather than by reading an env var the mesh never exports
        // to the process (`MESH_DIR` and the peer name are script-local there;
        // deriving the path from either would have been a guess that silently
        // collapses every peer onto one slot).
        // `ELOHIM_RELEASE_STAGING_ROOT` overrides for an operator who wants the
        // slot somewhere else.
        let staging_root = match std::env::var("ELOHIM_RELEASE_STAGING_ROOT") {
            Ok(explicit) if !explicit.trim().is_empty() => std::path::PathBuf::from(explicit),
            _ => config.storage_dir.join("release-adoption"),
        };

        // Same admin-connection resolution as POST /admin/coordinators/sync:
        // the embedded conductor's handle, else any live external-conductor
        // bridge. The external path is load-bearing for a split-conductor or
        // local-mesh peer, which receives coordinator hot-swaps by no other
        // route. A closure, because it is asked again when a late lamad bridge
        // lands (below): an external conductor's admin handle exists only once
        // some role has connected.
        let adoption_admin = {
            let embedded = agent_info_admin_ws.clone();
            let registry = hc_registry_for_http.clone();
            move || {
                embedded
                    .as_deref()
                    .cloned()
                    .or_else(|| registry.as_ref().and_then(|r| r.any_admin_websocket()))
            }
        };
        let hc_for_adoption = hc_registry_for_http.as_ref().and_then(|r| r.lamad_client());

        // Everything conductor-touching in the controller — head reads, the
        // soak attestor, installed reality, the conductor vehicles and the
        // lineage revert/sunset arms — is fixed by the lamad bridge and admin
        // handle present when it is BUILT. So the build is a closure: run now
        // with what boot has, and again, whole, if the bridge lands later.
        let build_controller = {
            let app_id = args.app_id.clone();
            let agent_pubkey = args.agent_pubkey.clone();
            let lineage_roles = std::sync::Arc::clone(&lineage_roles);
            let registry = hc_registry_for_http.clone();
            let lineage_bridge = lineage_bridge.clone();
            let db_pool = db_pool.clone();
            let content_events = content_events_for_adoption.clone();
            let stakes_resolver = reconcile_stakes_resolver.clone();
            let staging_root = staging_root.clone();
            let blob_store = blob_store.clone();
            #[cfg(feature = "p2p")]
            let p2p_handle = p2p_node.as_ref().map(|n| n.handle());
            let config = config.clone();
            move |hc_for_adoption: Option<Arc<elohim_storage::HcClient>>,
                  admin_for_adoption: Option<holochain_client::AdminWebsocket>|
                  -> watch::AdoptionController {
                // The vehicles. Each is registered ONLY when the machinery it routes to
                // actually exists on this node — an unregistered class refuses
                // `no_vehicle_for_class`, which is the honest answer, rather than
                // failing at the moment of apply with something that reads like a bug.
                let mut vehicles = apply::ApplyRegistry::new();
                // Task 13a: the lineage vehicle doubles as the revert seam, so it is
                // captured here and handed to the controller below.
                let mut lineage_reverter: Option<
                    std::sync::Arc<
                        dyn elohim_storage::services::release_adoption::revert::LineageReverter,
                    >,
                > = None;
                // Task 14b: and as the sunset seam, for the same reason — the object
                // that opened a window is the only one that can name its side app.
                let mut lineage_sunsetter: Option<
                    std::sync::Arc<
                        dyn elohim_storage::services::release_adoption::sunset::LineageSunsetter,
                    >,
                > = None;
                if let Some(ref admin) = admin_for_adoption {
                    vehicles = vehicles
                        .with(std::sync::Arc::new(apply::CoordinatorBundleVehicle::new(
                            admin.clone(),
                            app_id.clone(),
                        )))
                        .with(std::sync::Arc::new(apply::HappBundleVehicle::new(
                            admin.clone(),
                            app_id.clone(),
                        )));
                    // Rung 6. Registered only alongside the other conductor-touching
                    // vehicles AND only when a registry exists to dial the side app
                    // through — a lineage apply that could install v2 but never
                    // connect to it would leave a side app it can neither carry into
                    // nor account for. Unregistered, `happ-lineage` refuses
                    // `no_vehicle_for_class`, which is the honest answer.
                    if let Some(ref registry) = registry {
                        let mut vehicle = apply::HappLineageVehicle::new(
                            admin.clone(),
                            app_id.clone(),
                            std::sync::Arc::clone(&lineage_roles),
                            std::sync::Arc::clone(registry),
                        );
                        // Task 13a: a revert drops the trailing sweep's cursors for
                        // the reverted role — they are ordinals into a view of the
                        // side app the revert has just disabled.
                        if let Some(ref bridge) = lineage_bridge {
                            vehicle = vehicle.with_bridge(std::sync::Arc::clone(bridge)
                            as std::sync::Arc<
                                dyn elohim_storage::services::release_adoption::revert::RoleSweepState,
                            >);
                        }
                        // Kept beside the registry rather than only inside it: Task
                        // 13a's revert arm needs the SAME object that opens a window
                        // to close it, so the two halves cannot derive different side
                        // app ids.
                        let vehicle = std::sync::Arc::new(vehicle);
                        lineage_reverter = Some(std::sync::Arc::clone(&vehicle)
                        as std::sync::Arc<
                            dyn elohim_storage::services::release_adoption::revert::LineageReverter,
                        >);
                        lineage_sunsetter = Some(std::sync::Arc::clone(&vehicle)
                        as std::sync::Arc<
                            dyn elohim_storage::services::release_adoption::sunset::LineageSunsetter,
                        >);
                        vehicles = vehicles.with(vehicle);
                    }
                }
                if elohim_storage::runtime_config::config_path().is_some() {
                    vehicles = vehicles.with(std::sync::Arc::new(apply::ConfigEprVehicle::new()));
                }
                // Slice 2 (elected-content spec §12.8): the app-mount pointer vehicle.
                // Registered wherever there are content rows to point — it touches no
                // conductor, only the slug rows its release binds, and only those
                // whose own metadata names the channel. Without a pool `app-bundle`
                // refuses `no_vehicle_for_class`, the honest answer.
                if let Some(ref pool) = db_pool {
                    vehicles = vehicles.with(std::sync::Arc::new(apply::AppBundleVehicle::new(
                        pool.clone(),
                        elohim_storage::db::AppContext::default_lamad(),
                        content_events.clone(),
                    )));
                }
                // The storage-binary vehicle is registered on every node and refuses at
                // APPLY time on the declared stakes — deliberately, so the refusal is a
                // typed, reported `binary_stakes_not_simulacra` rather than an absence
                // an operator has to infer. Fail-closed either way: with no declared
                // stakes the resolver answers Bootstrap and the gate stays shut.
                {
                    let stakes: std::sync::Arc<
                        dyn elohim_storage::trust::StakesResolver + Send + Sync,
                    > = match stakes_resolver.clone() {
                        Some(resolver) => resolver,
                        None => std::sync::Arc::new(
                            elohim_storage::trust::FixedStakesResolver::bootstrap_default(),
                        ),
                    };
                    vehicles = vehicles.with(std::sync::Arc::new(
                        apply::StorageBinaryVehicle::new(staging_root.clone(), stakes, "lamad"),
                    ));
                }

                // The artifact source. The local blob store is the floor and the fast
                // path; when this node has a libp2p plane AND a pool to finalize
                // through, it is WRAPPED so a local miss becomes one bounded peer pull
                // through the same `race_fetch` helper `GET /blob/{hash}` and the
                // custody controller already use. Without either, the local-only source
                // stands exactly as before — `artifact_unavailable` stays transient and
                // the next sweep asks again.
                let local_artifacts: std::sync::Arc<dyn watch::ArtifactSource> =
                    std::sync::Arc::new(watch::BlobStoreArtifactSource::new(blob_store.clone()));
                #[cfg(feature = "p2p")]
                let artifacts: std::sync::Arc<dyn watch::ArtifactSource> = match (
                    p2p_handle.clone(),
                    db_pool.clone(),
                ) {
                    (Some(handle), Some(pool)) => {
                        let command_tx = handle.command_sender();
                        let peers: std::sync::Arc<
                            dyn elohim_storage::p2p::reconcile_peers::ReconcilePeers,
                        > = std::sync::Arc::new(handle);
                        info!("  Release adoption: peer-pull artifact source wired (libp2p)");
                        std::sync::Arc::new(
                        elohim_storage::services::release_adoption::artifact_pull::PeerPullArtifactSource::new(
                            local_artifacts.clone(),
                            std::sync::Arc::new(
                                elohim_storage::services::release_adoption::artifact_pull::RaceFetchPuller::new(
                                    command_tx,
                                    peers,
                                    pool,
                                    blob_store.clone(),
                                    // The `serve-blob` receiver: the canonical
                                    // agent identity when we have one, the
                                    // transport id only as a fallback — the same
                                    // preference `RaceFetchKicker` applies.
                                    agent_pubkey
                                        .clone()
                                        .or_else(|| {
                                            hc_for_adoption.as_ref().map(|hc| hc.agent_key_uhcak())
                                        })
                                        .or_else(|| config.self_cid.clone())
                                        .unwrap_or_default(),
                                    &config,
                                ),
                            ),
                        ),
                    )
                    }
                    _ => local_artifacts.clone(),
                };
                #[cfg(not(feature = "p2p"))]
                let artifacts: std::sync::Arc<dyn watch::ArtifactSource> = local_artifacts.clone();

                let mut controller = watch::AdoptionController::new(staging_root.clone())
                    .with_artifact_source(artifacts)
                    .with_apply_vehicles(std::sync::Arc::new(vehicles));
                // Rung 6's path evidence pairs the commitment's DHT body with its
                // PROJECTED lifecycle (`state`/`revoked_at`), which lives here.
                if let Some(ref pool) = db_pool {
                    controller = controller.with_db(pool.clone());
                }
                if let Some(hc) = hc_for_adoption.clone() {
                    controller = controller.with_conductor(hc.clone());
                    // T5's rail. Requires a conductor to author through, so it is
                    // wired here and nowhere else; without it an apply is un-attested
                    // rather than falsely attested.
                    controller = controller.with_soak_attestor(std::sync::Arc::new(
                        apply::SoakAttestor::from_runtime(
                            hc.clone(),
                            &config,
                            agent_pubkey.clone().unwrap_or_else(|| hc.agent_key_uhcak()),
                            0,
                            // The RUNNING binary's own build info — never a pin tag.
                            // Re-read here rather than threaded from the startup line
                            // because it is a compile-time constant read, and a
                            // thread-through across the runtime boundary would be a
                            // second place for it to go stale.
                            &elohim_compute::BuildInfo::new("elohim-storage"),
                        ),
                    ));
                }
                if let Some(ref admin) = admin_for_adoption {
                    controller = controller.with_installed_reality(std::sync::Arc::new(
                        watch::PassportInstalledReality {
                            admin_websocket: Some(admin.clone()),
                            app_id: app_id.clone(),
                        },
                    ));
                }
                // **Task 13a (Station 7) — the revert arm.** Both halves or neither:
                // `lineage_roles` names which windows are open, and the lineage
                // vehicle is the only thing that may close one. Absent a vehicle (no
                // conductor admin, or no client registry) the arm stays dark, which is
                // correct — a node that could not have crossed has no window to
                // revert.
                if let Some(reverter) = lineage_reverter {
                    controller = controller
                        .with_lineage_revert(std::sync::Arc::clone(&lineage_roles), reverter);
                }
                // **Task 14b (Station 8) — the sunset arm.** Wired beside the revert
                // arm and gated on the same vehicle. It additionally needs the
                // resolver the line above supplies, so a sunsetter without a revert
                // arm is inert rather than dangerous — and the arm itself never seals
                // without an active path, an active sunset commitment naming it, and
                // this peer's own carry complete.
                if let Some(sunsetter) = lineage_sunsetter {
                    controller = controller.with_lineage_sunset(sunsetter);
                }
                controller
            }
        };
        let controller = build_controller(hc_for_adoption.clone(), adoption_admin());

        // Boot order (alpha, 2026-11-08): on a cold fleet storage boots before
        // its conductor has installed the app, so `lamad` is not connected
        // yet. Before this the controller kept that boot-time `None` for the
        // life of the process — a permanent `conductor_unavailable`, and both
        // doorways serving "App not found" for every release-channel app. Now,
        // when a registry exists, wait for the SUPERVISED handle (it is the one
        // the supervisor re-mints after a conductor restart) and hand the
        // running loop the same build wired through it. Until then every
        // followed channel reports the transient `conductor_unavailable`,
        // which the CI release stage reads as pending.
        let late_wiring = match (&hc_for_adoption, hc_registry_for_http.clone()) {
            (None, Some(registry)) => {
                let (wired_tx, wired_rx) = tokio::sync::oneshot::channel();
                let acquire_shutdown = shutdown_tx.subscribe();
                info!(
                    "release-adoption: lamad conductor bridge not connected at boot — waiting \
                     for it; followed channels report conductor_unavailable until it lands"
                );
                tokio::spawn(async move {
                    // `None` only on shutdown.
                    let Some(hc) = registry.supervised_client("lamad", acquire_shutdown).await
                    else {
                        return;
                    };
                    info!(
                        "release-adoption: lamad conductor bridge acquired — wiring the \
                         controller through it"
                    );
                    if wired_tx
                        .send(build_controller(Some(hc), adoption_admin()))
                        .is_err()
                    {
                        warn!("release-adoption: controller loop gone before the late wiring");
                    }
                });
                Some(wired_rx)
            }
            _ => None,
        };

        // Release retention: the latest releases of each followed channel are
        // kept, older ones' bytes are let go from every store that holds them.
        if let Some(ref pool) = db_pool {
            use elohim_storage::services::release_adoption::retention;
            let mut sweeper = retention::RetentionSweeper::new(
                pool.clone(),
                blob_store.clone(),
                staging_root.clone(),
            )
            .with_self_cid(config.self_cid.clone())
            .with_self_agent_cid(
                hc_registry_for_http
                    .as_ref()
                    .and_then(|r| r.lamad_client())
                    .map(|hc| hc.agent_key_uhcak()),
            );
            if let Some(ref cache) = extraction_cache {
                sweeper = sweeper.with_extraction_cache(Arc::clone(cache));
            }
            #[cfg(feature = "p2p-iroh")]
            if let Some(iroh_blobs) = iroh_blob_store_for_http.clone() {
                sweeper = sweeper.with_iroh_store(iroh_blobs);
            }
            retention::spawn(sweeper);
        }

        if watch::spawn_late_bound(controller, late_wiring) {
            info!(
                staging_root = %staging_root.display(),
                slot = %apply::slot_path(&staging_root).display(),
                "release-adoption controller spawned"
            );
        }
    }

    // Coordinator staleness as a standing reading (coordinator-acceptance-
    // tightening-contract items 5-6; hosted-app-coordinator-coverage-gaps gap
    // 1). A slow pass of ONE `list_apps` call that reads only apps it has not
    // seen against the last applied bundle — so a person provisioned after a
    // coordinator-only release is brought to it — and publishes aggregate
    // gauges. Off the readiness path; its first pass waits one interval. The
    // boot bundle is this node's only on an embedded conductor; an external-
    // conductor peer measures against a persisted bundle once one is applied.
    {
        use elohim_storage::coordinator_standing::{
            self as standing, HcStatementContractReader, StatementContractReader,
        };
        let embedded_admin = agent_info_admin_ws.clone();
        let admin_registry = hc_registry_for_http.clone();
        let reader_registry = hc_registry_for_http.clone();
        standing::spawn(standing::StandingInputs {
            own_app: args.app_id.clone(),
            boot_happ_path: args.embedded_conductor.then(|| args.happ_path.clone()),
            admin: Arc::new(move || {
                embedded_admin.as_deref().cloned().or_else(|| {
                    admin_registry
                        .as_ref()
                        .and_then(|r| r.any_admin_websocket())
                })
            }),
            reader: Arc::new(move || {
                reader_registry
                    .as_ref()
                    .and_then(|r| r.lamad_client())
                    .map(|hc| {
                        Arc::new(HcStatementContractReader::new(hc))
                            as Arc<dyn StatementContractReader>
                    })
            }),
        });
    }

    // Durable correction discovery runs independently of direct notifications.
    // FeedbackNotify is read per send by back_prop::direct_notify_enabled;
    // disabling that accelerant must never disable this bounded sweep.
    if let (Some(pool), Some(hc)) = (
        db_pool.as_ref(),
        hc_registry_for_http.as_ref().and_then(|r| r.lamad_client()),
    ) {
        use elohim_storage::services::feedback_projector::{
            self, conductor::ConductorReader, FeedbackProjector, PinnedPolicy,
        };
        let evaluator = hc.agent_pub_key();
        let policy = PinnedPolicy::default();
        feedback_projector::cutover_standing_view(&mut *pool.get()?, &evaluator, &policy)?;
        feedback_projector::spawn(FeedbackProjector::new(
            pool.clone(),
            Arc::new(ConductorReader(hc)),
            evaluator,
            policy,
        ));
        info!("feedback projector spawned");
    }

    // ── Station 6: the trailing lineage bridge sweep ──────────────────────────
    //
    // The apply vehicle above crosses THIS peer's own chain once, when a window
    // opens. Its neighbours keep authoring on v1 for as long as the window is
    // open, and those records reach v2 only if somebody held-carries them. This
    // ticker is that somebody.
    //
    // Spawned OUTSIDE the release-adoption block on purpose: a window can be
    // open on a node whose adoption controller never armed (an operator-driven
    // crossing, a fixture, a peer with no artifact source), and a courier that
    // only sweeps where a controller happens to be running is a courier that
    // silently stops.
    //
    // It idles at zero conductor cost while no window is open — the first thing
    // a tick reads is the in-process `LineageRoles` snapshot.
    if let Some(bridge) = lineage_bridge {
        bridge.spawn(shutdown_tx.subscribe());
    }

    // ── Task 32: the per-space partition probe ───────────────────────────────
    //
    // Spawned beside the bridge sweep and for the same reason: a partition is
    // not scoped to an open window, and a probe that only ran where a
    // controller happened to be armed is a probe that goes quiet exactly when
    // it is needed. It classifies nothing for the first `boot_grace`, needs two
    // samples to say anything, and writes to `/version` under
    // `passport.lineage.partition`.
    if let Some(probe) = partition_probe {
        Arc::clone(&probe).spawn(shutdown_tx.subscribe());
    }

    info!("Press Ctrl+C to stop.");

    // Handle shutdown signal
    // Create P2P shutdown channel
    #[cfg(feature = "p2p")]
    let p2p_shutdown_rx = p2p_node
        .as_ref()
        .map(|node| node.shutdown_sender().subscribe());

    let shutdown = async {
        tokio::signal::ctrl_c().await.ok();
        info!("Shutting down...");
    };

    // Start the P2P node immediately before entering the event loop.
    // This shrinks the window between queuing bootstrap dials and polling
    // the swarm to near-zero. Decoupled from the shutdown-channel guard
    // below so that a missing shutdown channel cannot silently skip start().
    #[cfg(feature = "p2p")]
    if let Some(ref node) = p2p_node {
        if let Err(e) = node.start().await {
            error!(error = %e, "Failed to start P2P node");
            return Err(e.into());
        }
        info!("P2P node started — dials queued, event loop about to poll");
    }

    // Run HTTP server (and optionally P2P) with graceful shutdown
    #[cfg(feature = "p2p")]
    {
        if let (Some(node), Some(shutdown_rx)) = (p2p_node.as_ref(), p2p_shutdown_rx) {
            tokio::select! {
                result = http_server.run() => {
                    if let Err(e) = result {
                        error!(error = %e, "HTTP server error");
                    }
                }
                _ = node.run(shutdown_rx) => {
                    info!("P2P node stopped");
                }
                _ = shutdown => {
                    // Signal P2P to stop
                    if let Some(ref node) = p2p_node {
                        let _ = node.shutdown_sender().send(());
                    }
                }
            }
        } else {
            tokio::select! {
                result = http_server.run() => {
                    if let Err(e) = result {
                        error!(error = %e, "HTTP server error");
                    }
                }
                _ = shutdown => {}
            }
        }
    }

    #[cfg(not(feature = "p2p"))]
    {
        tokio::select! {
            result = http_server.run() => {
                if let Err(e) = result {
                    error!(error = %e, "HTTP server error");
                }
            }
            _ = shutdown => {}
        }
    }

    // Signal all graceful-shutdown subscribers (import handler, PeerStatus
    // heartbeat). A single broadcast fans out to every subscriber so the
    // heartbeat publishes its final `leaving` snapshot in parallel with the
    // import handler draining.
    let _ = shutdown_tx.send(());
    if let Some(handle) = import_handle {
        let _ = handle.await;
    }
    if let Some(handle) = presence_drain {
        let bound = elohim_storage::services::presence_recovery::PRESENCE_SHUTDOWN_DRAIN_BOUND;
        match tokio::time::timeout(bound, handle).await {
            Ok(Ok(())) => {}
            Ok(Err(join_error)) => warn!(
                error = %join_error,
                panicked = join_error.is_panic(),
                "presence recovery driver task ended abnormally (panic or cancellation) before \
                 finishing its shutdown drain — any cell probes it had offered were abandoned"
            ),
            Err(_) => warn!(
                bound_secs = bound.as_secs(),
                "presence recovery did not finish draining its offered cell probes within the \
                 shutdown bound — abandoning them; the conductor may still be running those calls"
            ),
        }
    }

    // Print stats before exit
    let stats = blob_store.stats();
    info!(
        blobs = stats.total_blobs,
        bytes = stats.total_bytes,
        "Final storage stats"
    );

    Ok(())
}

/// RAII single-flight release for the projection-reconcile heal leg. Dropping it
/// stores `false` into the shared in-flight flag, so the slot is released on
/// normal completion, panic-unwind, AND task cancellation. A manual store after
/// the heal `.await` would leak the flag (stick `true` for the process lifetime)
/// if the heal panicked at any await — silently freezing every future heal tick.
struct HealFlag(std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Drop for HealFlag {
    fn drop(&mut self) {
        self.0.store(false, std::sync::atomic::Ordering::Release);
    }
}

#[cfg(test)]
mod heal_flag_tests {
    use super::HealFlag;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    #[test]
    fn drop_releases_flag() {
        let flag = Arc::new(AtomicBool::new(true));
        {
            let _guard = HealFlag(flag.clone());
            assert!(
                flag.load(Ordering::Acquire),
                "flag stays true while the guard is alive"
            );
        }
        assert!(
            !flag.load(Ordering::Acquire),
            "dropping the guard must release the single-flight flag"
        );
    }

    #[tokio::test]
    async fn panic_in_task_still_releases_flag() {
        let flag = Arc::new(AtomicBool::new(true));
        let task_flag = flag.clone();
        let handle = tokio::spawn(async move {
            let _guard = HealFlag(task_flag);
            // Panic while holding the guard (stands in for a run_heal panic at an
            // await) — unwind must still run Drop and release the flag.
            panic!("simulated run_heal panic at await");
        });
        let joined = handle.await;
        assert!(joined.is_err(), "task should have panicked (JoinError)");
        assert!(
            !flag.load(Ordering::Acquire),
            "panic-unwind must release the single-flight flag via Drop"
        );
    }
}
