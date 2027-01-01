/**
 * Doorway Models - Gateway to the Elohim Network
 *
 * Doorways are Web 2.0 gateways that bridge users into the fully P2P
 * Holochain network. Similar to Mastodon instances in the Fediverse,
 * users select a doorway at registration which serves as their:
 *
 * - Identity provider (Imagodei SSO)
 * - Hosted Holochain gateway
 * - Recovery fallback if their local node fails
 *
 * Design notes:
 * - Doorways self-register on the DHT (decentralized discovery)
 * - Bootstrap list provides fallback for first-time users
 * - Doorway selection is stored in localStorage
 */

// =============================================================================
// Storage Keys
// =============================================================================

/** localStorage key for selected doorway URL */
export const DOORWAY_URL_KEY = 'elohim-doorway-url';

/** localStorage key for doorway metadata cache */
export const DOORWAY_CACHE_KEY = 'elohim-doorway-cache';

// =============================================================================
// Doorway Info
// =============================================================================

/** Status of a doorway */
export type DoorwayStatus = 'online' | 'degraded' | 'offline' | 'unknown';

/** Geographic region for doorway filtering */
export type DoorwayRegion =
  | 'north-america'
  | 'south-america'
  | 'europe'
  | 'asia-pacific'
  | 'africa'
  | 'middle-east'
  | 'global';

/** Features a doorway may support */
export type DoorwayFeature =
  | 'premium-content' // Supports gated/premium content
  | 'high-availability' // Multi-region redundancy
  | 'media-hosting' // Rich media storage
  | 'recovery-service' // Social recovery support
  | 'analytics' // Usage analytics
  | 'custom-domain'; // Custom domain support

/**
 * Information about an Elohim doorway.
 *
 * This is the primary type for representing a doorway in the UI
 * and is what gets stored in the on-chain registry.
 */
export interface DoorwayInfo {
  /** Unique identifier (kebab-case, e.g., "alpha-elohim-host") */
  id: string;

  /** Display name (e.g., "Alpha (US-West)") */
  name: string;

  /** Base URL for the doorway (e.g., "https://alpha.elohim.host") */
  url: string;

  /** Community description of this doorway */
  description: string;

  /** Geographic region */
  region: DoorwayRegion;

  /** Who operates this doorway */
  operator: string;

  /** Supported features */
  features: DoorwayFeature[];

  /** Current operational status */
  status: DoorwayStatus;

  /** Approximate number of users (optional, for guidance) */
  userCount?: number;

  /** Whether the doorway said it accepts new registrations. Absent until it has answered. */
  registrationOpen?: boolean;

  /** When this doorway was registered (ISO string) */
  registeredAt?: string;

  /** Number of vouches from other doorways/users */
  vouchCount?: number;

  /**
   * Gateway host whose federated identifiers this doorway serves — e.g. the
   * alpha doorway declares `alpha.elohim.host`, so `matthew@alpha.elohim.host`
   * resolves to it by DECLARATION rather than by string surgery on the typed
   * host. Absent means "this doorway vouches for nothing but its own host".
   */
  gatewayDomain?: string;

  /** Other hosts at which this same doorway answers, so that it is not taken for a second one. */
  alsoAt?: string[];
}

/**
 * Doorway with health check results.
 * Extends DoorwayInfo with runtime health data.
 */
export interface DoorwayWithHealth extends DoorwayInfo {
  /** Latency to doorway in ms (null if it did not answer, or was not asked) */
  latencyMs: number | null;

  /** When it was last asked (ISO string), or null if nobody has asked it */
  lastHealthCheck: string | null;

  /** Whether it answered when it was last asked, or null if nobody has asked it */
  isReachable: boolean | null;
}

// =============================================================================
// Registry Types
// =============================================================================

/**
 * Entry for registering a new doorway on-chain.
 * Used by doorway operators to advertise their service.
 */
export interface DoorwayRegistration {
  name: string;
  url: string;
  description: string;
  region: DoorwayRegion;
  operator: string;
  features: DoorwayFeature[];
  registrationOpen: boolean;
}

/**
 * Vouch for a doorway's reliability.
 * Users and other doorway operators can vouch.
 */
export interface DoorwayVouch {
  doorwayId: string;
  voucherId: string; // Agent who vouched
  timestamp: string;
  comment?: string;
}

/**
 * Status update from a doorway operator.
 */
export interface DoorwayStatusUpdate {
  doorwayId: string;
  status: DoorwayStatus;
  message?: string; // Optional status message
  expectedResolution?: string; // ISO date for degraded/offline
}

// =============================================================================
// Discovery Types
// =============================================================================

/**
 * Result of a doorway health check.
 */
