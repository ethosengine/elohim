//! Heartbeat task — periodic policy evaluation + `PeerStatus` publication
//! driven by a lifecycle state machine.
//!
//! Task 12 of Peer-Stewarded Availability Phase 1.
//!
//! The task is split behind two traits so unit tests can inject fakes:
//! - [`Publisher`] — publishes `PeerStatus` (real impl: [`ZomeCallPublisher`],
//!   Task 13).
//! - [`LiveProbe`] — samples runtime `LiveState` (real impl: [`DefaultProbe`],
//!   Task 13).
//!
//! Lifecycle transitions driven by `tick_once`:
//! - Starting → Online on first tick (peer has its first reading)
//! - Online → Degraded when `general_pool_member` drops false
//! - Degraded → Online when `general_pool_member` returns true
//! - Maintenance / Leaving are externally driven (not flipped by tick)

use crate::policy::{evaluate, EvaluatedFlags, LiveState, PolicyConfig};
use std::time::Duration;
use tokio::sync::broadcast;

/// How long a returned call on this role's socket stands in for a ping.
///
/// One and a half heartbeat ticks: the previous tick's `record_peer_status`
/// write (60s ago, give or take scheduling) vouches for this tick's sample; a
/// tick whose write failed or was skipped leaves nothing inside the window, and
/// the next sample asks.
pub const HEARTBEAT_VOUCH_WINDOW: Duration = Duration::from_secs(90);

#[derive(Debug, Clone)]
pub struct Published {
    pub status: String,
    pub flags: EvaluatedFlags,
    pub archetype_class: Option<String>,
}

#[async_trait::async_trait]
pub trait Publisher: Send + Sync + 'static {
    async fn publish(&self, p: Published) -> anyhow::Result<()>;
}

#[async_trait::async_trait]
pub trait LiveProbe: Send + Sync + 'static {
    async fn sample(&self) -> anyhow::Result<LiveState>;
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum LifecycleState {
    Starting,
    Online,
    Degraded,
    /// Operator-driven maintenance mode. Entered via
    /// [`HeartbeatTask::enter_maintenance`] / exited via
    /// [`HeartbeatTask::exit_maintenance`]. Phase 2's co-stewardship directive
    /// channel will drive these setters from operator intent.
    Maintenance,
    Leaving,
}

impl LifecycleState {
    fn as_str(self) -> &'static str {
        match self {
            LifecycleState::Starting => "starting",
            LifecycleState::Online => "online",
            LifecycleState::Degraded => "degraded",
            LifecycleState::Maintenance => "maintenance",
            LifecycleState::Leaving => "leaving",
        }
    }
}

pub struct HeartbeatTask<P: Publisher, L: LiveProbe> {
    cfg: PolicyConfig,
    publisher: P,
    probe: L,
    archetype_class: Option<String>,
    lifecycle: tokio::sync::Mutex<LifecycleState>,
}

impl<P: Publisher, L: LiveProbe> HeartbeatTask<P, L> {
    pub fn new(cfg: PolicyConfig, publisher: P, probe: L) -> Self {
        Self {
            cfg,
            publisher,
            probe,
            archetype_class: None,
            lifecycle: tokio::sync::Mutex::new(LifecycleState::Starting),
        }
    }

    pub fn with_archetype_class(mut self, class: String) -> Self {
        self.archetype_class = Some(class);
        self
    }

