/**
 * Doorway Admin API Models
 *
 * Types for the doorway operator dashboard, reflecting the
 * compute resources and human-scale metrics exposed by the
 * /admin/* endpoints.
 */

// ============================================================================
// Resource Models
// ============================================================================

/**
 * The part of GET /admin/resources (doorway-service admin.rs `ResourceSummary`) that something
 * measures. The answer also sends how much is in use, and storage and bandwidth, as fixed
 * numbers: they are left out so that no page can show them.
 */
export interface ResourceSummary {
  /** Processor cores this doorway may use. */
  cpu: { total: number };
  /** Gigabytes in the whole machine, not this doorway's share. */
  memory: { total: number };
  cache: { entries: number; hits: number; misses: number };
}

// ============================================================================
// WebSocket Models
// ============================================================================

/**
 * Node snapshot for WebSocket
 */
export interface NodeSnapshot {
  nodeId: string;
  status: string;
  combinedScore: number;
  stewardTier: string | null;
  trustScore: number | null;
  lastHeartbeatSecsAgo: number | null;
}

/**
 * Cluster snapshot for WebSocket
 */
export interface ClusterSnapshot {
  onlineNodes: number;
  totalNodes: number;
  healthRatio: number;
  avgTrustScore: number;
  avgImpactScore: number;
}

/**
 * Dashboard WebSocket messages
 */
export type DashboardMessage =
  | { type: 'initial_state'; timestamp: string; nodes: NodeSnapshot[]; cluster: ClusterSnapshot }
  | {
      type: 'node_update';
      timestamp: string;
      nodeId: string;
      status: string;
      combinedScore: number;
      changes: string[];
    }
  | {
      type: 'cluster_update';
      timestamp: string;
      onlineNodes: number;
      totalNodes: number;
      healthRatio: number;
      avgTrustScore: number;
      avgImpactScore: number;
    }
  | { type: 'heartbeat'; timestamp: string; intervalSecs: number }
  | { type: 'pong'; timestamp: string }
  | { type: 'error'; message: string };

/**
 * Client WebSocket messages
 */
export type ClientMessage =
  | { type: 'subscribe'; topics?: string[] }
  | { type: 'unsubscribe'; topics?: string[] }
  | { type: 'ping' };
