/**
 * doorway-app SessionTokenStore adapter for `DoorwaySessionClient`.
 *
 * doorway-app has only ever persisted ONE auth artifact: the raw JWT under
 * the localStorage key `doorway_auth_token` (read directly by the functional
 * auth interceptor in core/http/auth.interceptor.ts on every HttpClient
 * request). This adapter maps the client's `StoredSession` onto that SAME
 * single key — raw token value, no JSON envelope — so existing sessions
 * survive the migration and the interceptor keeps working unchanged.
 *
 * No platform guard: doorway-app is browser-only (no @angular/ssr). A person can still tell
 * their browser to let no site store anything. Then every use of localStorage throws, and
 * nobody is signed in here.
 *
 * Shape note: session metadata (humanId, agentPubKey, identifier, expiresAt)
 * is NOT persisted — it never was in this app. `get()` therefore
 * reconstructs a minimal `StoredSession` with ''-sentinels and
 * `expiresAt: 0`. Consequence: `DoorwaySessionClient.restoreSession()`
 * (the expiry-checked local restore) is NOT usable with this adapter — a
 * 0 expiry would always read as expired and clear the token.
 * AuthStateService instead validates the session by probing
 * GET /auth/account, exactly as it always has.
 */

import { Injectable } from '@angular/core';

import type { SessionTokenStore, StoredSession } from '@elohim/identity';

/** The legacy localStorage key — shared contract with auth.interceptor.ts. */
export const AUTH_TOKEN_KEY = 'doorway_auth_token';

/**
 * Where the main app keeps its sign-in when it shares this address: the keys that
 * `BrowserSessionTokenStore.clear()` removes (elohim-app, imagodei/services).
 */
const MAIN_APP_SESSION_KEYS = [
  'elohim-auth-token',
  'elohim-auth-provider',
  'elohim-auth-expiry',
  'elohim-auth-identifier',
  'elohim-auth-human-id',
  'elohim-auth-agent-pub-key',
  'elohim-installed-app-id',
  'holochain-signing-credentials',
  'elohim-doorway-cache',
];

/** The stored sign-in, or null when there is none or this browser does not let the page look. */
export function readStoredToken(): string | null {
  try {
    return localStorage.getItem(AUTH_TOKEN_KEY);
  } catch {
    return null;
  }
}

function forget(key: string): void {
  try {
    localStorage.removeItem(key);
  } catch {
    /* Where nothing can be stored there is nothing to remove. */
  }
}

@Injectable({ providedIn: 'root' })
export class DoorwaySessionTokenStore implements SessionTokenStore {
  get(): StoredSession | null {
    const token = readStoredToken();
    if (!token) {
      return null;
    }
    return {
      token,
      // Never persisted by doorway-app — '' marks an absent value and
      // expiresAt 0 marks "unknown; validate via /auth/account probe".
      humanId: '',
      agentPubKey: '',
      identifier: '',
      expiresAt: 0,
    };
  }

  set(session: StoredSession): void {
    // Persist exactly what doorway-app has always persisted: the raw JWT.
    this.setToken(session.token);
  }

  clear(): void {
    forget(AUTH_TOKEN_KEY);
  }

  /**
   * Forget the sign-in at this whole address: this app's, the main app's, and the cookie the
   * shared top bar reads to say that someone is signed in. Only for a person who is leaving.
   */
  clearAddress(): void {
    this.clear();
    for (const key of MAIN_APP_SESSION_KEYS) forget(key);
    // The doorway sets it at sign-in for the pages here to read; it is not a sign-in itself.
    document.cookie = 'elohim_session=; Path=/; Max-Age=0; SameSite=Lax';
  }

  /**
   * Legacy write path for components that receive a bare JWT from their own
   * login/register POSTs (threshold-login / threshold-register via
   * `AuthStateService.storeToken`). Same key, same raw-token value.
   * False when this browser does not let the page keep it.
   */
  setToken(token: string): boolean {
    try {
      localStorage.setItem(AUTH_TOKEN_KEY, token);
      return true;
    } catch {
      return false;
    }
  }
}