    pub async fn tick_once(&self) -> anyhow::Result<()> {
        let state = self.probe.sample().await?;
        let flags = evaluate(&self.cfg, &state);
        let mut lifecycle = self.lifecycle.lock().await;
        // Transition rules:
        //   Starting -> Online on first tick (peer has its first reading)
        //   Online -> Degraded when general_pool_member drops false
        //   Degraded -> Online when general_pool_member returns true
        //   Maintenance / Leaving are externally driven (not flipped by tick)
        match *lifecycle {
            LifecycleState::Starting => *lifecycle = LifecycleState::Online,
            LifecycleState::Online if !flags.general_pool_member => {
                *lifecycle = LifecycleState::Degraded;
            }
            LifecycleState::Degraded if flags.general_pool_member => {
                *lifecycle = LifecycleState::Online;
            }
            // Maintenance / Leaving are externally driven — while in either
            // state the task continues to publish heartbeats but status stays
            // pinned (e.g. "maintenance") regardless of live flags until the
            // operator explicitly transitions out via enter/exit_maintenance
            // or announce_leaving.
            _ => {}
        }
        let status = lifecycle.as_str().to_string();
        drop(lifecycle);
        self.publisher
            .publish(Published {
                status,
                flags,
                archetype_class: self.archetype_class.clone(),
            })
            .await
    }

    pub async fn announce_leaving(&self) -> anyhow::Result<()> {
        let mut lifecycle = self.lifecycle.lock().await;
        *lifecycle = LifecycleState::Leaving;
        drop(lifecycle);
        // Publish one final Leaving status with current state snapshot.
        let state = self.probe.sample().await.unwrap_or(LiveState {
            free_storage_pct: 0,
            conductor_healthy: false,
        });
        let flags = evaluate(&self.cfg, &state);
        self.publisher
            .publish(Published {
                status: "leaving".into(),
                flags,
                archetype_class: self.archetype_class.clone(),
            })
            .await
    }

    /// Transition the task into operator-driven Maintenance mode.
    ///
    /// Subsequent `tick_once` calls will continue publishing heartbeats but
    /// will keep `status = "maintenance"` regardless of live flags, until
    /// [`exit_maintenance`](Self::exit_maintenance) or
    /// [`announce_leaving`](Self::announce_leaving) is called.
    pub async fn enter_maintenance(&self) {
        let mut lifecycle = self.lifecycle.lock().await;
        *lifecycle = LifecycleState::Maintenance;
    }

    /// Exit Maintenance mode.
    ///
    /// Resets the state machine to `Starting` so the next `tick_once`
    /// reconciles from live flags (transitioning to Online, or Degraded if
    /// flags warrant it). No-op if not currently in Maintenance.
    pub async fn exit_maintenance(&self) {
        let mut lifecycle = self.lifecycle.lock().await;
        if *lifecycle == LifecycleState::Maintenance {
            *lifecycle = LifecycleState::Starting;
        }
    }

    pub async fn run(self, mut shutdown: broadcast::Receiver<()>) {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        // Skip the first immediate tick — we'll do it explicitly below so the
        // first heartbeat fires immediately at startup rather than after 60s.
        interval.tick().await;
        if let Err(e) = self.tick_once().await {
            tracing::warn!("initial heartbeat tick failed: {e}");
        }
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    if let Err(e) = self.tick_once().await {
                        tracing::warn!("heartbeat tick failed: {e}");
                    }
                }
                _ = shutdown.recv() => {
                    if let Err(e) = self.announce_leaving().await {
                        tracing::warn!("leaving announcement failed: {e}");
                    }
                    break;
                }
            }
        }
    }
}

// =============================================================================
// Real Publisher + LiveProbe implementations (Task 13)
// =============================================================================

/// Real [`Publisher`] that commits a `PeerStatus` DHT entry via a signed zome
/// call to the `infrastructure` coordinator (`record_peer_status`).
///
/// The payload is serialized as MessagePack (with named fields) to match the
/// DNA-side `PeerStatus` entry layout. See
/// `elohim/holochain/dna/infrastructure/zomes/infrastructure_integrity/src/peer_status.rs`.
/// Resolves its `HcClient` THROUGH the [`HcClientRegistry`](crate::hc_client_registry::HcClientRegistry)
/// role slot on every publish, rather than holding a private `Arc<HcClient>`
/// for the life of the process.
///
/// That handle-holding was the actual defect this type used to have: a
/// conductor restart invalidates the app-authentication token and closes the
/// websocket; the bridge supervisor (`hc_client_registry::spawn_bridge_supervisor`)
/// notices and re-mints a FRESH `HcClient` into the registry slot — but a
/// `Publisher` still clutching its own private `Arc<HcClient>` from boot never
/// sees that swap and keeps calling a corpse forever. Resolving the client
/// fresh from the registry on every call is what makes a supervisor re-mint
/// actually reach this task, the same way it already reaches every other
/// registry reader.
pub struct ZomeCallPublisher {
    registry: std::sync::Arc<crate::hc_client_registry::HcClientRegistry>,
    role: &'static str,
    agent: holochain_types::prelude::AgentPubKey,
}

