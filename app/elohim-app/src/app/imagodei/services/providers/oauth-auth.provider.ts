/**
 * OAuth Authentication Provider.
 *
 * Implements OAuth 2.0 Authorization Code flow for doorway authentication.
 * Used when users click a doorway in the picker to sign in.
 *
 * Flow:
 * 1. User clicks doorway in DoorwayPickerComponent
 * 2. initiateLogin() (or initiateRegistration(), which adds prompt=create)
 *    redirects the browser to the doorway's /auth/authorize
 * 3. User authenticates — or creates an account — on the doorway's own
 *    /threshold/login or /threshold/register page
 * 4. Doorway redirects back with authorization code
 * 5. handleCallback() exchanges code for JWT token
 *
 * This enables the thin-federated architecture where elohim-app
 * works with ANY doorway (like choosing a Mastodon instance).
 */

import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject, signal } from '@angular/core';

// @coverage: 62.9% (2026-02-24)

import { firstValueFrom } from 'rxjs';

import {
  type AuthProvider,
  type AuthCredentials,
  type AuthResult,
  type AuthFailure,
} from '../../models/auth.model';
import { DoorwayRegistryService } from '../doorway-registry.service';
import { safeReturnUrl } from '../return-address';

// =============================================================================
// OAuth Types
// =============================================================================

/** OAuth state stored in sessionStorage for CSRF protection */
interface OAuthState {
  state: string;
  doorwayUrl: string;
  redirectUri: string;
  codeVerifier?: string; // For PKCE (future)
  timestamp: number;
}

/** Response from POST /auth/token (snake_case per OAuth 2.0 + doorway extensions) */
interface OAuthTokenResponse {
  access_token: string;
  token_type: string;
  expires_in: number;
  refresh_token?: string;
  human_id: string;
  agent_pub_key: string;
  identifier: string;
  doorway_id?: string;
  doorway_url?: string;
  /**
   * Steward portal-handoff hint (camelCase by design — additive doorway
   * metadata outside the RFC 6749 envelope). Present only when the human is a
   * graduated steward with a reachable portal host. Display logic reads the
   * canonical AccountView.portalHosts instead; this field documents the wire.
   */
  portalHostUrl?: string;
}

/** Error response from OAuth endpoints */
interface OAuthErrorResponse {
  error: string;
  errorDescription?: string;
  state?: string;
}

// Storage key for OAuth state
const OAUTH_STATE_KEY = 'elohim-oauth-state';

/** How long a person may take at the doorway before they have to start again. */
const OAUTH_FLOW_TTL_MS = 10 * 60 * 1000;

// Storage key for return URL (separate from CSRF state)
const OAUTH_RETURN_URL_KEY = 'elohim-oauth-return-url';

// =============================================================================
// Provider Implementation
// =============================================================================

@Injectable({ providedIn: 'root' })
export class OAuthAuthProvider implements AuthProvider {
  readonly type = 'oauth' as const;

  private readonly http = inject(HttpClient);
  private readonly doorwayRegistry = inject(DoorwayRegistryService);

  /** Whether an OAuth flow is in progress */
  readonly isFlowInProgress = signal(false);

  /**
   * OAuth login is different - it redirects to the doorway.
   * This method handles the callback with the authorization code.
   */
  async login(credentials: AuthCredentials): Promise<AuthResult> {
    if (credentials.type !== 'oauth') {
      return {
        success: false,
        error: 'Invalid credentials type for OAuth provider',
        code: 'VALIDATION_ERROR',
      };
    }

    const oauthCreds = credentials;

    // The 'token' field contains the authorization code for OAuth
    // This is called from the callback handler
    return await this.exchangeCodeForToken(oauthCreds.provider, oauthCreds.token);
  }

  /**
   * Initiate OAuth login by redirecting to the doorway's authorize endpoint.
   *
   * @param doorwayUrl - URL of the doorway to authenticate with
   * @param returnUrl - URL to redirect back to after auth (default: current page)
   * @param loginHint - identifier the human already gave, so they need not retype it
   */
  initiateLogin(doorwayUrl: string, returnUrl?: string, loginHint?: string): void {
    this.beginAuthorizeFlow(doorwayUrl, returnUrl, loginHint);
  }

