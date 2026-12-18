//! elohim-node: Always-on infrastructure runtime for the Elohim Protocol
//!
//! This daemon runs on family hardware (plug-and-play nodes in a rack) and provides:
//! - Device-to-node sync (phones, laptops → family node)
//! - Cluster-to-cluster sync (family → family)
//! - Backup and replication based on reach levels
//! - Cluster orchestration via the pod module
//!
//! See README.md and ARCHITECTURE.md for details.

mod config;
mod dashboard;
mod elohim_service;
mod network;
mod pod;
mod update;

mod api;
mod cluster;
mod p2p;
mod storage;
mod sync;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use clap::Parser;
use tokio::sync::{mpsc, Mutex, RwLock};
use tracing::{error, info};

use config::Config;
use dashboard::{create_router, DashboardState};
use pod::{Pod, PodConfig};

#[derive(Parser)]
#[command(name = "elohim-node")]
#[command(about = "Always-on infrastructure runtime for the Elohim Protocol")]
struct Cli {
    /// Path to configuration file
    #[arg(short, long, default_value = "elohim-node.toml")]
    config: String,

    /// Data directory
    #[arg(short, long, env = "ELOHIM_DATA_DIR")]
    data_dir: Option<String>,

    /// Node ID (overrides config file)
    #[arg(long, env = "ELOHIM_NODE_ID")]
    node_id: Option<String>,

    /// Cluster name (overrides config file)
    #[arg(long, env = "ELOHIM_CLUSTER_NAME")]
    cluster_name: Option<String>,

    /// Enable Bitswap block exchange protocol
    #[arg(long, env = "ENABLE_BITSWAP")]
    enable_bitswap: bool,

