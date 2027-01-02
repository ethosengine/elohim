/**
 * Authentication Service for Hosted Human Login/Logout.
 *
 * This service manages authentication state and coordinates with auth providers
 * to handle login, logout, and token management.
 *
 * Design:
 * - Uses signals for reactive state management
 * - Supports multiple auth providers through the AuthProvider interface
 * - Persists auth state via BrowserSessionTokenStore (same localStorage keys
 *   as always; in-memory on the SSR server path)
 * - Delegates doorway session walking (token refresh, expiry-checked session
 *   restore) to @elohim/identity's DoorwaySessionClient — the consolidated,
 *   schema-contract-pinned auth wire surface
 * - Integrates with IdentityService for Holochain identity coordination
 * - Doorway-aware: Exposes selected doorway info for UI components
 *
 * Edge vs walking split (auth-wire plan 2026-06-10, Task 2):
 * - EDGE (stays here): the AuthProvider registry + provider selection,
 *   refresh and expiry TIMERS, the end of a sign-in, the AuthState signal,
 *   and auth base-URL derivation (the client receives a plain origin —
 *   no connection-strategy logic enters the client)
 * - WALKING (delegated): the /auth/refresh HTTP call and all token
 *   bookkeeping go through DoorwaySessionClient + the token store
 *
 * Doorway Integration:
 * - Users select a doorway (fediverse-style gateway) at registration
 * - Selected doorway is used for all auth operations
 * - Providers access doorway URL through DoorwayRegistryService
 *
 * Usage:
 * 1. Register providers on app initialization
 * 2. Call restoreSession() on app startup to recover existing auth
 * 3. Use login() / logout() for authentication flows
 *
 * A sign-in ends by itself: when its time is up and the doorway did not renew
 * it, or when a server refuses it and the doorway will not renew it either.
 * `isAuthenticated()` says what was last known; ask `stillSignedIn()` before
 * letting someone in or sending them away.
 */

import { isPlatformBrowser } from '@angular/common';
import { DestroyRef, Injectable, PLATFORM_ID, signal, computed, inject } from '@angular/core';

// @coverage: 93.5% (2026-02-24)

import {
  DoorwaySessionClient,
  DoorwaySessionError,
  InMemorySessionTokenStore,
} from '@elohim/identity';

import { workspaceDoorwayUrl } from '@workspace/runtime';

import { environment } from '../../../environments/environment';
import { resolveDoorwayUrl } from '../../elohim/utils/runtime-doorway';
import {
  type AuthState,
  type AuthProvider,
  type AuthProviderType,
  type AuthCredentials,
  type AuthResult,
  type AuthFailure,
  type AuthErrorCode,
  INITIAL_AUTH_STATE,
  parseExpiryDate,
} from '../models/auth.model';

import { BrowserSessionTokenStore } from './browser-session-token.store';
import { DoorwayRegistryService } from './doorway-registry.service';

// =============================================================================
// Service
// =============================================================================

/** Valid wire error codes — used to pass doorway envelope codes through. */
const AUTH_ERROR_CODES: ReadonlySet<string> = new Set([
  'INVALID_CREDENTIALS',
  'USER_EXISTS',
  'IDENTITY_EXISTS',
  'NOT_ENABLED',
  'VALIDATION_ERROR',
  'NETWORK_ERROR',
  'TOKEN_EXPIRED',
]);

/** A sign-in is renewed this long before it runs out, or halfway through a shorter one. */
const RENEW_BEFORE_MS = 5 * 60 * 1000;

/** How long to wait before asking a doorway that did not answer to renew again. */
const RENEW_RETRY_MS = 60 * 1000;

/** A doorway that has just renewed a sign-in is not asked about it again for this long. */
const VOUCHED_FOR_MS = 60 * 1000;

/** How long the doorway may take to answer about a session. */
const DOORWAY_TIMEOUT_MS = 10 * 1000;

/** Browsers fire a longer timer at once. */
const LONGEST_TIMER_MS = 2 ** 31 - 1;

/** The http(s) origin of a ws(s) address, or the address itself when it does not parse. */
function httpOrigin(address: string | undefined): string | undefined {
  const http = address?.replace(/^ws/, 'http');
  if (!http) return undefined;
  try {
    return new URL(http).origin;
  } catch {
    return http;
  }
}

