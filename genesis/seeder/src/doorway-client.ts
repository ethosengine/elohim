/**
 * Doorway Client - HTTP client for projection cache operations
 *
 * Provides APIs for:
 * - Pushing blobs to projection cache
 * - Checking blob existence
 * - Validating cache availability
 *
 * Architecture:
 * - Doorway exposes /blob/{cid} for blob serving (byte-profile CID only)
 * - Seeding uses admin API to push blobs
 * - Cache is eventually consistent with DHT
 *
 * Content Addressing:
 * - Every blob is addressed by ONE spelling: the byte-profile CIDv1 (raw codec
 *   0x55 + blake3-256), `bafkr4i…` (59 chars). There is no legacy spelling.
 *
 * Usage:
 *   const client = new DoorwayClient({ baseUrl: 'https://doorway.example.com', apiKey: 'xxx' });
 *   await client.checkHealth();
 *   const result = await client.pushBlob(cid, blob, metadata);
 *   console.log(result.cid); // bafkr4i...
 */

import { BlobMetadata } from './blob-manager.js';
import { byteCid } from './byte-cid.js';
import type { ContentFormat, ContentType, MasteryLevel, Reach } from './generated/schema-enums.js';
import type { CreateContentInput } from './generated/create-content-input.js';

// =============================================================================
// CID Utilities
// =============================================================================

/**
 * Compute the byte-profile CID (raw 0x55 + blake3-256) for raw data.
 *
 * Kept async for caller compatibility; the mint itself is `byteCid`.
 *
 * @param data - Raw bytes to compute CID for
 * @returns CID string (`bafkr4i…`)
 */
export async function computeCid(data: Uint8Array): Promise<string> {
  return byteCid(data);
}

// =============================================================================
// Types
// =============================================================================

export interface DoorwayClientConfig {
  /** Base URL of the doorway (e.g., https://doorway.example.com) */
  baseUrl: string;
  /** Direct storage URL for bulk operations (bypasses doorway proxy if set) */
  storageUrl?: string;
  /** API key for admin operations */
  apiKey?: string;
  /** Request timeout in ms (default: 30000) */
  timeout?: number;
  /** Retry attempts for failed requests (default: 3) */
  retries?: number;
  /** Dry run mode - log but don't actually push */
  dryRun?: boolean;
  /** Test seam for retry backoff waits. */
  sleep?: (milliseconds: number) => Promise<void>;
}

/** Credentials for authenticating the seeder against a bearer-gated doorway. */
export interface SeederCredentials {
  identifier: string;
  password: string;
}

/**
 * Read seeder doorway credentials from the environment.
 *
 * Returns null when EITHER var is unset — the dev/local-stack path. The
 * doorway's `require_seed_authority` gate passes dev_mode without a bearer
 * (Task 1 of the jenkins-seed-bearer-gate plan), so `pnpm hc:start:seed`
 * against the local stack stays unbroken when these are absent.
 *
 * On a non-dev (alpha/prod) doorway the gate fails closed: an unauthenticated
 * `PUT /admin/seed/blob` returns 401. Set both vars (Jenkins secrets) to
 * authenticate.
 */
export function readSeederCredentials(
  env: NodeJS.ProcessEnv = process.env
): SeederCredentials | null {
  const identifier = env.SEED_DOORWAY_IDENTIFIER;
  const password = env.SEED_DOORWAY_PASSWORD;
  if (!identifier || !password) {
    return null;
  }
  return { identifier, password };
}

export interface HealthStatus {
  healthy: boolean;
  version?: string;
  cacheEnabled: boolean;
  /** Conductor connection status - seeder should check this before seeding! */
  conductor?: {
    connected: boolean;
    connectedWorkers: number;
    totalWorkers: number;
  };
  error?: string;
}

/** Schema capability information from /db/schema endpoint */
export interface SchemaInfo {
  supportedVersions: number[];
  currentVersion: number;
  deprecatedVersions: number[];
}

/** Comprehensive status from /status endpoint */
export interface DoorwayStatus {
  status: 'healthy' | 'degraded' | 'unhealthy';
  version?: string;
  uptimeSeconds?: number;
  conductor: {
    connected: boolean;
    connectedWorkers: number;
    totalWorkers: number;
  };
  storage: {
    healthy: boolean;
    importEnabled: boolean;
    activeBatches?: number;
    url?: string;
  };
  diagnostics: {
    cellDiscovered: boolean;
    readyForSeeding: boolean;
    recommendations: string[];
  };
  cache?: {
    enabled: boolean;
    entries?: number;
    sizeBytes?: number;
  };
}

export interface PushResult {
  success: boolean;
  /** Byte-profile CID (`bafkr4i…`) of the pushed bytes */
  cid: string;
  cached: boolean;
  error?: string;
}

export interface BatchPushResult {
  success: number;
  failed: number;
  errors: Array<{ cid: string; error: string }>;
}

/** Result from bulk content/path creation */
export interface BulkCreateResult {
  inserted: number;
  skipped: number;
  errors: string[];
}

/** Result from bulk relationship creation */
export interface BulkRelationshipResult {
  created: number;
  errors: string[];
}

/** Result from bulk presence creation */
export interface BulkPresenceResult {
  created: number;
  errors: string[];
}

/** Result from bulk mastery upsert */
export interface BulkMasteryResult {
  created: number;
  updated: number;
  errors: string[];
}

/** Result from bulk event recording */
export interface BulkEventResult {
  recorded: number;
  errors: string[];
}

// =============================================================================
// Import API Types
// =============================================================================

