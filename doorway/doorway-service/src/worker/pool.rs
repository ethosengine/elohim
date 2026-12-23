//! In-process worker pool for request routing
//!
//! Provides the same benefits as NATS-based routing but without external dependencies:
//! - Fixed pool of conductor connections (no per-client connections)
//! - Request queuing under load
//! - No thread starvation
//!
//! Use this for single-node deployments. Use NATS for distributed multi-node setups.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, Semaphore};
use tracing::{debug, error, info};

use super::conductor::{ConductorConnection, TokenMinter};
use crate::types::{DoorwayError, Result};

/// Request sent to the worker pool
struct PoolRequest {
    /// Raw Holochain MessagePack payload
    payload: Vec<u8>,
    /// Channel to send response back
    response_tx: oneshot::Sender<Result<Vec<u8>>>,
    /// When its caller stops waiting
    deadline: tokio::time::Instant,
}

/// Configuration for the worker pool
pub struct PoolConfig {
    /// Number of worker tasks
    pub worker_count: usize,
    /// Conductor URL to connect to
    pub conductor_url: String,
    /// Request timeout in milliseconds
    pub request_timeout_ms: u64,
    /// Maximum queued requests
    pub max_queue_size: usize,
    /// App authentication token bytes for the Holochain 0.6 app interface.
    /// `None` for admin-interface pools (admin doesn't require auth);
    /// `Some(token)` for app-interface pools (zome calls), minted via the
    /// admin client's `issue_app_auth_token`.
    pub auth_token: Option<Vec<u8>>,
    /// Re-mints the app auth token when the connection loop detects unstable
    /// sessions (the stale-token signature after a conductor restart).
    /// `None` for admin-interface pools.
    pub token_minter: Option<TokenMinter>,
}

impl Default for PoolConfig {
    fn default() -> Self {
        Self {
            worker_count: 4,
            conductor_url: "ws://localhost:4444".to_string(),
            request_timeout_ms: 30000,
            max_queue_size: 1000,
            auth_token: None,
            token_minter: None,
        }
    }
}

/// Snapshot of pool metrics for reporting
#[derive(Debug, Clone)]
pub struct PoolMetrics {
    /// Number of workers currently connected to conductor
    pub connected_workers: usize,
    /// Total number of workers
    pub total_workers: usize,
    /// Worker utilization ratio (connected / total), 0.0 - 1.0
    pub utilization: f64,
    /// Approximate queue depth (permits consumed)
    pub queue_depth: usize,
    /// Maximum queue size
    pub max_queue_size: usize,
    /// Total requests processed successfully
    pub requests_ok: u64,
    /// Total requests that resulted in errors
    pub requests_err: u64,
    /// Error rate ratio (err / total), 0.0 - 1.0
    pub error_rate: f64,
}

/// In-process worker pool that manages conductor connections
pub struct WorkerPool {
    /// Channel to send requests to workers
    request_tx: mpsc::Sender<PoolRequest>,
    /// Semaphore to limit concurrent requests
    semaphore: Arc<Semaphore>,
    /// Request timeout
    timeout: Duration,
    /// Number of workers currently connected to conductor
    connected_workers: Arc<AtomicUsize>,
    /// Total number of workers
    worker_count: usize,
    /// Maximum queue size (for metrics)
    max_queue_size: usize,
    /// Count of successful requests
    requests_ok: Arc<AtomicU64>,
    /// Count of failed requests
    requests_err: Arc<AtomicU64>,
}

impl WorkerPool {
    /// Create and start a new worker pool
    pub async fn new(config: PoolConfig) -> Result<Self> {
        let (request_tx, request_rx) = mpsc::channel::<PoolRequest>(config.max_queue_size);
        let request_rx = Arc::new(tokio::sync::Mutex::new(request_rx));

        let semaphore = Arc::new(Semaphore::new(config.max_queue_size));
        let timeout = Duration::from_millis(config.request_timeout_ms);
        let connected_workers = Arc::new(AtomicUsize::new(0));

        info!(
            "Starting worker pool with {} workers, connecting to {}",
            config.worker_count, config.conductor_url
        );

        // Spawn worker tasks
        for i in 0..config.worker_count {
            let conductor_url = config.conductor_url.clone();
            let request_rx = Arc::clone(&request_rx);
            let connected_workers = Arc::clone(&connected_workers);
            let auth_token = config.auth_token.clone();
            let token_minter = config.token_minter.clone();

            tokio::spawn(async move {
                worker_task(
                    i,
                    conductor_url,
                    auth_token,
                    token_minter,
                    request_rx,
                    connected_workers,
                )
                .await;
            });
        }

        info!("Worker pool started with {} workers", config.worker_count);

        Ok(Self {
            request_tx,
            semaphore,
            timeout,
            connected_workers,
            worker_count: config.worker_count,
            max_queue_size: config.max_queue_size,
            requests_ok: Arc::new(AtomicU64::new(0)),
            requests_err: Arc::new(AtomicU64::new(0)),
        })
    }

