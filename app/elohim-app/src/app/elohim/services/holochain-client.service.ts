/**
 * Holochain Client Service
 *
 * Manages WebSocket connections to a Holochain conductor (Edge Node).
 * Handles authentication, signing credentials, and zome calls.
 *
 * Architecture supports multiple deployment modes via ConnectionStrategy:
 *
 * 1. Doorway Mode (browser):
 *    Browser → Doorway Proxy (wss://doorway-alpha.elohim.host) → Conductor
 *    Uses Projection tier for fast cached reads
 *
 * 2. Direct Mode (native/Tauri):
 *    Device → Local Conductor (ws://localhost:4444)
 *    Uses elohim-storage sidecar for blob storage
 *
 * @see https://github.com/holochain/holochain-client-js
 */

import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { Injectable, signal, computed, inject } from '@angular/core';

// @coverage: 36.2% (2026-02-24)

import {
  AdminWebsocket,
  AppWebsocket,
  type AgentPubKey,
  type CellId,
  type AppInfo,
} from '@holochain/client';
import { firstValueFrom } from 'rxjs';

import { looksLikeCapGrantRejection } from '@elohim/service/connection';

import { isWorkspaceRuntime, workspaceDoorwayUrl } from '@workspace/runtime';

import {
  type HolochainConnection,
  type HolochainConfig,
  type HolochainConnectionState,
  type ZomeCallResult,
  type ZomeCallInput,
  type StoredSigningCredentials,
  type EdgeNodeDisplayInfo,
  DEFAULT_HOLOCHAIN_CONFIG,
  INITIAL_CONNECTION_STATE,
  SIGNING_CREDENTIALS_KEY,
} from '../models/holochain-connection.model';
import { CONNECTION_STRATEGY } from '../providers/connection-strategy.provider';

import { LoggerService, type LogTimer } from './logger.service';
import { PerformanceMetricsService } from './performance-metrics.service';

import type { ConnectionConfig, ConnectionResult, Logger } from '@elohim/service/connection';

const CONNECTION_FAILED = 'Connection failed';

/** The doorway's word for "I know this person, and their account is kept elsewhere". */
const NOT_HOSTED_HERE = 'not-hosted-here';

/**
 * The doorway answered that it does not host this person's account. That is a
 * settled answer: asking again with the same sign-in gets the same one.
 */
export class NotHostedHereError extends Error {
  override readonly name = 'NotHostedHereError';

  constructor() {
    super('This doorway does not host your account.');
  }
}

/** The connection strategy hands the doorway's refusal over as text. */
function saysNotHostedHere(failure: unknown): boolean {
  const text = failure instanceof Error ? failure.message : failure;
  return typeof text === 'string' && text.includes(NOT_HOSTED_HERE);
}

@Injectable({
  providedIn: 'root',
})
export class HolochainClientService {
  /** HTTP client for REST API calls */
  private readonly http = inject(HttpClient);

  /** Performance metrics service for recording zome call metrics */
  private readonly metrics = inject(PerformanceMetricsService);

  /** Logger for structured logging with correlation IDs */
  private readonly logger = inject(LoggerService).createChild('HolochainClient');

  /** Connection strategy (injected based on environment) */
  private readonly strategy = inject(CONNECTION_STRATEGY);

  /** Current connection state */
  private readonly connectionSignal = signal<HolochainConnection>(INITIAL_CONNECTION_STATE);

  /** Track if connection error has been logged to avoid console spam */
  private connectionErrorLogged = false;

  /** Auto-reconnect configuration */
  private readonly reconnectConfig = {
    enabled: true,
    maxRetries: 5,
    baseDelayMs: 1000,
    maxDelayMs: 30000,
    currentRetries: 0,
  };

  /** Reconnect timeout handle */
  private reconnectTimeout: ReturnType<typeof setTimeout> | null = null;

  /** Track if we're currently attempting to reconnect */
  private isReconnecting = false;

  /**
   * The single in-flight signing-credential heal, shared across every
   * concurrently failing zome call. Never one heal per caller — the
   * strategy's own bound (`healSigningCredentials` returns `null` once it
   * has already healed this session) is per-instance, but without this
   * sharing, N calls failing on the same stale credential would each pay a
   * heal invocation before that bound catches the (N-1) extras.
   */
  private healSigningCredentialsPromise: Promise<ConnectionResult | null> | null = null;

  /** The connection being made now. Everyone who asks meanwhile waits for this one. */
  private connecting: Promise<void> | null = null;

  /** The sign-in the doorway said it does not host, so the same one is not sent again. */
  private readonly unhostedToken = signal<string | null>(null);

  /**
   * True once the doorway has said it does not host this person's account.
   * Reading and signing in still work; what needs their own agent does not.
   */
  readonly notHostedHere = computed(() => this.unhostedToken() !== null);

  /** Expose connection state as readonly */
  readonly connection = this.connectionSignal.asReadonly();

  /** Computed convenience accessors */
  readonly state = computed(() => this.connectionSignal().state);
  readonly isConnected = computed(() => this.connectionSignal().state === 'connected');
  readonly error = computed(() => this.connectionSignal().error);

