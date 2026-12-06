//! Capacity announcement types for gossipsub compute discovery.
//!
//! Nodes periodically broadcast their available compute capacity.
//! Training-wheels: broadcast only, no neighbor table consumption yet.

// TODO(elohim-hub-boundaries-design, row steward/node/src/pod/*): stays inside DwellingHub
// (pod monitor / consensus, blade-to-blade on the hub-internal swarm). Not wired yet: no gossipsub
// behaviour broadcasts the capacity announcement (hub-enablement-dial-readiness-2026-06-21.md
// row B1, "gossip announce un-wired").

use elohim_storage::identity::DeliveryCapabilities;
use serde::{Deserialize, Serialize};

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "in progress: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/pod/*"
    )
)]
/// Gossipsub topic for compute capacity announcements.
pub const CAPACITY_TOPIC: &str = "/elohim/compute/capacity/1.0.0";

#[expect(
    dead_code,
    reason = "in progress: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/pod/*"
)]
/// Broadcast interval in seconds.
pub const CAPACITY_BROADCAST_INTERVAL_SECS: u64 = 30;

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "in progress: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/pod/*"
    )
)]
/// Build a capacity announcement from current node state.
///
/// This constructs the announcement that would be published to the
/// `/elohim/compute/capacity/1.0.0` gossipsub topic every 30 seconds.
///
/// Delivery capability strings (from [`DeliveryCapabilities::to_capability_strings()`])
/// are appended to whatever compute capabilities the caller provides,
/// so that neighbors can discover both compute and delivery capabilities
/// from a single gossipsub announcement.
///
/// # TODO: Wire into gossipsub broadcast loop
///
/// The current `ElohimBehaviour` (in `p2p/transport.rs`) does not include a
/// gossipsub behaviour. To enable capacity broadcasts:
///
/// 1. Add `pub gossipsub: gossipsub::Behaviour` to `ElohimBehaviour`
/// 2. Subscribe to `CAPACITY_TOPIC` in `build_swarm()`
/// 3. Spawn a 30-second interval task in `main.rs` that calls
///    `swarm.behaviour_mut().gossipsub.publish(topic, announcement.encode())`
/// 4. Handle incoming `GossipsubEvent::Message` in the swarm event loop to
///    populate the neighbor capacity table (Task 9+)
pub fn build_announcement(
    node_id: &str,
    budget_remaining: u32,
    active_requests: u32,
    queue_depth: u32,
    capabilities: &[String],
    ready: bool,
) -> CapacityAnnouncement {
    CapacityAnnouncement {
        node_id: node_id.into(),
        timestamp: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        budget_remaining,
        active_requests,
        queue_depth,
        estimated_tokens_per_sec: 0.0, // TODO: measure actual throughput
        capabilities: capabilities.to_vec(),
        ready,
    }
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "in progress: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/pod/*"
    )
)]
/// Build a capacity announcement with delivery capabilities merged in.
///
/// This is the preferred constructor when the node has delivery infrastructure
/// (extraction cache, blob store, etc.). Delivery capability strings are
/// appended to the provided compute capabilities so that neighbors can
/// discover what content this peer can serve and at what cache tier.
///
/// # Example
///
/// ```rust,ignore
/// let delivery = DeliveryCapabilities {
///     serves_extracted: true,
///     serves_compressed: true,
///     ready_content: vec!["bafkrei...".into()],
///     cache_tier: CacheTier::Extraction,
/// };
/// let ann = build_announcement_with_delivery(
///     "node-1", 100, 0, 0,
///     &["path-recommendation".into()],
///     true, &delivery,
/// );
/// // ann.capabilities contains both compute and delivery strings
/// ```
pub fn build_announcement_with_delivery(
    node_id: &str,
    budget_remaining: u32,
    active_requests: u32,
    queue_depth: u32,
    capabilities: &[String],
    ready: bool,
    delivery: &DeliveryCapabilities,
) -> CapacityAnnouncement {
    let mut all_caps = capabilities.to_vec();
    all_caps.extend(delivery.to_capability_strings());

    CapacityAnnouncement {
        node_id: node_id.into(),
        timestamp: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        budget_remaining,
        active_requests,
        queue_depth,
        estimated_tokens_per_sec: 0.0, // TODO: measure actual throughput
        capabilities: all_caps,
        ready,
    }
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "in progress: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/pod/*"
    )
)]
/// A node's compute capacity announcement.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapacityAnnouncement {
    pub node_id: String,
    pub timestamp: u64,
    pub budget_remaining: u32,
    pub active_requests: u32,
    pub queue_depth: u32,
    pub estimated_tokens_per_sec: f32,
    pub capabilities: Vec<String>,
    pub ready: bool,
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "in progress: 2026-05-02-elohim-hub-boundaries-design.md, table 'What is hub-shape today vs not', row steward/node/src/pod/*"
    )
)]
impl CapacityAnnouncement {
    /// Encode to MessagePack bytes (4-byte BE length prefix + msgpack).
    pub fn encode(&self) -> Result<Vec<u8>, rmp_serde::encode::Error> {
        let msgpack = rmp_serde::encode::to_vec(self)?;
        let len = (msgpack.len() as u32).to_be_bytes();
        let mut buf = Vec::with_capacity(4 + msgpack.len());
        buf.extend_from_slice(&len);
        buf.extend_from_slice(&msgpack);
        Ok(buf)
    }