  /**
   * Initiate account CREATION at the doorway's own portal.
   *
   * Identical to {@link initiateLogin} except for `prompt=create`, which the
   * doorway's authorize endpoint reads to send an unauthenticated human to
   * `/threshold/register` instead of `/threshold/login`, request intact. The app
   * never posts a registration itself — registration happens at the portal, and
   * the human returns here through the same OAuth callback, signed in.
   *
   * @param doorwayUrl - URL of the doorway to register with
   * @param returnUrl - URL to redirect back to after auth (default: current page)
   * @param loginHint - identifier the human already gave, so they need not retype it
   */
  initiateRegistration(doorwayUrl: string, returnUrl?: string, loginHint?: string): void {
    this.beginAuthorizeFlow(doorwayUrl, returnUrl, loginHint, 'create');
  }

  /**
   * Mint CSRF state, remember it, and leave for the doorway's authorize endpoint.
   */
  private beginAuthorizeFlow(
    doorwayUrl: string,
    returnUrl?: string,
    loginHint?: string,
    prompt?: 'create'
  ): void {
    const state = this.generateState();
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    const redirectUri = returnUrl ?? `${globalThis.location.origin}/auth/callback`;

    // Store state for verification on callback
    const oauthState: OAuthState = {
      state,
      doorwayUrl,
      redirectUri,
      timestamp: Date.now(),
    };
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    sessionStorage.setItem(OAUTH_STATE_KEY, JSON.stringify(oauthState));

    // Build authorization URL (snake_case per OAuth 2.0 RFC 6749)
    const params = new URLSearchParams({
      client_id: 'elohim-app',
      redirect_uri: redirectUri,
      response_type: 'code',
      state,
    });

    if (loginHint) {
      params.set('login_hint', loginHint);
    }

    if (prompt) {
      params.set('prompt', prompt);
    }

    const authorizeUrl = `${doorwayUrl}/auth/authorize?${params.toString()}`;

    this.isFlowInProgress.set(true);

    // Redirect browser to doorway's authorize endpoint
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    globalThis.location.href = authorizeUrl;
  }

  /**
   * Handle the OAuth callback with authorization code.
   * Called from the auth callback component.
   *
   * @param code - Authorization code from doorway
   * @param state - State parameter for CSRF verification
   * @returns Authentication result
   */
  async handleCallback(code: string, state: string): Promise<AuthResult> {
    // Retrieve and verify stored state
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    const storedStateJson = sessionStorage.getItem(OAUTH_STATE_KEY);
    if (!storedStateJson) {
      return {
        success: false,
        error: 'OAuth session not found. Please try again.',
        code: 'VALIDATION_ERROR',
      };
    }

    let storedState: OAuthState;
    try {
      storedState = JSON.parse(storedStateJson);
    } catch {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
      sessionStorage.removeItem(OAUTH_STATE_KEY);
      return {
        success: false,
        error: 'Invalid OAuth session. Please try again.',
        code: 'VALIDATION_ERROR',
      };
    }

    // Verify state matches (CSRF protection)
    if (storedState.state !== state) {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
      sessionStorage.removeItem(OAUTH_STATE_KEY);
      return {
        success: false,
        error: 'OAuth state mismatch. Possible CSRF attack.',
        code: 'VALIDATION_ERROR',
      };
    }

    // Check if state is expired (10 minutes)
    const stateAge = Date.now() - storedState.timestamp;
    if (stateAge > OAUTH_FLOW_TTL_MS) {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
      sessionStorage.removeItem(OAUTH_STATE_KEY);
      return {
        success: false,
        error: 'OAuth session expired. Please try again.',
        code: 'TOKEN_EXPIRED',
      };
    }

    // Exchange code for token
    const result = await this.exchangeCodeForToken(
      storedState.doorwayUrl,
      code,
      storedState.redirectUri
    );

    // Adopt the doorway that just authenticated this human.
    //
    // Until now the ONLY thing that selected a doorway was the resolver step on
    // `/identity/login` (LoginComponent.onResolved → selectProbedDoorwayUrl), so
    // any entry that skips it — a portal-initiated sign-in, a deep link onto
    // `/auth/callback`, an app the doorway serves from its own origin — left the
    // app authenticated with `doorwayRegistry.selectedUrl()` still null. Every
    // doorway-scoped read then silently no-ops: `HostingAccountService.loadAccount()`
    // returns early ("no doorway selected") so `GET /auth/account` is never sent,
    // `AgencyService.hostedOrHostedSteward()` never sees `isSteward`, and a
    // graduated steward's badge is stuck reading "Hosted Visitor".
    //
    // Selection still costs a proof: `selectProbedDoorwayUrl` asks the host to
    // answer for itself at `/.well-known/elohim-auth` before adopting it, and a
    // host that does not answer is simply not selected. The URL here is the one
    // the app itself wrote before leaving (sessionStorage CSRF state) and just
    // redeemed a code against — not anything the redirect handed us.
    if (result.success) {
      await this.doorwayRegistry.selectProbedDoorwayUrl(storedState.doorwayUrl);
    }

    // Clear stored state on success or permanent failure
    if (result.success || result.code !== 'NETWORK_ERROR') {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
      sessionStorage.removeItem(OAUTH_STATE_KEY);
    }

    this.isFlowInProgress.set(false);

    return result;
  }