@Injectable({ providedIn: 'root' })
export class AuthService {
  // ==========================================================================
  // Dependencies
  // ==========================================================================

  private readonly doorwayRegistry = inject(DoorwayRegistryService);

  /** SSR-guarded session persistence (same localStorage keys as always). */
  private readonly sessionStore = inject(BrowserSessionTokenStore);

  // ==========================================================================
  // State
  // ==========================================================================

  /** Core authentication state signal */
  private readonly authSignal = signal<AuthState>(INITIAL_AUTH_STATE);

  /** Registered authentication providers */
  private readonly providers = new Map<AuthProviderType, AuthProvider>();

  /** Renews the sign-in before it runs out */
  private refreshTimer: ReturnType<typeof setTimeout> | null = null;

  /** Ends the sign-in when it has run out */
  private endTimer: ReturnType<typeof setTimeout> | null = null;

  /** The renewal under way, shared by everyone who asks for one */
  private renewing: Promise<AuthResult> | null = null;

  /** When the doorway last renewed this sign-in */
  private renewedAt = 0;

  /** Doorway session client (wire walking); rebuilt when the baseUrl changes. */
  private sessionClient: DoorwaySessionClient | null = null;

  /** baseUrl the cached session client was built for. */
  private sessionClientBaseUrl: string | null = null;

  // ==========================================================================
  // Public Signals (read-only)
  // ==========================================================================

  /** Complete authentication state */
  readonly auth = this.authSignal.asReadonly();

  /** Whether user is authenticated */
  readonly isAuthenticated = computed(() => this.authSignal().isAuthenticated);

  /** Current JWT token */
  readonly token = computed(() => this.authSignal().token);

  /** Holochain human ID */
  readonly humanId = computed(() => this.authSignal().humanId);

  /** Holochain agent public key */
  readonly agentPubKey = computed(() => this.authSignal().agentPubKey);

  /** User identifier (email/username) */
  readonly identifier = computed(() => this.authSignal().identifier);

  /** Auth provider type */
  readonly provider = computed(() => this.authSignal().provider);

  /** Whether an auth operation is in progress */
  readonly isLoading = computed(() => this.authSignal().isLoading);

  /** Current error message */
  readonly error = computed(() => this.authSignal().error);

  /** Token expiration time */
  readonly expiresAt = computed(() => this.authSignal().expiresAt);

  // ==========================================================================
  // Doorway Signals (delegated to registry)
  // ==========================================================================

  /** Selected doorway for authentication */
  readonly selectedDoorway = this.doorwayRegistry.selected;

  /** Selected doorway URL */
  readonly doorwayUrl = this.doorwayRegistry.selectedUrl;

  /** Whether a doorway has been selected */
  readonly hasDoorway = this.doorwayRegistry.hasSelection;

  // ==========================================================================
  // Constructor
  // ==========================================================================

  constructor() {
    // Attempt to restore session on service init
    this.restoreSession();
    this.followOtherTabs();
  }

  // ==========================================================================
  // Provider Management
  // ==========================================================================

  /**
   * Register an authentication provider.
   *
   * @param provider - Provider instance to register
   */
  registerProvider(provider: AuthProvider): void {
    this.providers.set(provider.type, provider);
  }

  /**
   * Get a registered provider by type.
   *
   * @param type - Provider type
   * @returns Provider instance or undefined
   */
  getProvider(type: AuthProviderType): AuthProvider | undefined {
    return this.providers.get(type);
  }

  /**
   * Check if a provider is registered.
   *
   * @param type - Provider type
   * @returns True if provider is registered
   */
  hasProvider(type: AuthProviderType): boolean {
    return this.providers.has(type);
  }

  // ==========================================================================
  // Authentication Operations
  // ==========================================================================

  /**
   * Login with credentials.
   *
   * @param type - Provider type to use
   * @param credentials - Authentication credentials
   * @returns Authentication result
   */
  async login(type: AuthProviderType, credentials: AuthCredentials): Promise<AuthResult> {
    const provider = this.providers.get(type);

    if (!provider) {
      const result: AuthResult = {
        success: false,
        error: `Authentication provider '${type}' not registered`,
        code: 'NOT_ENABLED',
      };
      return result;
    }

    this.updateState({ isLoading: true, error: null });

    try {
      const result = await provider.login(credentials);

      if (result.success) {
        this.handleAuthSuccess(result, type);
      } else {
        this.updateState({
          isLoading: false,
          error: result.error,
        });
      }

      return result;
    } catch (err) {
      const error = err instanceof Error ? err.message : 'Login failed';
      this.updateState({ isLoading: false, error });
      return { success: false, error, code: 'NETWORK_ERROR' };
    }
  }

