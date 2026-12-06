//! Local network discovery
//!
//! Discovers other Elohim peers (nodes, apps, doorways) on the local network
//! using mDNS and broadcasts notifications when new peers are found.

// TODO(elohim-hub-boundaries-design, row steward/node/src/dashboard/*): becomes
// `DwellingHub::operator_surface()`'s router. Not wired yet: nothing constructs
// `DiscoveryService`, so the dashboard's discovery and pairing routes read an
// always-empty peer list; the mDNS announce/scan, the pairing request/accept
// exchange and the `PairingMessage` wire are all unconnected.

use super::DiscoveredPeer;
use std::collections::HashMap;
use std::net::IpAddr;
use tokio::sync::mpsc;

/// mDNS service types we announce and listen for
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
pub const ELOHIM_NODE_SERVICE: &str = "_elohim-node._tcp.local.";
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
pub const ELOHIM_APP_SERVICE: &str = "_elohim-app._tcp.local.";
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
pub const ELOHIM_DOORWAY_SERVICE: &str = "_elohim-doorway._tcp.local.";

/// Discovery event sent when peers are found
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
#[derive(Debug, Clone)]
pub enum DiscoveryEvent {
    /// New peer discovered
    PeerDiscovered(DiscoveredPeer),
    /// Peer went offline
    PeerLost(String), // peer_id
    /// Pairing request received
    PairingRequest {
        from_peer_id: String,
        request_id: String,
    },
}

/// Discovery service configuration
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
#[derive(Debug, Clone)]
pub struct DiscoveryConfig {
    /// Enable mDNS discovery
    pub mdns_enabled: bool,
    /// Service name to announce
    pub service_name: String,
    /// Instance name (unique per node)
    pub instance_name: String,
    /// Port to announce
    pub port: u16,
    /// Additional TXT records
    pub txt_records: HashMap<String, String>,
}

/// Discovery service handle
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
pub struct DiscoveryService {
    config: DiscoveryConfig,
    event_tx: mpsc::Sender<DiscoveryEvent>,
    discovered: HashMap<String, DiscoveredPeer>,
}

#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
impl DiscoveryService {
    pub fn new(config: DiscoveryConfig, event_tx: mpsc::Sender<DiscoveryEvent>) -> Self {
        Self {
            config,
            event_tx,
            discovered: HashMap::new(),
        }
    }

    /// Start the discovery service
    pub async fn start(&mut self) -> anyhow::Result<()> {
        if !self.config.mdns_enabled {
            tracing::info!("mDNS discovery disabled");
            return Ok(());
        }

        tracing::info!(
            "Starting mDNS discovery, announcing as {}",
            self.config.instance_name
        );

        // TODO: Implement actual mDNS using libp2p-mdns or mdns crate
        // For now, this is a placeholder

        Ok(())
    }

    /// Trigger a manual network scan
    pub async fn scan_network(&mut self) -> Vec<DiscoveredPeer> {
        tracing::info!("Scanning local network for Elohim peers...");

        // TODO: Implement network scanning
        // 1. mDNS query for _elohim-*._tcp.local
        // 2. ARP scan for MAC addresses
        // 3. Check libp2p peer discovery

        self.discovered.values().cloned().collect()
    }

    /// Get MAC address for an IP
    pub fn get_mac_for_ip(_ip: IpAddr) -> Option<String> {
        // TODO: Implement ARP lookup
        // On Linux: read /proc/net/arp
        // On macOS: use arp command
        None
    }

    /// Send a pairing request to a peer
    pub async fn send_pairing_request(&self, peer_id: &str) -> anyhow::Result<String> {
        tracing::info!("Sending pairing request to {}", peer_id);

        // Generate request ID
        let request_id = uuid::Uuid::new_v4().to_string();

        // TODO: Implement pairing protocol
        // 1. Connect to peer via libp2p
        // 2. Send PairingRequest message
        // 3. Wait for response

        Ok(request_id)
    }

    /// Accept a pairing request
    pub async fn accept_pairing(
        &self,
        request_id: &str,
        _operator_keys: &OperatorKeys,
        _network_info: &NetworkInfo,
    ) -> anyhow::Result<()> {
        tracing::info!("Accepting pairing request {}", request_id);

        // TODO: Implement pairing acceptance
        // 1. Send acceptance message with keys and network info
        // 2. Establish trust relationship
        // 3. Begin sync

        Ok(())
    }
}

/// Operator keys sent during pairing
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
#[derive(Debug, Clone)]
pub struct OperatorKeys {
    /// Operator's agent public key
    pub agent_pub_key: String,
    /// Cluster key for this family
    pub cluster_key: String,
}

/// Network information sent during pairing
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
#[derive(Debug, Clone)]
pub struct NetworkInfo {
    /// Cluster name to join
    pub cluster_name: String,
    /// Known doorway URLs for bootstrap
    pub doorways: Vec<String>,
    /// Known peer addresses
    pub peers: Vec<String>,
}

/// Message types for pairing protocol
#[expect(
    dead_code,
    reason = "planned, not started: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/dashboard/*"
)]
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum PairingMessage {
    /// Initial discovery announcement
    Announce {
        peer_id: String,
        peer_type: String,
        hostname: String,
        mac_address: Option<String>,
    },

    /// Request to pair with a node
    PairingRequest {
        request_id: String,
        from_peer_id: String,
        from_hostname: String,
    },

    /// Accept pairing request
    PairingAccept {
        request_id: String,
        operator_agent_key: String,
        cluster_key: String,
        cluster_name: String,
        doorways: Vec<String>,
    },

    /// Reject pairing request
    PairingReject { request_id: String, reason: String },
}
