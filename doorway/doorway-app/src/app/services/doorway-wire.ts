/**
 * The doorway's answers as they arrive, and the one place they are turned into the models.
 *
 * Only answers whose shape or meaning differs from the model are here: snake_case names, bson
 * dates, constants that nothing measures. Each type names the doorway's own type for it.
 */

import { parseWireDate } from '../core/read/wire-date';
import type {
  DoorwayStatus,
  FederatedDoorway,
  FederationPeerConfig,
  GraduationCompletedResponse,
  GraduationPendingResponse,
  ListUsersParams,
  NodeDetails,
  NodesResponse,
  PeerAnswer,
  ResourceSummary,
  UserDetails,
  UserSortField,
  UserSummary,
  UsersResponse,
} from '../models/doorway.model';

/** The same shape with these fields as the wire spells them. */
type Wire<T, Fields> = Omit<T, keyof Fields> & Fields;

/** `CachePerformance` and `CacheStats`. */
interface CacheCounts {
  entries: number;
  hits: number;
  misses: number;
}

function cacheReading(counts: CacheCounts, hitRate: number) {
  const { entries, hits, misses } = counts;
  return { entries, hits, misses, hitRatePercent: hits + misses > 0 ? hitRate : null };
}

// ── Nodes and the machine ───────────────────────────────────────────────────

/** `NodeDetails`: the combined score is always a number there. */
export type NodeWire = Wire<NodeDetails, { combinedScore: number }>;
export type NodesWire = Wire<NodesResponse, { nodes: NodeWire[] }>;

/** A node or doorway whose region nobody set says "default". */
const regionOrNull = (region: string | null): string | null =>
  region === 'default' ? null : region;

/** The doorway starts a node at 0.5 and recalculates only when the node reports. */
export function toNode(wire: NodeWire): NodeDetails {
  const reported = wire.impactScore !== null || wire.lastHeartbeatSecsAgo !== null;
  return {
    ...wire,
    region: regionOrNull(wire.region),
    combinedScore: reported ? wire.combinedScore : null,
  };
}

export function toNodes(wire: NodesWire): NodesResponse {
  return { ...wire, nodes: wire.nodes.map(toNode) };
}

/** `ResourceSummary`, the measured part. `hitRate` is 0 to 100. */
export interface ResourcesWire {
  cpu: { total: number };
  memory: { total: number };
  cache: CacheCounts & { hitRate: number };
}

export function toResources(wire: ResourcesWire): ResourceSummary {
  return {
    cpuCores: wire.cpu.total,
    hostMemoryGb: wire.memory.total,
    cache: cacheReading(wire.cache, wire.cache.hitRate),
  };
}

// ── The doorway's status ────────────────────────────────────────────────────

/** `StatusResponse`, the part the model carries. */
export interface StatusWire {
  version: string;
  dev_mode: boolean;
  mongodb_connected: boolean;
  nats_connected: boolean;
  conductor: { connected_workers: number; total_workers: number };
  storage: {
    configured: boolean;
    reachable: boolean;
    healthy?: boolean;
    url?: string;
    error?: string;
  };
  cache: CacheCounts & { hit_rate: number };
  federation: {
    enabled: boolean;
    selfId: string | null;
    selfUrl: string | null;
    selfUptime7d: number | null;
    peerCount: number;
    /** `PeerHealthSummary`: `consensusStatus` is healthy, degraded or unreachable. */
    peers: { doorwayId: string; consensusStatus: string }[];
  };
  /** elohim-compute's `ComputeReport`. */
  compute: {
    build: { commit: string };
    startedAt: string;
    uptimeSeconds: number;
    resources: { activeConnections: number; managedStorageBytes: number };
  };
  region: string | null;
  humansServed: number | null;
  contentAvailable: number | null;
}

const PEER_ANSWERS: Record<string, PeerAnswer> = { healthy: 'answering', unreachable: 'silent' };

export function toStatus(wire: StatusWire): DoorwayStatus {
  return {
    version: wire.version,
    devMode: wire.dev_mode,
    databaseConnected: wire.mongodb_connected,
    natsConnected: wire.nats_connected,
    conductor: {
      connectedWorkers: wire.conductor.connected_workers,
      totalWorkers: wire.conductor.total_workers,
    },
    storage: {
      configured: wire.storage.configured,
      reachable: wire.storage.reachable,
      healthy: wire.storage.healthy ?? null,
      url: wire.storage.url ?? null,
      error: wire.storage.error ?? null,
    },
    cache: cacheReading(wire.cache, wire.cache.hit_rate),
    federation: {
      enabled: wire.federation.enabled,
      selfId: wire.federation.selfId,
      selfUrl: wire.federation.selfUrl,
      selfUptimePercent7d: wire.federation.selfUptime7d,
      peerCount: wire.federation.peerCount,
      peers: wire.federation.peers.map(({ doorwayId, consensusStatus }) => ({
        doorwayId,
        answer: PEER_ANSWERS[consensusStatus] ?? 'troubled',
      })),
    },
    startedAt: wire.compute.startedAt,
    uptimeSeconds: wire.compute.uptimeSeconds,
    commit: wire.compute.build.commit,
    activeConnections: wire.compute.resources.activeConnections,
    managedStorageBytes: wire.compute.resources.managedStorageBytes,
    region: wire.region,
    humansServed: wire.humansServed,
    // Without its database the doorway counts nothing and sends 0.
    contentAvailable: wire.mongodb_connected ? wire.contentAvailable : null,
  };
}

// ── Other doorways (snake_case) ─────────────────────────────────────────────

