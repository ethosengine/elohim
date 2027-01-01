/**
 * AuthStateService Tests
 *
 * Behavior contract preserved across the @elohim/identity migration
 * (auth-wire plan 2026-06-10, Task 3):
 * - init() without a stored token resolves unauthenticated WITHOUT probing
 *   /auth/account (the anonymous-page 401-noise guard)
 * - init() with a stored token probes /auth/account and hydrates the signals
 * - a ?session_token URL param always leaves the address; it is exchanged via
 *   GET /auth/exchange-session and stored under the legacy localStorage key
 *   only when nobody is signed in here, and the page says who is
 * - logout() clears the legacy key, resets the account, and navigates home —
 *   even when the server-side POST /auth/logout fails
 */

import { TestBed } from '@angular/core/testing';
import { HttpErrorResponse } from '@angular/common/http';
import { Router } from '@angular/router';
import { Subject, of, throwError } from 'rxjs';
import { vi, type Mock } from 'vitest';

import { NotificationService } from '../core/notifications/notification.service';
import { AccountResponse } from '../models/doorway.model';
import { AuthStateService } from './auth-state.service';
import { DoorwayAdminService } from './doorway-admin.service';
import { AUTH_TOKEN_KEY } from './doorway-session-token.store';

// Fixture matches the schema-contract-pinned generated AccountResponse
// (flat wire shape; auth-wire plan Task 4 retired the nested duplicate).
const STEWARD_ACCOUNT: AccountResponse = {
  humanId: 'human-1',
  agentPubKey: 'uhCAk-steward-key',
  identifier: 'operator@example.com',
  permissionLevel: 'ADMIN',
  storageBytes: 0,
  storageLimit: 0,
  storagePercent: 0,
  projectionQueries: 0,
  dailyQueryLimit: 0,
  queriesPercent: 0,
  bandwidthBytes: 0,
  dailyBandwidthLimit: 0,
  bandwidthPercent: 0,
  isSteward: true,
  keyExported: false,
};

/** Minimal fetch Response stand-in (DoorwaySessionClient uses ok/json/text). */
function jsonResponse(body: unknown, status = 200): Response {
  return {
    ok: status >= 200 && status < 300,
    status,
    json: async () => body,
    text: async () => JSON.stringify(body),
  } as unknown as Response;
}

