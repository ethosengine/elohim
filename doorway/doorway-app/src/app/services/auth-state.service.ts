import { DestroyRef, Injectable, inject, signal, computed } from '@angular/core';
import { HttpErrorResponse } from '@angular/common/http';
import { Router } from '@angular/router';
import { firstValueFrom, tap } from 'rxjs';

import { DoorwaySessionClient, DoorwaySessionError } from '@elohim/identity';

import {
  NotificationService,
  type NoticeOptions,
} from '../core/notifications/notification.service';
import { settle } from '../core/read/read';
import { DoorwayAdminService } from './doorway-admin.service';
import { AUTH_TOKEN_KEY, DoorwaySessionTokenStore } from './doorway-session-token.store';
import { standingLabel } from '../models/account-standing';
import { AccountResponse } from '../models/doorway.model';
import { environment } from '../../environments/environment';

/**
 * Auth display state for the operator dashboard.
 *
 * Edge vs walking split (auth-wire plan 2026-06-10, Task 3):
 * - EDGE (stays here): the account signal + display computeds
 *   (isSteward/modeLabel/initials), taking a session_token out of the URL and
 *   deciding whether it is used, the GET /auth/account probe (an account-surface
 *   view, not part of the session client's wire surface), and router navigation.
 * - WALKING (delegated): GET /auth/exchange-session and POST /auth/logout go
 *   through @elohim/identity's DoorwaySessionClient — the consolidated,
 *   schema-contract-pinned auth wire surface. All token persistence goes
 *   through DoorwaySessionTokenStore (the SAME legacy `doorway_auth_token`
 *   raw-JWT localStorage key the auth interceptor reads).
 *
 * Two answers of the doorway end a session here: its 401, and its word that the account is no
 * longer there. `sessionEnded` is true after both, `accountGone` after the second alone. Any
 * other failure to read the account leaves the person signed in, with `accountUnread` saying
 * that their account is not known.
 */
@Injectable({ providedIn: 'root' })
export class AuthStateService {
  private readonly adminService = inject(DoorwayAdminService);
  private readonly router = inject(Router);
  private readonly notify = inject(NotificationService);

  /** Session persistence — same legacy localStorage key as always. */
  private readonly tokenStore = inject(DoorwaySessionTokenStore);

  private readonly baseUrl = environment.doorwayUrl ?? '';

  private readonly _account = signal<AccountResponse | null>(null);
  private readonly _accountUnread = signal(false);
  private readonly _sessionEnded = signal(false);
  private readonly _accountGone = signal(false);
  private readonly _isLoading = signal(true);
  private starting: Promise<void> | null = null;
  /** Moves on whenever the session changes, so a late answer about an older one is dropped. */
  private sessionTurn = 0;
  /** The sign-in `account` was read with. */
  private readonly accountToken = signal<string | null>(null);
  private readonly _signIn = signal<string | null>(null);
  /** The message about a link that carried a sign-in, and the sign-in it was said of. */
  private linkNotice: { id: number; signIn: string | null } | null = null;

  readonly account = this._account.asReadonly();
  readonly isLoading = this._isLoading.asReadonly();
  /** Signed in, but the doorway could not say who: offer "Try again" (`refresh()`). */
  readonly accountUnread = this._accountUnread.asReadonly();
  /** The doorway refused the stored sign-in, so it was dropped. The login page says so. */
  readonly sessionEnded = this._sessionEnded.asReadonly();
  /** It ended because the doorway no longer has the account. The login page says so. */
  readonly accountGone = this._accountGone.asReadonly();
  /**
   * The sign-in stored here now. It moves as soon as this tab or another one changes it, and so
   * before `account` can say whose it is.
   */
  readonly signIn = this._signIn.asReadonly();
  /**
   * The account of the sign-in stored here now. Null when it is not known, and so also between
   * another tab signing someone in and the doorway saying who that is.
   */
  readonly ownAccount = computed(() =>
    this._signIn() === this.accountToken() ? this._account() : null
  );
  /** The person has just signed out in this tab. The front page says so, until they go on. */
  readonly justLeft = signal(false);
  readonly isAuthenticated = computed(() => this._account() !== null || this._accountUnread());
  readonly isSteward = computed(() => this._account()?.isSteward ?? false);
  /** Where the person stands, in their words. Null when the doorway has not said. */
  readonly modeLabel = computed(() => {
    const account = this._account();
    return account && standingLabel(account);
  });
  readonly initials = computed(() => {
    const account = this._account();
    const name = account?.displayName ?? account?.identifier;
    return name ? name.charAt(0).toUpperCase() : '?';
  });