impl ZomeCallPublisher {
    pub fn new(
        registry: std::sync::Arc<crate::hc_client_registry::HcClientRegistry>,
        role: &'static str,
        agent: holochain_types::prelude::AgentPubKey,
    ) -> Self {
        Self {
            registry,
            role,
            agent,
        }
    }
}

/// Wire-side mirror of the DNA `PeerLifecycleState` enum.
///
/// MUST match variant names exactly — serde externally-tagged encoding writes
/// the variant name as a MessagePack string, which is what the DNA integrity
/// zome expects when it deserializes the entry.
#[derive(serde::Serialize)]
enum WirePeerLifecycleState {
    Starting,
    Online,
    Degraded,
    Maintenance,
    Leaving,
}

impl WirePeerLifecycleState {
    fn parse(s: &str) -> Self {
        match s {
            "starting" => Self::Starting,
            "degraded" => Self::Degraded,
            "maintenance" => Self::Maintenance,
            "leaving" => Self::Leaving,
            _ => Self::Online,
        }
    }
}

/// Wire-side mirror of the DNA `PeerCapabilityFlags` struct.
#[derive(serde::Serialize)]
struct WirePeerCapabilityFlags {
    general_pool_member: bool,
    accepting_stewardship_reserves: bool,
}

/// Wire-side mirror of the DNA `PeerStatus` entry. Field names and order
/// MUST match the integrity zome definition.
#[derive(serde::Serialize)]
struct WirePeerStatus {
    peer_id: holochain_types::prelude::AgentPubKey,
    status: WirePeerLifecycleState,
    flags: WirePeerCapabilityFlags,
    archetype_class: Option<String>,
    timestamp: holochain_types::prelude::Timestamp,
}

#[async_trait::async_trait]
impl Publisher for ZomeCallPublisher {
    async fn publish(&self, p: Published) -> anyhow::Result<()> {
        let wire = WirePeerStatus {
            peer_id: self.agent.clone(),
            status: WirePeerLifecycleState::parse(&p.status),
            flags: WirePeerCapabilityFlags {
                general_pool_member: p.flags.general_pool_member,
                accepting_stewardship_reserves: p.flags.accepting_stewardship_reserves,
            },
            archetype_class: p.archetype_class,
            timestamp: holochain_types::prelude::Timestamp::now(),
        };

        let payload = rmp_serde::to_vec_named(&wire)
            .map_err(|e| anyhow::anyhow!("encode PeerStatus: {e}"))?;

        let hc = self.registry.client(self.role).ok_or_else(|| {
            anyhow::anyhow!(
                "{} bridge unavailable — the supervisor has not re-minted it yet",
                self.role
            )
        })?;

        // WHO IS SPEAKING: the node, on a 60 s clock, whether or not anything
        // changed — a machine write on a timer in the steward's voice. That is
        // the anti-pattern the plane guard refuses; this writer is carried as
        // declared debt (`chain_write_gate::PLANE_DEBT`) and counted on every
        // tick until plane-separation §5.5 moves its readers to substrate
        // liveness. Do not change the writer before the readers.
        crate::chain_write_gate::as_writer(
            crate::chain_write_gate::WriterKind::Heartbeat,
            hc.call_zome("infrastructure", "record_peer_status", payload),
        )
        .await
        .map_err(|e| anyhow::anyhow!("record_peer_status zome call failed: {e}"))?;
        Ok(())
    }
}

