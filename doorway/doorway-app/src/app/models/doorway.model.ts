/**
 * Doorway Admin API Models
 *
 * What the doorway's answers say, after DoorwayAdminService has read them. The Rust that
 * serialises each answer is the authority and is named beside each type.
 *
 * A figure the doorway sends but nothing measures is not here at all, or is null: a constant
 * 0 on the wire is not a reading. Null always means "not measured", never zero.
 */

// ============================================================================
// Node Models
// ============================================================================

/**
 * Health status of a node
 */
export type NodeStatus =
  | 'discovered'
  | 'registering'
  | 'online'
  | 'degraded'
  | 'offline'
  | 'failed';

/**
 * Steward tier levels
 */
export type StewardTier = 'caretaker' | 'guardian' | 'steward' | 'pioneer';

/**
 * One node, from routes/admin.rs `NodeDetails`. Ratios (trust, delivery, impact, combined) are
 * 0 to 1. The usage fields are always null today: nothing reports a heartbeat.
 */
export interface NodeDetails {
  nodeId: string;
  status: NodeStatus;
  natsProvisioned: boolean;
  lastHeartbeatSecsAgo: number | null;

  // Technical resource metrics
  cpuCores: number | null;
  memoryGb: number | null;
  storageTb: number | null;
  bandwidthMbps: number | null;
  cpuUsagePercent: number | null;
  memoryUsagePercent: number | null;
  storageUsageTb: number | null;
  activeConnections: number | null;
  custodiedContentGb: number | null;

  // Human-scale metrics
  stewardTier: StewardTier | null;
  maxReachLevel: number | null;
  activeReachLevels: number[] | null;
  trustScore: number | null;
  humansServed: number | null;
  contentCustodied: number | null;
  successfulDeliveries: number | null;
  failedDeliveries: number | null;
  deliverySuccessRate: number | null;
  impactScore: number | null;
  /** Null until a node has reported: the doorway starts every node at a neutral 0.5. */
  combinedScore: number | null;

  // Location
  region: string | null;
}

/**
 * Node counts by status
 */
export interface NodeStatusCounts {
  online: number;
  degraded: number;
  offline: number;
  failed: number;
  discovering: number;
  registering: number;
}

/**
 * Response from GET /admin/nodes
 */
export interface NodesResponse {
  total: number;
  byStatus: NodeStatusCounts;
  nodes: NodeDetails[];
}

// ============================================================================
// Resource Models
// ============================================================================

/**
 * The doorway's in-memory answer cache, counted since the doorway started.
 */
export interface CachePerformance {
  entries: number;
  hits: number;
  misses: number;
  /** 0 to 100, as it arrives. Null before the first lookup. */
  hitRatePercent: number | null;
}

/**
 * From routes/admin.rs `ResourceSummary`. The answer also has used, available and utilization
 * for CPU, memory and storage, a storage size, a bandwidth and a connection count; every one
 * of those is a constant, so they are left out here.
 */
export interface ResourceSummary {
  cpuCores: number;
  /** The memory of the machine the doorway runs on, not the share the doorway may use. */
  hostMemoryGb: number;
  cache: CachePerformance;
}

// ============================================================================
// Route Registry Models
// ============================================================================

/**
 * Route source info from registry. `sourceType` is steward_peer, dna, external_agent or builtin.
 */
export interface RouteSourceInfo {
  sourceType: string;
  routeCount: number;
  endpoint: string | null;
}

/**
 * Route registry response from GET /admin/routes
 */
export interface RouteRegistryResponse {
  totalRoutes: number;
  stewardRegistered: boolean;
  stewardUrl: string | null;
  routeSources: RouteSourceInfo[];
}

// ============================================================================
// This doorway
// ============================================================================

/**
 * How this doorway is doing, from routes/status.rs `StatusResponse` (/status.json). Most of
 * that answer is snake_case; `federation`, `compute` and the last few fields are camelCase.
 *
 * `conductor.connected` is left out: the doorway forces it to true in dev mode, which alpha
 * runs in. Count the workers instead.
 */
export interface DoorwayStatus {
  version: string;
  devMode: boolean;
  databaseConnected: boolean;
  natsConnected: boolean;
  conductor: { connectedWorkers: number; totalWorkers: number };
  storage: {
    configured: boolean;
    reachable: boolean;
    healthy: boolean | null;
    /** An address inside the doorway's own network: Technical details only. */
    url: string | null;
    error: string | null;
  };
  cache: CachePerformance;
  federation: {
    enabled: boolean;
    selfId: string | null;
    selfUrl: string | null;
    /** 0 to 100, over the last seven days. */
    selfUptimePercent7d: number | null;
    peerCount: number;
    /** The doorways this one asks as it answers. A doorway listed nowhere here was not asked. */
    peers: { doorwayId: string; answer: PeerAnswer }[];
  };
  /** RFC 3339: when this doorway's process started. */
  startedAt: string;
  uptimeSeconds: number;
  /** The commit this doorway was built from: Technical details only. */
  commit: string;
  activeConnections: number;
  managedStorageBytes: number;
  region: string | null;
  /** Active accounts whose hosting promise has not run out. */
  humansServed: number | null;
  contentAvailable: number | null;
}