    /// Send a request through the pool and wait for response
    pub async fn request(&self, payload: Vec<u8>) -> Result<Vec<u8>> {
        // One deadline from here: the wait for a place in the queue, the wait in
        // it and the call itself all count against it.
        let deadline = tokio::time::Instant::now() + self.timeout;
        let answered = async {
            // Limits queue depth
            let _permit = self
                .semaphore
                .acquire()
                .await
                .map_err(|_| DoorwayError::Internal("Pool semaphore closed".into()))?;

            let (response_tx, response_rx) = oneshot::channel();
            self.request_tx
                .send(PoolRequest {
                    payload,
                    response_tx,
                    deadline,
                })
                .await
                .map_err(|_| DoorwayError::Internal("Worker pool closed".into()))?;
            response_rx
                .await
                .map_err(|_| DoorwayError::Internal("Response channel closed".into()))?
        };
        let result = tokio::time::timeout_at(deadline, answered)
            .await
            .unwrap_or_else(|_| Err(DoorwayError::Holochain("Request timeout".into())));

        // Track success/error counts
        match &result {
            Ok(_) => {
                self.requests_ok.fetch_add(1, Ordering::Relaxed);
            }
            Err(_) => {
                self.requests_err.fetch_add(1, Ordering::Relaxed);
            }
        }

        result
    }

    /// Get current queue depth (approximate: permits consumed out of max)
    pub fn queue_depth(&self) -> usize {
        self.max_queue_size
            .saturating_sub(self.semaphore.available_permits())
    }

    /// Check if the worker pool is healthy (at least one worker connected to conductor)
    pub fn is_healthy(&self) -> bool {
        self.connected_workers.load(Ordering::Relaxed) > 0
    }

    /// Get the number of workers currently connected to conductor
    pub fn connected_count(&self) -> usize {
        self.connected_workers.load(Ordering::Relaxed)
    }

    /// Get the total number of workers
    pub fn worker_count(&self) -> usize {
        self.worker_count
    }

    /// Get a snapshot of pool metrics for reporting
    pub fn metrics(&self) -> PoolMetrics {
        let connected = self.connected_workers.load(Ordering::Relaxed);
        let ok = self.requests_ok.load(Ordering::Relaxed);
        let err = self.requests_err.load(Ordering::Relaxed);
        let total_requests = ok + err;
        let error_rate = if total_requests > 0 {
            err as f64 / total_requests as f64
        } else {
            0.0
        };
        let utilization = if self.worker_count > 0 {
            connected as f64 / self.worker_count as f64
        } else {
            0.0
        };

        PoolMetrics {
            connected_workers: connected,
            total_workers: self.worker_count,
            utilization,
            queue_depth: self.queue_depth(),
            max_queue_size: self.max_queue_size,
            requests_ok: ok,
            requests_err: err,
            error_rate,
        }
    }
}

/// How often an idle worker re-checks connectivity to keep the
/// connected-workers gauge (which drives pool health/routing) fresh.
const CONNECTIVITY_RECHECK: Duration = Duration::from_secs(1);

/// How long a disconnected worker waits before re-checking the connection.
const DISCONNECTED_POLL: Duration = Duration::from_millis(250);