  /**
   * Exchange authorization code for access token.
   */
  private async exchangeCodeForToken(
    doorwayUrl: string,
    code: string,
    redirectUri?: string
  ): Promise<AuthResult> {
    const tokenUrl = `${doorwayUrl}/auth/token`;

    const body = {
      grant_type: 'authorization_code',
      code,
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
      redirect_uri: redirectUri ?? `${globalThis.location.origin}/auth/callback`,
      client_id: 'elohim-app',
    };

    try {
      const response = await firstValueFrom(
        this.http.post<OAuthTokenResponse>(tokenUrl, body, {
          headers: { 'Content-Type': 'application/json' },
        })
      );

      // Calculate expiry time
      const expiresAt = new Date(Date.now() + response.expires_in * 1000);

      return {
        success: true,
        token: response.access_token,
        humanId: response.human_id,
        agentPubKey: response.agent_pub_key,
        expiresAt: expiresAt.toISOString(),
        identifier: response.identifier,
      };
    } catch (err) {
      return this.handleError(err);
    }
  }

  /**
   * Remember where the person was going before they leave for the doorway.
   *
   * Uses a dedicated sessionStorage key separate from the CSRF state. An
   * address that is unsafe, or just the front page, clears an older one, so a
   * second sign-in never lands where the first was going.
   */
  storeReturnUrl(url: string): void {
    const address = safeReturnUrl(url);
    if (address && address !== '/') {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
      sessionStorage.setItem(OAUTH_RETURN_URL_KEY, address);
    } else {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
      sessionStorage.removeItem(OAUTH_RETURN_URL_KEY);
    }
  }

  /**
   * The remembered address, left in place for another try. Checked again on the
   * way out: storage is writable by anything running on this origin.
   */
  peekReturnUrl(): string | null {
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    return safeReturnUrl(sessionStorage.getItem(OAUTH_RETURN_URL_KEY));
  }

  /**
   * Consume the stored return URL (reads and removes in one call).
   * Returns null if no return URL was stored.
   */
  consumeReturnUrl(): string | null {
    const url = this.peekReturnUrl();
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    sessionStorage.removeItem(OAUTH_RETURN_URL_KEY);
    return url;
  }

  /**
   * Whether this person left for a doorway and came back without finishing.
   *
   * The state written on the way out is removed when a sign-in completes, so
   * finding it still here means they turned back. Sending them straight out
   * again would trap them. An attempt too old to finish no longer counts.
   */
  hasUnfinishedFlow(): boolean {
    try {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: throws without a browser, answered by the catch
      const stored = sessionStorage.getItem(OAUTH_STATE_KEY);
      if (!stored) return false;
      const { timestamp } = JSON.parse(stored) as OAuthState;
      return Date.now() - timestamp <= OAUTH_FLOW_TTL_MS;
    } catch {
      return false;
    }
  }

  /**
   * Logout - clear any OAuth state.
   */
  // eslint-disable-next-line @typescript-eslint/require-await -- Interface requires Promise<void> but no async work needed
  async logout(): Promise<void> {
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    sessionStorage.removeItem(OAUTH_STATE_KEY);
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    sessionStorage.removeItem(OAUTH_RETURN_URL_KEY);
    this.isFlowInProgress.set(false);
  }