/// Measure available disk space on the volume containing `path`, returned as
/// an integer percentage in `[0, 100]`.
///
/// Uses `fs4::available_space` / `fs4::total_space` — a cross-platform
/// statvfs/GetDiskFreeSpaceEx wrapper — and clamps to the valid range.
/// If `total == 0` (a pathological response from the platform), returns 100
/// to avoid spuriously flipping peers out of the general pool.
///
/// This is a free function (not a probe method) to keep the test surface
/// narrow: the disk-measurement logic can be exercised without constructing
/// a real `HcClient`.
pub fn measure_free_pct(path: &std::path::Path) -> anyhow::Result<u8> {
    let avail = fs4::available_space(path)?;
    let total = fs4::total_space(path)?;
    if total == 0 {
        return Ok(100);
    }
    let pct = (avail as f64 / total as f64 * 100.0) as u64;
    Ok(pct.min(100) as u8)
}

/// Real [`LiveProbe`] combining a blob store handle (for free-storage sampling)
/// and an [`HcClient`](crate::hc_client::HcClient) handle (for a conductor ping).
///
/// Free-storage % is computed against the blob store's root directory via
/// [`measure_free_pct`]. Measurement runs inside `spawn_blocking` so a slow
/// filesystem mount cannot stall the tokio runtime. Any error falls back to
/// 100% (logged) so transient probe failures do not flip an otherwise healthy
/// peer out of the general pool.
pub struct DefaultProbe {
    storage_path: std::path::PathBuf,
    registry: std::sync::Arc<crate::hc_client_registry::HcClientRegistry>,
    role: &'static str,
}

impl DefaultProbe {
    pub fn new(
        blob: std::sync::Arc<crate::blob_store::BlobStore>,
        registry: std::sync::Arc<crate::hc_client_registry::HcClientRegistry>,
        role: &'static str,
    ) -> Self {
        Self {
            storage_path: blob.root_dir().to_path_buf(),
            registry,
            role,
        }
    }
}