/// Worker task that processes requests from the pool.
///
/// Creates its [`ConductorConnection`] exactly ONCE: the connection's internal
/// loop owns all reconnection (stability-gated exponential backoff, token
/// re-mint, shutdown-on-drop). Recreating the handle on failure — what this
/// function used to do — leaked the previous detached connection loop, and the
/// accumulated leaked loops were the 2026-06-10 conductor reconnect storm.
async fn worker_task(
    worker_id: usize,
    conductor_url: String,
    auth_token: Option<Vec<u8>>,
    token_minter: Option<TokenMinter>,
    request_rx: Arc<tokio::sync::Mutex<mpsc::Receiver<PoolRequest>>>,
    connected_workers: Arc<AtomicUsize>,
) {
    info!(
        "Worker {} starting, connecting to {} ({})",
        worker_id,
        conductor_url,
        if auth_token.is_some() {
            "authenticated"
        } else {
            "unauthenticated"
        }
    );

    let conductor =
        ConductorConnection::spawn_with_auth_minter(&conductor_url, auth_token, token_minter);

    let mut counted_connected = false;

    loop {
        // Reconcile the connected-workers gauge with the connection's actual
        // state, and avoid draining requests into a dead connection.
        if !conductor.is_connected().await {
            if counted_connected {
                counted_connected = false;
                connected_workers.fetch_sub(1, Ordering::Relaxed);
                info!(
                    "Worker {} disconnected ({} workers now connected)",
                    worker_id,
                    connected_workers.load(Ordering::Relaxed)
                );
            }
            // A dropped pool closes the queue. Nobody reads the queue while
            // disconnected, so look here or this worker and its reconnect loop
            // outlive the pool. A busy lock means another worker is looking.
            if request_rx.try_lock().is_ok_and(|rx| rx.is_closed()) {
                info!("Worker {} shutting down (channel closed)", worker_id);
                return;
            }
            tokio::time::sleep(DISCONNECTED_POLL).await;
            continue;
        }
        if !counted_connected {
            counted_connected = true;
            connected_workers.fetch_add(1, Ordering::Relaxed);
            info!(
                "Worker {} connected to conductor ({} workers now connected)",
                worker_id,
                connected_workers.load(Ordering::Relaxed)
            );
        }

        // Get next request; time out periodically to refresh the gauge. The
        // wait for the lock is inside the timeout: idle workers queue on it, and
        // one that waited outside re-checked its connection only on its turn, so
        // a dead conductor kept a healthy gauge for a second per worker. Both
        // waits are cancel-safe, so no request is lost when the timeout fires.
        let request = {
            let next = async { request_rx.lock().await.recv().await };
            match tokio::time::timeout(CONNECTIVITY_RECHECK, next).await {
                Err(_) => continue,
                Ok(Some(r)) => r,
                Ok(None) => {
                    // Channel closed — pool dropped; shut down. Dropping the
                    // conductor handle stops its connection loop too.
                    if counted_connected {
                        connected_workers.fetch_sub(1, Ordering::Relaxed);
                    }
                    info!("Worker {} shutting down (channel closed)", worker_id);
                    return;
                }
            }
        };

        // The caller timed out while this waited in the queue and was told it
        // failed, so it may have retried. Sending it now would run it twice.
        if request.response_tx.is_closed() {
            debug!("Worker {} dropped a request nobody awaits", worker_id);
            continue;
        }

        debug!(
            "Worker {} processing request ({} bytes)",
            worker_id,
            request.payload.len()
        );

        // Send to conductor. On failure we do NOT recreate the connection —
        // the internal loop reconnects with backoff; we just report the error.
        // It gets the time its caller has left, no more, so a request still unsent
        // when the caller gives up is dropped there too.
        let left = request
            .deadline
            .saturating_duration_since(tokio::time::Instant::now());
        let left_ms = u64::try_from(left.as_millis()).unwrap_or(u64::MAX);
        let result = conductor.request(request.payload, left_ms).await;

        match &result {
            Ok(data) => debug!("Worker {} got response ({} bytes)", worker_id, data.len()),
            Err(e) => {
                error!(
                    "Worker {} request failed: {} (connection loop will reconnect with backoff)",
                    worker_id, e
                );
            }
        }

        // Send response back
        let _ = request.response_tx.send(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = PoolConfig::default();
        assert_eq!(config.worker_count, 4);
        assert_eq!(config.max_queue_size, 1000);
        assert!(
            config.auth_token.is_none(),
            "Default config has no auth token; admin pools rely on this"
        );
    }

    #[test]
    fn test_config_with_auth_token() {
        // App-interface pools must be able to carry an auth token
        let token: Vec<u8> = vec![1, 2, 3, 4];
        let config = PoolConfig {
            worker_count: 2,
            conductor_url: "ws://localhost:4445".to_string(),
            request_timeout_ms: 5000,
            max_queue_size: 100,
            auth_token: Some(token.clone()),
            token_minter: None,
        };
        assert_eq!(config.auth_token.as_deref(), Some(token.as_slice()));
    }

    #[test]
    fn test_pool_metrics_initial() {
        // Verify PoolMetrics default construction
        let metrics = PoolMetrics {
            connected_workers: 0,
            total_workers: 4,
            utilization: 0.0,
            queue_depth: 0,
            max_queue_size: 1000,
            requests_ok: 0,
            requests_err: 0,
            error_rate: 0.0,
        };
        assert_eq!(metrics.utilization, 0.0);
        assert_eq!(metrics.error_rate, 0.0);
    }

    /// Idle workers used to take turns re-checking their connection (each held
    /// the request lock for a full `CONNECTIVITY_RECHECK`), so a conductor that
    /// dropped every session at once was reported gone only after about one
    /// second PER WORKER.
    #[tokio::test]
    async fn the_gauge_empties_in_one_recheck_whatever_the_worker_count() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let mut sessions = tokio::task::JoinSet::new();
            while let Ok((stream, _)) = listener.accept().await {
                sessions.spawn(async move {
                    if let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await {
                        while futures_util::StreamExt::next(&mut ws).await.is_some() {}
                    }
                });
            }
        });
        let pool = WorkerPool::new(PoolConfig {
            worker_count: 8,
            conductor_url: format!("ws://{addr}"),
            ..Default::default()
        })
        .await
        .expect("pool");
        let reaches = |want: usize, within: Duration| {
            let pool = &pool;
            async move {
                tokio::time::timeout(within, async {
                    while pool.connected_count() != want {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                    }
                })
                .await
                .is_ok()
            }
        };
        assert!(
            reaches(8, Duration::from_secs(20)).await,
            "all workers connect"
        );

        server.abort();
        assert!(
            reaches(0, CONNECTIVITY_RECHECK * 3).await,
            "still counting {} dead session(s)",
            pool.connected_count()
        );
    }

    /// A caller that timed out has been told its request failed. Running it
    /// anyway once the conductor returns repeats whatever the caller retried.
    #[tokio::test]
    async fn a_request_whose_caller_gave_up_is_never_sent() {
        let reserved = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("reserve");
        let addr = reserved.local_addr().expect("addr");
        drop(reserved);
        let pool = WorkerPool::new(PoolConfig {
            worker_count: 1,
            conductor_url: format!("ws://{addr}"),
            request_timeout_ms: 1000,
            ..Default::default()
        })
        .await
        .expect("pool");
        assert!(
            pool.request(b"abandoned".to_vec()).await.is_err(),
            "no conductor, so the caller times out"
        );

        let listener = tokio::net::TcpListener::bind(addr).await.expect("return");
        let first_frame = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.expect("accept");
                let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await else {
                    continue;
                };
                while let Some(Ok(message)) = futures_util::StreamExt::next(&mut ws).await {
                    if message.is_binary() {
                        return message.into_data().to_vec();
                    }
                }
            }
        });
        for _ in 0..20 {
            if first_frame.is_finished() {
                break;
            }
            let _ = pool.request(b"wanted".to_vec()).await;
        }
        assert!(first_frame.is_finished(), "the conductor got a request");
        assert_eq!(first_frame.await.expect("server"), b"wanted".to_vec());
    }

    /// The time a request spent waiting for a worker counts against it. A worker that gave it the
    /// whole budget again kept it alive after its caller was told it had failed.
    #[tokio::test]
    async fn a_request_keeps_one_deadline_through_both_queues() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        // Answers nothing.
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    if let Ok(mut ws) = tokio_tungstenite::accept_async(stream).await {
                        while futures_util::StreamExt::next(&mut ws).await.is_some() {}
                    }
                });
            }
        });
        let pool = Arc::new(
            WorkerPool::new(PoolConfig {
                worker_count: 1,
                conductor_url: format!("ws://{addr}"),
                request_timeout_ms: 1000,
                ..Default::default()
            })
            .await
            .expect("pool"),
        );
        while !pool.is_healthy() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        let ask = |after: u64| {
            let pool = Arc::clone(&pool);
            async move {
                tokio::time::sleep(Duration::from_millis(after)).await;
                let _ = pool.request(b"x".to_vec()).await;
            }
        };
        // The second waits 700 ms for the only worker and has 300 ms left.
        let begun = std::time::Instant::now();
        tokio::join!(ask(0), ask(300));
        let idle = async {
            let (tx, rx) = oneshot::channel();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
            pool.request_tx
                .send(PoolRequest {
                    payload: Vec::new(),
                    response_tx: tx,
                    deadline,
                })
                .await
                .expect("queue");
            while pool.request_tx.capacity() < pool.max_queue_size {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            drop(rx);
            begun.elapsed()
        }
        .await;
        assert!(
            idle < Duration::from_millis(1700),
            "the worker was held for {idle:?}"
        );
    }

    /// The closed queue was only noticed by a CONNECTED worker, so a pool
    /// dropped during an outage kept every worker and its reconnect loop.
    #[tokio::test]
    async fn dropping_a_disconnected_pool_ends_its_workers() {
        let reserved = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("reserve");
        let addr = reserved.local_addr().expect("addr");
        drop(reserved);
        // Every worker and connection loop holds a clone, so the count says
        // when the last one is gone.
        let minter: TokenMinter = Arc::new(|| Box::pin(async { None }));
        let pool = WorkerPool::new(PoolConfig {
            conductor_url: format!("ws://{addr}"),
            token_minter: Some(Arc::clone(&minter)),
            ..Default::default()
        })
        .await
        .expect("pool");
        tokio::time::sleep(Duration::from_millis(300)).await;
        drop(pool);
        let ended = tokio::time::timeout(Duration::from_secs(5), async {
            while Arc::strong_count(&minter) > 1 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        assert!(
            ended.is_ok(),
            "{} task handle(s) outlive the pool",
            Arc::strong_count(&minter) - 1
        );
    }
}
