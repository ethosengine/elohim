/**
 * The account pages ask the server about the person who is signed in, and a
 * failure to answer is never shown as an account with nothing in it.
 */
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import { AuthService } from '@app/imagodei';

import { AccountService } from './account.service';
import { PortalHostService } from './portal-host.service';
import { RevocationService } from './revocation.service';

describe('account services', () => {
  let http: HttpTestingController;
  const token = signal<string | null>('jwt-adam');
  const humanId = signal<string | null>('adam');
  const isAuthenticated = signal(true);

  beforeEach(() => {
    token.set('jwt-adam');
    humanId.set('adam');
    isAuthenticated.set(true);
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: AuthService, useValue: { token, humanId, isAuthenticated } },
      ],
    });
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => http.verify());

  it.each([
    ['the account', '/api/v1/account', () => TestBed.inject(AccountService).refresh()],
    [
      'revoked keys',
      '/api/v1/account/revocations',
      () => TestBed.inject(RevocationService).listRevocations(),
    ],
    [
      'recovery requests',
      '/api/v1/account/pending-recovery',
      () => TestBed.inject(RevocationService).listPendingRecovery(),
    ],
    [
      'revoking a key',
      '/api/v1/account/self-revocation',
      () => TestBed.inject(RevocationService).selfRevoke('key'),
    ],
    [
      'portal hosts',
      '/api/v1/account/portal-hosts',
      () => TestBed.inject(PortalHostService).list(),
    ],
  ])('says who is asking for %s', async (_what, url, ask) => {
    const pending = ask();
    const req = http.expectOne(url);
    expect(req.request.headers.get('Authorization')).toBe('Bearer jwt-adam');
    req.flush([]);
    await pending;
  });

  it.each([
    [401, false, 'signed-out'],
    // Signing in again would lead straight back here.
    [401, true, 'could-not-load'],
    [502, true, 'could-not-load'],
  ])(
    'a %i while signed in is %s is reported as %s, in words for a person',
    async (status, signedIn, expected) => {
      isAuthenticated.set(signedIn);
      const account = TestBed.inject(AccountService);
      const pending = account.refresh();
      expect(account.status()).toBe('loading');

      http
        .expectOne('/api/v1/account')
        .flush({ error: 'no X-Agent-Id' }, { status, statusText: 'Refused' });

      await expect(pending).resolves.toBe(false);
      expect(account.status()).toBe(expected);
      expect(account.error()).not.toMatch(/http|X-Agent|\d{3}/i);
    }
  );

  it('does not show one person the account of another', async () => {
    const account = TestBed.inject(AccountService);
    const first = account.refresh();
    http.expectOne('/api/v1/account').flush({ human: { id: 'adam' } });
    await first;
    expect(account.status()).toBe('ready');

    humanId.set('eve');
    const second = account.refresh();
    expect(account.account()).toBeNull();
    http.expectOne('/api/v1/account').flush({}, { status: 502, statusText: 'Bad Gateway' });
    await second;
    expect(account.account()).toBeNull();
  });
});
