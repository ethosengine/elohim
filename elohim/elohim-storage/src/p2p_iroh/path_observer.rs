//! iroh path observability: which path (direct, relay) carries each peer's
//! traffic, its RTT, and connection open/close accounting.
//!
//! One [`EndpointHooks`] hook sees every handshake on the endpoint (dialed and
//! accepted, every ALPN including iroh-blobs and iroh-gossip). Per connection it
//! spawns one task bounded by the connection's lifetime that follows
//! `path_events()` and the close reason. A sampler task folds the live
//! connections per peer on an interval and publishes the gauges.
//!
//! Binding rules from iroh's hooks.rs: the hook holds no `Endpoint`, and never
//! clones the `Connection` out of `after_handshake`. Only the weak handle, its
//! `closed()` future (registered here, while `&conn` is a live strong
//! reference) and the owned `path_events()` stream leave the hook.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use iroh::endpoint::{
    AfterHandshakeOutcome, Connection, ConnectionError, EndpointHooks, PathEvent,
    WeakConnectionHandle,
};
use iroh::{EndpointId, TransportAddr};

use super::auth::{IDENTITY_HANDSHAKE_ALPN, TRUST_ALPN};
use super::codec::OBSERVATION_LOG_ALPN;
use super::epr::{EPR_ALPN, EPR_ATOM_ALPN};
use super::shard::SHARD_ALPN;
use super::sync::SYNC_ALPN;
use super::view_fed::VIEW_FED_ALPN;

/// Default sampler interval; `ELOHIM_IROH_PATH_SAMPLE_SECS` overrides (1..=300).
pub const DEFAULT_PATH_SAMPLE_SECS: u64 = 15;

/// Selected-path class of one connection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    None = 0,
    Direct = 1,
    Relay = 2,
    Other = 3,
}

impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Direct => "direct",
            Self::Relay => "relay",
            Self::Other => "other",
        }
    }

    pub(crate) fn of_addr(addr: &TransportAddr) -> Self {
        if addr.is_ip() {
            Self::Direct
        } else if addr.is_relay() {
            Self::Relay
        } else {
            Self::Other
        }
    }

    fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Direct,
            2 => Self::Relay,
            3 => Self::Other,
            _ => Self::None,
        }
    }

    /// Roll-up rank for one peer: direct beats relay beats other.
    fn rank(self) -> u8 {
        match self {
            Self::Direct => 3,
            Self::Relay => 2,
            Self::Other => 1,
            Self::None => 0,
        }
    }
}

/// Bounded label for a connection's ALPN.
pub(crate) fn alpn_class(alpn: &[u8]) -> &'static str {
    match alpn {
        a if a == SYNC_ALPN => "sync",
        a if a == EPR_ALPN => "epr",
        a if a == EPR_ATOM_ALPN => "epr-atom",
        a if a == SHARD_ALPN => "shard",
        a if a == VIEW_FED_ALPN => "view-fed",
        a if a == IDENTITY_HANDSHAKE_ALPN => "identity",
        a if a == TRUST_ALPN => "trust",
        a if a == OBSERVATION_LOG_ALPN => "observation",
        a if a == iroh_blobs::ALPN => "blobs",
        a if a == iroh_gossip::ALPN => "gossip",
        _ => "other",
    }
}

/// Close reason label. `ConnectionError` is not `#[non_exhaustive]` in the
/// pinned noq-proto, so this match lists every variant and has no wildcard: a new
/// upstream variant is a compile error, which is wanted.
pub(crate) fn close_reason(e: &ConnectionError) -> &'static str {
    match e {
        ConnectionError::ApplicationClosed(_) => "app",
        ConnectionError::TimedOut => "timeout",
        ConnectionError::Reset => "reset",
        ConnectionError::LocallyClosed => "local",
        ConnectionError::TransportError(_) | ConnectionError::ConnectionClosed(_) => "transport",
        ConnectionError::VersionMismatch | ConnectionError::CidsExhausted => "other",
    }
}

struct Tracked {
    peer: EndpointId,
    alpn_class: &'static str,
    weak: WeakConnectionHandle,
    selected: AtomicU8,
}