describe('AuthStateService', () => {
  let mockAdmin: { getAccount: Mock };
  let mockRouter: { navigate: Mock };
  let fetchMock: Mock;

  beforeEach(() => {
    localStorage.clear();
    window.history.replaceState({}, '', '/');

    mockAdmin = { getAccount: vi.fn().mockReturnValue(of(STEWARD_ACCOUNT)) };
    mockRouter = { navigate: vi.fn() };
    fetchMock = vi.fn();
    // DoorwaySessionClient binds globalThis.fetch at construction — stub
    // BEFORE the service (and its composed client) is instantiated.
    vi.stubGlobal('fetch', fetchMock);

    TestBed.configureTestingModule({
      providers: [
        { provide: DoorwayAdminService, useValue: mockAdmin },
        { provide: Router, useValue: mockRouter },
      ],
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    localStorage.clear();
    window.history.replaceState({}, '', '/');
  });

  function service(): AuthStateService {
    return TestBed.inject(AuthStateService);
  }
  const said = () =>
    TestBed.inject(NotificationService)
      .notifications()
      .map(n => n.message);

  describe('init', () => {
    it('should resolve unauthenticated without probing /auth/account when no token is stored', async () => {
      const auth = service();

      await auth.init();

      expect(mockAdmin.getAccount).not.toHaveBeenCalled();
      expect(fetchMock).not.toHaveBeenCalled();
      expect(auth.isAuthenticated()).toBe(false);
      expect(auth.isLoading()).toBe(false);
    });

    it('should probe /auth/account and hydrate signals when a token is stored', async () => {
      localStorage.setItem(AUTH_TOKEN_KEY, 'stored-jwt');
      const auth = service();

      await auth.init();

      expect(mockAdmin.getAccount).toHaveBeenCalledTimes(1);
      expect(auth.isAuthenticated()).toBe(true);
      expect(auth.isSteward()).toBe(true);
      expect(auth.modeLabel()).toBe('Steward');
      expect(auth.initials()).toBe('O');
      expect(auth.account()).toEqual(STEWARD_ACCOUNT);
    });

    it('should exchange a session_token URL param, persist the JWT, and scrub the URL', async () => {
      window.history.replaceState({}, '', '/account?session_token=transfer-1&tab=usage');
      fetchMock.mockResolvedValue(
        jsonResponse({
          token: 'exchanged-jwt',
          humanId: 'human-1',
          agentPubKey: 'agent-key-1',
          identifier: 'operator@example.com',
          expiresAt: 1750000000,
        })
      );
      const auth = service();

      await auth.init();

      expect(fetchMock).toHaveBeenCalledWith(
        '/auth/exchange-session?session_token=transfer-1',
        expect.objectContaining({ method: 'GET' })
      );
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('exchanged-jwt');
      expect(window.location.pathname + window.location.search).toBe('/account?tab=usage');
      // The freshly stored token feeds straight into the account probe.
      expect(mockAdmin.getAccount).toHaveBeenCalledTimes(1);
      expect(auth.isAuthenticated()).toBe(true);
      expect(said()).toEqual([
        'You are now signed in as operator@example.com. If that is not you, sign out.',
      ]);
    });

    it('should resolve unauthenticated when the session_token exchange fails', async () => {
      window.history.replaceState({}, '', '/?session_token=expired-1');
      fetchMock.mockResolvedValue(jsonResponse({ error: 'expired' }, 401));
      const auth = service();

      await auth.init();

      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
      expect(window.location.search).toBe('');
      expect(mockAdmin.getAccount).not.toHaveBeenCalled();
      expect(auth.isAuthenticated()).toBe(false);
      expect(auth.isLoading()).toBe(false);
      expect(said()).toEqual([
        'The link you opened could not sign you in. It works once, and only for a minute. You can sign in here instead.',
      ]);
    });

    it('does not call a link used up when the doorway is in trouble', async () => {
      window.history.replaceState({}, '', '/?session_token=transfer-1');
      fetchMock.mockResolvedValue(jsonResponse({ error: 'busy' }, 503));
      await service().init();
      expect(window.location.search).toBe('');
      expect(said()).toEqual([
        'The link you opened could not sign you in just now. Go back and open it again, or sign in here.',
      ]);
    });
  });

  describe('a link that carries a sign-in, when someone is signed in here', () => {
    const WREN = {
      token: 'link-jwt',
      humanId: 'human-2',
      agentPubKey: 'agent-key-2',
      identifier: 'wren',
      expiresAt: 1750000000,
    };

    beforeEach(() => {
      localStorage.setItem(AUTH_TOKEN_KEY, 'stored-jwt');
      window.history.replaceState({}, '', '/account?session_token=transfer-1&tab=usage');
      fetchMock.mockResolvedValue(jsonResponse(WREN));
    });

    it('keeps who is signed in, and says who that is', async () => {
      const auth = service();
      const starting = auth.init();
      // Before anything is asked: a reload or a copy of the address must not carry it on.
      expect(window.location.search).toBe('?tab=usage');
      await starting;

      expect(fetchMock).not.toHaveBeenCalled();
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('stored-jwt');
      expect(auth.account()).toEqual(STEWARD_ACCOUNT);
      expect(said()).toEqual(['You are signed in here as operator@example.com.']);
    });

    it('keeps the sign-in whose account cannot be read just now', async () => {
      mockAdmin.getAccount.mockReturnValue(
        throwError(() => new HttpErrorResponse({ status: 503 }))
      );
      await service().init();
      expect(fetchMock).not.toHaveBeenCalled();
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('stored-jwt');
      expect(said()).toEqual(['You are signed in here.']);
    });

    it('is used when the sign-in stored here turns out to have ended', async () => {
      mockAdmin.getAccount.mockReturnValueOnce(
        throwError(() => new HttpErrorResponse({ status: 401 }))
      );
      const auth = service();
      await auth.init();
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('link-jwt');
      expect(auth.sessionEnded()).toBe(false);
      expect(said()).toEqual(['You are now signed in as wren. If that is not you, sign out.']);
    });

    it('does not replace a sign-in made while the doorway was answering', async () => {
      localStorage.clear();
      let answer: (response: Response) => void = () => undefined;
      fetchMock.mockReturnValue(new Promise<Response>(resolve => (answer = resolve)));
      const auth = service();
      const starting = auth.init();
      auth.storeToken('typed-here');
      answer(jsonResponse(WREN));
      await starting;
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('typed-here');
      expect(auth.account()).toEqual(STEWARD_ACCOUNT);
      expect(said()).toEqual(['You are signed in here as operator@example.com.']);
    });
  });

  describe('what a link that carries a sign-in leaves on the page', () => {
    const NOW_WREN = 'You are now signed in as wren. If that is not you, sign out.';
    const WREN = { token: 'link-jwt', identifier: 'wren' };
    const spent = () => fetchMock.mockResolvedValue(jsonResponse({ error: 'expired' }, 401));

    beforeEach(() => {
      vi.useFakeTimers();
      window.history.replaceState({}, '', '/account?session_token=transfer-1');
      fetchMock.mockResolvedValue(jsonResponse(WREN));
    });
    afterEach(() => vi.useRealTimers());

    it('goes away by itself for someone who was signed in already', async () => {
      localStorage.setItem(AUTH_TOKEN_KEY, 'stored-jwt');
      await service().init();
      expect(said()).toHaveLength(1);
      vi.advanceTimersByTime(60_000);
      expect(said()).toEqual([]);
    });

    it('stays for someone it signed in, while they stay signed in', async () => {
      const auth = service();
      await auth.init();
      await auth.refresh();
      vi.advanceTimersByTime(60_000);
      expect(said()).toEqual([NOW_WREN]);
    });

    it.each<[string, (auth: AuthStateService) => unknown]>([
      ['signing out', auth => auth.logout()],
      ['closing the account', auth => auth.clearLocalSession()],
      ['a sign-in that ended', auth => auth.endSession('link-jwt')],
      ['another sign-in', auth => auth.storeToken('typed-here')],
      [
        'signing out in another tab',
        () => {
          localStorage.clear();
          globalThis.dispatchEvent(new StorageEvent('storage', { key: AUTH_TOKEN_KEY }));
        },
      ],
    ])('names nobody after %s', async (_, change) => {
      const auth = service();
      await auth.init();
      expect(said()).toEqual([NOW_WREN]);
      fetchMock.mockResolvedValue(jsonResponse({ success: true }));
      await change(auth);
      expect(said()).toEqual([]);
    });

    it('does not say that it failed once the person has signed in another way', async () => {
      spent();
      const auth = service();
      await auth.init();
      expect(said()).toHaveLength(1);
      auth.storeToken('typed-here');
      expect(said()).toEqual([]);
    });

    it('says that it is signing the person in, and gives up on a doorway that is too slow', async () => {
      fetchMock.mockImplementation(
        (_url: string, { signal }: RequestInit) =>
          new Promise((_, reject) =>
            signal?.addEventListener('abort', () => reject(new DOMException('', 'AbortError')))
          )
      );
      const auth = service();
      const starting = auth.init();
      expect(said()).toEqual(['Signing you in…']);
      await vi.advanceTimersByTimeAsync(7000);
      expect(said()).toEqual(['Signing you in…']);
      expect(auth.isLoading()).toBe(true);
      await vi.advanceTimersByTimeAsync(1500);
      await starting;
      expect(auth.isLoading()).toBe(false);
      expect(said()).toEqual([
        'The link you opened could not sign you in just now. Go back and open it again, or sign in here.',
      ]);
    });
  });

  describe('an account that cannot be read', () => {
    const answerWith = (status: number, error?: unknown) =>
      mockAdmin.getAccount.mockReturnValue(
        throwError(() => new HttpErrorResponse({ status, error }))
      );

    beforeEach(() => localStorage.setItem(AUTH_TOKEN_KEY, 'stored-jwt'));

    it('is still a signed-in person when the doorway is in trouble', async () => {
      answerWith(503);
      const auth = service();
      await auth.init();

      expect(auth.isAuthenticated()).toBe(true);
      expect(auth.accountUnread()).toBe(true);
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('stored-jwt');

      mockAdmin.getAccount.mockReturnValue(of(STEWARD_ACCOUNT));
      await auth.refresh();
      expect(auth.accountUnread()).toBe(false);
      expect(auth.account()).toEqual(STEWARD_ACCOUNT);
    });

    it('is an ended sign-in, forgotten and explained, when the doorway refuses it', async () => {
      answerWith(401);
      const auth = service();
      await auth.init();

      expect(auth.isAuthenticated()).toBe(false);
      expect(auth.sessionEnded()).toBe(true);
      expect(auth.accountGone()).toBe(false);
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
      expect(said()).toEqual([]);
    });

    it('is an ended sign-in, and known to be a lost account, when the doorway no longer has it', async () => {
      answerWith(404, { error: 'User not found', code: 'USER_NOT_FOUND' });
      const auth = service();
      await auth.init();

      expect(auth.isAuthenticated()).toBe(false);
      expect(auth.sessionEnded()).toBe(true);
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
      // The sign-in page has the sentence for it.
      expect(auth.accountGone()).toBe(true);
      expect(said()).toEqual([]);

      auth.storeToken('next-person');
      expect(auth.accountGone()).toBe(false);
    });

    it.each<[string, unknown]>([
      ['a proxy’s page', '<html><body>404 Not Found</body></html>'],
      ['nothing', null],
      ['no code', { error: 'User not found' }],
      ['another code', { error: 'Not found', code: 'NOT_FOUND' }],
    ])('is still a signed-in person when a 404 carries %s', async (_, body) => {
      answerWith(404, body);
      const auth = service();
      await auth.init();

      expect(auth.accountUnread()).toBe(true);
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('stored-jwt');
      expect(said()).toEqual([]);
    });
  });

  describe('another tab', () => {
    const NEXT: AccountResponse = { ...STEWARD_ACCOUNT, humanId: 'human-2', identifier: 'wren' };
    /** Another tab wrote (or removed) the sign-in; the browser tells this one. */
    const elsewhere = (token: string | null): void => {
      if (token) localStorage.setItem(AUTH_TOKEN_KEY, token);
      else localStorage.removeItem(AUTH_TOKEN_KEY);
      globalThis.dispatchEvent(new StorageEvent('storage', { key: AUTH_TOKEN_KEY }));
    };

    beforeEach(() => localStorage.setItem(AUTH_TOKEN_KEY, 'stored-jwt'));

    it('keeps its newer sign-in when the old one is refused late', async () => {
      const late = new Subject<AccountResponse>();
      mockAdmin.getAccount.mockReturnValueOnce(late);
      const auth = service();
      const reading = auth.refresh();
      localStorage.setItem(AUTH_TOKEN_KEY, 'newer-jwt');
      mockAdmin.getAccount.mockReturnValue(of(NEXT));
      late.error(new HttpErrorResponse({ status: 401 }));
      await reading;
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('newer-jwt');
      expect(auth.sessionEnded()).toBe(false);
      expect(auth.account()?.identifier).toBe('wren');

      await auth.endSession('stored-jwt');
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('newer-jwt');
    });

    it('is followed when it signs someone else in, or out', async () => {
      const auth = service();
      await auth.init();
      expect(auth.shownToken()).toBe('stored-jwt');

      localStorage.setItem(AUTH_TOKEN_KEY, 'newer-jwt');
      expect(auth.shownToken()).toBeNull();
      const next = new Subject<AccountResponse>();
      mockAdmin.getAccount.mockReturnValue(next);
      expect(auth.ownAccount()).toEqual(STEWARD_ACCOUNT);
      elsewhere('newer-jwt');
      // Until the doorway answers, nobody can say whose the new sign-in is.
      expect(auth.ownAccount()).toBeNull();
      next.next(NEXT);
      next.complete();
      await vi.waitFor(() => expect(auth.ownAccount()?.identifier).toBe('wren'));
      expect(auth.shownToken()).toBe('newer-jwt');

      elsewhere(null);
      expect(auth.isAuthenticated()).toBe(false);
      expect(auth.sessionEnded()).toBe(false);
    });
  });

  describe('what a person leaves behind at this address', () => {
    beforeEach(() => {
      localStorage.setItem(AUTH_TOKEN_KEY, 'stored-jwt');
      localStorage.setItem('elohim-auth-token', 'main-app-jwt');
      localStorage.setItem('holochain-signing-credentials', '{}');
      localStorage.setItem('elohim-theme', 'dark');
      document.cookie = 'elohim_session=yes; Path=/; SameSite=Lax';
    });
    afterEach(() => {
      document.cookie = 'elohim_session=; Path=/; Max-Age=0';
    });

    it('is no sign-in at all after leaving, the main app and its cookie included', () => {
      service().clearLocalSession();
      expect(Object.keys(localStorage)).toEqual(['elohim-theme']);
      expect(document.cookie).not.toContain('elohim_session');
    });

    it('is the main app’s own sign-in when only this one ran out', async () => {
      mockAdmin.getAccount.mockReturnValue(
        throwError(() => new HttpErrorResponse({ status: 401 }))
      );
      await service().init();
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
      expect(localStorage.getItem('elohim-auth-token')).toBe('main-app-jwt');
    });
  });

  describe('logout', () => {
    it('should POST /auth/logout with the stored bearer, clear the key, and navigate home', async () => {
      localStorage.setItem(AUTH_TOKEN_KEY, 'stored-jwt');
      fetchMock.mockResolvedValue(jsonResponse({ success: true, message: 'ok' }));
      const auth = service();
      await auth.init();

      await auth.logout();

      expect(fetchMock).toHaveBeenCalledWith(
        '/auth/logout',
        expect.objectContaining({
          method: 'POST',
          headers: expect.objectContaining({ Authorization: 'Bearer stored-jwt' }),
        })
      );
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
      expect(auth.isAuthenticated()).toBe(false);
      expect(mockRouter.navigate).toHaveBeenCalledWith(['/']);
    });

    it('should still clear the session and navigate when the server logout fails', async () => {
      localStorage.setItem(AUTH_TOKEN_KEY, 'stored-jwt');
      fetchMock.mockResolvedValue(jsonResponse({ error: 'boom' }, 500));
      const auth = service();

      await auth.logout();

      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
      expect(auth.isAuthenticated()).toBe(false);
      expect(mockRouter.navigate).toHaveBeenCalledWith(['/']);
    });

    it('signs out at once, and a slow doorway cannot end the next sign-in', async () => {
      localStorage.setItem(AUTH_TOKEN_KEY, 'stored-jwt');
      let answer: (response: Response) => void = () => undefined;
      fetchMock.mockReturnValue(new Promise<Response>(resolve => (answer = resolve)));
      const auth = service();

      const leaving = auth.logout();
      expect(auth.isAuthenticated()).toBe(false);
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
      expect(mockRouter.navigate).toHaveBeenCalledWith(['/']);

      auth.storeToken('next-person');
      answer(jsonResponse({ success: true, message: 'ok' }));
      await leaving;
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('next-person');
    });
  });

  describe('storeToken', () => {
    it('should persist a bare JWT under the legacy key (login/register component path)', () => {
      const auth = service();

      auth.storeToken('fresh-login-jwt');

      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('fresh-login-jwt');
    });
  });

  describe('refresh', () => {
    it('should re-probe /auth/account and update the account signal', async () => {
      const auth = service();

      await auth.refresh();

      expect(mockAdmin.getAccount).toHaveBeenCalledTimes(1);
      expect(auth.account()).toEqual(STEWARD_ACCOUNT);
    });
  });
});