  // There is no `register` here. Registration is the doorway portal's, reached
  // through OAuthAuthProvider.initiateRegistration (prompt=create); this
  // service only ever receives the session that comes back.

  /**
   * Sign out. This device forgets the sign-in at once, before anything is asked
   * of the doorway: whoever closes the page now must not stay signed in. That
   * includes the doorway's own pages, when they are at this address.
   */
  async logout(): Promise<void> {
    const { provider, token } = this.authSignal();

    this.clearTimers();
    if (token) this.tellDoorwayOfSignOut(token);
    this.sessionStore.clear();
    this.sessionStore.clearDoorwayPages();
    this.updateState(INITIAL_AUTH_STATE);

    // Call provider logout if available
    if (provider) {
      const providerInstance = this.providers.get(provider);
      if (providerInstance) {
        try {
          await providerInstance.logout();
        } catch {
          // Provider logout failed silently
        }
      }
    }
  }

  /**
   * Have the doorway clear its public browser projection of this sign-in.
   * Nobody waits for the answer, and it may arrive after the next person has
   * signed in, so this client holds the ended sign-in in a store of its own.
   */
  private tellDoorwayOfSignOut(token: string): void {
    const tokenStore = new InMemorySessionTokenStore();
    tokenStore.set({ token, humanId: '', agentPubKey: '', identifier: '', expiresAt: 0 });
    const client = new DoorwaySessionClient({
      baseUrl: this.deriveAuthBaseUrl(),
      // The page may be closed or left at once; the request still goes out.
      fetchImpl: async (input, init) => this.askDoorway(input, { ...init, keepalive: true }),
      tokenStore,
    });
    client.logout().catch(() => {
      // The person is signed out here whether or not the doorway answered.
    });
  }

  /**
   * Ask the doorway to renew the current sign-in (`POST /auth/refresh`, walked
   * by DoorwaySessionClient). It needs no registered provider: whoever signed
   * the person in, the doorway renews the token it issued. Calls made while one
   * is under way share its answer.
   *
   * A refusal does not end the sign-in, which lasts until its own time is up.
   */
  async refreshToken(): Promise<AuthResult> {
    this.renewing ??= this.renew().finally(() => {
      this.renewing = null;
    });
    return this.renewing;
  }

  private async renew(): Promise<AuthResult> {
    const currentToken = this.token();
    const providerType = this.provider();

    if (!currentToken || !providerType) {
      return {
        success: false,
        error: 'No active session to refresh',
        code: 'TOKEN_EXPIRED',
      };
    }

    try {
      const response = await this.getSessionClient(this.deriveAuthBaseUrl()).refresh();

      if (this.token() !== currentToken) {
        // They signed out, or someone else signed in, while the doorway was
        // answering. The client has stored the answer; put back what is true.
        this.storeCurrentSignIn();
        return { success: false, error: 'This sign-in has ended', code: 'TOKEN_EXPIRED' };
      }

      const result = {
        success: true as const,
        token: response.token,
        humanId: response.humanId,
        agentPubKey: response.agentPubKey,
        expiresAt: response.expiresAt,
        identifier: response.identifier,
        installedAppId: response.installedAppId,
      };

      this.renewedAt = Date.now();
      this.handleAuthSuccess(result, providerType);
      return result;
    } catch (err) {
      return this.refreshFailure(err);
    }
  }

  // ==========================================================================
  // The end of a sign-in
  // ==========================================================================

  /**
   * Whether somebody is signed in at this moment. A sign-in whose time is up is
   * ended here, because timers do not run while a device sleeps. Not for use in
   * a computed or a template: read `isAuthenticated()` there.
   */
  stillSignedIn(): boolean {
    const { isAuthenticated, expiresAt } = this.authSignal();
    if (isAuthenticated && expiresAt && expiresAt.getTime() <= Date.now()) {
      this.endSignIn();
    }
    return this.isAuthenticated();
  }

