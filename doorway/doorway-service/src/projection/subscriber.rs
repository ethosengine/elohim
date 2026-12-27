//! Signal Subscriber — connects to Holochain conductor for real-time signals.
//!
//! Subscribes to the conductor's app WebSocket interface and receives
//! post_commit signals from the DNA, feeding them to the Projection Engine.
//!
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use tokio::sync::broadcast;
use tokio::time::sleep;
use tracing::{debug, error, info};

use super::engine::ProjectionSignal;

// =============================================================================
// CacheSignal Support - for warm_cache and doorway-client signals
// =============================================================================

/// CacheSignal from doorway-client crate
/// Used by warm_cache to pre-populate doorway cache
#[derive(Debug, Clone, Deserialize)]
pub struct CacheSignal {
    pub signal_type: CacheSignalType,
    pub doc_type: String,
    pub doc_id: String,
    #[serde(default)]
    pub data: Option<serde_json::Value>,
    #[serde(default)]
    pub ttl_secs: Option<u64>,
    #[serde(default)]
    pub public: bool,
    #[serde(default)]
    pub reach: Option<String>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum CacheSignalType {
    Upsert,
    Delete,
    Invalidate,
}

/// DoorwaySignal wrapper from doorway-client crate
#[derive(Debug, Clone, Deserialize)]
pub struct DoorwaySignal {
    pub namespace: String,
    pub payload: CacheSignal,
}

// =============================================================================
// InfrastructureSignal Support - for ContentServer endpoint registration
// =============================================================================

/// Storage endpoint from infrastructure DNA
#[derive(Debug, Clone, Deserialize)]
pub struct StorageEndpointData {
    pub url: String,
    pub protocol: String,
    pub priority: u8,
}

/// ContentServer data from infrastructure DNA
#[derive(Debug, Clone, Deserialize)]
pub struct ContentServerData {
    pub content_cid: String,
    pub capability: String,
    pub serve_url: Option<String>,
    #[serde(default)]
    pub endpoints: Vec<StorageEndpointData>,
    pub online: bool,
    pub priority: u8,
    pub region: Option<String>,
    pub bandwidth_mbps: Option<u32>,
    pub registered_at: u64,
    pub last_heartbeat: u64,
}

/// Infrastructure signals from infrastructure DNA
/// Used by doorway to register content server endpoints for fallback fetching
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", content = "payload")]
pub enum InfrastructureSignal {
    /// ContentServer was registered or updated
    ContentServerCommitted {
        action_hash: String,
        entry_hash: String,
        server: ContentServerData,
        author: String,
    },
    // Other infrastructure signals (doorway heartbeats, etc.) can be added here
    // but we only care about ContentServerCommitted for blob routing
}

impl CacheSignal {
    /// Convert CacheSignal to ProjectionSignal format
    ///
    /// For cache warming, we don't have action_hash/author from the original
    /// commit, so we use placeholder values. The data is still valid and
    /// comes from the authoritative Holochain DHT.
    pub fn to_projection_signal(self) -> ProjectionSignal {
        let action = match self.signal_type {
            CacheSignalType::Upsert => "commit".to_string(),
            CacheSignalType::Delete => "delete".to_string(),
            CacheSignalType::Invalidate => "invalidate".to_string(),
        };

        ProjectionSignal {
            doc_type: self.doc_type,
            action,
            id: self.doc_id,
            data: self.data.unwrap_or(serde_json::Value::Null),
            // Placeholder values for cache-only signals
            // These signals come from warm_cache which reads from DHT
            // but doesn't have the original action metadata
            action_hash: "cache-warm".to_string(),
            entry_hash: None,
            author: "cache-warm".to_string(),
            search_tokens: vec![],
            invalidates: vec![],
            ttl_secs: self.ttl_secs,
        }
    }
}

/// Holochain WebSocket message types
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum HolochainMessage {
    /// Signal from a zome
    Signal {
        cell_id: Vec<Vec<u8>>,
        signal: JsonValue,
    },
    /// Response to a request
    Response { id: u64, data: JsonValue },
}

/// Signal from Holochain conductor (app interface format)
#[derive(Debug, Clone, Deserialize)]
pub struct AppSignal {
    /// The cell that emitted the signal
    #[serde(default)]
    pub cell_id: Option<Vec<Vec<u8>>>,
    /// The signal payload (our ProjectionSignal)
    pub signal: JsonValue,
}

/// Subscriber configuration
#[derive(Clone)]
pub struct SubscriberConfig {
    /// Conductor admin WebSocket URL (for requesting auth tokens)
    pub admin_url: String,
    /// Conductor app WebSocket URL (for receiving signals)
    pub app_url: String,
    /// Installed app ID to authenticate as
    pub installed_app_id: String,
    /// Token expiry in seconds (0 = no expiry)
    pub token_expiry_seconds: u64,
    /// Reconnection delay on disconnect
    pub reconnect_delay: Duration,
    /// Maximum reconnection attempts (0 = infinite)
    pub max_reconnect_attempts: u32,
    /// Ping interval for keepalive
    pub ping_interval: Duration,
    /// Storage URL for cache stream warm-up on reconnect
    pub storage_url: Option<String>,
    /// Projection store for cache stream warm-up on reconnect
    pub projection_store: Option<Arc<super::store::ProjectionStore>>,
    /// Called after authentication and signal handler installation, including on recovery.
    pub on_connected: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Called once after the live connection passes its stability check.
    pub on_stable: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Called on every reconnect attempt — feeds peer-health observability
    /// so reconnect storms are visible to operators (/status).
    pub on_reconnect: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Shared warm-up circuit map (Plan A): reconnect warm-up records its
    /// outcome here so reconnect flapping cannot bypass the breaker.
    pub warmup_state: Option<Arc<super::warm_stream::WarmupState>>,
}

impl std::fmt::Debug for SubscriberConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubscriberConfig")
            .field("admin_url", &self.admin_url)
            .field("app_url", &self.app_url)
            .field("installed_app_id", &self.installed_app_id)
            .field("token_expiry_seconds", &self.token_expiry_seconds)
            .field("reconnect_delay", &self.reconnect_delay)
            .field("max_reconnect_attempts", &self.max_reconnect_attempts)
            .field("ping_interval", &self.ping_interval)
            .field("storage_url", &self.storage_url)
            .field(
                "projection_store",
                &self
                    .projection_store
                    .as_ref()
                    .map(|_| "ProjectionStore(...)"),
            )
            .field("on_stable", &self.on_stable.as_ref().map(|_| "Fn"))
            .field("on_connected", &self.on_connected.as_ref().map(|_| "Fn"))
            .field("on_reconnect", &self.on_reconnect.as_ref().map(|_| "Fn"))
            .field(
                "warmup_state",
                &self.warmup_state.as_ref().map(|_| "WarmupState(...)"),
            )
            .finish()
    }
}