  /** Current configuration */
  private config: HolochainConfig = DEFAULT_HOLOCHAIN_CONFIG;

  // ==========================================================================
  // Strategy Accessors
  // ==========================================================================

  /** Get the current connection strategy name (e.g., 'doorway', 'direct') */
  get strategyName(): string {
    return this.strategy.name;
  }

  /** Get the current connection mode */
  get connectionMode(): 'doorway' | 'direct' {
    return this.strategy.mode;
  }

  /**
   * Get content sources for ContentResolver based on connection strategy.
   */
  getContentSources() {
    return this.strategy.getContentSources(this.buildConnectionConfig());
  }

  /**
   * Build ConnectionConfig from current HolochainConfig.
   * Includes the doorway JWT for conductor affinity routing when available.
   */
  private buildConnectionConfig(): ConnectionConfig {
    // Read doorway JWT from localStorage for conductor affinity routing.
    // In multi-conductor deployments, doorway uses this token to route
    // admin and app WebSocket connections to the same conductor.
    const doorwayToken = this.readDoorwayToken();
    let installedAppId: string | undefined;
    try {
      // Per-user app ID from login auto-provisioning (multi-conductor)
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: inside try/catch SSR fallback
      installedAppId = localStorage.getItem('elohim-installed-app-id') ?? undefined;
    } catch {
      // localStorage not available (SSR) — no app id
    }

    // Bridge Angular LoggerService to connection strategy Logger interface
    const strategyLogger: Logger = {
      debug: (msg: string, ctx?: Record<string, unknown>) => this.logger.debug(msg, ctx),
      info: (msg: string, ctx?: Record<string, unknown>) => this.logger.info(msg, ctx),
      warn: (msg: string, ctx?: Record<string, unknown>) => this.logger.warn(msg, ctx),
      error: (msg: string, err?: unknown, ctx?: Record<string, unknown>) =>
        saysNotHostedHere(err) ? this.logger.debug(msg, ctx) : this.logger.error(msg, err, ctx),
    };

    return {
      mode: this.strategy.mode,
      adminUrl: this.config.adminUrl,
      appUrl: this.config.appUrl,
      proxyApiKey: this.config.proxyApiKey,
      storageUrl: this.config.storageUrl,
      hAppId: installedAppId ?? this.config.hAppId,
      happPath: this.config.happPath,
      origin: this.config.origin,
      useLocalProxy: this.config.useLocalProxy,
      // Where the doorway lives when it is NOT this page's origin.
      //
      // The workspace-vendor fence answers first — in a dev workspace only it
      // knows the sibling endpoint, and the token's own claim would name a
      // host the browser cannot reach. Everywhere else the authority is the
      // session itself: a doorway-minted JWT names the doorway that minted it,
      // and that is the only doorway that can verify it. Falling through to
      // the build-time `adminUrl` sent a runtime session to whatever host the
      // environment file was compiled with — on the household mesh a
      // localhost-minted token was redeemed at doorway-alpha, which answered
      // (correctly) `401 Invalid or expired token`.
      //
      // `undefined` when neither is known, in which case the library uses
      // adminUrl exactly as before.
      doorwayOrigin: workspaceDoorwayUrl() ?? this.issuingDoorwayUrl(doorwayToken),
      doorwayToken,
      logger: strategyLogger,
    };
  }

  /** The doorway JWT of the signed-in person, or `undefined` when nobody is (or during SSR). */
  // eslint-disable-next-line sonarjs/function-return-type -- intentional `string | undefined`; the rule misfires on nullable unions in this toolchain
  private readDoorwayToken(): string | undefined {
    try {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: inside try/catch SSR fallback
      return localStorage.getItem('elohim-auth-token') ?? undefined;
    } catch {
      return undefined;
    }
  }

  /**
   * The doorway a session token names as its issuer, or `undefined`.
   *
   * Read, never trusted: the doorway re-verifies the token it is handed, and
   * a token naming a host that cannot verify it simply fails there. What this
   * buys is that the request goes to the host that CAN — the one that minted
   * it — instead of whichever host the environment file was compiled against.
   */
  // eslint-disable-next-line sonarjs/function-return-type -- intentional `string | undefined`; the rule misfires on nullable unions in this toolchain
  private issuingDoorwayUrl(token: string | undefined): string | undefined {
    if (!token) return undefined;
    try {
      const payload = token.split('.')[1];
      if (!payload) return undefined;
      const json = atob(payload.replaceAll('-', '+').replaceAll('_', '/'));
      const claims = JSON.parse(json) as { doorway_url?: unknown };
      const url = claims.doorway_url;
      return typeof url === 'string' && url.startsWith('http') ? url : undefined;
    } catch {
      // Not a JWT, or not decodable here — fall back to the configured host.
      return undefined;
    }
  }

  /**
   * Resolve admin URL based on environment.
   * Uses strategy pattern for environment-specific URL resolution.
   */
  private resolveAdminUrl(): string {
    return this.strategy.resolveAdminUrl(this.buildConnectionConfig());
  }