#[async_trait::async_trait]
impl LiveProbe for DefaultProbe {
    async fn sample(&self) -> anyhow::Result<LiveState> {
        // Free storage %: offload to a blocking thread — statvfs can block on
        // slow mounts (NFS, failing disks) and we must not stall the runtime.
        let path = self.storage_path.clone();
        let free_storage_pct =
            match tokio::task::spawn_blocking(move || measure_free_pct(&path)).await {
                Ok(Ok(pct)) => pct,
                Ok(Err(e)) => {
                    tracing::warn!("free-storage probe failed: {e}; defaulting to 100%");
                    100
                }
                Err(e) => {
                    tracing::warn!("free-storage probe join error: {e}; defaulting to 100%");
                    100
                }
            };

        // Conductor health: HcClient::ping crosses the authenticated app
        // websocket used by zome calls. An admin-only probe is insufficient:
        // the admin socket can stay live while the app socket/token is dead.
        // Resolve through the registry (not a held handle) so a supervisor
        // re-mint is reflected on the very next tick.
        //
        // ASKED ONLY WHEN NOTHING HAS ANSWERED. This task's own
        // `record_peer_status` write crosses the same socket every tick, so a
        // write that returned inside the window already proves everything a
        // ping would — and a ping on top of it was one conductor round trip a
        // minute per node spent re-learning it. Any doubt (no answer on this
        // mint inside the window, a closed streak, a role not observed `Live`)
        // falls through to the ping, unchanged.
        let conductor_healthy = match self.registry.client(self.role) {
            Some(hc)
                if crate::hc_client_registry::bridge_vouched_within(
                    self.role,
                    hc.connection_generation(),
                    HEARTBEAT_VOUCH_WINDOW,
                ) =>
            {
                crate::metrics::inc_bridge_probe_vouched(self.role, "heartbeat");
                true
            }
            Some(hc) => match hc.ping().await {
                Ok(crate::hc_client::BridgeProbe::Running) => true,
                // The websocket is fine and the app is not. A node in this
                // state cannot write truth, so it is not healthy — reporting
                // otherwise is the heartbeat's share of the same lie `/health`
                // was telling. The WARN is already emitted once per transition
                // by the observer `ping` folded into.
                Ok(crate::hc_client::BridgeProbe::NotRunning { .. }) => false,
                Err(e) => {
                    tracing::warn!("conductor ping failed: {e}");
                    false
                }
            },
            None => {
                tracing::warn!(
                    role = self.role,
                    "conductor bridge unavailable — supervisor has not re-minted it yet"
                );
                false
            }
        };

        Ok(LiveState {
            free_storage_pct,
            conductor_healthy,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::config::{NetworkConfig, PoolConfig, StewardshipConfig};
    use crate::policy::AutoOrBool;

    fn base_cfg() -> PolicyConfig {
        PolicyConfig {
            pool: PoolConfig {
                accept_general_traffic: AutoOrBool::Auto,
                min_free_storage_pct: 20,
                require_conductor_healthy: true,
            },
            stewardship: StewardshipConfig {
                accept_new_reserves: AutoOrBool::Auto,
                max_storage_pct: 80,
            },
            network: NetworkConfig {
                expose_conductor_externally: false,
                conductor_external_bind: "0.0.0.0:8445".into(),
                conductor_internal_port: 4445,
                conductor_admin_external_bind: "0.0.0.0:8444".into(),
                conductor_admin_internal_port: 4444,
            },
            reservoir: Default::default(),
            write_through: std::collections::HashMap::new(),
        }
    }

    struct TestPublisher {
        tx: tokio::sync::mpsc::UnboundedSender<Published>,
    }

    #[async_trait::async_trait]
    impl Publisher for TestPublisher {
        async fn publish(&self, p: Published) -> anyhow::Result<()> {
            self.tx.send(p)?;
            Ok(())
        }
    }

    struct TestProbe {
        state: LiveState,
    }

    #[async_trait::async_trait]
    impl LiveProbe for TestProbe {
        async fn sample(&self) -> anyhow::Result<LiveState> {
            Ok(self.state)
        }
    }

    #[tokio::test]
    async fn first_tick_transitions_starting_to_online() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = HeartbeatTask::new(
            base_cfg(),
            TestPublisher { tx },
            TestProbe {
                state: LiveState {
                    free_storage_pct: 50,
                    conductor_healthy: true,
                },
            },
        );
        task.tick_once().await.unwrap();
        let p = rx.recv().await.unwrap();
        assert_eq!(p.status, "online");
        assert!(p.flags.general_pool_member);
    }

    #[tokio::test]
    async fn degraded_on_unhealthy_conductor() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = HeartbeatTask::new(
            base_cfg(),
            TestPublisher { tx },
            TestProbe {
                state: LiveState {
                    free_storage_pct: 50,
                    conductor_healthy: false,
                },
            },
        );
        task.tick_once().await.unwrap(); // Starting -> Online (first tick always transitions)
        let _ = rx.recv().await.unwrap(); // online
        task.tick_once().await.unwrap(); // Online -> Degraded since flags.general_pool_member=false
        let p = rx.recv().await.unwrap();
        assert_eq!(p.status, "degraded");
        assert!(!p.flags.general_pool_member);
    }

    #[tokio::test]
    async fn announce_leaving_publishes_leaving_status() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = HeartbeatTask::new(
            base_cfg(),
            TestPublisher { tx },
            TestProbe {
                state: LiveState {
                    free_storage_pct: 50,
                    conductor_healthy: true,
                },
            },
        );
        task.announce_leaving().await.unwrap();
        let p = rx.recv().await.unwrap();
        assert_eq!(p.status, "leaving");
    }