impl Default for SubscriberConfig {
    fn default() -> Self {
        Self {
            admin_url: "ws://localhost:4444".to_string(),
            app_url: "ws://localhost:4445".to_string(),
            installed_app_id: "elohim".to_string(),
            token_expiry_seconds: 0, // No expiry - we'll refresh on reconnect
            reconnect_delay: Duration::from_secs(5),
            max_reconnect_attempts: 0,             // Infinite
            ping_interval: Duration::from_secs(5), // Must be < conductor idle timeout (~10s)
            storage_url: None,
            projection_store: None,
            on_stable: None,
            on_connected: None,
            on_reconnect: None,
            warmup_state: None,
        }
    }
}

impl SubscriberConfig {
    /// Register before spawning so even a fast first connection has a health entry.
    pub fn with_peer_health(
        mut self,
        registry: Arc<elohim_compute::PeerHealthRegistry>,
        id: String,
    ) -> Self {
        registry.register(&id, &self.app_url);
        self.on_reconnect = Some({
            let registry = Arc::clone(&registry);
            let id = id.clone();
            Arc::new(move || registry.record_reconnect(&id))
        });
        self.on_stable = Some({
            let registry = Arc::clone(&registry);
            let id = id.clone();
            Arc::new(move || registry.record_stable(&id))
        });
        self.on_connected = Some(Arc::new(move || {
            registry.update_health(&id, elohim_compute::ServiceHealth::Healthy, "connected");
        }));
        self
    }