#[derive(Default)]
struct Inner {
    conns: Mutex<HashMap<usize, Arc<Tracked>>>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IrohPathObserverInner")
    }
}

/// Registry of live iroh connections, fed by the endpoint hook.
#[derive(Clone, Debug, Default)]
pub struct IrohPathObserver {
    inner: Arc<Inner>,
}

impl IrohPathObserver {
    pub fn new() -> Self {
        Self::default()
    }

    pub(crate) fn hook(&self) -> PathHook {
        PathHook {
            inner: self.inner.clone(),
        }
    }

    /// Live connections currently tracked (leak detection).
    pub fn tracked(&self) -> usize {
        self.inner.conns.lock().map(|g| g.len()).unwrap_or(0)
    }

    #[cfg(test)]
    fn inner_strong_count(&self) -> usize {
        Arc::strong_count(&self.inner)
    }
}

/// The endpoint hook. Holds no `Endpoint`.
#[derive(Debug)]
pub(crate) struct PathHook {
    inner: Arc<Inner>,
}

fn selected_path(conn: &Connection) -> Option<(Kind, Duration)> {
    conn.paths()
        .iter()
        .find(|p| p.is_selected())
        .map(|p| (Kind::of_addr(p.remote_addr()), p.rtt()))
}

impl EndpointHooks for PathHook {
    async fn after_handshake<'a>(&'a self, conn: &'a Connection) -> AfterHandshakeOutcome {
        let id = conn.stable_id();
        let peer = conn.remote_id();
        let class = alpn_class(conn.alpn());
        let side = if conn.side().is_client() {
            "dialed"
        } else {
            "accepted"
        };
        crate::metrics::inc_iroh_connection(side, class);
        let initial = selected_path(conn).map_or(Kind::None, |(k, _)| k);
        let weak = conn.weak_handle();
        // Registered now, while `&conn` keeps a strong reference alive; called
        // later it could resolve to None at once for a short-lived connection.
        let closed = weak.closed();
        let mut events = conn.path_events();
        let tracked = Arc::new(Tracked {
            peer,
            alpn_class: class,
            weak,
            selected: AtomicU8::new(initial as u8),
        });
        if let Ok(mut g) = self.inner.conns.lock() {
            g.insert(id, tracked.clone());
        }
        crate::metrics::iroh_conn_open(&peer_label(&peer), initial.label());
        let mut guard = ConnGuard {
            inner: self.inner.clone(),
            id,
            tracked: tracked.clone(),
            reason: "unknown",
        };
        tokio::spawn(async move {
            tokio::pin!(closed);
            loop {
                tokio::select! {
                    biased;
                    c = &mut closed => {
                        if let Some(c) = c {
                            guard.reason = close_reason(&c.reason);
                        }
                        break;
                    }
                    ev = events.next() => match ev {
                        Some(PathEvent::Selected { remote_addr, .. }) => {
                            let to = Kind::of_addr(&remote_addr);
                            let from = Kind::from_u8(tracked.selected.swap(to as u8, Ordering::Relaxed));
                            crate::metrics::iroh_path_selected(from.label(), to.label());
                        }
                        Some(PathEvent::Opened { remote_addr, .. }) => {
                            crate::metrics::inc_iroh_path_event("opened", Kind::of_addr(&remote_addr).label());
                        }
                        Some(PathEvent::Closed { remote_addr, .. }) => {
                            crate::metrics::inc_iroh_path_event("closed", Kind::of_addr(&remote_addr).label());
                        }
                        // The sampler re-establishes the truth on its next tick.
                        Some(PathEvent::Lagged { .. }) => crate::metrics::inc_iroh_path_event("lagged", "none"),
                        Some(_) => {}
                        None => break,
                    }
                }
            }
            drop(guard);
        });
        AfterHandshakeOutcome::Accept
    }
}

/// Removes the registry entry and settles the gauges when the connection task
/// ends, including on panic or abort.
struct ConnGuard {
    inner: Arc<Inner>,
    id: usize,
    tracked: Arc<Tracked>,
    reason: &'static str,
}