  /**
   * Test connection to admin proxy (Phase 1)
   *
   * Verifies we can reach the proxy and list apps.
   * Does NOT establish app interface (that's Phase 2).
   */
  async testAdminConnection(config?: Partial<HolochainConfig>): Promise<{
    success: boolean;
    apps?: string[];
    error?: string;
  }> {
    if (config) {
      this.config = { ...DEFAULT_HOLOCHAIN_CONFIG, ...config };
    }

    const viaWorkspaceDoorway = isWorkspaceRuntime() && this.config.useLocalProxy;
    const mode = viaWorkspaceDoorway ? 'workspace doorway endpoint' : 'direct';
    this.logger.info('Testing admin connection', { mode });

    this.updateState({ state: 'connecting' });

    try {
      const adminUrl = this.resolveAdminUrl();

      // Browser uses native WebSocket - wsClientOptions.origin is for Node.js ws library only
      // In browser, omit wsClientOptions to avoid passing it as WebSocket subprotocol
      const adminWs = await AdminWebsocket.connect({ url: new URL(adminUrl) });

      this.updateState({ adminWs });

      // List apps to verify connection works
      const apps = await adminWs.listApps({});
      const appIds = apps.map(app => app.installed_app_id);

      this.updateState({
        state: 'connected',
        connectedAt: new Date(),
        error: undefined,
      });

      // Reset error logging flag on successful connection
      this.connectionErrorLogged = false;

      this.logger.info('Connection successful', { mode, url: adminUrl, apps: appIds });

      return { success: true, apps: appIds };
    } catch (err) {
      const errorMessage = err instanceof Error ? err.message : CONNECTION_FAILED;
      this.logger.error(CONNECTION_FAILED, err, { mode });

      this.updateState({
        state: 'error',
        error: errorMessage,
      });

      return { success: false, error: errorMessage };
    }
  }

  /**
   * Connect to Holochain conductor using the injected connection strategy.
   *
   * The strategy handles the full 11-step connection flow:
   * 1. Connect to AdminWebsocket (through proxy or direct)
   * 2. Generate signing credentials
   * 3. Generate agent key
   * 4. Check/install app
   * 5. Extract cell IDs (multi-DNA support)
   * 6. Grant zome call capabilities
   * 7. Register signing credentials
   * 8. Find/create app interface
   * 9. Authorize signing credentials
   * 10. Issue app auth token
   * 11. Connect to AppWebsocket
   *
   * The service manages Angular state updates based on strategy results.
   *
   * Callers that ask at the same time share one connection. Rejects with
   * {@link NotHostedHereError} when the doorway does not host this person's
   * account, and then asks it nothing more until they sign in again.
   */
  async connect(config?: Partial<HolochainConfig>): Promise<void> {
    if (config) {
      this.config = { ...DEFAULT_HOLOCHAIN_CONFIG, ...config };
    }

    const refused = this.unhostedToken();
    if (refused !== null) {
      if (refused === this.readDoorwayToken()) throw new NotHostedHereError();
      this.unhostedToken.set(null);
    }

    this.connecting ??= this.openConnection().finally(() => {
      this.connecting = null;
    });
    return this.connecting;
  }

  private async openConnection(): Promise<void> {
    this.updateState({ state: 'connecting' });

    try {
      // Delegate to connection strategy
      const connectionConfig = this.buildConnectionConfig();
      this.logger.info('Connecting', { strategy: this.strategy.name });

      this.updateState({ state: 'authenticating' });
      const result = await this.strategy.connect(connectionConfig);

      if (!result.success) {
        throw new Error(result.error ?? CONNECTION_FAILED);
      }

      // Update state from strategy result, and persist the signing
      // credentials it minted (shared with the heal-and-retry path below).
      this.applyConnectionResult(result);

      // Reset error logging flag on successful connection
      this.connectionErrorLogged = false;

      this.logger.info('Connected', {
        strategy: this.strategy.name,
        hAppId: this.config.hAppId,
        agentPubKey: result.agentPubKey ? this.encodeAgentPubKey(result.agentPubKey) : 'N/A',
        cellCount: result.cellIds?.size ?? 0,
        mode: this.strategy.mode,
      });
    } catch (err) {
      if (saysNotHostedHere(err)) {
        const notHosted = new NotHostedHereError();
        this.unhostedToken.set(this.readDoorwayToken() ?? null);
        this.logger.info(notHosted.message);
        this.updateState({ state: 'error', error: notHosted.message });
        throw notHosted;
      }

      const errorMessage = err instanceof Error ? err.message : 'Unknown connection error';
      this.logger.error(CONNECTION_FAILED, err, { strategy: this.strategy.name });

      this.updateState({
        state: 'error',
        error: errorMessage,
      });

      // Schedule reconnect for retriable chaperone/conductor errors
      // instead of leaving the user in a terminal error state
      const isRetriable =
        errorMessage.includes('502') ||
        errorMessage.includes('503') ||
        errorMessage.includes('genesis') ||
        errorMessage.includes('temporarily unavailable') ||
        errorMessage.includes('No cells found');
      if (isRetriable && this.reconnectConfig.enabled && !this.isReconnecting) {
        this.logger.info('Retriable connection error — scheduling reconnect', {
          error: errorMessage,
        });
        this.scheduleReconnect();
        return; // Don't throw — let reconnect handle it
      }

      throw err;
    }
  }