    /// Create config from environment
    pub fn from_env() -> Self {
        Self {
            admin_url: std::env::var("HOLOCHAIN_ADMIN_URL")
                .unwrap_or_else(|_| "ws://localhost:4444".to_string()),
            app_url: std::env::var("HOLOCHAIN_APP_URL")
                .unwrap_or_else(|_| "ws://localhost:4445".to_string()),
            installed_app_id: std::env::var("HOLOCHAIN_APP_ID")
                .unwrap_or_else(|_| "elohim".to_string()),
            token_expiry_seconds: std::env::var("HOLOCHAIN_TOKEN_EXPIRY")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            reconnect_delay: Duration::from_secs(
                std::env::var("PROJECTION_RECONNECT_DELAY")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(5),
            ),
            max_reconnect_attempts: std::env::var("PROJECTION_MAX_RECONNECT")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0),
            ping_interval: Duration::from_secs(30),
            storage_url: None,
            projection_store: None,
            on_stable: None,
            on_connected: None,
            on_reconnect: None,
            warmup_state: None,
        }
    }
}

/// Content server registration event for blob cache
#[derive(Debug, Clone)]
pub struct ContentServerRegistration {
    pub content_cid: String,
    pub endpoints: Vec<String>,
    pub capability: String,
    pub priority: u8,
    pub region: Option<String>,
    pub online: bool,
}

/// Ceiling for the escalated reconnect wait.
const MAX_RECONNECT_WAIT: Duration = Duration::from_secs(60);

/// A conductor session must hold this long before the reconnect ladder resets.
const STABLE_HOLD_THRESHOLD: Duration = Duration::from_secs(10);

/// Signal Subscriber - receives signals from Holochain conductor
pub struct SignalSubscriber {
    config: SubscriberConfig,
    /// Channel to send parsed signals to the engine (content projection)
    signal_tx: broadcast::Sender<ProjectionSignal>,
    /// Channel to send content server registrations (blob routing)
    blob_registry_tx: broadcast::Sender<ContentServerRegistration>,
    /// Shutdown signal
    shutdown_tx: broadcast::Sender<()>,
    /// Single-flight guard for the cache warm-up stream — a flapping
    /// conductor must not fan out one full cache pull per reconnect.
    warm_stream_active: Arc<std::sync::atomic::AtomicBool>,
}

impl SignalSubscriber {
    /// Create a new signal subscriber
    pub fn new(config: SubscriberConfig) -> Self {
        let (signal_tx, _) = broadcast::channel(1000);
        let (blob_registry_tx, _) = broadcast::channel(1000);
        let (shutdown_tx, _) = broadcast::channel(1);

        Self {
            config,
            signal_tx,
            blob_registry_tx,
            shutdown_tx,
            warm_stream_active: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        }
    }

    /// Get a receiver for projection signals (content metadata → MongoDB)
    pub fn subscribe(&self) -> broadcast::Receiver<ProjectionSignal> {
        self.signal_tx.subscribe()
    }

    /// Get a receiver for content server registrations (blob endpoints → TieredBlobCache)
    pub fn subscribe_blob_registry(&self) -> broadcast::Receiver<ContentServerRegistration> {
        self.blob_registry_tx.subscribe()
    }

    /// Get a shutdown receiver
    pub fn shutdown_receiver(&self) -> broadcast::Receiver<()> {
        self.shutdown_tx.subscribe()
    }