  /** The token of whoever is signed in at this moment, or null. */
  signInNow(): string | null {
    return this.stillSignedIn() ? this.token() : null;
  }

  /**
   * A server answered 401 to a request made with `token`. One server's word is
   * not enough: another doorway may simply not know this sign-in. So the
   * doorway is asked to renew it, and when it refuses, the sign-in is over. A
   * doorway that did not answer has refused nothing. Resolves once that is
   * settled, and never rejects.
   */
  async signInRefused(token: string): Promise<void> {
    if (token !== this.token() || !this.stillSignedIn()) return;
    if (Date.now() - this.renewedAt < VOUCHED_FOR_MS) return;

    const renewed = await this.refreshToken();
    if (renewed.success || renewed.code === 'NETWORK_ERROR') return;
    if (token === this.token()) this.endSignIn();
  }

  /**
   * End the sign-in on this device, unless another tab has stored a newer one:
   * then this tab takes that up.
   */
  private endSignIn(): void {
    this.clearTimers();
    const stored = this.sessionStore.get();
    if (stored && stored.token !== this.token() && this.restoreSession()) return;
    this.sessionStore.clear();
    this.updateState(INITIAL_AUTH_STATE);
  }

  /**
   * Another tab may sign out, or sign someone else in. This tab follows, so that
   * what it shows and what it sends are always the same person's.
   */
  private followOtherTabs(): void {
    if (!isPlatformBrowser(inject(PLATFORM_ID))) return;
    const follow = (): void => this.takeUpStoredSignIn();
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: guarded by isPlatformBrowser
    globalThis.addEventListener('storage', follow);
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: guarded by isPlatformBrowser
    inject(DestroyRef).onDestroy(() => globalThis.removeEventListener('storage', follow));
  }

  private takeUpStoredSignIn(): void {
    const { token, humanId, expiresAt } = this.authSignal();
    // A person's own node signs them in without a token, and stores nothing.
    if (this.isAuthenticated() && !token) return;

    const stored = this.sessionStore.get();
    if (!stored) {
      if (!token) return;
      this.clearTimers();
      this.updateState(INITIAL_AUTH_STATE);
      return;
    }

    const heldUntil = expiresAt ? Math.floor(expiresAt.getTime() / 1000) : 0;
    const sameSignIn =
      stored.token === token &&
      (stored.humanId || null) === humanId &&
      stored.expiresAt === heldUntil;
    // The other tab writes one entry at a time and an event follows each, so a
    // sign-in that is not whole yet is left for the next event. Restoring it
    // now would find it run out, and clear it for both tabs.
    const isWhole = stored.expiresAt * 1000 > Date.now() && this.sessionStore.getProviderType();
    if (!sameSignIn && isWhole) this.restoreSession();
  }

  /** Make the stored sign-in agree with the one this service holds. */
  private storeCurrentSignIn(): void {
    const { isAuthenticated, token, provider, expiresAt, ...person } = this.authSignal();
    if (!isAuthenticated || !token || !provider) {
      this.sessionStore.clear();
      return;
    }
    this.sessionStore.set({
      token,
      humanId: person.humanId ?? '',
      agentPubKey: person.agentPubKey ?? '',
      identifier: person.identifier ?? '',
      expiresAt: expiresAt ? Math.floor(expiresAt.getTime() / 1000) : 0,
    });
    this.sessionStore.setProviderType(provider);
  }

  // ==========================================================================
  // Session Management
  // ==========================================================================

  /**
   * Restore session from the persisted token store.
   *
   * Delegates the expiry-checked read to DoorwaySessionClient.restoreSession()
   * (purely local — clears the stored session when expired); the provider
   * type and the AuthState hydration stay at the service edge.
   *
   * @returns True if session was restored
   */
  restoreSession(): boolean {
    try {
      const provider = this.sessionStore.getProviderType();
      const client = this.getSessionClient(this.deriveAuthBaseUrl());
      const stored = client.restoreSession();

      if (!stored || !provider) {
        return false;
      }

      const expiresAt = new Date(stored.expiresAt * 1000);

      this.updateState({
        isAuthenticated: true,
        token: stored.token,
        provider,
        expiresAt,
        // '' is the token store's absent-value sentinel — map back to null
        identifier: stored.identifier || null,
        humanId: stored.humanId || null,
        agentPubKey: stored.agentPubKey || null,
        isLoading: false,
        error: null,
      });

      // Schedule token refresh
      this.scheduleRefresh(expiresAt);

      return true;
    } catch {
      // Session restore failure is non-critical - user can login again
      return false;
    }
  }