  /**
   * Apply a successful `ConnectionResult` to Angular state and persist the
   * signing credentials the strategy minted — the shared tail of both a
   * fresh `connect()` and a post-heal reconnect. Cache invalidation on heal
   * reuses this exact path rather than a second hand-rolled copy of it.
   */
  private applyConnectionResult(result: ConnectionResult): void {
    const firstCellId = result.cellIds?.values().next().value ?? null;

    this.updateState({
      state: 'connected',
      adminWs: result.adminWs ?? undefined,
      appWs: result.appWs ?? undefined,
      agentPubKey: result.agentPubKey ?? undefined,
      cellId: firstCellId,
      cellIds: result.cellIds ?? new Map(),
      appInfo: result.appInfo ?? null,
      connectedAt: new Date(),
      error: undefined,
    });

    const credentials = this.strategy.getSigningCredentials();
    if (credentials) {
      this.storeSigningCredentials(credentials);
    }
  }

  /**
   * Disconnect from Holochain conductor using the connection strategy.
   */
  async disconnect(): Promise<void> {
    // Cancel any pending reconnect
    this.cancelReconnect();

    try {
      await this.strategy.disconnect();
      this.logger.info('Disconnected', { strategy: this.strategy.name });
    } catch (err) {
      this.logger.warn('Error during disconnect', {
        error: err instanceof Error ? err.message : String(err),
      });
    }

    this.connectionSignal.set(INITIAL_CONNECTION_STATE);
  }

  // ==========================================================================
  // Auto-Reconnect Logic
  // ==========================================================================

  /**
   * Enable or disable auto-reconnect.
   */
  setAutoReconnect(enabled: boolean): void {
    this.reconnectConfig.enabled = enabled;
    if (!enabled) {
      this.cancelReconnect();
    }
  }

  /**
   * Get current reconnect status.
   */
  getReconnectStatus(): { isReconnecting: boolean; retryCount: number; maxRetries: number } {
    return {
      isReconnecting: this.isReconnecting,
      retryCount: this.reconnectConfig.currentRetries,
      maxRetries: this.reconnectConfig.maxRetries,
    };
  }

  /**
   * Schedule a reconnection attempt with exponential backoff.
   */
  private scheduleReconnect(): void {
    if (!this.reconnectConfig.enabled) {
      this.logger.debug('Auto-reconnect disabled, not scheduling');
      return;
    }

    if (this.reconnectConfig.currentRetries >= this.reconnectConfig.maxRetries) {
      this.logger.error('Max reconnect attempts reached', undefined, {
        attempts: this.reconnectConfig.currentRetries,
        maxRetries: this.reconnectConfig.maxRetries,
      });
      this.isReconnecting = false;
      return;
    }

    // Calculate delay with exponential backoff
    const delay = Math.min(
      this.reconnectConfig.baseDelayMs * Math.pow(2, this.reconnectConfig.currentRetries),
      this.reconnectConfig.maxDelayMs
    );

    this.reconnectConfig.currentRetries++;
    this.isReconnecting = true;

    this.logger.info('Scheduling reconnect', {
      attempt: this.reconnectConfig.currentRetries,
      maxRetries: this.reconnectConfig.maxRetries,
      delayMs: delay,
    });

    this.updateState({ state: 'reconnecting' as HolochainConnectionState });

    this.reconnectTimeout = setTimeout(
      () =>
        void (async () => {
          try {
            await this.connect();
            // Success - reset retry count
            this.reconnectConfig.currentRetries = 0;
            this.isReconnecting = false;
            this.logger.info('Reconnection successful');
          } catch (err) {
            this.logger.warn('Reconnection attempt failed', {
              attempt: this.reconnectConfig.currentRetries,
              error: err instanceof Error ? err.message : String(err),
            });
            // A doorway that does not host this person will not start to by being asked again.
            if (err instanceof NotHostedHereError) {
              this.isReconnecting = false;
              return;
            }
            // Schedule another attempt
            this.scheduleReconnect();
          }
        })(),
      delay
    );
  }

  /**
   * Cancel any pending reconnection attempt.
   */
  private cancelReconnect(): void {
    if (this.reconnectTimeout) {
      clearTimeout(this.reconnectTimeout);
      this.reconnectTimeout = null;
    }
    this.isReconnecting = false;
    this.reconnectConfig.currentRetries = 0;
  }

  /**
   * Handle connection loss - trigger reconnect if enabled.
   */
  private handleConnectionLost(reason?: string): void {
    if (this.connectionSignal().state === 'disconnected') {
      return; // Already disconnected intentionally
    }

    this.logger.warn('Connection lost', { reason });
    this.updateState({
      state: 'error',
      error: reason ?? 'Connection lost',
    });

    // Trigger auto-reconnect
    if (this.reconnectConfig.enabled && !this.isReconnecting) {
      this.scheduleReconnect();
    }
  }