    /// Signal shutdown
    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(());
    }

    /// Start the subscriber (blocking)
    ///
    /// Uses `TypedAppClient` for authenticated connection and signal subscription.
    /// All wire protocol handling is delegated to the official holochain_client —
    /// no manual msgpack encoding, no format guessing.
    pub async fn run(&self) {
        use crate::conductor::typed_app::{hold_connection, TypedAppClient};
        use holochain_types::signal::Signal;

        let mut reconnect_attempts = 0u32;
        let mut shutdown_rx = self.shutdown_receiver();

        loop {
            if shutdown_rx.try_recv().is_ok() {
                info!("Signal subscriber shutting down");
                break;
            }

            info!(
                "Connecting to conductor (admin: {}, app: {})",
                self.config.admin_url, self.config.app_url
            );

            // Connect via TypedAppClient (issues token + authenticates in one step)
            let client = match TypedAppClient::connect(
                &self.config.admin_url,
                &self.config.app_url,
                &self.config.installed_app_id,
            )
            .await
            {
                Ok(c) => c,
                Err(e) => {
                    error!("Conductor connection failed: {}", e);
                    reconnect_attempts += 1;
                    if self.config.max_reconnect_attempts > 0
                        && reconnect_attempts >= self.config.max_reconnect_attempts
                    {
                        error!(
                            "Max reconnection attempts ({}) reached, stopping",
                            self.config.max_reconnect_attempts
                        );
                        break;
                    }
                    if self
                        .wait_reconnect(&mut shutdown_rx, reconnect_attempts)
                        .await
                    {
                        info!("Signal subscriber shutting down");
                        break;
                    }
                    continue;
                }
            };

            // Subscribe to signals — TypedAppClient delegates to AppWebsocket::on_signal
            let signal_tx = self.signal_tx.clone();
            let _signal_handle = client
                .on_signal(move |signal| {
                    if let Signal::App { signal, .. } = signal {
                        let bytes: Vec<u8> = signal.into_inner().into();
                        if let Ok(value) = rmp_serde::from_slice::<JsonValue>(&bytes) {
                            if let Ok(proj_signal) =
                                serde_json::from_value::<ProjectionSignal>(value.clone())
                            {
                                info!(
                                    doc_type = proj_signal.doc_type,
                                    action = proj_signal.action,
                                    id = proj_signal.id,
                                    "Received projection signal"
                                );
                                let _ = signal_tx.send(proj_signal);
                            } else {
                                debug!("Received non-projection app signal: {:?}", value);
                            }
                        }
                    }
                })
                .await;

            self.subscription_active();

            // Trigger cache stream warm-up on (re)connect
            if let (Some(ref storage_url), Some(ref store)) =
                (&self.config.storage_url, &self.config.projection_store)
            {
                // Single-flight: a flapping conductor used to spawn one full
                // cache stream per reconnect with no cancellation — up to
                // dozens of concurrent full-cache pulls against storage.
                let already_running = self
                    .warm_stream_active
                    .swap(true, std::sync::atomic::Ordering::SeqCst);
                if already_running {
                    debug!("Cache stream warm-up already in flight; not spawning another");
                } else {
                    let store = Arc::clone(store);
                    let url = storage_url.clone();
                    let active = Arc::clone(&self.warm_stream_active);
                    let ws = self.config.warmup_state.clone();
                    tokio::spawn(async move {
                        let result = super::warm_stream::stream_from_peer(store, &url).await;
                        let ok = result.errors.is_empty()
                            || result.content_count
                                + result.human_count
                                + result.relationship_count
                                > 0;
                        if let Some(ws) = ws {
                            // Record-only (observability): a per-conductor
                            // subscriber warms a single peer, so we never gate
                            // (skipping the only upstream would starve it). tick
                            // is the pass counter; the reconnect path does not
                            // drive cooldown recovery (see warm_stream.rs tick
                            // note) — error_streak/circuit feed /health/startup.
                            ws.health.record_outcome(&url, ok, 0);
                        }
                        active.store(false, std::sync::atomic::Ordering::SeqCst);
                    });
                    info!("Cache stream warm-up triggered after connect");
                }
            }

            // Hold connection with health checks until disconnect or shutdown
            let hold = hold_connection(&client, Duration::from_secs(30), self.shutdown_receiver());
            if self.hold_subscription(hold, client.is_healthy()).await {
                reconnect_attempts = 0;
            } else {
                reconnect_attempts = reconnect_attempts.saturating_add(1);
            }

            // Wait before reconnecting
            if self
                .wait_reconnect(&mut shutdown_rx, reconnect_attempts)
                .await
            {
                info!("Signal subscriber shutting down");
                break;
            }
        }

        info!("Signal subscriber stopped");
    }

    // The regular 30s check is later than the 10s stability threshold.
    // Check the live socket before clearing either retry streak. Keep the
    // timer inside this session so a dropped session cannot reset a later one.
    async fn hold_subscription(
        &self,
        hold: impl std::future::Future<Output = ()>,
        probe: impl std::future::Future<Output = bool>,
    ) -> bool {
        tokio::pin!(hold);
        tokio::select! {
            biased;
            () = &mut hold => return false,
            healthy = async { sleep(STABLE_HOLD_THRESHOLD).await; probe.await } => {
                if !healthy {
                    return false;
                }
            }
        }
        if let Some(stable) = &self.config.on_stable {
            stable();
        }
        hold.await;
        true
    }

    fn subscription_active(&self) {
        info!("Signal subscription active");
        if let Some(on_connected) = &self.config.on_connected {
            on_connected();
        }
    }

    /// Wait for the (exponentially escalated) reconnect delay or shutdown.
    ///
    /// Returns `true` when shutdown was received — the caller must stop its
    /// loop instead of reconnecting (the signal used to be swallowed here).
    async fn wait_reconnect(
        &self,
        shutdown_rx: &mut broadcast::Receiver<()>,
        attempts: u32,
    ) -> bool {
        let delay = self
            .config
            .reconnect_delay
            .saturating_mul(2u32.saturating_pow(attempts.min(8)))
            .min(MAX_RECONNECT_WAIT);
        if let Some(ref on_reconnect) = self.config.on_reconnect {
            on_reconnect();
        }
        info!("Reconnecting in {:?} (attempt {})", delay, attempts);
        tokio::select! {
            _ = sleep(delay) => false,
            _ = shutdown_rx.recv() => {
                info!("Shutdown received during reconnect wait");
                true
            }
        }
    }
}