    /// Decode from MessagePack bytes (skip 4-byte BE length prefix).
    pub fn decode(bytes: &[u8]) -> Result<Self, rmp_serde::decode::Error> {
        if bytes.len() < 4 {
            return Err(rmp_serde::decode::Error::LengthMismatch(4));
        }
        rmp_serde::decode::from_slice(&bytes[4..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_announcement() -> CapacityAnnouncement {
        CapacityAnnouncement {
            node_id: "node-123".into(),
            timestamp: 1709827200,
            budget_remaining: 42,
            active_requests: 2,
            queue_depth: 5,
            estimated_tokens_per_sec: 150.0,
            capabilities: vec!["path-recommendation".into(), "content-safety-review".into()],
            ready: true,
        }
    }

    #[test]
    fn test_encode_decode_roundtrip() {
        let original = sample_announcement();
        let encoded = original.encode().unwrap();
        let decoded = CapacityAnnouncement::decode(&encoded).unwrap();

        assert_eq!(decoded.node_id, "node-123");
        assert_eq!(decoded.budget_remaining, 42);
        assert_eq!(decoded.active_requests, 2);
        assert_eq!(decoded.capabilities.len(), 2);
        assert!(decoded.ready);
    }

    #[test]
    fn test_encode_has_length_prefix() {
        let announcement = sample_announcement();
        let encoded = announcement.encode().unwrap();

        // First 4 bytes are BE length of the msgpack payload
        let len = u32::from_be_bytes([encoded[0], encoded[1], encoded[2], encoded[3]]);
        assert_eq!(len as usize, encoded.len() - 4);
    }

    #[test]
    fn test_json_serialization() {
        let announcement = sample_announcement();
        let json = serde_json::to_string(&announcement).unwrap();
        assert!(json.contains("nodeId"));
        assert!(json.contains("budgetRemaining"));
        assert!(json.contains("estimatedTokensPerSec"));
    }

    #[test]
    fn test_topic_constant() {
        assert_eq!(CAPACITY_TOPIC, "/elohim/compute/capacity/1.0.0");
    }

    #[test]
    fn test_build_announcement() {
        let ann = build_announcement("node-test", 42, 2, 5, &["path-recommendation".into()], true);
        assert_eq!(ann.node_id, "node-test");
        assert_eq!(ann.budget_remaining, 42);
        assert_eq!(ann.active_requests, 2);
        assert_eq!(ann.queue_depth, 5);
        assert_eq!(ann.capabilities, vec!["path-recommendation"]);
        assert!(ann.ready);
        assert!(ann.timestamp > 0);
        // estimated_tokens_per_sec is 0.0 until actual throughput measurement
        assert_eq!(ann.estimated_tokens_per_sec, 0.0);
    }

    #[test]
    fn test_build_announcement_encodes_correctly() {
        let ann = build_announcement(
            "node-abc",
            100,
            0,
            0,
            &["content-safety-review".into(), "path-recommendation".into()],
            false,
        );
        // Verify the announcement round-trips through encode/decode
        let encoded = ann.encode().unwrap();
        let decoded = CapacityAnnouncement::decode(&encoded).unwrap();
        assert_eq!(decoded.node_id, "node-abc");
        assert_eq!(decoded.budget_remaining, 100);
        assert_eq!(decoded.active_requests, 0);
        assert_eq!(decoded.queue_depth, 0);
        assert_eq!(decoded.capabilities.len(), 2);
        assert!(!decoded.ready);
    }

    #[test]
    fn test_build_announcement_with_delivery_merges_capabilities() {
        use elohim_storage::identity::CacheTier;

        let delivery = DeliveryCapabilities {
            serves_extracted: true,
            serves_compressed: true,
            ready_content: vec!["bafkrei-abc".into()],
            cache_tier: CacheTier::Extraction,
        };
        let ann = build_announcement_with_delivery(
            "node-delivery",
            50,
            1,
            3,
            &["path-recommendation".into()],
            true,
            &delivery,
        );

        assert_eq!(ann.node_id, "node-delivery");
        assert_eq!(ann.budget_remaining, 50);
        assert_eq!(ann.active_requests, 1);
        assert_eq!(ann.queue_depth, 3);
        assert!(ann.ready);
        // Should contain the original compute capability + delivery strings
        assert!(ann
            .capabilities
            .contains(&"path-recommendation".to_string()));
        assert!(ann.capabilities.contains(&"serves_extracted".to_string()));
        assert!(ann.capabilities.contains(&"serves_compressed".to_string()));
        assert!(ann
            .capabilities
            .contains(&"cache_tier:extraction".to_string()));
        assert!(ann.capabilities.contains(&"warm:bafkrei-abc".to_string()));
        // Total: 1 compute + 4 delivery (serves_extracted, serves_compressed, cache_tier, warm:bafkrei-abc)
        assert_eq!(ann.capabilities.len(), 5);
    }

    #[test]
    fn test_build_announcement_with_delivery_empty_delivery() {
        let delivery = DeliveryCapabilities::default();
        let ann = build_announcement_with_delivery(
            "node-minimal",
            100,
            0,
            0,
            &["content-safety-review".into()],
            false,
            &delivery,
        );
        // Default delivery has serves_extracted=false, serves_compressed=false,
        // cache_tier=BlobOnly, empty ready_content.
        // Only cache_tier string is always emitted.
        assert!(ann
            .capabilities
            .contains(&"content-safety-review".to_string()));
        assert!(ann
            .capabilities
            .contains(&"cache_tier:blob-only".to_string()));
        // Should NOT contain serves_extracted or serves_compressed (both false)
        assert!(!ann.capabilities.contains(&"serves_extracted".to_string()));
        assert!(!ann.capabilities.contains(&"serves_compressed".to_string()));
        // 1 compute + 1 delivery (cache_tier only)
        assert_eq!(ann.capabilities.len(), 2);
    }

    #[test]
    fn test_build_announcement_with_delivery_roundtrips() {
        use elohim_storage::identity::CacheTier;

        let delivery = DeliveryCapabilities {
            serves_extracted: true,
            serves_compressed: false,
            ready_content: vec!["hash-1".into(), "hash-2".into()],
            cache_tier: CacheTier::Projection,
        };
        let ann = build_announcement_with_delivery("node-rt", 42, 2, 5, &[], true, &delivery);
        let encoded = ann.encode().unwrap();
        let decoded = CapacityAnnouncement::decode(&encoded).unwrap();

        assert_eq!(decoded.node_id, "node-rt");
        assert!(decoded
            .capabilities
            .contains(&"serves_extracted".to_string()));
        assert!(decoded
            .capabilities
            .contains(&"cache_tier:projection".to_string()));
        assert!(decoded.capabilities.contains(&"warm:hash-1".to_string()));
        assert!(decoded.capabilities.contains(&"warm:hash-2".to_string()));
        // serves_extracted + cache_tier + 2 warm hashes = 4
        assert_eq!(decoded.capabilities.len(), 4);
    }
}
