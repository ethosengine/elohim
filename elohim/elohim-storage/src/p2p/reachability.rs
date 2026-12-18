//! Evidence-only reachability from AutoNAT v2 probes.
//!
//! An address is `confirmed` only when an AutoNAT v2 server dialled it back,
//! and `failed` when a server reported it unreachable. Nothing else counts as
//! evidence: announced addresses and relay reservations also reach the swarm's
//! external-address set (the relay client confirms `/p2p-circuit` addresses),
//! so NAT status is never derived from `Swarm::external_addresses()`.
//!
//! The upstream client never re-probes a failed candidate, so `private`
//! persists until another address is confirmed or the process restarts.

use std::collections::BTreeSet;

use libp2p::multiaddr::Protocol;
use libp2p::Multiaddr;

/// Rolled-up reachability, as the `/p2p/status` `natStatus` wire values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NatStatus {
    Unknown,
    Public,
    Private,
}

impl NatStatus {
    /// The lowercase wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Public => "public",
            Self::Private => "private",
        }
    }
}

/// Probe verdicts per address.
#[derive(Debug, Default)]
pub struct ReachabilityTracker {
    confirmed: BTreeSet<Multiaddr>,
    failed: BTreeSet<Multiaddr>,
}

fn is_relayed(addr: &Multiaddr) -> bool {
    addr.iter().any(|p| matches!(p, Protocol::P2pCircuit))
}

impl ReachabilityTracker {
    /// A server dialled `addr` back.
    pub fn probe_confirmed(&mut self, addr: &Multiaddr) {
        if is_relayed(addr) {
            return;
        }
        self.failed.remove(addr);
        self.confirmed.insert(addr.clone());
    }

    /// A server reported `addr` unreachable.
    pub fn probe_failed(&mut self, addr: &Multiaddr) {
        if is_relayed(addr) {
            return;
        }
        self.confirmed.remove(addr);
        self.failed.insert(addr.clone());
    }

    /// The swarm expired `addr` as an external address.
    pub fn address_expired(&mut self, addr: &Multiaddr) {
        self.confirmed.remove(addr);
    }

    /// Public if any address is confirmed, else private if any failed, else unknown.
    pub fn status(&self) -> NatStatus {
        if !self.confirmed.is_empty() {
            NatStatus::Public
        } else if !self.failed.is_empty() {
            NatStatus::Private
        } else {
            NatStatus::Unknown
        }
    }

    /// Confirmed addresses, sorted and unique.
    pub fn confirmed(&self) -> Vec<Multiaddr> {
        self.confirmed.iter().cloned().collect()
    }

    pub fn confirmed_count(&self) -> usize {
        self.confirmed.len()
    }

    pub fn failed_count(&self) -> usize {
        self.failed.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(s: &str) -> Multiaddr {
        s.parse().unwrap()
    }

    #[test]
    fn unknown_until_evidence() {
        let t = ReachabilityTracker::default();
        assert_eq!(t.status(), NatStatus::Unknown);
        assert!(t.confirmed().is_empty());
    }

    #[test]
    fn public_after_probe_confirmed() {
        let mut t = ReachabilityTracker::default();
        let a = addr("/ip4/203.0.113.7/tcp/9876");
        t.probe_confirmed(&a);
        assert_eq!(t.status(), NatStatus::Public);
        assert_eq!(t.confirmed(), vec![a]);
    }

    #[test]
    fn relayed_address_ignored() {
        let mut t = ReachabilityTracker::default();
        let relay = libp2p::identity::Keypair::generate_ed25519()
            .public()
            .to_peer_id();
        t.probe_confirmed(&addr(&format!(
            "/ip4/1.2.3.4/tcp/4001/p2p/{relay}/p2p-circuit"
        )));
        assert_eq!(t.status(), NatStatus::Unknown);
    }

    #[test]
    fn private_after_failed_then_public() {
        let mut t = ReachabilityTracker::default();
        let a = addr("/ip4/203.0.113.7/tcp/9876");
        let b = addr("/ip4/203.0.113.8/tcp/9876");
        t.probe_failed(&a);
        assert_eq!(t.status(), NatStatus::Private);
        assert_eq!(t.failed_count(), 1);
        t.probe_confirmed(&b);
        assert_eq!(t.status(), NatStatus::Public);
        t.probe_confirmed(&a);
        assert_eq!(t.failed_count(), 0);
        assert_eq!(t.confirmed_count(), 2);
    }

    #[test]
    fn expiry_drops_confirmed() {
        let mut t = ReachabilityTracker::default();
        let a = addr("/ip4/203.0.113.7/tcp/9876");
        t.probe_confirmed(&a);
        t.address_expired(&a);
        assert_eq!(t.status(), NatStatus::Unknown);
        t.probe_failed(&addr("/ip4/203.0.113.9/tcp/1"));
        t.address_expired(&addr("/ip4/198.51.100.1/tcp/1"));
        assert_eq!(t.status(), NatStatus::Private);
    }

    #[test]
    fn confirmed_list_sorted_unique() {
        let mut t = ReachabilityTracker::default();
        let a = addr("/ip4/203.0.113.9/tcp/1");
        let b = addr("/ip4/203.0.113.1/tcp/1");
        t.probe_confirmed(&a);
        t.probe_confirmed(&b);
        t.probe_confirmed(&a);
        let list = t.confirmed();
        assert_eq!(list.len(), 2);
        let mut sorted = list.clone();
        sorted.sort();
        assert_eq!(list, sorted);
    }

    #[test]
    fn wire_values_are_lowercase() {
        assert_eq!(NatStatus::Unknown.as_str(), "unknown");
        assert_eq!(NatStatus::Public.as_str(), "public");
        assert_eq!(NatStatus::Private.as_str(), "private");
    }
}