  /**
   * Wait for connection to be established (with timeout).
   * Returns true if connected, false if timed out.
   *
   * Default timeout is 30 seconds to accommodate doorway connections
   * which can take 15-20 seconds on first connect.
   */
  async waitForConnection(timeoutMs = 30000): Promise<boolean> {
    const startTime = Date.now();
    const pollInterval = 100;

    while (Date.now() - startTime < timeoutMs) {
      const { state, appWs, cellIds } = this.connectionSignal();

      if (state === 'connected' && appWs && cellIds.size > 0) {
        return true;
      }

      if (state === 'error') {
        return false;
      }

      await new Promise(resolve => setTimeout(resolve, pollInterval));
    }

    return false;
  }

  /**
   * Make a zome call (waits for connection if not yet established)
   * Records performance metrics for all calls.
   *
   * For multi-DNA hApps, use input.roleName to specify which DNA to call:
   * - 'lamad' (default) - Content & Learning DNA (content_store zome)
   * - 'infrastructure' - Doorway Federation DNA
   * - 'imagodei' - Identity & Relationships DNA
   */
  async callZome<T>(input: ZomeCallInput): Promise<ZomeCallResult<T>> {
    const roleName = input.roleName ?? 'lamad';
    const callContext = this.createCallContext(input, roleName);
    const timer = this.logger.startTimer('zome-call');

    // Validate connection state and wait if needed
    const connectionValidation = await this.validateConnection(callContext, timer);
    if (!connectionValidation.valid) {
      // Non-null assertion needed: TypeScript doesn't narrow discriminated unions correctly here
      return connectionValidation.error;
    }

    const { appWs, cellIds } = connectionValidation;

    // Look up the correct cell ID for this role
    const cellIdResult = this.getCellIdForRole(cellIds, roleName, callContext, timer);
    if (!cellIdResult.success) {
      return cellIdResult.error;
    }

    // Execute the zome call
    return this.executeZomeCall(appWs, cellIdResult.cellId, input, roleName, callContext, timer);
  }

  /**
   * Generate correlation ID and create call context for tracing.
   */
  private createCallContext(input: ZomeCallInput, roleName: string): Record<string, unknown> {
    const randomBytes = crypto.getRandomValues(new Uint8Array(6));
    const randomStr = Array.from(randomBytes)
      .map(b => b.toString(36))
      .join('')
      .substring(0, 6);
    const correlationId = `zome-${Date.now()}-${randomStr}`;

    return {
      correlationId,
      zomeName: input.zomeName,
      fnName: input.fnName,
      roleName,
    };
  }

  /**
   * Validate connection state and wait if needed.
   */
  private async validateConnection(
    callContext: Record<string, unknown>,
    timer: LogTimer
  ): Promise<
    | { valid: true; appWs: AppWebsocket; cellIds: Map<string, CellId> }
    | { valid: false; error: ZomeCallResult<never> }
  > {
    const { state } = this.connectionSignal();
    let { appWs, cellIds } = this.connectionSignal();

    // Return immediately if in disconnected or error state
    if (state === 'disconnected' || state === 'error') {
      timer.end({ ...callContext, success: false, reason: 'not_connected' });
      this.metrics.recordQuery(timer.elapsed(), false);
      return {
        valid: false,
        error: { success: false, error: 'Not connected to Holochain conductor' },
      };
    }

    // If not connected yet, wait for connection (only if actively connecting)
    if ((!appWs || cellIds.size === 0) && (state === 'connecting' || state === 'authenticating')) {
      this.logger.debug('Waiting for connection before zome call', callContext);
      const connected = await this.waitForConnection();
      if (!connected) {
        timer.end({ ...callContext, success: false, reason: 'timeout' });
        this.metrics.recordQuery(timer.elapsed(), false);
        return {
          valid: false,
          error: { success: false, error: 'Connection timed out' },
        };
      }
      // Re-read connection state after waiting
      ({ appWs, cellIds } = this.connectionSignal());
    }

    if (!appWs || cellIds.size === 0) {
      timer.end({ ...callContext, success: false, reason: 'no_connection' });
      this.metrics.recordQuery(timer.elapsed(), false);
      return {
        valid: false,
        error: { success: false, error: 'Not connected to Holochain conductor' },
      };
    }

    return { valid: true, appWs, cellIds };
  }

  /**
   * Look up the cell ID for the specified role.
   */
  private getCellIdForRole(
    cellIds: Map<string, CellId>,
    roleName: string,
    callContext: Record<string, unknown>,
    timer: LogTimer
  ): { success: true; cellId: CellId } | { success: false; error: ZomeCallResult<never> } {
    const cellId = cellIds.get(roleName);
    if (!cellId) {
      const availableRoles = Array.from(cellIds.keys()).join(', ');
      timer.end({ ...callContext, success: false, reason: 'no_cell', availableRoles });
      this.metrics.recordQuery(timer.elapsed(), false);
      return {
        success: false,
        error: {
          success: false,
          error: `No cell found for role '${roleName}'. Available roles: ${availableRoles}`,
        },
      };
    }
    return { success: true, cellId };
  }