  constructor() {
    // Another tab may sign out, or sign someone else in. What this one shows, and what it sends,
    // must stay the same person's.
    const follow = (event: StorageEvent): void => {
      if (event.key === AUTH_TOKEN_KEY || event.key === null) void this.readWhoIsHere();
    };
    globalThis.addEventListener('storage', follow);
    inject(DestroyRef).onDestroy(() => globalThis.removeEventListener('storage', follow));
  }

  /**
   * Find out who is signed in. The app root and the route guard both ask on a first load; they
   * share one answer, because the URL's session_token can be exchanged only once.
   */
  init(): Promise<void> {
    this.starting ??= this.start().finally(() => (this.starting = null));
    return this.starting;
  }

  private async start(): Promise<void> {
    this._isLoading.set(true);
    try {
      // First of all, and before the router reads the address.
      const code = takeCodeFromAddress();

      // Anonymous-page guard: if no token is stored, there is no credential to
      // send and the server will 401. Probing unconditionally produced a
      // console-visible "Failed to load resource: 401" on anonymous pages such
      // as /threshold/login — the browser network layer logs the response
      // before RxJS processes it. Skip the probe and resolve as unauthenticated
      // immediately.
      if (this.storedToken() === null) this._account.set(null);
      else await this.refresh();

      if (code) await this.arriveWith(code);
    } finally {
      this._isLoading.set(false);
    }
  }

  /** Read the account again. Never rejects: see `accountUnread` and `sessionEnded`. */
  async refresh(): Promise<void> {
    const turn = ++this.sessionTurn;
    const asked = this.storedToken();
    this.setSignIn(asked);
    let gone = false;
    const account = this.adminService
      .getAccount()
      .pipe(tap({ error: (error: unknown) => (gone = saysAccountGone(error)) }));
    const result = await settle(() => firstValueFrom(account));
    if (turn !== this.sessionTurn) return;
    // The answer is about a sign-in that another tab has replaced since.
    if (this.storedToken() !== asked) return this.readWhoIsHere();

    if (result.kind === 'ok') {
      this.setSession(result.value);
    } else if (result.kind === 'refused' && result.status === 401) {
      this.forgetSession();
    } else if (gone) {
      this.forgetSession();
      this._accountGone.set(true);
    } else {
      // Never keep showing the person an earlier sign-in belonged to.
      if (this.storedToken() !== this.accountToken()) this._account.set(null);
      this._accountUnread.set(this._account() === null && this.storedToken() !== null);
    }
  }

  /** Read the account of whoever is signed in now, or know that nobody is. */
  private readWhoIsHere(): Promise<void> {
    if (this.storedToken() !== null) return this.refresh();
    this.setSession(null);
    return Promise.resolve();
  }

  /**
   * The doorway no longer accepts `token`: drop it, so that the login page can say that the
   * sign-in ended and ask for a new one. A newer one, made in another tab, is kept and read.
   */
  async endSession(token: string): Promise<void> {
    if (this.storedToken() !== token) return this.readWhoIsHere();
    this.forgetSession();
  }

  private forgetSession(): void {
    this.tokenStore.clear();
    this.setSession(null);
    this._sessionEnded.set(true);
  }

  private setSession(account: AccountResponse | null): void {
    this.sessionTurn++;
    const token = this.storedToken();
    this.accountToken.set(token);
    this.setSignIn(token);
    this._account.set(account);
    this._accountUnread.set(false);
    this._sessionEnded.set(false);
    this._accountGone.set(false);
  }

  /** A message about the sign-in before this one is no longer true, so it goes. */
  private setSignIn(token: string | null): void {
    this._signIn.set(token);
    if (!this.linkNotice || this.linkNotice.signIn === token) return;
    this.notify.dismiss(this.linkNotice.id);
    this.linkNotice = null;
  }

  /**
   * Sign out of this browser at once, then tell the doorway. The call is a courtesy: what it
   * would clear in the browser is cleared here already.
   */
  async logout(): Promise<void> {
    const session = this.tokenStore.get();
    this.clearLocalSession();
    this.justLeft.set(true);
    void this.router.navigate(['/']);
    if (!session) return;

    // With its own copy, so that a slow answer cannot clear a sign-in made in the meantime.
    const farewell = new DoorwaySessionClient({
      baseUrl: this.baseUrl,
      tokenStore: { get: () => session, set: () => undefined, clear: () => undefined },
    });
    await Promise.race([
      farewell.logout().catch(() => undefined),
      new Promise(done => setTimeout(done, 30_000)),
    ]);
  }