/** `FederationDoorwaysResponse` of `DoorwaySummary`. */
export interface FederationDoorwaysWire {
  doorways: {
    id: string;
    url: string;
    identity_root: string | null;
    region: string | null;
    tier: string;
    capabilities: string[];
  }[];
  self_id: string | null;
}

export function toFederatedDoorways(wire: FederationDoorwaysWire): FederatedDoorway[] {
  return wire.doorways.map(doorway => ({
    id: doorway.id,
    url: doorway.url,
    region: doorway.region,
    tier: doorway.tier,
    capabilities: doorway.capabilities,
    identityRoot: doorway.identity_root,
    isSelf: doorway.id === wire.self_id,
  }));
}

/** `FederationPeersConfigResponse` of `FederationPeerConfigEntry`. */
export interface FederationPeersWire {
  peers: {
    url: string;
    reachable: boolean;
    doorway_id: string | null;
    region: string | null;
    capabilities: string[];
  }[];
}

export function toFederationPeers(wire: FederationPeersWire): FederationPeerConfig[] {
  return wire.peers.map(peer => ({
    url: peer.url,
    foundAtLastCheck: peer.reachable,
    doorwayId: peer.doorway_id,
    region: peer.region,
    capabilities: peer.capabilities,
  }));
}

// ── Moving to their own node ────────────────────────────────────────────────

/** A response whose users carry their one date as RFC 3339 text. */
type DatedUsers<Response extends { users: object[] }, Field extends string> = Wire<
  Response,
  { users: Wire<Response['users'][number], Record<Field, string | null>>[] }
>;

export type GraduationPendingWire = DatedUsers<GraduationPendingResponse, 'keyExportedAt'>;
export type GraduationCompletedWire = DatedUsers<GraduationCompletedResponse, 'stewardshipAt'>;

/** What the name of a closed account begins with. */
const CLOSED_NAME = /^closed:-?\d+:/;

/** Someone who closed their account here has left, so they are not shown as ready to move. */
export function toGraduationPending(wire: GraduationPendingWire): GraduationPendingResponse {
  const users = wire.users
    .filter(user => !CLOSED_NAME.test(user.identifier))
    .map(user => ({ ...user, keyExportedAt: parseWireDate(user.keyExportedAt) }));
  return { users, total: users.length };
}

export function toGraduationCompleted(wire: GraduationCompletedWire): GraduationCompletedResponse {
  return {
    ...wire,
    users: wire.users.map(user => ({
      ...user,
      identifier: user.identifier.replace(CLOSED_NAME, ''),
      stewardshipAt: parseWireDate(user.stewardshipAt),
    })),
  };
}

/** The success of POST /admin/graduation/force/{key}: it has no `success` field. */
export interface GraduatedWire {
  status?: string;
  identifier?: string;
}

export function isGraduated(answer: GraduatedWire): boolean {
  return answer.status === 'graduated';
}

/** Whom the doorway says it recorded, or null when it names nobody. */
export function graduatedName(answer: GraduatedWire): string | null {
  return answer.identifier?.replace(CLOSED_NAME, '') || null;
}

// ── Accounts (absent dates are left out, present ones are in bson's own spelling) ──

type UserDates = 'createdAt' | 'updatedAt' | 'lastLoginAt';
type Dated<T, Fields extends keyof T> = Omit<T, Fields> & Partial<Record<Fields, string>>;

export type UserSummaryWire = Dated<UserSummary, 'createdAt' | 'lastLoginAt'>;
export type UsersWire = Wire<UsersResponse, { users: UserSummaryWire[] }>;
export type UserDetailsWire = Omit<Dated<UserDetails, UserDates>, 'usage'> & {
  usage: Dated<UserDetails['usage'], 'periodStart' | 'lastUpdated'>;
};

export function toUsers(wire: UsersWire): UsersResponse {
  return {
    ...wire,
    users: wire.users.map(user => ({
      ...user,
      createdAt: parseWireDate(user.createdAt),
      lastLoginAt: parseWireDate(user.lastLoginAt),
    })),
  };
}

export function toUserDetails(wire: UserDetailsWire): UserDetails {
  return {
    ...wire,
    createdAt: parseWireDate(wire.createdAt),
    updatedAt: parseWireDate(wire.updatedAt),
    lastLoginAt: parseWireDate(wire.lastLoginAt),
    usage: {
      ...wire.usage,
      periodStart: parseWireDate(wire.usage.periodStart),
      lastUpdated: parseWireDate(wire.usage.lastUpdated),
    },
  };
}

/** What the doorway calls each field a list can be sorted by. */
const USER_SORT_FIELDS: Record<UserSortField, string> = {
  identifier: 'identifier',
  permissionLevel: 'permission_level',
  isActive: 'is_active',
  storageLimit: 'quota.storage_limit',
  createdAt: 'metadata.created_at',
};

/**
 * The doorway leaves '+' alone, so a space must be %20. What a person typed to search for is
 * escaped, so that it means itself.
 */
export function usersQuery(params: ListUsersParams): string {
  const { search, sortBy, ...rest } = params;
  const query: Record<string, unknown> = {
    ...rest,
    search: search?.trim().replaceAll(/[.*+?^${}()|[\]\\]/g, String.raw`\$&`),
    sortBy: sortBy && USER_SORT_FIELDS[sortBy],
  };
  const pairs = Object.entries(query)
    .filter(([, value]) => value !== undefined && value !== '')
    .map(([name, value]) => `${name}=${encodeURIComponent(String(value))}`);
  return pairs.length ? `?${pairs.join('&')}` : '';
}