  /**
   * Execute the zome call and handle errors.
   */
  private async executeZomeCall<T>(
    appWs: AppWebsocket,
    cellId: CellId,
    input: ZomeCallInput,
    roleName: string,
    callContext: Record<string, unknown>,
    timer: LogTimer
  ): Promise<ZomeCallResult<T>> {
    try {
      const result = await appWs.callZome({
        cell_id: cellId,
        zome_name: input.zomeName,
        fn_name: input.fnName,
        payload: input.payload,
      });

      // Record successful query
      this.metrics.recordQuery(timer.elapsed(), true);
      timer.end({ ...callContext, success: true });

      return { success: true, data: result as T };
    } catch (err) {
      return this.handleZomeCallFailure(err, input, roleName, callContext, timer);
    }
  }

  /**
   * The conductor rejected this zome call. If it's cap-grant-shaped
   * (`looksLikeCapGrantRejection`) and the connection strategy exposes a
   * device-credential heal, attempt ONE bounded heal-and-retry: heal the
   * signing credential, re-apply the fresh connection state, and retry this
   * SAME call exactly once. Anything else — an ordinary zome error, a
   * strategy with no heal (Direct/Tauri), a heal that reports it already
   * ran this session, or a retry that fails too — surfaces the ORIGINAL
   * error via {@link handleZomeCallError} unchanged. Never a second heal for
   * the same failure, and never the retry's own error shape.
   */
  private async handleZomeCallFailure<T>(
    err: unknown,
    input: ZomeCallInput,
    roleName: string,
    callContext: Record<string, unknown>,
    timer: LogTimer
  ): Promise<ZomeCallResult<T>> {
    if (!this.strategy.healSigningCredentials || !looksLikeCapGrantRejection(err)) {
      return this.handleZomeCallError(err, callContext, timer);
    }

    this.logger.warn(
      "Zome call rejected — the conductor may have lost this device's signing credential; " +
        'attempting one bounded heal-and-retry',
      callContext
    );

    const healResult = await this.healSigningCredentialsShared();
    if (!healResult) {
      // No heal happened (already attempted this session) or it failed —
      // surface the ORIGINAL rejection, never a heal-specific message.
      return this.handleZomeCallError(err, callContext, timer);
    }

    this.applyConnectionResult(healResult);

    const { appWs: healedAppWs, cellIds: healedCellIds } = this.connectionSignal();
    const healedCellId = healedCellIds.get(roleName);
    if (!healedAppWs || !healedCellId) {
      // The heal reconnected, but this role's cell isn't in the fresh
      // connection — surface the ORIGINAL error rather than a confusing one.
      return this.handleZomeCallError(err, callContext, timer);
    }

    try {
      const result = await healedAppWs.callZome({
        cell_id: healedCellId,
        zome_name: input.zomeName,
        fn_name: input.fnName,
        payload: input.payload,
      });

      this.metrics.recordQuery(timer.elapsed(), true);
      timer.end({ ...callContext, success: true, healedRetry: true });

      return { success: true, data: result as T };
    } catch {
      // The retry failed too — surface the ORIGINAL rejection, not the
      // retry's own error shape.
      return this.handleZomeCallError(err, callContext, timer);
    }
  }

  /**
   * Run the strategy's device-credential heal, sharing ONE in-flight
   * attempt across every concurrently failing call. Concurrent callers all
   * await the same promise instead of each minting their own heal — the
   * unbounded-mint failure mode this heal exists to close, wearing a
   * different hat.
   */
  private healSigningCredentialsShared(): Promise<ConnectionResult | null> {
    if (!this.healSigningCredentialsPromise) {
      if (!this.strategy.healSigningCredentials) {
        return Promise.resolve(null);
      }
      this.healSigningCredentialsPromise = this.strategy
        .healSigningCredentials(this.buildConnectionConfig())
        .finally(() => {
          this.healSigningCredentialsPromise = null;
        });
    }
    return this.healSigningCredentialsPromise;
  }

  /**
   * Handle zome call errors with connection error suppression.
   */
  private handleZomeCallError(
    err: unknown,
    callContext: Record<string, unknown>,
    timer: LogTimer
  ): ZomeCallResult<never> {
    const errorMessage = err instanceof Error ? err.message : 'Zome call failed';
    this.metrics.recordQuery(timer.elapsed(), false);

    // Detect connection-related errors and only log once
    const isConnectionError =
      errorMessage.includes('Websocket') ||
      errorMessage.includes('InvalidToken') ||
      errorMessage.includes('not open') ||
      errorMessage.includes('not connected');

    if (isConnectionError) {
      if (!this.connectionErrorLogged) {
        this.logger.error('Connection error (subsequent errors suppressed)', err, callContext);
        this.connectionErrorLogged = true;
      }
    } else {
      this.logger.error('Zome call failed', err, callContext);
    }

    return { success: false, error: errorMessage };
  }