export interface ImportQueueRequest {
  /** Optional batch ID (generated if not provided) */
  batchId?: string;
  /** Hash of the blob in elohim-storage containing the items JSON
   *  REQUIRED - upload to storage first, then queue import */
  blobCid: string;
  /** Total number of items in the blob */
  totalItems: number;
  /** Schema version for the import data */
  schemaVersion?: number;
  /**
   * Items per chunk (optional, uses server default if not provided).
   * Smaller chunks = less conductor pressure but slower throughput.
   * Server default: 50 items per chunk.
   */
  chunkSize?: number;
  /**
   * Delay between chunks in ms (optional, uses server default if not provided).
   * Higher delay = more conductor breathing room but slower throughput.
   * Server default: 300ms.
   */
  chunkDelayMs?: number;
}

export interface ImportQueueResponse {
  batchId: string;
  queuedCount: number;
  processing: boolean;
  message?: string;
}

export interface ImportStatusResponse {
  batchId: string;
  status: 'queued' | 'processing' | 'completed' | 'completed_with_errors' | 'failed';
  totalItems: number;
  processedCount: number;
  errorCount: number;
  skippedCount?: number;  // Items that already existed in DHT
  errors: string[];
  elapsedMs?: number;
  itemsPerSecond?: number;
  completedAt?: string;
}

// =============================================================================
// Shed-write retry (the one 503 policy every seeder write goes through)
// =============================================================================

/** Retries after the first attempt for a 503 that carries a retry hint. */
export const SHED_RETRY_MAX_RETRIES = 12;
/** Longest single wait, whatever the server's hint says. */
export const SHED_RETRY_DELAY_CAP_MS = 15_000;
/** Backoff base when a retryable 503 names no `retryAfter` (doubles, capped). */
export const SHED_RETRY_BACKOFF_BASE_MS = 2_000;
/** Total sleep one request may spend waiting on sheds before its 503 is returned. */
export const SHED_RETRY_TOTAL_BOUND_MS = 180_000;
/**
 * Total shed-wait one seeder PROCESS may spend across all its requests. A peer
 * whose circuit stays open would otherwise cost every one of N writes its full
 * per-request bound (165 presences x 180 s); past this the 503 is returned at once.
 */
export const SHED_RETRY_PROCESS_BOUND_MS = 600_000;
let processShedSleptMs = 0;
/** Test seam: forget the process-wide shed wait already spent. */
export function resetShedRetryProcessBudget(): void {
  processShedSleptMs = 0;
}

/**
 * The wait (ms) a 503 asks for, or null when the 503 is not retryable.
 *
 * A 503 is retryable only when it says it is transient: a JSON body with
 * `status: "catching-up"` (storage/doorway admission shed — e.g.
 * `{"status":"catching-up","cause":"upstream","circuit":"open","retryAfter":30}`)
 * or a retry hint (`retryAfter` in the body, else the `Retry-After` header).
 * The hint wins, capped; with no hint the wait is a capped doubling backoff.
 */
export function shedRetryDelayMs(
  status: number,
  bodyText: string,
  retryAfterHeader: string | null,
  retryIndex: number
): number | null {
  if (status !== 503) return null;
  let body: { status?: unknown; retryAfter?: unknown } = {};
  try {
    const parsed: unknown = JSON.parse(bodyText);
    if (parsed && typeof parsed === 'object') body = parsed as typeof body;
  } catch {
    // not JSON: only the header can make it retryable
  }
  const bodyHint = typeof body.retryAfter === 'number' ? body.retryAfter : NaN;
  const headerHint = retryAfterHeader ? Number.parseInt(retryAfterHeader, 10) : NaN;
  const hintSecs = Number.isFinite(bodyHint) ? bodyHint : headerHint;
  if (body.status !== 'catching-up' && !Number.isFinite(hintSecs)) return null;
  const wait = Number.isFinite(hintSecs)
    ? Math.max(0, hintSecs) * 1000
    : SHED_RETRY_BACKOFF_BASE_MS * 2 ** retryIndex;
  return Math.min(wait, SHED_RETRY_DELAY_CAP_MS);
}

/**
 * Issue one write via `send` and re-issue it while the answer is a retryable 503
 * (see shedRetryDelayMs), within SHED_RETRY_MAX_RETRIES and
 * SHED_RETRY_TOTAL_BOUND_MS. Any other response — and a 503 left after the
 * budget — is returned with its body still readable; errors thrown by `send`
 * propagate untouched (never retried here). `send` must build a fresh request
 * each call (a string body is safe to resend).
 */
export async function sendRetryingShed(
  send: () => Promise<Response>,
  label: string,
  sleep: (ms: number) => Promise<void> = ms => new Promise(resolve => setTimeout(resolve, ms))
): Promise<Response> {
  let slept = 0;
  for (let retry = 0; ; retry++) {
    const response = await send();
    if (response.status !== 503) return response;
    const text = await response.text();
    const delay = shedRetryDelayMs(503, text, response.headers.get('Retry-After'), retry);
    if (
      delay !== null &&
      retry < SHED_RETRY_MAX_RETRIES &&
      slept + delay <= SHED_RETRY_TOTAL_BOUND_MS &&
      processShedSleptMs + delay <= SHED_RETRY_PROCESS_BOUND_MS
    ) {
      console.log(
        `   ⏳ 503 shed on ${label} — retry ${retry + 1}/${SHED_RETRY_MAX_RETRIES} in ${delay / 1000}s`
      );
      await sleep(delay);
      slept += delay;
      processShedSleptMs += delay;
      continue;
    }
    return new Response(text, {
      status: response.status,
      statusText: response.statusText,
      headers: response.headers,
    });
  }
}

