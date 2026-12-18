//! libp2p-metrics (prometheus-client 0.25) exported through `crate::metrics::gather_text()`.
//!
//! Recorders exist upstream only for swarm, kad, gossipsub, identify, relay server,
//! dcutr and ping; relay client, autonat, mdns and request-response events are not
//! recorded. The registry is process-global and shared: a process that builds a
//! second swarm still sums swarm counters, but its bandwidth and gossipsub wiring
//! lands in a throwaway registry (see [`with_gossipsub_registry`] and [`bandwidth_registry`]).
//!
//! Inside this crate `crate::metrics` is the `prometheus` registry and
//! `libp2p::metrics` is libp2p-metrics; never import the latter unqualified.

use std::ops::{Deref, DerefMut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use libp2p::metrics::{Metrics, Recorder, Registry};
use libp2p::swarm::SwarmEvent;
use prometheus_client::encoding::text::encode_registry;

struct Shared {
    registry: Mutex<Registry>,
    metrics: Metrics,
}

static SHARED: OnceLock<Shared> = OnceLock::new();
/// Bandwidth lives in its own registry: `with_bandwidth_metrics` returns a builder
/// whose type borrows the `&mut Registry`, so that borrow must outlive
/// `.with_behaviour`, which takes the shared lock for gossipsub.
static BANDWIDTH: OnceLock<Mutex<Registry>> = OnceLock::new();
static BANDWIDTH_WIRED: AtomicBool = AtomicBool::new(false);
static GOSSIPSUB_WIRED: AtomicBool = AtomicBool::new(false);

fn shared() -> &'static Shared {
    SHARED.get_or_init(|| {
        let mut registry = Registry::default();
        let metrics = Metrics::new(&mut registry);
        Shared {
            registry: Mutex::new(registry),
            metrics,
        }
    })
}

fn bandwidth() -> &'static Mutex<Registry> {
    BANDWIDTH.get_or_init(|| Mutex::new(Registry::default()))
}

/// Registry a wiring site registers into: the process-wide one the first time,
/// a throwaway one for any later caller (a duplicate TYPE line breaks the classic
/// text parser).
pub enum RegistryClaim {
    /// The shared registry, held under its lock.
    Shared(MutexGuard<'static, Registry>),
    /// A registry nothing scrapes.
    Scratch(Registry),
}

impl Deref for RegistryClaim {
    type Target = Registry;
    fn deref(&self) -> &Registry {
        match self {
            Self::Shared(guard) => guard,
            Self::Scratch(registry) => registry,
        }
    }
}

impl DerefMut for RegistryClaim {
    fn deref_mut(&mut self) -> &mut Registry {
        match self {
            Self::Shared(guard) => guard,
            Self::Scratch(registry) => registry,
        }
    }
}

fn claim(flag: &AtomicBool, target: &'static Mutex<Registry>) -> RegistryClaim {
    if flag.swap(true, Ordering::AcqRel) {
        RegistryClaim::Scratch(Registry::default())
    } else {
        RegistryClaim::Shared(target.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Registry for `SwarmBuilder::with_bandwidth_metrics`. Keep the claim alive until
/// the swarm is built (the builder's type borrows it); it locks only the bandwidth
/// registry, so `.with_behaviour` may take the gossipsub claim meanwhile.
pub fn bandwidth_registry() -> RegistryClaim {
    claim(&BANDWIDTH_WIRED, bandwidth())
}

/// Run `f` against the shared registry the first time, else a throwaway one. Never
/// call it re-entrantly from `f`: the lock is not.
pub fn with_gossipsub_registry<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    let mut registry = claim(&GOSSIPSUB_WIRED, &shared().registry);
    f(&mut registry)
}

/// Record a protocol event. Lock-free with respect to the registry.
pub fn record<E>(event: &E)
where
    Metrics: Recorder<E>,
{
    shared().metrics.record(event);
}

/// Record a swarm event (before it is matched and moved).
pub fn record_swarm_event<B>(event: &SwarmEvent<B>) {
    shared().metrics.record(event);
}

/// Classic Prometheus 0.0.4 text of the shared registry: no `# EOF`, no `# UNIT`.
/// Empty on encode failure, mirroring `crate::metrics::gather_text`.
pub fn encode_text() -> String {
    let mut text = String::new();
    for registry in [&shared().registry, bandwidth()] {
        let guard = registry.lock().unwrap_or_else(PoisonError::into_inner);
        if encode_registry(&mut text, &guard).is_err() {
            return String::new();
        }
    }
    text.lines()
        .filter(|line| !line.starts_with("# UNIT "))
        .map(|line| format!("{line}\n"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use libp2p::core::transport::ListenerId;
    use libp2p::gossipsub;
    use libp2p::Multiaddr;
    use prometheus_client::metrics::counter::Counter;

    fn type_lines(text: &str) -> Vec<&str> {
        text.lines().filter(|l| l.starts_with("# TYPE ")).collect()
    }

    #[test]
    fn encode_text_exports_unlabelled_swarm_counters_from_boot() {
        let text = encode_text();
        assert!(text.contains("libp2p_swarm_dial_attempt_total"), "{text}");
        assert!(text.contains("libp2p_swarm_listener_error_total"), "{text}");
        assert!(!text.lines().any(|l| l.starts_with("# EOF")));
        assert!(!text.lines().any(|l| l.starts_with("# UNIT ")));
    }

    #[test]
    fn encode_text_has_only_classic_types() {
        record_swarm_event(&SwarmEvent::<()>::NewListenAddr {
            listener_id: ListenerId::next(),
            address: "/ip4/127.0.0.1/tcp/4001".parse::<Multiaddr>().unwrap(),
        });
        let text = encode_text();
        let types = type_lines(&text);
        assert!(!types.is_empty());
        for line in types {
            assert!(
                ["counter", "gauge", "histogram"]
                    .iter()
                    .any(|t| line.ends_with(&format!(" {t}"))),
                "non-classic TYPE: {line}"
            );
        }
    }

    #[test]
    fn swarm_event_is_recorded() {
        record_swarm_event(&SwarmEvent::<()>::NewListenAddr {
            listener_id: ListenerId::next(),
            address: "/ip4/127.0.0.1/tcp/4002".parse::<Multiaddr>().unwrap(),
        });
        assert!(encode_text().contains("libp2p_swarm_new_listen_addr_total"));
    }

    #[test]
    fn gossipsub_message_event_counts() {
        let message = gossipsub::Message {
            source: None,
            data: vec![1, 2, 3],
            sequence_number: None,
            topic: gossipsub::IdentTopic::new("t").hash(),
        };
        record(&gossipsub::Event::Message {
            propagation_source: libp2p::PeerId::random(),
            message_id: gossipsub::MessageId::new(b"m"),
            message,
        });
        assert!(encode_text().contains("libp2p_gossipsub_messages_total"));
    }

    #[test]
    fn claim_registers_once() {
        static FLAG: AtomicBool = AtomicBool::new(false);
        static TARGET: OnceLock<Mutex<Registry>> = OnceLock::new();
        let target = TARGET.get_or_init(|| Mutex::new(Registry::default()));
        for _ in 0..2 {
            let mut c = claim(&FLAG, target);
            c.register("probe", "probe", Counter::<u64>::default());
        }
        let mut text = String::new();
        encode_registry(&mut text, &target.lock().unwrap()).unwrap();
        assert_eq!(text.matches("# TYPE probe ").count(), 1, "{text}");
    }
}