  /**
   * Whether the current sign-in names this address as the doorway that issued it.
   * Only that doorway may be handed the sign-in. Choosing another doorway does
   * not change who issued it, so the choice is not asked here.
   */
  wasIssuedBy(doorwayUrl: string): boolean {
    try {
      const payload = this.token()?.split('.')[1] ?? '';
      const claims = JSON.parse(atob(payload.replaceAll('-', '+').replaceAll('_', '/'))) as {
        doorway_url?: string;
      };
      return new URL(claims.doorway_url ?? '').origin === new URL(doorwayUrl).origin;
    } catch {
      return false;
    }
  }

  /**
   * Check if there's a stored session (without restoring).
   *
   * @returns True if session data exists
   */
  hasStoredSession(): boolean {
    return this.sessionStore.get() !== null;
  }

  // ==========================================================================
  // Private Helpers
  // ==========================================================================

  /**
   * Handle successful authentication.
   */
  private handleAuthSuccess(
    result: AuthResult & { success: true },
    provider: AuthProviderType
  ): void {
    const expiresAt = parseExpiryDate(result.expiresAt);

    // Update state
    this.updateState({
      isAuthenticated: true,
      token: result.token,
      humanId: result.humanId,
      agentPubKey: result.agentPubKey,
      expiresAt,
      provider,
      identifier: result.identifier,
      isLoading: false,
      error: null,
    });

    // Persist via the session token store (same localStorage keys as before;
    // also seeds the bearer source DoorwaySessionClient refreshes from)
    this.sessionStore.set({
      token: result.token,
      humanId: result.humanId,
      agentPubKey: result.agentPubKey,
      identifier: result.identifier,
      expiresAt: expiresAt ? Math.floor(expiresAt.getTime() / 1000) : 0,
      installedAppId: result.installedAppId,
    });
    this.sessionStore.setProviderType(provider);

    // Schedule token refresh
    this.scheduleRefresh(expiresAt);
  }

  /**
   * Map a thrown refresh error onto the AuthResult failure contract,
   * preserving pre-migration semantics: doorway envelope code/message when
   * present, provider-equivalent status mapping otherwise, NETWORK_ERROR
   * for network-level failures.
   */
  private refreshFailure(err: unknown): AuthFailure {
    if (err instanceof DoorwaySessionError) {
      return {
        success: false,
        error: err.message,
        code: this.mapRefreshErrorCode(err),
      };
    }

    const error = err instanceof Error ? err.message : 'Token refresh failed';
    return { success: false, error, code: 'NETWORK_ERROR' };
  }

  /** Status→code mapping mirroring the password provider's getHttpErrorCode. */
  private mapRefreshErrorCode(err: DoorwaySessionError): AuthErrorCode {
    if (err.code && AUTH_ERROR_CODES.has(err.code)) {
      return err.code as AuthErrorCode;
    }
    switch (err.status) {
      case 401:
        return 'INVALID_CREDENTIALS';
      case 409:
        return 'USER_EXISTS';
      case 501:
        return 'NOT_ENABLED';
      default:
        return 'NETWORK_ERROR';
    }
  }

  /**
   * Doorway base URL for session walking. The service owns this derivation —
   * the client receives a plain origin (no strategy logic in the client).
   * Priority: PROVEN doorway selection > this workspace's doorway > environment
   * authUrl > the serving doorway > adminUrl. Bearer tokens ride this URL, so a
   * selection only overrides the default with proof.
   */
  private deriveAuthBaseUrl(): string {
    // A doorway selection overrides the environment ONLY when it carries proof:
    // `selectedUrl()` is null until DoorwayRegistryService has verified it.
    const doorwayUrl = this.doorwayRegistry.selectedUrl();
    if (doorwayUrl) {
      return doorwayUrl;
    }

    // A development workspace serves the doorway at a sibling origin, resolved
    // by the vendor fence (`app/workspace-runtime/`). Returns null off-workspace.
    const workspaceDoorway = workspaceDoorwayUrl();
    if (workspaceDoorway) {
      return workspaceDoorway;
    }

    // Explicit authUrl (local dev or production)
    if (environment.holochain?.authUrl) {
      return environment.holochain.authUrl;
    }

    // Otherwise the doorway serving this page, as for every other request. A
    // build names one doorway and is served by several: asking the named one
    // about a sign-in another issued would send the bearer to a stranger, and
    // be refused. A native shell serves no doorway, so there it is the named one.
    return resolveDoorwayUrl(httpOrigin(environment.holochain?.adminUrl));
  }