// =============================================================================
// Deferred commitment-write retry
// =============================================================================

/** Backoffs after a transient deferred commitment write (four attempts total). */
export const DEFERRED_COMMITMENT_BACKOFFS_MS = [1_000, 2_000, 4_000] as const;

/**
 * Re-issue one commitment write only when storage answers HTTP 400 and its
 * body contains `deferred`. Every other response is returned unchanged (and
 * with a readable body) so the caller's existing error handling remains in
 * force. Persistent deferral throws after four attempts and names that count.
 */
export async function sendRetryingDeferredCommitmentWrite(
  send: () => Promise<Response>,
  label: string,
  sleep: (milliseconds: number) => Promise<void> = async milliseconds => {
    await new Promise(resolve => setTimeout(resolve, milliseconds));
  },
): Promise<Response> {
  const maxAttempts = DEFERRED_COMMITMENT_BACKOFFS_MS.length + 1;
  for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
    const response = await send();
    if (response.status !== 400) return response;

    const text = await response.clone().text();
    if (!text.includes('deferred')) {
      return response;
    }

    const reason = text.replace(/\s+/g, ' ').trim();
    if (attempt === maxAttempts) {
      throw new Error(`${label}: failed after ${maxAttempts} attempts — HTTP 400: ${reason}`);
    }

    const delay = DEFERRED_COMMITMENT_BACKOFFS_MS[attempt - 1]!;
    console.warn(
      `${label}: retrying attempt ${attempt + 1}/${maxAttempts} in ${delay / 1000}s — ${reason}`,
    );
    await sleep(delay);
  }

  throw new Error(`${label}: failed after ${maxAttempts} attempts`);
}

// =============================================================================
// Doorway Client
// =============================================================================

export class DoorwayClient {
  private config: DoorwayClientConfig & {
    baseUrl: string;
    timeout: number;
    retries: number;
    dryRun: boolean;
    sleep: (milliseconds: number) => Promise<void>;
  };

  /**
   * Bearer JWT minted by `login()`. When present it is sent on every request
   * and takes precedence over `apiKey` — this is how gated admin calls
   * (`PUT /admin/seed/blob`, `POST /admin/cache/*`) carry Stage-A identity.
   */
  private jwt: string | null = null;

  constructor(config: DoorwayClientConfig) {
    // Warn if storageUrl has a non-root path (common misconfiguration)
    if (config.storageUrl) {
      try {
        const parsed = new URL(config.storageUrl);
        if (parsed.pathname !== '/') {
          console.warn(`⚠️ storageUrl has non-root path: ${config.storageUrl}`);
          console.warn(`  Should point directly to elohim-storage (e.g., http://host:8090)`);
        }
      } catch { /* ignore parse errors */ }
    }

    this.config = {
      baseUrl: config.baseUrl.replace(/\/$/, ''), // Remove trailing slash
      storageUrl: config.storageUrl?.replace(/\/$/, ''), // Direct storage URL for /db/* routes
      apiKey: config.apiKey || '',
      timeout: config.timeout || 30000,
      retries: config.retries || 3,
      dryRun: config.dryRun || false,
      sleep: config.sleep ?? (async milliseconds => {
        await new Promise(resolve => setTimeout(resolve, milliseconds));
      }),
    };
  }

  /**
   * The bearer JWT held after a successful `login()`, or null when the seeder
   * is running unauthenticated (dev/local-stack path). Exposed so callers that
   * make raw `fetch` calls outside this client (e.g. the projection cache
   * warm-up in seed.ts) can reuse the same bearer.
   */
  get bearerToken(): string | null {
    return this.jwt;
  }

  /**
   * Adopt a bearer JWT obtained elsewhere (e.g. an earlier `login()` on a
   * sibling client). Lets a single seed-start authentication serve multiple
   * client instances without re-logging in.
   */
  setBearerToken(token: string | null): void {
    this.jwt = token;
  }