  /**
   * Make a zome call via REST API (uses Doorway cache for reads)
   *
   * This is preferred for read-only calls that benefit from caching.
   * The Doorway gateway caches responses based on zome-defined cache rules.
   * Records performance metrics for all calls.
   *
   * Endpoint: POST /api/v1/zome/{dna_hash}/{zome_name}/{fn_name}
   */
  async callZomeRest<T>(input: ZomeCallInput): Promise<ZomeCallResult<T>> {
    const startTime = Date.now();
    const roleName = input.roleName ?? 'lamad';

    // Ensure we have cell IDs for DNA hash lookup
    const cellIdsResult = await this.ensureCellIds(startTime);
    if (!cellIdsResult.success) {
      return cellIdsResult.error;
    }

    const { cellIds } = cellIdsResult;

    // Look up the correct cell ID for this role
    const cellIdResult = this.lookupCellId(cellIds, roleName, startTime);
    if (!cellIdResult.success) {
      return cellIdResult.error;
    }

    // Build REST API URL
    const dnaHash = this.uint8ArrayToBase64(cellIdResult.cellId[0]);
    const restUrl = this.resolveRestUrl(dnaHash, input.zomeName, input.fnName);

    // Execute the REST call
    return this.executeRestCall(restUrl, input, startTime);
  }

  /**
   * Ensure cell IDs are available, waiting for connection if needed.
   */
  private async ensureCellIds(
    startTime: number
  ): Promise<
    | { success: true; cellIds: Map<string, CellId> }
    | { success: false; error: ZomeCallResult<never> }
  > {
    const { state } = this.connectionSignal();
    let { cellIds } = this.connectionSignal();

    if (cellIds.size === 0) {
      // If not connected but connecting, wait for connection
      if (state === 'connecting' || state === 'authenticating') {
        const connected = await this.waitForConnection();
        if (!connected) {
          this.metrics.recordQuery(Date.now() - startTime, false);
          return { success: false, error: { success: false, error: 'Connection timed out' } };
        }
        // Re-read connection state after waiting
        ({ cellIds } = this.connectionSignal());
      } else {
        this.metrics.recordQuery(Date.now() - startTime, false);
        return {
          success: false,
          error: { success: false, error: 'Not connected - no cell IDs available' },
        };
      }
    }

    return { success: true, cellIds };
  }

  /**
   * Look up cell ID for a specific role.
   */
  private lookupCellId(
    cellIds: Map<string, CellId>,
    roleName: string,
    startTime: number
  ): { success: true; cellId: CellId } | { success: false; error: ZomeCallResult<never> } {
    const cellId = cellIds.get(roleName);
    if (!cellId) {
      this.metrics.recordQuery(Date.now() - startTime, false);
      const availableRoles = Array.from(cellIds.keys()).join(', ');
      return {
        success: false,
        error: {
          success: false,
          error: `No cell found for role '${roleName}'. Available roles: ${availableRoles}`,
        },
      };
    }
    return { success: true, cellId };
  }

  /**
   * Execute REST API call and handle errors.
   */
  private async executeRestCall<T>(
    restUrl: string,
    input: ZomeCallInput,
    startTime: number
  ): Promise<ZomeCallResult<T>> {
    try {
      const response = await firstValueFrom(
        this.http.post<T>(restUrl, input.payload ?? null, {
          headers: {
            'Content-Type': 'application/json',
          },
        })
      );

      this.metrics.recordQuery(Date.now() - startTime, true);
      return { success: true, data: response };
    } catch (err) {
      return this.handleRestCallError(err, input, startTime);
    }
  }

  /**
   * Handle REST call errors and extract error messages.
   */
  private handleRestCallError(
    err: unknown,
    input: ZomeCallInput,
    startTime: number
  ): ZomeCallResult<never> {
    let errorMessage = 'REST call failed';

    if (err instanceof HttpErrorResponse) {
      const errorBody = err.error as Record<string, unknown> | null;
      if (errorBody?.['error'] && typeof errorBody['error'] === 'string') {
        errorMessage = errorBody['error'];
      } else if (err.message) {
        errorMessage = err.message;
      }
    } else if (err instanceof Error) {
      errorMessage = err.message;
    }

    this.metrics.recordQuery(Date.now() - startTime, false);
    this.logger.error('REST call failed', undefined, {
      zomeName: input.zomeName,
      fnName: input.fnName,
      error: errorMessage,
    });

    return { success: false, error: errorMessage };
  }

  /**
   * Resolve REST API URL for zome calls
   * Converts WebSocket config to HTTP endpoint
   */
  private resolveRestUrl(dnaHash: string, zomeName: string, fnName: string): string {
    // Use the admin URL base, but convert to HTTPS for REST
    const baseUrl = this.config.adminUrl
      .replace('wss://', 'https://')
      .replace('ws://', 'http://')
      .replace(/\/$/, ''); // Remove trailing slash

    // Add API key if configured
    const apiKeyParam = this.config.proxyApiKey
      ? `?apiKey=${encodeURIComponent(this.config.proxyApiKey)}`
      : '';

    // Endpoint: /api/v1/zome/{dna_hash}/{zome_name}/{fn_name}
    return `${baseUrl}/api/v1/zome/${encodeURIComponent(dnaHash)}/${encodeURIComponent(zomeName)}/${encodeURIComponent(fnName)}${apiKeyParam}`;
  }