    /// Pod subcommand for manual operations
    #[command(subcommand)]
    pod_cmd: Option<pod::cli::PodCommands>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Initialize tracing
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("elohim_node=info".parse()?),
        )
        .init();

    let cli = Cli::parse();

    info!("Starting elohim-node");
    info!("Config file: {}", cli.config);

    // Load or create default config
    let mut config = if std::path::Path::new(&cli.config).exists() {
        let content = std::fs::read_to_string(&cli.config)?;
        toml::from_str(&content)?
    } else {
        info!("Config file not found, using defaults");
        Config::default()
    };

    // Apply CLI overrides
    if let Some(node_id) = cli.node_id {
        config.node.id = node_id;
    }
    if let Some(cluster_name) = cli.cluster_name {
        config.node.cluster_name = cluster_name;
    }
    if let Some(data_dir) = cli.data_dir {
        config.node.data_dir = PathBuf::from(data_dir);
    }
    if cli.enable_bitswap {
        config.bitswap.enabled = true;
    }

    info!("Node ID: {}", config.node.id);
    info!("Cluster: {}", config.node.cluster_name);
    info!("Data dir: {}", config.node.data_dir.display());

    // Handle pod subcommand if present
    if let Some(pod_cmd) = cli.pod_cmd {
        let pod_config = PodConfig {
            enabled: config.pod.enabled,
            decision_interval_secs: config.pod.decision_interval_secs,
            rules_file: config.pod.rules_file.clone(),
            dry_run: config.pod.dry_run,
        };

        let mut pod = Pod::new(config.node.id.clone(), pod_config);

        let result = pod::cli::execute_command(&mut pod, pod_cmd).await;

        match result {
            Ok(output) => {
                println!("{}", output);
                return Ok(());
            }
            Err(e) => {
                eprintln!("Error: {}", e);
                std::process::exit(1);
            }
        }
    }

    // Create dashboard state
    let dashboard_state = Arc::new(RwLock::new(DashboardState::new(config.clone())));

    // Create pod instance
    let pod_config = PodConfig {
        enabled: config.pod.enabled,
        decision_interval_secs: config.pod.decision_interval_secs,
        rules_file: config.pod.rules_file.clone(),
        dry_run: config.pod.dry_run,
    };
    let pod = Arc::new(RwLock::new(Pod::new(config.node.id.clone(), pod_config)));

    // Start pod in background
    if config.pod.enabled {
        let pod_clone = pod.clone();
        tokio::spawn(async move {
            let mut pod = pod_clone.write().await;
            if let Err(e) = pod.start().await {
                tracing::error!(error = %e, "Pod failed to start");
            }
        });
        info!("Pod started in background");
    } else {
        info!("Pod is disabled");
    }

    // --- Blob Store ---
    // Initialize shared blob store (used by P2P and storage HTTP server)
    let data_dir = &config.node.data_dir;
    let blob_dir = config
        .storage
        .blob_dir
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join("blobs"));
    let blob_store = Arc::new(
        elohim_storage::BlobStore::new(&blob_dir)
            .await
            .expect("Failed to initialize blob store"),
    );
    info!(path = %blob_dir.display(), "Blob store initialized");

    // --- P2P Layer ---
    // Build unified libp2p swarm with node + storage + bitswap protocols
    match p2p::build_swarm(&config.p2p, data_dir, blob_store.clone(), &config.bitswap) {
        Ok(swarm) => {
            info!(peer_id = %swarm.local_peer_id(), "P2P swarm built");
            if config.bitswap.enabled {
                info!("Bitswap block exchange enabled");
            }

            // Create sync engine
            let engine = Arc::new(Mutex::new(
                sync::SyncEngine::new(data_dir).expect("Failed to initialize sync engine"),
            ));

            // Create sync coordinator
            let coordinator =
                sync::SyncCoordinator::new(engine.clone(), config.sync.sync_interval_ms);

            // Channels between swarm event loop and coordinator
            let (swarm_event_tx, swarm_event_rx) = mpsc::channel(256);
            let (swarm_cmd_tx, _swarm_cmd_rx) =
                mpsc::channel::<sync::coordinator::SwarmCommand>(256);

            // Spawn swarm event loop
            let swarm_handle = swarm;
            tokio::spawn(async move {
                swarm_handle.run(swarm_event_tx).await;
            });

            // Spawn coordinator
            tokio::spawn(async move {
                coordinator.run(swarm_event_rx, swarm_cmd_tx).await;
            });

            info!("P2P sync layer started");
        }
        Err(e) => {
            error!(error = %e, "Failed to build P2P swarm, running without P2P");
        }
    }

    // --- Storage HTTP Server ---
    // Serve the storage HTTP API (doorway/Tauri connect here)
    let storage_http_port = config.storage.http_port;
    let blob_store_http = blob_store.clone();
    tokio::spawn(async move {
        let addr = SocketAddr::from(([0, 0, 0, 0], storage_http_port));
        info!(%addr, "Storage HTTP server listening");
        // TODO: Initialize full HttpServer with ContentDb, services, etc.
        // For now, start a minimal blob-serving endpoint.
        let app = axum::Router::new().route(
            "/blob/{hash}",
            axum::routing::get({
                let store = blob_store_http.clone();
                move |axum::extract::Path(hash): axum::extract::Path<String>| {
                    let store = store.clone();
                    async move {
                        let Ok(cid) = elohim_epr::address::ByteCid::parse(&hash) else {
                            return axum::response::Response::builder()
                                .status(400)
                                .body(axum::body::Body::from("invalid byte cid"))
                                .unwrap();
                        };
                        match store.get(&cid).await {
                            Ok(data) => axum::response::Response::builder()
                                .header("content-type", "application/octet-stream")
                                .body(axum::body::Body::from(data))
                                .unwrap(),
                            Err(_) => axum::response::Response::builder()
                                .status(404)
                                .body(axum::body::Body::from("not found"))
                                .unwrap(),
                        }
                    }
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
        if let Err(e) = axum::serve(listener, app).await {
            tracing::error!(error = %e, "Storage HTTP server failed");
        }
    });

    // --- Elohim Agent Service ---
    // Initialize AI agent service with admission control and REA accounting.
    // Training-wheels phase: MockBackend, no live LLM required.
    let elohim_init_config = elohim_service::AgentInitConfig {
        node_id: config.node.id.clone(),
        ..Default::default()
    };

    let elohim_state = match elohim_service::initialize_agent_service(elohim_init_config).await {
        Ok(state) => {
            info!("Elohim agent service initialized");
            Some(Arc::new(state))
        }
        Err(e) => {
            error!(error = %e, "Failed to initialize Elohim agent service, running without it");
            None
        }
    };

    // Create dashboard router with pod
    let mut app = create_router(dashboard_state);

    // Merge elohim invoke/health routes if agent service initialized
    if let Some(elohim_state) = elohim_state {
        let elohim_router = axum::Router::new()
            .route(
                "/elohim/invoke",
                axum::routing::post(elohim_service::handle_invoke),
            )
            .route(
                "/elohim/health",
                axum::routing::get(elohim_service::handle_health),
            )
            .with_state(elohim_state);

        app = app.merge(elohim_router);
        info!("Elohim invoke/health routes registered");
    }

    // Prometheus text exposition (distinct from the JSON `/api/metrics` dashboard route).
    app = app.route("/metrics", axum::routing::get(prometheus_metrics));

    // Bind to HTTP port
    let addr = SocketAddr::from(([0, 0, 0, 0], config.api.http_port));
    info!("Dashboard listening on http://{}", addr);

    // Start server
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}

/// `GET /metrics`: Prometheus text. `gather_text()` already carries the libp2p
/// section (storage feature `p2p`); appending it again would duplicate every TYPE
/// line and break the scrape.
async fn prometheus_metrics() -> impl axum::response::IntoResponse {
    (
        [(
            axum::http::header::CONTENT_TYPE,
            "text/plain; version=0.0.4",
        )],
        elohim_storage::metrics::gather_text(),
    )
}

#[cfg(test)]
mod metrics_route_tests {
    use super::*;
    use axum::response::IntoResponse;

    #[tokio::test]
    async fn prometheus_metrics_serves_libp2p_once() {
        let resp = prometheus_metrics().await.into_response();
        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        assert_eq!(
            resp.headers()[axum::http::header::CONTENT_TYPE],
            "text/plain; version=0.0.4"
        );
        let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(body.contains("libp2p_swarm_dial_attempt_total"), "{body}");
        let mut seen = std::collections::HashSet::new();
        for line in body.lines().filter(|l| l.starts_with("# TYPE ")) {
            assert!(seen.insert(line.to_string()), "duplicate: {line}");
        }
    }
}