/** What another doorway's own health answer said, or that none came. */
export type PeerAnswer = 'answering' | 'troubled' | 'silent';

/**
 * GET /health, from routes/health.rs `HealthResponse`, the part a visitor needs. In dev mode
 * `status` says "online" with no conductor connected: read it together with DoorwayStatus.
 */
export interface DoorwayHealth {
  status: string;
  registrationOpen: boolean;
}

/** GET /admin/self-healing, from routes/self_healing.rs `SelfHealingView`. */
export type { StabilityStatusView } from '../generated/stability-status-view';

/** GET /p2p/status, from elohim-storage's `P2PStatusInfo` (src/p2p/mod.rs). */
export type { P2PStatusView } from '../generated/p2p-status-view';

// ============================================================================
// Pipeline Models
// ============================================================================

/**
 * Accounts by stage, from routes/admin.rs `PipelineResponse`. The stages overlap:
 * `registeredTotal` already holds everyone in the later ones, so it is the total and the
 * numbers are never added up. A count the doorway failed to take arrives as 0.
 */
export interface PipelineResponse {
  registeredTotal: number;
  registeredActive: number;
  hostedTotal: number;
  graduatingCount: number;
  stewardCount: number;
}

// ============================================================================
// Federation Models (Admin)
// ============================================================================

/**
 * A doorway this one knows, from routes/federation.rs `DoorwaySummary` (snake_case).
 *
 * Its `status` is the literal "online" for everyone, so it is left out: a listed doorway is
 * registered, and nothing measured whether it answers.
 */
export interface FederatedDoorway {
  id: string;
  url: string;
  region: string | null;
  tier: string;
  capabilities: string[];
  identityRoot: string | null;
  /** This is the doorway that answered (`self_id` of the same answer). */
  isSelf: boolean;
}

/**
 * A peer address an administrator added, from routes/federation.rs
 * `FederationPeerConfigEntry` (snake_case).
 */
export interface FederationPeerConfig {
  url: string;
  /**
   * The wire calls this `reachable`. It means "was found when peers were last looked up", and
   * stays true for a peer that has since stopped answering.
   */
  foundAtLastCheck: boolean;
  doorwayId: string | null;
  region: string | null;
  capabilities: string[];
}

// ============================================================================
// Graduation Models
// ============================================================================

/**
 * Someone who has taken their key and is not recorded as running their own node, from
 * routes/admin_conductors.rs `GraduationPendingUser`. `agentPubKey` is the row's identity.
 */
export interface GraduationPendingUser {
  identifier: string;
  humanId: string;
  agentPubKey: string;
  conductorId: string | null;
  keyExportedAt: Date | null;
}

export interface GraduationPendingResponse {
  users: GraduationPendingUser[];
  total: number;
}

/**
 * Someone recorded as running their own node, from routes/admin_conductors.rs
 * `GraduationCompletedUser`.
 */
export interface GraduationCompletedUser {
  identifier: string;
  humanId: string;
  agentPubKey: string;
  stewardshipAt: Date | null;
  /** This doorway still holds a place for them. */
  needsCleanup: boolean;
  conductorId: string | null;
}

export interface GraduationCompletedResponse {
  users: GraduationCompletedUser[];
  total: number;
  /** Graduated people whose place here has been given back. */
  freedCapacity: number;
  /** Graduated people this doorway still holds a place for. */
  orphanedCount: number;
}

// ============================================================================
// Capabilities Models
// ============================================================================

/**
 * Server capabilities from GET /admin/capabilities. `federation` is the same reading as `nats`
 * there (routes/admin.rs `CapabilitiesResponse`), not whether other doorways are known.
 */
export interface CapabilitiesResponse {
  orchestrator: boolean;
  federation: boolean;
  conductorPool: boolean;
  nats: boolean;
}

// ============================================================================
// Account Models
// ============================================================================

/**
 * Agency pipeline step for self-service view
 */
export type AgencyStep = 'hosted' | 'key_export' | 'install_app' | 'steward';

/**
 * Portal host response from GET /auth/portal-host
 */
export interface PortalHostResponse {
  reachable: boolean;
  hostUrl?: string;
  allHosts: string[];
}

/**
 * Account response from GET /auth/account — the schema-contract-pinned
 * generated wire shape (flat camelCase; Rust wire authority:
 * doorway-service/src/routes/auth_routes.rs AccountResponse). Re-exported
 * here to preserve existing import paths; the drifted hand-written nested
 * shape (usage/quota objects, isActive/hasLocalConductor/doorwayName — none
 * of which the wire carries) was retired (auth-wire plan Task 4).
 */