  /**
   * Get installed app info
   */
  private async getInstalledApp(adminWs: AdminWebsocket): Promise<AppInfo | null> {
    try {
      const apps = await adminWs.listApps({});
      return apps.find(app => app.installed_app_id === this.config.hAppId) ?? null;
    } catch {
      return null;
    }
  }

  /**
   * Extract all cell IDs from app info, keyed by role name.
   *
   * For multi-DNA hApps like Elohim, this returns a map:
   * - 'lamad' → CellId for content/learning DNA
   * - 'infrastructure' → CellId for doorway/network DNA
   * - 'imagodei' → CellId for identity DNA
   *
   * Holochain cell_info structure (0.6.x):
   * { "role_name": [{ type: "provisioned", value: { cell_id: [...] } }] }
   */
  private extractAllCellIds(appInfo: AppInfo): Map<string, CellId> {
    const cellIds = new Map<string, CellId>();
    const cellInfoEntries = Object.entries(appInfo.cell_info);

    for (const [roleName, cells] of cellInfoEntries) {
      const cellArray = cells as { type: string; value: { cell_id: CellId } }[];
      for (const cell of cellArray) {
        if (cell.type === 'provisioned' && cell.value?.cell_id) {
          cellIds.set(roleName, cell.value.cell_id);
          this.logger.debug('Found cell for role', {
            roleName,
            dnaHash: this.uint8ArrayToBase64(cell.value.cell_id[0]).slice(0, 12) + '...',
          });
          break; // Only take first provisioned cell per role
        }
      }
    }

    return cellIds;
  }

  /**
   * Update connection state
   */
  private updateState(partial: Partial<HolochainConnection>): void {
    this.connectionSignal.update(current => ({
      ...current,
      ...partial,
    }));
  }

  /**
   * Store signing credentials in localStorage
   */
  private storeSigningCredentials(credentials: StoredSigningCredentials): void {
    try {
      // Convert Uint8Arrays to base64 for storage
      const serialized = {
        capSecret: this.uint8ArrayToBase64(credentials.capSecret),
        keyPair: {
          publicKey: this.uint8ArrayToBase64(credentials.keyPair.publicKey),
          privateKey: this.uint8ArrayToBase64(credentials.keyPair.privateKey),
        },
        signingKey: this.uint8ArrayToBase64(credentials.signingKey),
      };

      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: inside try/catch SSR fallback
      localStorage.setItem(SIGNING_CREDENTIALS_KEY, JSON.stringify(serialized));
    } catch (err) {
      this.logger.warn('Could not store signing credentials', {
        error: err instanceof Error ? err.message : String(err),
      });
    }
  }

  /**
   * Encode agent public key for display (truncated)
   */
  private encodeAgentPubKey(key: AgentPubKey): string {
    return this.uint8ArrayToBase64(key).substring(0, 12) + '...';
  }

  /**
   * Convert Uint8Array to base64
   */
  public uint8ArrayToBase64(arr: Uint8Array): string {
    return btoa(String.fromCodePoint(...Array.from(arr)));
  }

  // =========================================================================
  // Public Utility Methods for UI Display
  // =========================================================================

  /**
   * Get current configuration (for displaying URLs in UI)
   */
  public getConfig(): HolochainConfig {
    return this.config;
  }

  /**
   * Check if signing credentials exist in localStorage
   */
  public hasStoredCredentials(): boolean {
    try {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: inside try/catch SSR fallback
      const stored = localStorage.getItem(SIGNING_CREDENTIALS_KEY);
      return stored !== null;
    } catch {
      return false;
    }
  }

  /**
   * Get display-friendly connection info for UI rendering
   */
  public getDisplayInfo(): EdgeNodeDisplayInfo {
    const conn = this.connectionSignal();
    const config = this.config;

    let cellIdDisplay: { dnaHash: string; agentPubKey: string } | null = null;
    let dnaHash: string | null = null;

    // Use the primary cell (lamad role) for display info
    const primaryCellId = conn.cellIds.get('lamad');
    if (primaryCellId) {
      dnaHash = this.uint8ArrayToBase64(primaryCellId[0]);
      cellIdDisplay = {
        dnaHash,
        agentPubKey: this.uint8ArrayToBase64(primaryCellId[1]),
      };
    }

    // Extract network seed from appInfo if available
    // AppInfo structure may have network_seed in manifest_network_seed
    const networkSeed =
      (conn.appInfo as { manifest_network_seed?: string })?.manifest_network_seed ?? null;

    return {
      state: conn.state,
      mode: this.connectionMode,
      adminUrl: config.adminUrl,
      appUrl: config.appUrl,
      agentPubKey: conn.agentPubKey ? this.uint8ArrayToBase64(conn.agentPubKey) : null,
      cellId: cellIdDisplay,
      hAppId: config.hAppId,
      dnaHash,
      connectedAt: conn.connectedAt ?? null,
      hasStoredCredentials: this.hasStoredCredentials(),
      networkSeed,
      error: conn.error ?? null,
    };
  }
}