// Exercise the legacy wire fixtures separately from the typed production subscription.
#[cfg(test)]
impl SignalSubscriber {
    /// Process a signal value from the conductor.
    ///
    /// Attempts to parse the generic ProjectionSignal format from various
    /// Holochain wrapper formats.
    fn process_signal_value(&self, value: &JsonValue) {
        // Format 1: Direct generic signal object
        if let Ok(signal) = serde_json::from_value::<ProjectionSignal>(value.clone()) {
            self.emit_signal(signal);
            return;
        }

        // Format 2: DoorwaySignal (from warm_cache / doorway-client)
        // { "namespace": "doorway", "payload": { CacheSignal } }
        if let Ok(doorway_signal) = serde_json::from_value::<DoorwaySignal>(value.clone()) {
            if doorway_signal.namespace == "doorway" {
                let signal = doorway_signal.payload.to_projection_signal();
                info!(
                    doc_type = signal.doc_type,
                    id = signal.id,
                    "Received cache signal from warm_cache"
                );
                self.emit_signal(signal);
                return;
            }
        }

        // Format 3: InfrastructureSignal (from infrastructure DNA)
        // Used for ContentServer endpoint registration - goes to blob cache, NOT MongoDB
        if let Ok(infra_signal) = serde_json::from_value::<InfrastructureSignal>(value.clone()) {
            self.process_infrastructure_signal(infra_signal);
            return;
        }

        // Format 5: Wrapped in { "signal": ... }
        if let Some(signal_data) = value.get("signal") {
            self.process_signal_value(signal_data);
            return;
        }

        // Format 6: App signal wrapper { "type": "Signal", "data": ... }
        if value.get("type").and_then(|t| t.as_str()) == Some("Signal") {
            if let Some(data) = value.get("data") {
                self.process_signal_value(data);
                return;
            }
        }

        // Format 7: Holochain client format { "App": ... }
        if let Some(app) = value.get("App") {
            self.process_signal_value(app);
            return;
        }

        debug!("Unrecognized signal format: {:?}", value);
    }

    /// Process an infrastructure signal (ContentServer registrations, etc.)
    ///
    /// ContentServerCommitted signals now go to ProjectionStore via signal_tx,
    /// updating the blob_endpoints field on documents with matching blob_cid.
    /// This is part of the metadata layer merge (ProjectionStore is single source
    /// of truth for blob metadata, TieredBlobCache is bytes-only).
    fn process_infrastructure_signal(&self, signal: InfrastructureSignal) {
        match signal {
            InfrastructureSignal::ContentServerCommitted {
                server,
                author,
                action_hash,
                ..
            } => {
                // Build endpoint URLs from endpoints list (preferred) or serve_url (deprecated)
                let mut endpoint_urls: Vec<String> = server
                    .endpoints
                    .iter()
                    .filter(|e| e.protocol == "http" || e.protocol == "https")
                    .map(|e| e.url.clone())
                    .collect();

                // Fallback: add serve_url if endpoints is empty
                if endpoint_urls.is_empty() {
                    if let Some(url) = server.serve_url {
                        endpoint_urls.push(url);
                    }
                }

                // Only process if we have endpoints and server is online
                if !endpoint_urls.is_empty() && server.online {
                    // Clone content_cid before it's moved
                    let content_cid = server.content_cid.clone();

                    info!(
                        content_cid = %content_cid,
                        endpoints = ?endpoint_urls,
                        capability = %server.capability,
                        "ContentServer registered - updating projection store"
                    );

                    // Convert to ProjectionSignal with "update_endpoints" action
                    // This routes through the normal signal channel to ProjectionEngine,
                    // which updates blob_endpoints on documents with matching blob_cid
                    let signal = ProjectionSignal {
                        doc_type: "BlobEndpoint".to_string(), // Metadata only, not stored as doc
                        action: "update_endpoints".to_string(),
                        id: content_cid.clone(), // blob_cid
                        data: serde_json::json!(endpoint_urls.clone()), // Array of endpoint URLs
                        action_hash,
                        entry_hash: None,
                        author,
                        search_tokens: vec![],
                        invalidates: vec![],
                        ttl_secs: None,
                    };

                    if let Err(e) = self.signal_tx.send(signal) {
                        tracing::warn!(
                            "Failed to send endpoint update signal (no receivers?): {}",
                            e
                        );
                    }

                    // Also send to blob_registry_tx for backwards compatibility
                    // (in case any consumers still use it)
                    let registration = ContentServerRegistration {
                        content_cid,
                        endpoints: endpoint_urls,
                        capability: server.capability,
                        priority: server.priority,
                        region: server.region,
                        online: server.online,
                    };

                    // Ignore errors - old consumers may not exist
                    let _ = self.blob_registry_tx.send(registration);
                } else {
                    debug!(
                        content_cid = %server.content_cid,
                        online = server.online,
                        "Ignoring ContentServer (offline or no endpoints)"
                    );
                }
            }
        }
    }