  /**
   * Refresh token using refreshToken (if available).
   */
  async refreshToken(token: string): Promise<AuthResult> {
    // OAuth typically uses refreshToken grant
    // For now, we redirect back to the doorway for re-authentication
    const doorwayUrl = this.doorwayRegistry.selectedUrl();
    if (!doorwayUrl) {
      return {
        success: false,
        error: 'No doorway selected for token refresh',
        code: 'NETWORK_ERROR',
      };
    }

    // Try to refresh using the doorway's refresh endpoint
    const url = `${doorwayUrl}/auth/refresh`;

    try {
      const response = await firstValueFrom(
        this.http.post<OAuthTokenResponse>(
          url,
          {},
          {
            headers: {
              'Content-Type': 'application/json',
              Authorization: `Bearer ${token}`,
            },
          }
        )
      );

      const expiresAt = new Date(Date.now() + response.expires_in * 1000);

      return {
        success: true,
        token: response.access_token,
        humanId: response.human_id,
        agentPubKey: response.agent_pub_key,
        expiresAt: expiresAt.toISOString(),
        identifier: response.identifier,
      };
    } catch (err) {
      return this.handleError(err);
    }
  }

  /**
   * Check if there's a pending OAuth callback.
   * Call this on app init to detect OAuth redirects.
   */
  hasPendingCallback(): boolean {
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    const url = new URL(globalThis.location.href);
    const code = url.searchParams.get('code');
    const state = url.searchParams.get('state');

    if (!code || !state) return false;

    // Also check we have stored state
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    const storedState = sessionStorage.getItem(OAUTH_STATE_KEY);
    return storedState !== null;
  }

  /**
   * Get callback parameters from current URL.
   */
  getCallbackParams(): { code: string; state: string } | null {
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    const url = new URL(globalThis.location.href);
    const code = url.searchParams.get('code');
    const state = url.searchParams.get('state');
    const error = url.searchParams.get('error');

    if (error) {
      return null;
    }

    if (!code || !state) return null;

    return { code, state };
  }

  /**
   * Clear callback parameters from URL without navigation.
   */
  clearCallbackParams(): void {
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only oauth surface, never SSR-rendered
    const url = new URL(globalThis.location.href);
    url.searchParams.delete('code');
    url.searchParams.delete('state');
    url.searchParams.delete('error');
    url.searchParams.delete('error_description');

    // Replace current URL without navigation
    globalThis.history.replaceState({}, '', url.toString());
  }

  /**
   * Generate a random state string for CSRF protection.
   */
  private generateState(): string {
    const array = new Uint8Array(32);
    crypto.getRandomValues(array);
    return Array.from(array, b => b.toString(16).padStart(2, '0')).join('');
  }

  /**
   * Handle HTTP errors and convert to AuthResult.
   */
  private handleError(err: unknown): AuthResult {
    if (err instanceof HttpErrorResponse) {
      const body = err.error as OAuthErrorResponse | undefined;

      // OAuth-specific error handling
      const error = body?.errorDescription ?? body?.error ?? this.getHttpErrorMessage(err.status);
      const code = this.getErrorCode(body?.error ?? '', err.status);

      return {
        success: false,
        error,
        code,
      };
    }

    return {
      success: false,
      error: err instanceof Error ? err.message : 'OAuth authentication failed',
      code: 'NETWORK_ERROR',
    };
  }

  /**
   * Get user-friendly error message for HTTP status.
   */
  private getHttpErrorMessage(status: number): string {
    switch (status) {
      case 400:
        return 'Invalid OAuth request';
      case 401:
        return 'Authorization code expired or invalid';
      case 403:
        return 'Access denied by doorway';
      case 404:
        return 'OAuth endpoint not found';
      default:
        return `OAuth request failed (${status})`;
    }
  }

  /**
   * Map OAuth error to auth error code.
   */
  private getErrorCode(oauthError: string, status: number): AuthFailure['code'] {
    switch (oauthError) {
      case 'invalid_grant':
      case 'invalid_code':
        return 'INVALID_CREDENTIALS';
      case 'expired_token':
      case 'invalid_token':
        return 'TOKEN_EXPIRED';
      case 'access_denied':
        return 'INVALID_CREDENTIALS';
      default:
        return status === 401 ? 'INVALID_CREDENTIALS' : 'NETWORK_ERROR';
    }
  }
}