  /**
   * Lazily build (and cache per baseUrl) the composed DoorwaySessionClient.
   * The token store is the shared persistence seam: the service writes
   * sessions there on auth success, the client reads the bearer from it.
   */
  private getSessionClient(baseUrl: string): DoorwaySessionClient {
    if (!this.sessionClient || this.sessionClientBaseUrl !== baseUrl) {
      this.sessionClient = new DoorwaySessionClient({
        baseUrl,
        // Late-bound platform fetch (browser and SSR Node both provide it)
        fetchImpl: async (input, init) => this.askDoorway(input, init),
        tokenStore: this.sessionStore,
      });
      this.sessionClientBaseUrl = baseUrl;
    }
    return this.sessionClient;
  }

  private async askDoorway(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
    return globalThis.fetch(input, { ...init, signal: AbortSignal.timeout(DOORWAY_TIMEOUT_MS) });
  }

  /**
   * Renew the sign-in before `expiresAt`, and end it then if that did not work.
   */
  private scheduleRefresh(expiresAt: Date | null): void {
    this.clearTimers();

    if (!expiresAt) return;

    const left = Math.max(0, expiresAt.getTime() - Date.now());
    this.endTimer = setTimeout(() => this.stillSignedIn(), Math.min(left, LONGEST_TIMER_MS));
    this.renewIn(left - Math.min(RENEW_BEFORE_MS, left / 2));
  }

  private renewIn(delay: number): void {
    this.refreshTimer = setTimeout(
      () => {
        void this.refreshToken().then(result => {
          const unanswered = !result.success && result.code === 'NETWORK_ERROR';
          if (unanswered && this.isAuthenticated()) this.renewIn(RENEW_RETRY_MS);
        });
      },
      Math.min(delay, LONGEST_TIMER_MS)
    );
  }

  private clearTimers(): void {
    if (this.refreshTimer) clearTimeout(this.refreshTimer);
    if (this.endTimer) clearTimeout(this.endTimer);
    this.refreshTimer = null;
    this.endTimer = null;
  }

  /**
   * Update authentication state (partial update).
   */
  private updateState(partial: Partial<AuthState>): void {
    this.authSignal.update(current => ({
      ...current,
      ...partial,
    }));
  }

  /**
   * Clear any error state.
   */
  clearError(): void {
    this.updateState({ error: null });
  }

  /**
   * Set authentication state from an external auth result.
   * Used by OAuth callback to complete the login flow.
   *
   * @param result - Successful auth result from OAuth provider
   * @param providerType - The provider type that was used (default: oauth)
   */
  setAuthFromResult(result: AuthResult, providerType: AuthProviderType = 'oauth'): void {
    if (!result.success) {
      this.updateState({
        isLoading: false,
        error: result.error,
      });
      return;
    }

    this.handleAuthSuccess(result, providerType);
  }

  /**
   * Set authentication state from a Tauri local session.
   * Used by TauriAuthService after OAuth handoff or session restoration.
   *
   * @param session - Local session from elohim-storage
   */
  setTauriSession(session: {
    humanId: string;
    agentPubKey: string;
    doorwayUrl: string;
    identifier: string;
    displayName?: string;
  }): void {
    this.updateState({
      isAuthenticated: true,
      humanId: session.humanId,
      agentPubKey: session.agentPubKey,
      identifier: session.identifier,
      // Tauri sessions don't use JWT tokens - local session is the auth
      token: null,
      expiresAt: null,
      provider: 'tauri' as AuthProviderType,
      isLoading: false,
      error: null,
    });
  }
}