impl Drop for ConnGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = self.inner.conns.lock() {
            g.remove(&self.id);
        }
        let kind = Kind::from_u8(self.tracked.selected.load(Ordering::Relaxed));
        crate::metrics::iroh_conn_close(
            &peer_label(&self.tracked.peer),
            kind.label(),
            self.tracked.alpn_class,
            self.reason,
        );
    }
}

fn peer_label(id: &EndpointId) -> String {
    id.fmt_short().to_string()
}

/// Sampler interval from `ELOHIM_IROH_PATH_SAMPLE_SECS`, clamped to 1..=300.
pub fn sample_interval_from_env() -> Duration {
    let secs = std::env::var("ELOHIM_IROH_PATH_SAMPLE_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_PATH_SAMPLE_SECS)
        .clamp(1, 300);
    Duration::from_secs(secs)
}

/// Fold the live connections per peer every `every` and publish the per-peer
/// gauges, until `stop` changes or its sender drops.
pub fn spawn_iroh_path_sampler(
    obs: IrohPathObserver,
    every: Duration,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                _ = stop.changed() => return,
                _ = tick.tick() => {}
            }
            sample_once(&obs);
        }
    })
}

fn sample_once(obs: &IrohPathObserver) {
    let snapshot: Vec<(usize, Arc<Tracked>)> = obs
        .inner
        .conns
        .lock()
        .map(|g| g.iter().map(|(k, v)| (*k, v.clone())).collect())
        .unwrap_or_default();
    let mut per_peer: HashMap<EndpointId, (Kind, Option<Duration>)> = HashMap::new();
    for (id, tracked) in snapshot {
        // A transient strong handle, held for microseconds and never across an
        // await or a lock. If the application dropped its last handle meanwhile,
        // the close happens on this drop instead.
        let Some(conn) = tracked.weak.upgrade() else {
            if let Ok(mut g) = obs.inner.conns.lock() {
                g.remove(&id);
            }
            continue;
        };
        let selected = selected_path(&conn);
        drop(conn);
        let Some((kind, rtt)) = selected else {
            continue;
        };
        let entry = per_peer.entry(tracked.peer).or_insert((Kind::None, None));
        if kind.rank() > entry.0.rank() {
            *entry = (kind, Some(rtt));
        } else if kind == entry.0 {
            entry.1 = Some(entry.1.map_or(rtt, |r| r.min(rtt)));
        }
    }
    crate::metrics::publish_iroh_paths(
        per_peer
            .iter()
            .map(|(p, (k, r))| (peer_label(p), k.label(), r.map(|d| d.as_secs_f64())))
            .collect(),
    );
    crate::metrics::set_iroh_path_observer_tracked(
        i64::try_from(obs.tracked()).unwrap_or(i64::MAX),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_of_addr_classifies_ip_relay() {
        let ip = TransportAddr::Ip("127.0.0.1:4433".parse().unwrap());
        assert_eq!(Kind::of_addr(&ip), Kind::Direct);
        let relay = TransportAddr::Relay("https://relay.example.org".parse().unwrap());
        assert_eq!(Kind::of_addr(&relay), Kind::Relay);
        assert_eq!(Kind::from_u8(Kind::Relay as u8), Kind::Relay);
        assert_eq!(Kind::from_u8(9), Kind::None);
    }

    #[test]
    fn alpn_class_is_bounded() {
        let cases: [(&[u8], &str); 10] = [
            (SYNC_ALPN, "sync"),
            (EPR_ALPN, "epr"),
            (EPR_ATOM_ALPN, "epr-atom"),
            (SHARD_ALPN, "shard"),
            (VIEW_FED_ALPN, "view-fed"),
            (IDENTITY_HANDSHAKE_ALPN, "identity"),
            (TRUST_ALPN, "trust"),
            (OBSERVATION_LOG_ALPN, "observation"),
            (iroh_blobs::ALPN, "blobs"),
            (iroh_gossip::ALPN, "gossip"),
        ];
        for (alpn, class) in cases {
            assert_eq!(alpn_class(alpn), class);
        }
        assert_eq!(alpn_class(b"/something/else"), "other");
    }

    #[test]
    fn close_reason_labels_unit_variants() {
        assert_eq!(close_reason(&ConnectionError::Reset), "reset");
        assert_eq!(close_reason(&ConnectionError::TimedOut), "timeout");
        assert_eq!(close_reason(&ConnectionError::LocallyClosed), "local");
        assert_eq!(close_reason(&ConnectionError::VersionMismatch), "other");
        assert_eq!(close_reason(&ConnectionError::CidsExhausted), "other");
    }

    fn loopback_config(dir: &std::path::Path) -> super::super::IrohConfig {
        super::super::IrohConfig {
            blobs_dir: dir.join("blobs_iroh"),
            secret_key_path: dir.join("iroh.key"),
            relay_url: None,
            use_n0_relays: false,
            use_n0_discovery: false,
            discovery_resolvers: vec![],
        }
    }

    fn metric_line_value(body: &str, prefix: &str) -> Option<f64> {
        body.lines()
            .find(|l| l.starts_with(prefix))
            .and_then(|l| l.rsplit(' ').next())
            .and_then(|v| v.parse().ok())
    }

    /// A loopback connection held open: the dialer reports a direct path for the
    /// peer, the hook counts the dial, and closing everything leaves no tracked
    /// connection and no per-peer series.
    #[tokio::test]
    async fn loopback_connection_is_direct_and_cleans_up() {
        crate::metrics::register_all();
        let run = async {
            let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let a = super::super::IrohNode::start(loopback_config(da.path()))
                .await
                .unwrap();
            let b = super::super::IrohNode::start(loopback_config(db.path()))
                .await
                .unwrap();
            let b_addr = b.node_addr().await.unwrap();
            let b_label = peer_label(&b.node_id());
            let dialed_line = "elohim_iroh_connections_total{alpn_class=\"blobs\",side=\"dialed\"}";
            let dialed_before =
                metric_line_value(&crate::metrics::gather_text(), dialed_line).unwrap_or(0.0);

            // Held open so the sampler sees a live connection.
            let conn = a
                .endpoint()
                .connect(b_addr, iroh_blobs::ALPN)
                .await
                .unwrap();
            let selected_line =
                format!("elohim_iroh_peer_path_selected{{kind=\"direct\",peer=\"{b_label}\"}}");
            let mut selected = None;
            for _ in 0..250 {
                sample_once(a.path_observer());
                selected = metric_line_value(&crate::metrics::gather_text(), &selected_line);
                if selected == Some(1.0) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let body = crate::metrics::gather_text();
            assert_eq!(selected, Some(1.0), "{body}");
            assert!(
                metric_line_value(&body, dialed_line).unwrap_or(0.0) > dialed_before,
                "{body}"
            );
            assert!(
                body.contains(&format!(
                    "elohim_iroh_peer_path_rtt_seconds{{kind=\"direct\",peer=\"{b_label}\"}}"
                )),
                "{body}"
            );

            conn.close(0u32.into(), b"done");
            drop(conn);
            a.endpoint().close().await;
            b.endpoint().close().await;
            let observer = a.path_observer().clone();
            for _ in 0..250 {
                if observer.tracked() == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert_eq!(observer.tracked(), 0);
            sample_once(&observer);
            let body = crate::metrics::gather_text();
            assert!(
                !body.contains(&format!("peer=\"{b_label}\"")),
                "peer series left behind: {body}"
            );
            a.shutdown().await.unwrap();
            b.shutdown().await.unwrap();
        };
        tokio::time::timeout(Duration::from_secs(30), run)
            .await
            .expect("loopback path test within 30 s");
    }

    #[tokio::test]
    async fn endpoint_releases_hook_on_close() {
        let dir = tempfile::tempdir().unwrap();
        let observer = IrohPathObserver::new();
        let endpoint =
            super::super::build_endpoint_observed(&loopback_config(dir.path()), &observer)
                .await
                .unwrap();
        assert!(observer.inner_strong_count() > 1);
        endpoint.close().await;
        drop(endpoint);
        for _ in 0..250 {
            if observer.inner_strong_count() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(observer.inner_strong_count(), 1);
    }
}