export interface DoorwayHealthCheckResult {
  url: string;
  status: DoorwayStatus;
  latencyMs: number | null;
  version?: string; // Doorway software version
  checkedAt: string;
  error?: string;
}

/**
 * Cached doorway data for offline access.
 */
export interface DoorwayCacheEntry {
  doorway: DoorwayInfo;
  fetchedAt: string;
  expiresAt: string;
}

/**
 * Bootstrap doorway list for first-time users.
 * Hardcoded fallback when DHT is unavailable.
 *
 * It says where a doorway is, never how it is: whether one is up and taking new
 * people in is known only once it has answered `GET /health`.
 *
 * Every doorway that people can sign in at belongs here: a sign-in carried in a
 * link is taken only from a doorway the app knows. The addresses are declared in
 * genesis/orchestrator/manifests/doorway/.
 */
export const BOOTSTRAP_DOORWAYS: DoorwayInfo[] = [
  {
    id: 'doorway-alpha-elohim-host',
    name: 'Alpha Gateway',
    url: 'https://doorway-alpha.elohim.host',
    // This doorway answers for `user@alpha.elohim.host`. Declared here because
    // the resolver no longer derives `doorway-{host}` from what was typed.
    gatewayDomain: 'alpha.elohim.host',
    alsoAt: ['doorways.elohim.host'],
    description:
      'Development doorway operated by Matthew Dowell @ Ethos Engine. For alpha/dev testing.',
    region: 'north-america',
    operator: 'Matthew Dowell',
    features: ['premium-content', 'high-availability', 'recovery-service', 'media-hosting'],
    status: 'unknown',
    vouchCount: 0,
  },
  {
    id: 'apex-elohim-host',
    name: 'Elohim Gateway',
    // The accounts here carry this same name: `user@elohim.host`.
    url: 'https://elohim.host',
    description: 'Second doorway on the alpha network, operated by Matthew Dowell @ Ethos Engine.',
    region: 'north-america',
    operator: 'Matthew Dowell',
    features: [],
    status: 'unknown',
    vouchCount: 0,
  },
];

// =============================================================================
// Selection State
// =============================================================================

/**
 * User's doorway selection state.
 */
export interface DoorwaySelection {
  /** Selected doorway info */
  doorway: DoorwayInfo;

  /** When selection was made */
  selectedAt: string;

  /** Whether this was auto-selected or user choice */
  isExplicit: boolean;

  /**
   * Whether this doorway carries PROOF that it is a doorway — it is a
   * build-time configured origin, an entry from the doorway registry, or a
   * host that answered its own `/.well-known/elohim-auth`.
   *
   * Only a verified selection may become an auth base URL. The flag is never
   * trusted off the wire: `DoorwayRegistryService.restoreSelection()` recomputes
   * it, because localStorage is attacker-writable and a selection persisted
   * before this rule existed would otherwise survive it.
   */
  verified: boolean;
}

// =============================================================================
// API Types
// =============================================================================

/** Request to validate a doorway URL */
export interface ValidateDoorwayRequest {
  url: string;
}

/** Response from doorway validation */
export interface ValidateDoorwayResponse {
  isValid: boolean;
  doorway?: DoorwayInfo;
  error?: string;
}

/** Response from doorway health endpoint */
export interface DoorwayHealthResponse {
  status: DoorwayStatus;
  version: string;
  uptime: number; // Seconds
  userCount?: number;
  registrationOpen: boolean;
}

// =============================================================================
// Framework-agnostic federated-identifier helpers (re-exported)
// =============================================================================

// The canonical implementations live in elohim-imagodei so they can be shared
// with the standalone imagodei-portal bundle (Task D2) without pulling in
// Angular DI.  We import + re-export the discriminated-union helpers for
// consumers that want the richer outcome shapes, and keep the original
// null-returning wrappers below for backward compat with existing Angular call
// sites.
//
// NOTE: we use a named `import` (not an `export { } from` re-export) so that
// Vite's resolve.alias intercepts the specifier correctly in all module-runner
// contexts including pool:forks test workers.
import {
  parseFederatedIdentifier as _parseFedId,
  resolveGatewayToDoorwayUrl as _resolveGateway,
  probeDoorway as _probeDoorway,
} from 'elohim-imagodei/federated-identifier';

export const parseFederatedIdentifierOutcome: typeof _parseFedId = _parseFedId;
export const resolveGatewayToDoorwayUrlOutcome: typeof _resolveGateway = _resolveGateway;

/**
 * Ask a typed host to prove it is a doorway (`GET /.well-known/elohim-auth`).
 *
 * Returns that host's origin, or null. This is the ONLY way an origin the user
 * typed becomes a doorway the app will talk to — `resolveGatewayToDoorwayUrl`
 * below is lookup-only and never invents one.
 */