    #[tokio::test]
    async fn enter_maintenance_publishes_maintenance_on_next_tick() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = HeartbeatTask::new(
            base_cfg(),
            TestPublisher { tx },
            TestProbe {
                state: LiveState {
                    free_storage_pct: 50,
                    conductor_healthy: true,
                },
            },
        );
        task.tick_once().await.unwrap(); // Starting -> Online
        let _ = rx.recv().await;
        task.enter_maintenance().await;
        task.tick_once().await.unwrap();
        let p = rx.recv().await.unwrap();
        assert_eq!(p.status, "maintenance");
    }

    #[tokio::test]
    async fn maintenance_persists_across_ticks_until_explicit_exit() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = HeartbeatTask::new(
            base_cfg(),
            TestPublisher { tx },
            TestProbe {
                state: LiveState {
                    free_storage_pct: 50,
                    conductor_healthy: true,
                },
            },
        );
        task.tick_once().await.unwrap();
        let _ = rx.recv().await;
        task.enter_maintenance().await;
        for _ in 0..3 {
            task.tick_once().await.unwrap();
            let p = rx.recv().await.unwrap();
            assert_eq!(p.status, "maintenance");
        }
    }

    #[tokio::test]
    async fn exit_maintenance_returns_to_online() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = HeartbeatTask::new(
            base_cfg(),
            TestPublisher { tx },
            TestProbe {
                state: LiveState {
                    free_storage_pct: 50,
                    conductor_healthy: true,
                },
            },
        );
        task.tick_once().await.unwrap();
        let _ = rx.recv().await;
        task.enter_maintenance().await;
        task.tick_once().await.unwrap();
        let _ = rx.recv().await; // maintenance
        task.exit_maintenance().await;
        task.tick_once().await.unwrap();
        let p = rx.recv().await.unwrap();
        assert_eq!(p.status, "online");
    }

    #[test]
    fn measure_free_pct_returns_bounded_value() {
        let tmp = tempfile::tempdir().expect("tmp dir");
        let pct = measure_free_pct(tmp.path()).expect("measure");
        assert!(pct <= 100, "free pct within bounds: {pct}");
    }

    #[tokio::test]
    async fn archetype_class_propagates() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let task = HeartbeatTask::new(
            base_cfg(),
            TestPublisher { tx },
            TestProbe {
                state: LiveState {
                    free_storage_pct: 50,
                    conductor_healthy: true,
                },
            },
        )
        .with_archetype_class("home-nuc".into());
        task.tick_once().await.unwrap();
        let p = rx.recv().await.unwrap();
        assert_eq!(p.archetype_class.as_deref(), Some("home-nuc"));
    }

    // ---- ZomeCallPublisher resolves through the registry -------------------
    //
    // Regression coverage for the fourth-unsupervised-client defect: before
    // this fix, `ZomeCallPublisher` held its own private `Arc<HcClient>` for
    // the life of the process, so a bridge supervisor re-mint into the
    // registry never reached it. Now it resolves `registry.client(role)` on
    // every publish — proven here by an empty registry (no live conductor
    // needed): the slot being `None` must surface as an honest error, never a
    // panic, and the error must name which role is missing so an operator
    // reading the log knows what to look for.

    #[tokio::test]
    async fn publisher_errors_honestly_when_its_registry_role_is_unset() {
        let registry = std::sync::Arc::new(crate::hc_client_registry::HcClientRegistry::empty());
        let agent = holochain_types::prelude::AgentPubKey::from_raw_36(vec![0u8; 36]);
        let publisher = ZomeCallPublisher::new(registry, "infrastructure", agent);
        let err = publisher
            .publish(Published {
                status: "online".into(),
                flags: EvaluatedFlags {
                    general_pool_member: true,
                    accepting_stewardship_reserves: false,
                },
                archetype_class: None,
            })
            .await
            .expect_err("no client in the registry slot must be an Err, never a panic");
        assert!(
            err.to_string().contains("infrastructure"),
            "the error must name the unavailable role: {err}"
        );
    }
}
