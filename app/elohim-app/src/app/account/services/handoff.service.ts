/**
 * Handoff Service — a sign-in carried from a doorway in a link.
 *
 * A doorway sends a person to /account?session_token=xxx&doorway_url=yyy, where
 * the token is a code that works once and doorway_url says who issued it. This
 * service exchanges the code for a sign-in at that doorway and hands the result
 * to AuthService. The doorway's pages and the security page's "Manage from your
 * steward" make such links, to open a person's account on their own node.
 *
 * The code is exchanged only at the doorway serving this page or at one the app
 * already knows, and never while someone is signed in.
 */

import { HttpClient } from '@angular/common/http';
import { Injectable, inject, signal } from '@angular/core';

import { firstValueFrom } from 'rxjs';

import { AuthService, DoorwayRegistryService } from '@app/imagodei';

// Wire shapes (/auth/exchange-session, /auth/session-token) are the
// schema-contract-pinned generated contracts re-exported by @elohim/identity
// (auth-wire plan Task 4 — local hand-written duplicates retired).
import type { ExchangeSessionResponse, SessionTokenResponse } from '@elohim/identity';

/**
 * What became of the sign-in in a link: the person is signed in by it; someone
 * was signed in already and still is; the link names a doorway this app does not
 * know, so nobody was asked; or the doorway did not accept the code.
 */
export type HandoffOutcome = 'signed-in' | 'kept' | 'refused' | 'failed';

/** The outcomes that lead to the account, which says there what happened. */
export type HandoffNotice = Extract<HandoffOutcome, 'signed-in' | 'kept'>;

// ---------------------------------------------------------------------------
// Service
// ---------------------------------------------------------------------------

@Injectable({ providedIn: 'root' })
export class HandoffService {
  private readonly http = inject(HttpClient);
  private readonly auth = inject(AuthService);
  private readonly registry = inject(DoorwayRegistryService);

  private readonly untold = signal<HandoffNotice | null>(null);

  /** What a link did to the sign-in here, for the account to say. */
  readonly notice = this.untold.asReadonly();

  /** The person has left the page that told them. */
  forgetNotice(): void {
    this.untold.set(null);
  }

  /**
   * Take the sign-in a link carries, if there is reason to.
   *
   * @param code       The link's session_token.
   * @param doorwayUrl The link's doorway_url, or '' when it has none.
   */
  async consumeHandoffToken(code: string, doorwayUrl: string): Promise<HandoffOutcome> {
    if (this.keepSignIn()) return 'kept';

    const doorway = await this.knownIssuer(doorwayUrl);
    if (doorway === null) return 'refused';

    try {
      const resp = await firstValueFrom(
        this.http.get<ExchangeSessionResponse>(
          `${doorway}/auth/exchange-session?session_token=${encodeURIComponent(code)}`
        )
      );

      // Someone may have signed in, here or in another tab, in the meantime.
      if (this.keepSignIn()) return 'kept';

      // Provider type 'oauth' is the one for hosted doorway sessions.
      this.auth.setAuthFromResult(
        {
          success: true,
          token: resp.token,
          humanId: resp.humanId,
          agentPubKey: resp.agentPubKey,
          identifier: resp.identifier,
          expiresAt: resp.expiresAt,
        },
        'oauth'
      );
      this.untold.set('signed-in');
      return 'signed-in';
    } catch {
      return 'failed';
    }
  }

  private keepSignIn(): boolean {
    const signedIn = this.auth.stillSignedIn();
    if (signedIn) this.untold.set('kept');
    return signedIn;
  }

  /**
   * The origin to exchange the code at ('' is the one serving this page), or
   * null when the link names a doorway the app does not know.
   */
  private async knownIssuer(doorwayUrl: string): Promise<string | null> {
    // The app on a person's own device signs them in itself. Nothing there opens
    // such a link, and no doorway serves its pages.
    if ('__TAURI__' in globalThis) return null;
    if (!doorwayUrl) return '';

    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: optional chaining, and a render without a location knows only listed doorways
    const here = globalThis.location?.origin;
    if (URL.canParse(doorwayUrl) && new URL(doorwayUrl).origin === here) return here;
    return this.registry.trustedOrigin(doorwayUrl);
  }

  /**
   * Mint a single-use session-transfer code from the doorway's existing
   * GET /auth/session-token endpoint (Bearer-authenticated, 60s TTL, consumed
   * exactly once by the receiving portal's back-channel redeem).
   *
   * Used by the "Manage from your steward →" redirect: the code rides the
   * redirect URL instead of the JWT — the JWT must NEVER appear in a URL
   * (history/referrer/log leakage). Returns null on any failure; callers must
   * not fall back to placing the JWT on the URL.
   */
  async mintHandoffToken(): Promise<string | null> {
    const bearer = this.auth.token();
    if (!bearer) return null;
    try {
      const resp = await firstValueFrom(
        this.http.get<SessionTokenResponse>('/auth/session-token', {
          headers: { Authorization: `Bearer ${bearer}` },
        })
      );
      return resp.sessionToken || null;
    } catch {
      return null;
    }
  }
}