  /**
   * Leave this address signed out, the main app here included, WITHOUT the server courtesy call.
   *
   * For the one case where the session is already gone on the doorway side —
   * the human closed their account (`POST /auth/close-account`). Calling
   * `logout()` there would POST a bearer the doorway has just destroyed, which
   * answers 401 and prints a console error on a page that did nothing wrong.
   */
  clearLocalSession(): void {
    this.tokenStore.clearAddress();
    this.setSession(null);
  }

  /**
   * Store a JWT token (used after login or session exchange). False when this browser does not
   * let the page keep it: then nobody new is signed in, and the caller has to say so.
   */
  storeToken(token: string): boolean {
    if (!this.tokenStore.setToken(token)) return false;
    this.sessionTurn++;
    this._sessionEnded.set(false);
    this._accountGone.set(false);
    this.setSignIn(token);
    return true;
  }

  /**
   * The session this portal already holds, for a person continuing to an app
   * without typing their password again. Null when nobody is signed in here.
   */
  storedToken(): string | null {
    return this.tokenStore.get()?.token ?? null;
  }

  /**
   * The sign-in of the person `account` names. Null when that is no longer the one stored here:
   * another tab has signed someone else in, and this page still shows who was here before.
   */
  shownToken(): string | null {
    const stored = this.storedToken();
    return stored !== null && stored === this.accountToken() ? stored : null;
  }

  /**
   * The person came by a link that carries a sign-in: the main app opens this doorway that way,
   * so that they need not type their password again. It signs them in only when nobody is signed
   * in here. Otherwise whoever is signed in stays so. Either way a message says who that is.
   */
  private async arriveWith(code: string): Promise<void> {
    if (this.storedToken() !== null) return this.sayWhoIsHere();
    const waiting = this.notify.info('Signing you in…', { stays: true });
    await this.signInWith(code);
    this.notify.dismiss(waiting);
  }

  private async signInWith(code: string): Promise<void> {
    const limit = new AbortController();
    const timer = setTimeout(() => limit.abort(), LINK_WAIT_MS);
    // It keeps what it is given to itself, so that it cannot replace a sign-in made meanwhile.
    const client = new DoorwaySessionClient({
      baseUrl: this.baseUrl,
      fetchImpl: (input, init) => fetch(input, { ...init, signal: limit.signal }),
    });
    const arrival = await client.exchangeSessionToken(code).then(
      session => session,
      (error: unknown) => {
        const spent = error instanceof DoorwaySessionError && error.status === 401;
        this.sayOfLink('warning', spent ? LINK_SPENT : LINK_NOT_READ);
        return null;
      }
    );
    clearTimeout(timer);
    if (!arrival) return;
    if (this.storedToken() !== null) {
      await this.refresh();
      return this.sayWhoIsHere();
    }
    if (!this.storeToken(arrival.token)) return this.sayOfLink('warning', LINK_NOT_KEPT);
    await this.refresh();
    if (this.storedToken() !== arrival.token) return;
    this.sayOfLink(
      'info',
      `You are now signed in as ${arrival.identifier}. If that is not you, sign out.`,
      { stays: true }
    );
  }

  private sayWhoIsHere(): void {
    if (this.storedToken() === null) return;
    const name = this.ownAccount()?.identifier;
    this.sayOfLink('info', `You are signed in here${name ? ` as ${name}` : ''}.`);
  }

  /** It is taken back when the sign-in here changes: see `setSignIn`. */
  private sayOfLink(type: 'info' | 'warning', message: string, options?: NoticeOptions): void {
    this.linkNotice = { id: this.notify[type](message, options), signIn: this.storedToken() };
  }
}

/** How long a link that carries a sign-in may keep the page waiting. */
const LINK_WAIT_MS = 8000;
const LINK_SPENT =
  'The link you opened could not sign you in. It works once, and only for a minute. You can sign in here instead.';
const LINK_NOT_READ =
  'The link you opened could not sign you in just now. Go back and open it again, or sign in here.';
const LINK_NOT_KEPT =
  'This browser doesn’t let this page keep you signed in. Allow this site to store data, then sign in here.';

/** The code of a link that carries a sign-in, taken out of the address. Null without one. */
function takeCodeFromAddress(): string | null {
  const address = new URL(window.location.href);
  if (!address.searchParams.has('session_token')) return null;
  const code = address.searchParams.get('session_token');
  address.searchParams.delete('session_token');
  window.history.replaceState({}, '', address);
  return code;
}

/**
 * The doorway's own word that the account of this sign-in is not there. A 404 without its code
 * can come from a proxy, or a doorway without the route.
 */
function saysAccountGone(error: unknown): boolean {
  if (!(error instanceof HttpErrorResponse) || error.status !== 404) return false;
  return (error.error as { code?: string } | null)?.code === 'USER_NOT_FOUND';
}