export const probeDoorway: typeof _probeDoorway = _probeDoorway;

// =============================================================================
// Helpers
// =============================================================================

/**
 * Get region display name.
 */
export function getRegionDisplayName(region: DoorwayRegion): string {
  const names: Record<DoorwayRegion, string> = {
    'north-america': 'North America',
    'south-america': 'South America',
    europe: 'Europe',
    'asia-pacific': 'Asia Pacific',
    africa: 'Africa',
    'middle-east': 'Middle East',
    global: 'Global',
  };
  return names[region] ?? region;
}

/**
 * Get status display info.
 */
export function getStatusDisplay(status: DoorwayStatus): {
  label: string;
  color: string;
  icon: string;
} {
  const displays: Record<DoorwayStatus, { label: string; color: string; icon: string }> = {
    online: { label: 'Online', color: 'var(--el-success)', icon: 'check_circle' },
    degraded: { label: 'Degraded', color: 'var(--el-caution)', icon: 'warning' },
    offline: { label: 'Offline', color: 'var(--el-error)', icon: 'error' },
    unknown: { label: 'Unknown', color: 'var(--el-text-muted)', icon: 'help' },
  };
  return displays[status] ?? displays['unknown'];
}

/**
 * Get feature display info.
 */
export function getFeatureDisplay(feature: DoorwayFeature): { label: string; icon: string } {
  const displays: Record<DoorwayFeature, { label: string; icon: string }> = {
    'premium-content': { label: 'Premium Content', icon: 'star' },
    'high-availability': { label: 'High Availability', icon: 'verified' },
    'media-hosting': { label: 'Media Hosting', icon: 'cloud' },
    'recovery-service': { label: 'Recovery Support', icon: 'restore' },
    analytics: { label: 'Analytics', icon: 'analytics' },
    'custom-domain': { label: 'Custom Domain', icon: 'language' },
  };
  return displays[feature] ?? { label: feature, icon: 'extension' };
}

/**
 * Parse a federated identifier (user@gateway.host) into parts.
 *
 * Thin wrapper over the framework-agnostic helper in elohim-imagodei that
 * preserves the original null-returning signature for existing Angular call
 * sites.  New code should prefer `parseFederatedIdentifierOutcome` from this
 * module (or import directly from 'elohim-imagodei') for the richer
 * discriminated-union shape.
 */
export function parseFederatedIdentifier(identifier: string): {
  username: string;
  gatewayDomain: string;
} | null {
  const outcome = _parseFedId(identifier);
  if (!outcome.ok) return null;
  return { username: outcome.value.username, gatewayDomain: outcome.value.gatewayDomain };
}

/**
 * Look up the doorway that vouches for a gateway host — or null.
 *
 * Null is the ANSWER, not a gap to paper over: an unknown host has no doorway
 * until it proves itself via `probeDoorway`. The former fallbacks
 * (`https://doorway-{host}`, then `https://{host}`) made a typed identifier
 * name the origin a plaintext password was POSTed to, so both are gone and the
 * signature is nullable. Callers must branch.
 */
export function resolveGatewayToDoorwayUrl(
  gatewayDomain: string,
  knownDoorways: DoorwayInfo[] = BOOTSTRAP_DOORWAYS
): string | null {
  const outcome = _resolveGateway(gatewayDomain, knownDoorways);
  return outcome.ok ? outcome.doorway.url : null;
}

function openRank({ registrationOpen }: DoorwayInfo): number {
  if (registrationOpen === undefined) return 1;
  return registrationOpen ? 0 : 2;
}

/**
 * Sort doorways by relevance.
 * Prioritizes: online status, registration open, vouch count.
 */
export function sortDoorwaysByRelevance(doorways: DoorwayInfo[]): DoorwayInfo[] {
  return [...doorways].sort((a, b) => {
    // Online first
    const statusOrder: Record<DoorwayStatus, number> = {
      online: 0,
      degraded: 1,
      offline: 2,
      unknown: 3,
    };
    const statusDiff = statusOrder[a.status] - statusOrder[b.status];
    if (statusDiff !== 0) return statusDiff;

    // Registration open first, then not known, then closed
    const openDiff = openRank(a) - openRank(b);
    if (openDiff !== 0) return openDiff;

    // Higher vouch count first
    const vouchDiff = (b.vouchCount ?? 0) - (a.vouchCount ?? 0);
    if (vouchDiff !== 0) return vouchDiff;

    // Alphabetical fallback
    return a.name.localeCompare(b.name);
  });
}

export {
  type FederatedIdentifier,
  type ParseOutcome,
  type DoorwayDescriptor,
  type ResolveOutcome,
} from 'elohim-imagodei/federated-identifier';