  /**
   * Authenticate against the bearer-gated doorway (POST /auth/login) and hold
   * the resulting JWT for subsequent gated admin calls.
   *
   * Stage A of the jenkins-seed-bearer-gate plan: a registered admin account
   * (e.g. `jenkins-ci@alpha.elohim.host`) carries a login event + actor, which
   * is the identity+audit the gate requires (deliberately a JWT, not a shared
   * X-API-Key — see the plan's "Why this is the honest Stage A").
   *
   * Token refresh is intentionally out of scope: seed runs are short. If a run
   * ever outlives token expiry, that is a future concern (re-login per run).
   *
   * @throws Error with an actionable message on 401 (bad creds) naming the env
   *   vars; network failures propagate.
   */
  async login(creds: SeederCredentials): Promise<void> {
    if (this.config.dryRun) {
      console.log(`[DRY RUN] Would authenticate as ${creds.identifier}`);
      return;
    }

    let response: Response;
    try {
      response = await this.fetch('/auth/login', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ identifier: creds.identifier, password: creds.password }),
        timeout: 15000,
      });
    } catch (error) {
      throw new Error(
        `Seeder authentication request to ${this.config.baseUrl}/auth/login failed: ` +
          `${error instanceof Error ? error.message : 'network error'}. ` +
          `Check the doorway is reachable and SEED_DOORWAY_IDENTIFIER points at the right host.`
      );
    }

    if (!response.ok) {
      const detail = await response.text().catch(() => '');
      throw new Error(
        `Seeder authentication failed (HTTP ${response.status}) as ` +
          `SEED_DOORWAY_IDENTIFIER=${creds.identifier}. ` +
          `Check SEED_DOORWAY_IDENTIFIER / SEED_DOORWAY_PASSWORD (bad or expired credentials).` +
          (detail ? ` Doorway said: ${detail.slice(0, 200)}` : '')
      );
    }

    const body = (await response.json()) as { token?: string };
    if (!body?.token) {
      throw new Error(
        'Seeder authentication succeeded but the doorway returned no token — ' +
          'unexpected /auth/login response shape.'
      );
    }
    this.jwt = body.token;
  }

  /**
   * Translate a 401/403 from a gated admin route into an actionable error
   * naming the credential env vars, instead of a raw HTTP/fetch dump.
   *
   * Returns null when the response is not an auth failure (caller keeps its
   * existing error path).
   */
  private describeAuthFailure(status: number, errorText: string): string | null {
    if (status === 401) {
      return this.jwt
        ? `Doorway rejected the seeder's bearer (401) — the JWT is invalid or expired. ` +
            `Re-authenticate (the seed run may have outlived the token).`
        : `Doorway requires authentication (401) but the seeder has no bearer. ` +
            `Set SEED_DOORWAY_IDENTIFIER and SEED_DOORWAY_PASSWORD (Jenkins seed credentials) ` +
            `so the seeder authenticates before gated admin calls. ` +
            `(${errorText.slice(0, 200)})`;
    }
    if (status === 403) {
      return `Doorway accepted the seeder's identity but it is under-privileged (403) — ` +
        `SEED_DOORWAY_IDENTIFIER must resolve to an Admin-level account. ` +
        `(${errorText.slice(0, 200)})`;
    }
    return null;
  }

  /**
   * Check doorway health, conductor connectivity, and cache availability.
   *
   * IMPORTANT: The seeder should verify `conductor.connected === true` before
   * attempting to seed. The doorway's /health endpoint now returns conductor
   * status in the response body.
   */
  async checkHealth(): Promise<HealthStatus> {
    try {
      const response = await this.fetch('/health', {
        method: 'GET',
        timeout: 5000, // Quick timeout for health check
      });

      if (!response.ok) {
        return {
          healthy: false,
          cacheEnabled: false,
          error: `HTTP ${response.status}: ${response.statusText}`,
        };
      }

      const data = await response.json();

      // Check conductor connectivity - this is critical for seeding
      const conductorConnected = data.conductor?.connected ?? false;
      const conductorWorkers = data.conductor?.connectedWorkers ?? 0;
      const totalWorkers = data.conductor?.totalWorkers ?? 0;

      // Include conductor status in health response
      return {
        healthy: conductorConnected, // Only healthy if conductor is connected
        version: data.version,
        cacheEnabled: data.cache?.enabled ?? true,
        conductor: {
          connected: conductorConnected,
          connectedWorkers: conductorWorkers,
          totalWorkers: totalWorkers,
        },
        error: conductorConnected ? undefined : data.error || `Conductor not connected (${conductorWorkers}/${totalWorkers} workers)`,
      };
    } catch (error) {
      return {
        healthy: false,
        cacheEnabled: false,
        error: error instanceof Error ? error.message : 'Unknown error',
      };
    }
  }

  /**
   * Get comprehensive status including conductor, storage, and diagnostics.
   *
   * This is the recommended method for preflight checks before seeding.
   * It provides much more detail than checkHealth().
   *
   * Fetches `/status.json`, NOT `/status` — `/status` (routes::status_page,
   * doorway-service/src/routes/status.rs) has served an operator-facing Askama
   * HTML dashboard unconditionally since fa909fe2c4 (2026-03-12); there is no
   * content negotiation on it. `/status.json` (routes::status_check) is the
   * machine-readable contract, serializing the same StatusResponse this method
   * parses — same conductor/storage field shapes, so no other change is
   * needed here. Fetching `/status` instead throws `SyntaxError: Unexpected
   * token '<'` on `response.json()` the instant an HTML response body starts
   * with `<!DOCTYPE`, which stalled the household-formation prologue's
   * doorway-readiness leg.
   */
  async checkStatus(): Promise<DoorwayStatus | null> {
    try {
      const response = await this.fetch('/status.json', {
        method: 'GET',
        timeout: 10000,
      });

      if (!response.ok) {
        console.warn(`Status check failed: HTTP ${response.status}`);
        return null;
      }

      const data = await response.json();
      return {
        status: data.status || 'unhealthy',
        version: data.version,
        uptimeSeconds: data.uptimeSeconds,
        conductor: {
          connected: data.conductor?.connected ?? false,
          connectedWorkers: data.conductor?.connectedWorkers ?? 0,
          totalWorkers: data.conductor?.totalWorkers ?? 0,
        },
        storage: {
          healthy: data.storage?.healthy ?? false,
          importEnabled: data.storage?.importEnabled ?? false,
          activeBatches: data.storage?.activeBatches,
          url: data.storage?.url,
        },
        diagnostics: {
          cellDiscovered: data.diagnostics?.cellDiscovered ?? false,
          readyForSeeding: data.diagnostics?.readyForSeeding ?? false,
          recommendations: data.diagnostics?.recommendations ?? [],
        },
        cache: data.cache,
      };
    } catch (error) {
      console.warn(`Status check error: ${error instanceof Error ? error.message : error}`);
      return null;
    }
  }

  /**
   * Get schema capability information from storage.
   *
   * Returns supported schema versions, current version, and deprecated versions.
   * Used for pre-flight validation to ensure seeder compatibility.
   */
  async getSchemaInfo(): Promise<SchemaInfo> {
    const response = await this.fetch('/db/schema', {
      method: 'GET',
      timeout: 10000,
    });

    if (!response.ok) {
      const errorText = await response.text();
      throw new Error(`Schema info request failed: HTTP ${response.status}: ${errorText}`);
    }

    return await response.json();
  }

  /**
   * Wait for doorway to be ready for seeding.
   *
   * Polls /status until conductor and storage are healthy.
   * Returns the final status or throws on timeout.
   */
  async waitForReady(options: {
    timeoutMs?: number;
    pollIntervalMs?: number;
    onStatus?: (status: DoorwayStatus) => void;
  } = {}): Promise<DoorwayStatus> {
    const { timeoutMs = 120000, pollIntervalMs = 5000, onStatus } = options;
    const startTime = Date.now();

    while (Date.now() - startTime < timeoutMs) {
      const status = await this.checkStatus();

      if (status) {
        onStatus?.(status);

        // Check if ready for seeding
        if (status.conductor.connected && status.storage.healthy) {
          return status;
        }
      }

      await new Promise(resolve => setTimeout(resolve, pollIntervalMs));
    }

    throw new Error(`Doorway not ready after ${timeoutMs}ms`);
  }

  /**
   * Check if a blob exists in the cache.
   */
  async blobExists(cid: string): Promise<boolean> {
    try {
      // Use GET (not HEAD) — content-addressed routes 404 on HEAD even when GET 200s.
      const response = await this.fetch(`/blob/${cid}`, {
        method: 'GET',
      });
      return response.status === 200;
    } catch {
      return false;
    }
  }

  /**
   * Push a blob to the projection cache.
   *
   * Uses the admin seed endpoint which accepts blobs for caching.
   * The CID is recomputed from the bytes; a caller-supplied CID that does not
   * match them is refused before any request is made.
   *
   * @param cid - Byte-profile CID the caller expects the bytes to have
   * @param data - Blob data as Buffer
   * @param metadata - Blob metadata including mime type
   * @returns PushResult carrying the CID
   */
  async pushBlob(
    cid: string,
    data: Buffer,
    metadata: BlobMetadata
  ): Promise<PushResult> {
    const actual = byteCid(data);
    if (cid !== actual) {
      return {
        success: false,
        cid: actual,
        cached: false,
        error: `blob CID mismatch: caller declared ${cid} but the bytes address to ${actual}`,
      };
    }

    if (this.config.dryRun) {
      console.log(`[DRY RUN] Would push blob: ${cid} (${data.length} bytes)`);
      return { success: true, cid, cached: false };
    }

    // Check if already cached
    if (await this.blobExists(cid)) {
      return { success: true, cid, cached: true };
    }

    try {
      const response = await this.fetch('/admin/seed/blob', {
        method: 'PUT',
        headers: {
          'Content-Type': metadata.mimeType,
          'X-Content-Address': cid,
          'X-Blob-Size': String(metadata.sizeBytes),
          ...(metadata.entryPoint && { 'X-Entry-Point': metadata.entryPoint }),
          ...(metadata.fallbackUrl && { 'X-Fallback-Url': metadata.fallbackUrl }),
        },
        body: data,
      });

      if (!response.ok) {
        const errorText = await response.text();
        const authMessage = this.describeAuthFailure(response.status, errorText);
        return {
          success: false,
          cid,
          cached: false,
          error: authMessage ?? `HTTP ${response.status}: ${errorText}`,
        };
      }

      return { success: true, cid, cached: false };
    } catch (error) {
      return {
        success: false,
        cid,
        cached: false,
        error: error instanceof Error ? error.message : 'Unknown error',
      };
    }
  }

  /**
   * Push multiple blobs in batch.
   *
   * Processes blobs sequentially to avoid overwhelming the cache.
   * Returns CIDs for all successfully pushed blobs.
   */
  async pushBlobs(
    blobs: Array<{ cid: string; data: Buffer; metadata: BlobMetadata }>
  ): Promise<BatchPushResult> {
    let success = 0;
    let failed = 0;
    const errors: Array<{ cid: string; error: string }> = [];

    for (const blob of blobs) {
      const result = await this.pushBlob(blob.cid, blob.data, blob.metadata);

      if (result.success) {
        success++;
        if (result.cached) {
          console.log(`  ✓ ${result.cid} (already cached)`);
        } else {
          console.log(`  ✓ ${result.cid} (pushed ${blob.data.length} bytes)`);
        }
      } else {
        failed++;
        errors.push({ cid: blob.cid, error: result.error || 'Unknown error' });
        console.error(`  ✗ ${result.cid || blob.cid}: ${result.error}`);
      }
    }

    return { success, failed, errors };
  }

  /**
   * Register an HTML5 app with the cache.
   *
   * This tells the cache about the app so it can serve files from the zip.
   */
  async registerApp(
    slug: string,
    blobCid: string,
    entryPoint: string = 'index.html',
    fallbackUrl?: string
  ): Promise<{ success: boolean; error?: string }> {
    if (this.config.dryRun) {
      console.log(`[DRY RUN] Would register app: ${slug} -> ${blobCid}`);
      return { success: true };
    }

    try {
      const response = await this.fetch('/admin/apps/register', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
        },
        body: JSON.stringify({
          slug: slug,
          blobCid: blobCid,
          entryPoint: entryPoint,
          fallbackUrl: fallbackUrl,
        }),
      });

      if (!response.ok) {
        const errorText = await response.text();
        return {
          success: false,
          error: `HTTP ${response.status}: ${errorText}`,
        };
      }

      return { success: true };
    } catch (error) {
      return {
        success: false,
        error: error instanceof Error ? error.message : 'Unknown error',
      };
    }
  }

  /**
   * Get cache statistics.
   */
  async getStats(): Promise<{
    entries: number;
    sizeBytes: number;
    hitRate: number;
  } | null> {
    try {
      const response = await this.fetch('/admin/cache/stats');
      if (!response.ok) return null;
      return await response.json();
    } catch {
      return null;
    }
  }

  // ===========================================================================
  // Import API - Queue content for batch import
  // ===========================================================================

  /**
   * Queue content items for import via doorway.
   *
   * @param batchType - Type of content to import (e.g., 'content', 'paths')
   * @param request - Import request with items or blobCid
   * @returns Import queue response with batchId
   */
  async queueImport(
    batchType: string,
    request: ImportQueueRequest
  ): Promise<ImportQueueResponse> {
    if (this.config.dryRun) {
      console.log(`[DRY RUN] Would queue import: ${batchType} (${request.totalItems} items, blob: ${request.blobCid.slice(0, 20)}...)`);
      return {
        batchId: `dry-run-${Date.now()}`,
        queuedCount: request.totalItems,
        processing: false,
        message: 'Dry run - not actually queued',
      };
    }

    // Retry loop for 503 (discovery in progress) errors
    const maxRetries = 12; // ~60 seconds with 5 second delays
    const retryDelay = 5000;

    for (let attempt = 1; attempt <= maxRetries; attempt++) {
      const requestBody = JSON.stringify(request);

      // IMPORT_DEBUG: Log request
      if (process.env.IMPORT_DEBUG) {
        console.log(`[IMPORT_DEBUG] seeder -> doorway request:`);
        console.log(`  URL: POST /import/${batchType}`);
        console.log(`  Body: ${requestBody.slice(0, 2000)}${requestBody.length > 2000 ? '...' : ''}`);
      }

      const response = await this.fetch(`/import/${batchType}`, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
        },
        body: requestBody,
      });

      if (response.ok) {
        const responseBody = await response.json();

        // IMPORT_DEBUG: Log response
        if (process.env.IMPORT_DEBUG) {
          console.log(`[IMPORT_DEBUG] doorway -> seeder response:`);
          console.log(`  Status: ${response.status}`);
          console.log(`  Body: ${JSON.stringify(responseBody).slice(0, 2000)}`);
        }

        return responseBody;
      }

      // Read body once
      const responseText = await response.text();

      // IMPORT_DEBUG: Log error response
      if (process.env.IMPORT_DEBUG) {
        console.log(`[IMPORT_DEBUG] doorway -> seeder ERROR response:`);
        console.log(`  Status: ${response.status}`);
        console.log(`  Body: ${responseText.slice(0, 2000)}`);
      }

      // Handle 503 (discovery in progress) with retry
      if (response.status === 503) {
        const errorData = (() => {
          try { return JSON.parse(responseText); }
          catch { return { error: 'Service unavailable' }; }
        })();
        const retryAfter = response.headers.get('Retry-After');
        const delay = retryAfter ? parseInt(retryAfter, 10) * 1000 : retryDelay;

        if (attempt < maxRetries) {
          console.log(`   ⏳ Doorway not ready: ${errorData.error || 'Discovery in progress'}`);
          console.log(`      Retry ${attempt}/${maxRetries} in ${delay / 1000}s...`);
          await new Promise(resolve => setTimeout(resolve, delay));
          continue;
        }
      }

      throw new Error(`Import queue failed: HTTP ${response.status}: ${responseText}`);
    }

    throw new Error(`Import queue failed: Doorway not ready after ${maxRetries} retries`);
  }

  /**
   * Get import batch status.
   *
   * @param batchType - Type of content being imported
   * @param batchId - Batch ID returned from queueImport
   * @returns Import status with progress and errors
   */
  async getImportStatus(
    batchType: string,
    batchId: string
  ): Promise<ImportStatusResponse | null> {
    try {
      const response = await this.fetch(`/import/${batchType}/${batchId}`);

      if (response.status === 404) {
        return null;
      }

      if (!response.ok) {
        const errorText = await response.text();
        throw new Error(`Get import status failed: HTTP ${response.status}: ${errorText}`);
      }

      return await response.json();
    } catch (error) {
      if (error instanceof Error && error.message.includes('404')) {
        return null;
      }
      throw error;
    }
  }

  /**
   * Queue import and poll until completion.
   *
   * @param batchType - Type of content to import
   * @param request - Import request with items
   * @param options - Polling options
   * @returns Final import status
   */
  async queueImportAndWait(
    batchType: string,
    request: ImportQueueRequest,
    options: {
      pollIntervalMs?: number;
      timeoutMs?: number;
      onProgress?: (status: ImportStatusResponse) => void;
    } = {}
  ): Promise<ImportStatusResponse> {
    const pollInterval = options.pollIntervalMs || 5000;
    const timeout = options.timeoutMs || 300000; // 5 min default

    // Queue the import
    const queueResult = await this.queueImport(batchType, request);
    console.log(`📤 Import queued: ${queueResult.batchId} (${queueResult.queuedCount} items)`);

    // If already completed (synchronous processing)
    if (queueResult.processing === false && queueResult.queuedCount === 0) {
      // Might be an error or already processed
      const status = await this.getImportStatus(batchType, queueResult.batchId);
      if (status) return status;
    }

    // Poll for completion
    const startTime = Date.now();
    let lastProcessed = 0;

    while (Date.now() - startTime < timeout) {
      await new Promise(resolve => setTimeout(resolve, pollInterval));

      const status = await this.getImportStatus(batchType, queueResult.batchId);
      if (!status) {
        throw new Error(`Batch ${queueResult.batchId} not found during polling`);
      }

      // Report progress
      if (status.processedCount !== lastProcessed) {
        if (options.onProgress) {
          options.onProgress(status);
        }
        lastProcessed = status.processedCount;
      }

      // Check for completion
      if (status.status === 'completed' || status.status === 'failed') {
        return status;
      }
    }

    throw new Error(`Import timed out after ${timeout}ms`);
  }

  // ===========================================================================
  // Direct Bulk Operations - Calls elohim-storage via Doorway's /db/* proxy
  // ===========================================================================

  /**
   * Bulk create content items directly via storage service.
   *
   * This bypasses the queue-based import flow and directly calls the
   * elohim-storage bulk endpoint through Doorway's API proxy.
   *
   * @param items - Content items to create (with contentBody field, not content)
   * @returns BulkCreateResult with inserted/skipped counts
   */
  async bulkCreateContent(
    items: Array<CreateContentInput>
  ): Promise<BulkCreateResult> {
    if (this.config.dryRun) {
      console.log(`[DRY RUN] Would bulk create ${items.length} content items`);
      return { inserted: items.length, skipped: 0, errors: [] };
    }

    const response = await this.fetch('/db/content/bulk', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Schema-Version': '1' },
      body: JSON.stringify(items),
      timeout: 120000, // 2 min for bulk ops
    });

    if (!response.ok) {
      const errorText = await response.text();
      if (response.status === 400 && errorText.includes('Unsupported schema version')) {
        const supported = response.headers.get('X-Supported-Schema-Versions');
        throw new Error(`Schema version mismatch: ${errorText}. Supported: ${supported}`);
      }
      throw new Error(`Bulk create content failed: HTTP ${response.status}: ${errorText}`);
    }

    return await response.json();
  }

  /**
   * Bulk create relationships directly via storage service.
   *
   * @param items - Relationship items to create
   * @returns BulkCreateResult with created count
   */
  async bulkCreateRelationships(
    items: Array<{
      schemaVersion?: number;
      sourceId: string;
      targetId: string;
      relationshipType: string;
      confidence?: number;
      inferenceSource?: string;
      metadata?: Record<string, unknown>;
    }>
  ): Promise<BulkRelationshipResult> {
    if (this.config.dryRun) {
      console.log(`[DRY RUN] Would bulk create ${items.length} relationships`);
      return { created: items.length, errors: [] };
    }

    const response = await this.fetch('/db/relationships/bulk', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Schema-Version': '1' },
      body: JSON.stringify(items),
      timeout: 120000,
    });

    if (!response.ok) {
      const errorText = await response.text();
      if (response.status === 400 && errorText.includes('Unsupported schema version')) {
        const supported = response.headers.get('X-Supported-Schema-Versions');
        throw new Error(`Schema version mismatch: ${errorText}. Supported: ${supported}`);
      }
      throw new Error(`Bulk create relationships failed: HTTP ${response.status}: ${errorText}`);
    }

    return await response.json();
  }

  /**
   * Bulk create contributor presences directly via storage service.
   *
   * @param items - Presence items to create
   * @returns BulkPresenceResult with created count
   */
  async bulkCreatePresences(
    items: Array<{
      displayName: string;
      presenceState?: string;
      externalIdentifiers?: unknown;
      establishingContentIds: string[];
      affinityTotal?: number;
      uniqueEngagers?: number;
      citationCount?: number;
      recognitionScore?: number;
    }>
  ): Promise<BulkPresenceResult> {
    if (this.config.dryRun) {
      console.log(`[DRY RUN] Would bulk create ${items.length} contributor presences`);
      return { created: items.length, errors: [] };
    }

    const response = await this.fetch('/db/presences/bulk', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Schema-Version': '1' },
      body: JSON.stringify(items),
      timeout: 120000,
    });

    if (!response.ok) {
      const errorText = await response.text();
      if (response.status === 400 && errorText.includes('Unsupported schema version')) {
        const supported = response.headers.get('X-Supported-Schema-Versions');
        throw new Error(`Schema version mismatch: ${errorText}. Supported: ${supported}`);
      }
      throw new Error(`Bulk create presences failed: HTTP ${response.status}: ${errorText}`);
    }

    return await response.json();
  }

  /**
   * Bulk record economic events directly via storage service.
   *
   * @param items - Economic event items to record
   * @returns BulkEventResult with recorded count
   */
  async bulkRecordEvents(
    items: Array<{
      action: string;
      provider: string;
      receiver: string;
      resourceConformsTo?: string;
      resourceQuantityValue?: number;
      resourceQuantityUnit?: string;
      lamadEventType?: string;
      contentId?: string;
      contributorPresenceId?: string;
      pathId?: string;
      metadata?: Record<string, unknown>;
    }>
  ): Promise<BulkEventResult> {
    if (this.config.dryRun) {
      console.log(`[DRY RUN] Would bulk record ${items.length} economic events`);
      return { recorded: items.length, errors: [] };
    }

    const response = await this.fetch('/db/events/bulk', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Schema-Version': '1' },
      body: JSON.stringify(items),
      timeout: 120000,
    });

    if (!response.ok) {
      const errorText = await response.text();
      if (response.status === 400 && errorText.includes('Unsupported schema version')) {
        const supported = response.headers.get('X-Supported-Schema-Versions');
        throw new Error(`Schema version mismatch: ${errorText}. Supported: ${supported}`);
      }
      throw new Error(`Bulk record events failed: HTTP ${response.status}: ${errorText}`);
    }

    return await response.json();
  }

  /**
   * Bulk upsert content mastery records directly via storage service.
   *
   * @param items - Mastery items to create/update
   * @returns BulkMasteryResult with created/updated counts
   */
  async bulkUpsertMastery(
    items: Array<{
      humanId: string;
      contentId: string;
      masteryLevel?: MasteryLevel;
      masteryLevelIndex?: number;
      freshnessScore?: number;
      engagementCount?: number;
    }>
  ): Promise<BulkMasteryResult> {
    if (this.config.dryRun) {
      console.log(`[DRY RUN] Would bulk upsert ${items.length} mastery records`);
      return { created: items.length, updated: 0, errors: [] };
    }

    const response = await this.fetch('/db/mastery/bulk', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Schema-Version': '1' },
      body: JSON.stringify(items),
      timeout: 120000,
    });

    if (!response.ok) {
      const errorText = await response.text();
      if (response.status === 400 && errorText.includes('Unsupported schema version')) {
        const supported = response.headers.get('X-Supported-Schema-Versions');
        throw new Error(`Schema version mismatch: ${errorText}. Supported: ${supported}`);
      }
      throw new Error(`Bulk upsert mastery failed: HTTP ${response.status}: ${errorText}`);
    }

    return await response.json();
  }

  /**
   * Internal fetch wrapper with auth, timeout, and retry logic.
   *
   * For /db/* paths: Uses storageUrl directly if configured (bypasses doorway proxy).
   * This is useful when doorway's proxy is unavailable but storage is accessible.
   */
  protected async fetch(
    path: string,
    options: {
      method?: string;
      headers?: Record<string, string>;
      body?: Buffer | string;
      timeout?: number;
    } = {}
  ): Promise<Response> {
    // Use storage URL directly for /db/* paths if configured
    const baseUrl = (path.startsWith('/db/') && this.config.storageUrl)
      ? this.config.storageUrl
      : this.config.baseUrl;
    const url = `${baseUrl}${path}`;
    const timeout = options.timeout || this.config.timeout;

    const headers: Record<string, string> = {
      ...options.headers,
    };

    // A login() JWT takes precedence — it carries Stage-A identity+audit and is
    // what the doorway's require_seed_authority gate accepts. Fall back to the
    // configured apiKey (dev / legacy shared secret) when not authenticated:
    // the doorway reads the operator's key from X-API-Key.
    if (this.jwt) {
      headers['Authorization'] = `Bearer ${this.jwt}`;
    } else if (this.config.apiKey) {
      headers['Authorization'] = `Bearer ${this.config.apiKey}`;
      headers['X-API-Key'] = this.config.apiKey;
    }

    // Convert Buffer to Uint8Array for fetch compatibility
    let body: BodyInit | undefined;
    if (options.body) {
      if (Buffer.isBuffer(options.body)) {
        body = new Uint8Array(options.body);
      } else {
        body = options.body;
      }
    }

    // Catching-up (projector-backpressure) retry budget — SEPARATE from the
    // network-error retry below. Under seed load the projector re-enters the
    // `catching-up` admission state and SHEDS writes with
    // 503 {"status":"catching-up"} (genesis #1079/#1182/#1191 — the seed itself
    // backlogs the projector, so the up-front wait-storage-ready gate cannot
    // prevent a shed the seeding causes). A shed write was REJECTED, not lost —
    // retry the whole request until the projector drains, respecting
    // Retry-After. Bounded; on exhaustion the 503 is returned (reconstructed so
    // the body stays readable) and the caller's own handling runs unchanged.
    // The policy lives in sendRetryingShed (above), shared with the seeders
    // that write with plain fetch.
    const send = () => sendRetryingShed(async () => {
      let lastError: Error | null = null;
      let response: Response | null = null;

      for (let attempt = 1; attempt <= this.config.retries; attempt++) {
        try {
          const controller = new AbortController();
          const timeoutId = setTimeout(() => controller.abort(), timeout);

          response = await fetch(url, {
            method: options.method || 'GET',
            headers,
            body,
            signal: controller.signal,
          });

          clearTimeout(timeoutId);
          break;
        } catch (error) {
          lastError = error instanceof Error ? error : new Error(String(error));

          if (attempt < this.config.retries) {
            // Exponential backoff
            const delay = Math.min(1000 * Math.pow(2, attempt - 1), 10000);
            await new Promise(resolve => setTimeout(resolve, delay));
          }
        }
      }

      if (!response) {
        throw lastError || new Error('Request failed after retries');
      }
      return response;
    }, `${options.method || 'GET'} ${path}`);

    const method = options.method || 'GET';
    if (path === '/api/v1/commitments' && (method === 'POST' || method === 'PUT')) {
      return sendRetryingDeferredCommitmentWrite(send, `${method} ${path}`, this.config.sleep);
    }
    return send();
  }
}

// =============================================================================
// Pre-flight Validation
// =============================================================================

/**
 * Pre-flight check for seeding readiness.
 *
 * Validates:
 * - Doorway is reachable
 * - Cache is enabled
 * - Admin API is accessible
 */
export async function validateSeedingPrerequisites(
  doorwayUrl: string,
  apiKey?: string
): Promise<{
  ready: boolean;
  issues: string[];
}> {
  const issues: string[] = [];
  const client = new DoorwayClient({ baseUrl: doorwayUrl, apiKey });

  // Check doorway health
  const health = await client.checkHealth();
  if (!health.healthy) {
    issues.push(`Doorway not reachable: ${health.error}`);
    return { ready: false, issues };
  }

  if (!health.cacheEnabled) {
    issues.push('Doorway cache is disabled');
  }

  // Try to get cache stats (validates admin access)
  const stats = await client.getStats();
  if (stats === null) {
    issues.push('Cannot access admin API (check API key)');
  }

  return {
    ready: issues.length === 0,
    issues,
  };
}

export default DoorwayClient;