    /// Emit a parsed signal to the engine.
    ///
    /// Type-agnostic logging - just logs doc_type, action, id.
    fn emit_signal(&self, signal: ProjectionSignal) {
        info!(
            doc_type = signal.doc_type,
            action = signal.action,
            id = signal.id,
            "Received projection signal"
        );

        if let Err(e) = self.signal_tx.send(signal) {
            tracing::warn!("Failed to send signal to engine (no receivers?): {}", e);
        }
    }
}

/// Spawn the signal subscriber as a background task
pub fn spawn_subscriber(
    config: SubscriberConfig,
) -> (Arc<SignalSubscriber>, tokio::task::JoinHandle<()>) {
    let subscriber = Arc::new(SignalSubscriber::new(config));
    let subscriber_clone = subscriber.clone();

    let handle = tokio::spawn(async move {
        subscriber_clone.run().await;
    });

    (subscriber, handle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn subscription_recovers_health_before_the_next_signal() {
        use elohim_compute::{PeerHealthRegistry, ServiceHealth};

        let peers = Arc::new(PeerHealthRegistry::new());
        let config = SubscriberConfig {
            reconnect_delay: Duration::ZERO,
            ..SubscriberConfig::default()
        }
        .with_peer_health(Arc::clone(&peers), "conductor-0".into());
        let subscriber = SignalSubscriber::new(config);
        let mut shutdown = subscriber.shutdown_receiver();
        assert_eq!(peers.snapshot()[0].health, ServiceHealth::Offline);
        subscriber.subscription_active();
        assert_eq!(peers.active_count(), 1);

        assert!(!subscriber.wait_reconnect(&mut shutdown, 1).await);
        let reconnecting = &peers.snapshot()[0];
        assert_eq!(reconnecting.health, ServiceHealth::Degraded);
        assert_eq!(reconnecting.reconnect_attempts, 1);
        assert_eq!(peers.active_count(), 0);

        subscriber.subscription_active();
        let recovered = &peers.snapshot()[0];
        assert_eq!(recovered.health, ServiceHealth::Healthy);
        assert_eq!(recovered.reason, "connected");
        assert_eq!(recovered.reconnect_attempts, 1);
        assert_eq!(recovered.signals_received, 0);
        assert_eq!(peers.active_count(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn short_sessions_accumulate_until_a_live_stable_session() {
        use elohim_compute::PeerHealthRegistry;
        use std::future::{pending, ready};

        let peers = Arc::new(PeerHealthRegistry::new());
        let subscriber = SignalSubscriber::new(
            SubscriberConfig {
                reconnect_delay: Duration::ZERO,
                ..SubscriberConfig::default()
            }
            .with_peer_health(Arc::clone(&peers), "conductor-0".into()),
        );
        let mut shutdown = subscriber.shutdown_receiver();
        for attempt in 1..=3 {
            subscriber.subscription_active();
            assert!(
                !subscriber
                    .hold_subscription(sleep(Duration::from_secs(1)), ready(true))
                    .await
            );
            assert!(!subscriber.wait_reconnect(&mut shutdown, attempt).await);
            assert_eq!(peers.snapshot()[0].reconnect_attempts, attempt);
        }
        subscriber.subscription_active();
        assert!(!subscriber.hold_subscription(pending(), ready(false)).await);
        assert_eq!(peers.snapshot()[0].reconnect_attempts, 3);

        subscriber.subscription_active();
        let session = subscriber.hold_subscription(pending(), ready(true));
        tokio::pin!(session);
        assert!(futures::poll!(&mut session).is_pending());
        tokio::time::advance(STABLE_HOLD_THRESHOLD - Duration::from_millis(1)).await;
        assert!(futures::poll!(&mut session).is_pending());
        assert_eq!(peers.snapshot()[0].reconnect_attempts, 3);
        tokio::time::advance(Duration::from_millis(1)).await;
        assert!(futures::poll!(&mut session).is_pending());
        assert_eq!(peers.snapshot()[0].reconnect_attempts, 0);
        assert_eq!(peers.active_count(), 1);
    }

    #[test]
    fn test_config_default() {
        let config = SubscriberConfig::default();
        assert_eq!(config.admin_url, "ws://localhost:4444");
        assert_eq!(config.app_url, "ws://localhost:4445");
        assert_eq!(config.installed_app_id, "elohim");
        assert_eq!(config.reconnect_delay, Duration::from_secs(5));
    }

    #[test]
    fn test_signal_parsing() {
        let subscriber = SignalSubscriber::new(SubscriberConfig::default());

        // Test generic signal format (new format)
        let json = serde_json::json!({
            "doc_type": "Content",
            "action": "commit",
            "id": "test-content",
            "data": {
                "title": "Test Content",
                "description": "A test document"
            },
            "action_hash": "uhCkk...",
            "entry_hash": "uhCEk...",
            "author": "uhCAk...",
            "search_tokens": ["test", "content"]
        });

        // Just test that parsing doesn't panic
        subscriber.process_signal_value(&json);
    }

    #[test]
    fn test_wrapped_signal_parsing() {
        let subscriber = SignalSubscriber::new(SubscriberConfig::default());

        // Test wrapped format { "signal": ... }
        let json = serde_json::json!({
            "signal": {
                "doc_type": "Content",
                "action": "commit",
                "id": "test-content",
                "data": {"title": "Test Content"},
                "action_hash": "uhCkk...",
                "author": "uhCAk..."
            }
        });

        subscriber.process_signal_value(&json);
    }

    #[test]
    fn test_doorway_cache_signal_parsing() {
        let subscriber = SignalSubscriber::new(SubscriberConfig::default());

        // Test DoorwaySignal format (from warm_cache / doorway-client)
        let json = serde_json::json!({
            "namespace": "doorway",
            "payload": {
                "signal_type": "upsert",
                "doc_type": "Content",
                "doc_id": "manifesto",
                "data": {
                    "id": "manifesto",
                    "title": "Elohim Protocol Manifesto",
                    "contentType": "manifesto"
                },
                "ttl_secs": 3600,
                "public": true,
                "reach": "commons"
            }
        });

        // Test that parsing doesn't panic
        subscriber.process_signal_value(&json);
    }

    #[test]
    fn test_cache_signal_to_projection_signal() {
        let cache_signal = CacheSignal {
            signal_type: CacheSignalType::Upsert,
            doc_type: "Content".to_string(),
            doc_id: "test-content".to_string(),
            data: Some(serde_json::json!({
                "title": "Test Content"
            })),
            ttl_secs: Some(3600),
            public: true,
            reach: Some("commons".to_string()),
        };

        let projection_signal = cache_signal.to_projection_signal();

        assert_eq!(projection_signal.doc_type, "Content");
        assert_eq!(projection_signal.action, "commit");
        assert_eq!(projection_signal.id, "test-content");
        assert_eq!(projection_signal.ttl_secs, Some(3600));
        assert_eq!(projection_signal.action_hash, "cache-warm");
        assert_eq!(projection_signal.author, "cache-warm");
    }

    #[test]
    fn test_cache_signal_delete_to_projection_signal() {
        let cache_signal = CacheSignal {
            signal_type: CacheSignalType::Delete,
            doc_type: "Content".to_string(),
            doc_id: "deleted-content".to_string(),
            data: None,
            ttl_secs: None,
            public: false,
            reach: None,
        };

        let projection_signal = cache_signal.to_projection_signal();

        assert_eq!(projection_signal.action, "delete");
        assert_eq!(projection_signal.id, "deleted-content");
        assert_eq!(projection_signal.data, serde_json::Value::Null);
    }

    #[test]
    fn test_infrastructure_signal_parsing() {
        // Test ContentServerCommitted signal parsing
        let json = serde_json::json!({
            "type": "ContentServerCommitted",
            "payload": {
                "action_hash": "uhCkkABC123",
                "entry_hash": "uhCEkDEF456",
                "server": {
                    "content_cid": "bafkr4igmsvmk6eeyrv3rmxjyr4gn7rgwfajvhugyyji7kgkvgpwx3fp4oe",
                    "capability": "blob",
                    "serve_url": "http://localhost:8080/store",
                    "endpoints": [
                        {
                            "url": "http://192.168.1.100:8080/store",
                            "protocol": "http",
                            "priority": 100
                        },
                        {
                            "url": "https://my-node.example.com/api/blob",
                            "protocol": "https",
                            "priority": 50
                        }
                    ],
                    "online": true,
                    "priority": 80,
                    "region": "us-west",
                    "bandwidth_mbps": 100,
                    "registered_at": 1704067200,
                    "last_heartbeat": 1704067200
                },
                "author": "uhCAkXYZ789"
            }
        });

        let signal: InfrastructureSignal = serde_json::from_value(json).unwrap();

        match signal {
            InfrastructureSignal::ContentServerCommitted { server, author, .. } => {
                assert_eq!(
                    server.content_cid,
                    "bafkr4igmsvmk6eeyrv3rmxjyr4gn7rgwfajvhugyyji7kgkvgpwx3fp4oe"
                );
                assert_eq!(server.capability, "blob");
                assert_eq!(server.endpoints.len(), 2);
                assert_eq!(server.endpoints[0].url, "http://192.168.1.100:8080/store");
                assert_eq!(server.endpoints[0].priority, 100);
                assert!(server.online);
                assert_eq!(author, "uhCAkXYZ789");
            }
        }
    }

    #[test]
    fn test_infrastructure_signal_with_subscriber() {
        let subscriber = SignalSubscriber::new(SubscriberConfig::default());

        // Subscribe to both channels before processing
        let mut signal_rx = subscriber.subscribe();
        let mut blob_rx = subscriber.subscribe_blob_registry();

        // Test ContentServerCommitted signal
        let json = serde_json::json!({
            "type": "ContentServerCommitted",
            "payload": {
                "action_hash": "uhCkkABC123",
                "entry_hash": "uhCEkDEF456",
                "server": {
                    "content_cid": "bafkr4ihoggwjrcoigoqxjcdcbjikzuvmbqdyiljjmubobcq5lfwnnjmo7m",
                    "capability": "blob",
                    "endpoints": [{
                        "url": "http://localhost:8080/store",
                        "protocol": "http",
                        "priority": 100
                    }],
                    "online": true,
                    "priority": 50,
                    "registered_at": 1704067200,
                    "last_heartbeat": 1704067200
                },
                "author": "uhCAk123"
            }
        });

        // Process the signal - should emit to both channels
        subscriber.process_signal_value(&json);

        // Check that projection signal was emitted (new behavior - routes to ProjectionStore)
        match signal_rx.try_recv() {
            Ok(signal) => {
                assert_eq!(signal.action, "update_endpoints");
                assert_eq!(
                    signal.id,
                    "bafkr4ihoggwjrcoigoqxjcdcbjikzuvmbqdyiljjmubobcq5lfwnnjmo7m"
                ); // blob_cid
                assert!(signal.data.as_array().is_some());
                let endpoints = signal.data.as_array().unwrap();
                assert_eq!(endpoints.len(), 1);
                assert_eq!(
                    endpoints[0].as_str().unwrap(),
                    "http://localhost:8080/store"
                );
            }
            Err(_) => panic!("Expected ProjectionSignal to be emitted for update_endpoints"),
        }

        // Check that registration was also emitted to blob registry (backwards compatibility)
        match blob_rx.try_recv() {
            Ok(registration) => {
                assert_eq!(
                    registration.content_cid,
                    "bafkr4ihoggwjrcoigoqxjcdcbjikzuvmbqdyiljjmubobcq5lfwnnjmo7m"
                );
                assert_eq!(registration.endpoints.len(), 1);
                assert_eq!(registration.endpoints[0], "http://localhost:8080/store");
            }
            Err(_) => panic!("Expected ContentServerRegistration to be emitted"),
        }
    }

    #[test]
    fn reconnect_failure_feeds_shared_breaker() {
        use crate::projection::warm_stream::WarmStreamHealth;
        let h = WarmStreamHealth::new(3, 5);
        h.record_outcome("ws://conductor:8445", false, 0);
        let snap = h.snapshot();
        assert_eq!(snap[0].error_streak, 1);
    }
}