import type { AccountResponse as AccountWireResponse } from '../generated/account-response';

/** Schema-pinned account wire shape, including the node-key ceremony fields. */
export type AccountResponse = AccountWireResponse;

/**
 * Response to `POST /auth/close-account` (three-reds plan S2 Task 9 /
 * hosted-human plan Task 3). Bearer-authorised; the body is
 * `{ confirmIdentifier }` and a mismatch is refused by the DOORWAY with
 * 400 `CONFIRMATION_MISMATCH` — the page never judges the confirmation itself.
 *
 * eslint-disable-next-line sonarjs/todo-tag -- names the backend contract this waits on
 * TODO(wire-codegen): replace with the generated type once a view schema for
 * the close-account response lands alongside the route.
 */
export interface CloseAccountResponse {
  closed: boolean;
  cellUninstalled: boolean;
  alreadyClosed: boolean;
  revocationCid?: string;
  hostedCellGrantRevoked: boolean;
  /** Parts of the closing that did not go through although the account is closed. */
  warnings: string[];
}

// ============================================================================
// User Admin Models
// ============================================================================

/**
 * Permission levels for users
 */
export type UserPermissionLevel = 'PUBLIC' | 'AUTHENTICATED' | 'ADMIN';

/**
 * Usage tracking for hosted users. Nothing in the doorway writes these counters yet, so they
 * arrive as zeros.
 */
export interface UserUsage {
  storageBytes: number;
  storageMb: number;
  projectionQueries: number;
  bandwidthBytes: number;
  bandwidthMb: number;
  periodStart: Date | null;
  lastUpdated: Date | null;
}

/**
 * Quota limits and status. Percentages are 0 to 100. A limit of 0 means no limit.
 */
export interface UserQuota {
  storageLimitBytes: number;
  storageLimitMb: number;
  storagePercentUsed: number;
  dailyQueryLimit: number;
  queriesPercentUsed: number;
  dailyBandwidthLimitBytes: number;
  dailyBandwidthLimitMb: number;
  bandwidthPercentUsed: number;
  enforceHardLimit: boolean;
  isOverQuota: boolean;
}

/**
 * One account in the list, from routes/admin_users.rs `UserSummary`. `storagePercent` is 0 to
 * 100. Dates are null when the doorway has none or sent one that cannot be read.
 */
export interface UserSummary {
  id: string;
  identifier: string;
  identifierType: string;
  permissionLevel: UserPermissionLevel;
  isActive: boolean;
  createdAt: Date | null;
  lastLoginAt: Date | null;
  storageUsedMb: number;
  storageLimitMb: number;
  storagePercent: number;
  isOverQuota: boolean;
}

/**
 * Full user details with usage and quota
 */
export interface UserDetails {
  id: string;
  identifier: string;
  identifierType: string;
  humanId: string;
  agentPubKey: string;
  permissionLevel: UserPermissionLevel;
  isActive: boolean;
  tokenVersion: number;
  createdAt: Date | null;
  updatedAt: Date | null;
  lastLoginAt: Date | null;
  usage: UserUsage;
  quota: UserQuota;
}

/**
 * Paginated users response
 */
export interface UsersResponse {
  users: UserSummary[];
  total: number;
  page: number;
  limit: number;
  totalPages: number;
}

/** What the account list can be ordered by. */
export type UserSortField =
  | 'identifier'
  | 'permissionLevel'
  | 'isActive'
  | 'storageLimit'
  | 'createdAt';

/**
 * Parameters for listing users
 */
export interface ListUsersParams {
  page?: number;
  limit?: number;
  search?: string;
  permissionLevel?: UserPermissionLevel;
  isActive?: boolean;
  sortBy?: UserSortField;
  sortDir?: 'asc' | 'desc';
}

// ============================================================================
// User Admin Helpers
// ============================================================================

/**
 * A permission level in words. PUBLIC lets a person sign in and do no more than someone without
 * an account may.
 */
export function permissionLevelName(level: UserPermissionLevel): string {
  switch (level) {
    case 'ADMIN':
      return 'Administrator';
    case 'AUTHENTICATED':
      return 'Member';
    case 'PUBLIC':
      return 'Visitor';
    default:
      return level;
  }
}

/**
 * Format bytes as human-readable string
 */
export function formatBytes(bytes: number): string {
  if (!(bytes > 0)) return '0 B';
  const k = 1024;
  const sizes = ['B', 'KB', 'MB', 'GB', 'TB'];
  const i = Math.floor(Math.log(bytes) / Math.log(k));
  return parseFloat((bytes / Math.pow(k, i)).toFixed(2)) + ' ' + sizes[i];
}
