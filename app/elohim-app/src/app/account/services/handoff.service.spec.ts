/**
 * Opening an account link that carries a sign-in from a doorway, with the real
 * guard, sign-in and doorway list joined together: who is asked, who is signed
 * in afterwards, and what is left in the address.
 */
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { signal, type WritableSignal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  RedirectCommand,
  Router,
  convertToParamMap,
  provideRouter,
  type ActivatedRouteSnapshot,
  type RouterStateSnapshot,
} from '@angular/router';

import { vi } from 'vitest';

import { HolochainClientService } from '@app/elohim/services/holochain-client.service';
import { AuthService, DoorwayRegistryService } from '@app/imagodei';
import {
  BOOTSTRAP_DOORWAYS,
  DOORWAY_URL_KEY,
  type DoorwayInfo,
} from '@app/imagodei/models/doorway.model';

import { accountGuard } from '../guards/account-guard';

import { AccountService } from './account.service';
import { HandoffService } from './handoff.service';

const HOUR = 3600_000;
const PAGE = '/account/security';
const EXCHANGE = '/auth/exchange-session?session_token=code';
const SIGN_IN_INSTEAD = `/account/sign-in-link?returnUrl=${encodeURIComponent(PAGE)}`;

describe('an account link that carries a sign-in', () => {
  let http: HttpTestingController;

  const person = (name: string) => ({
    token: `token-of-${name}`,
    humanId: `human-${name}`,
    agentPubKey: `key-of-${name}`,
    identifier: name,
    expiresAt: Date.now() + HOUR,
  });
  const signedInAs = () => TestBed.inject(AuthService).identifier();
  const notice = () => TestBed.inject(HandoffService).notice();
  /** What the app does by itself between two steps of the person or the doorway. */
  const settle = () => new Promise(resolve => setTimeout(resolve));

  /** The doorway this person used here the last time, before the app was opened again. */
  const usedBefore = (url: string) =>
    localStorage.setItem(
      DOORWAY_URL_KEY,
      JSON.stringify({
        doorway: { id: 'home', name: 'Home', url, features: [], status: 'unknown' },
        selectedAt: new Date().toISOString(),
        isExplicit: true,
      })
    );

  /** Open the link; the result is where the person ends up. */
  const open = (doorwayUrl?: string): Promise<unknown> => {
    const query = new URLSearchParams({ session_token: 'code' });
    if (doorwayUrl !== undefined) query.set('doorway_url', doorwayUrl);
    const route = {
      queryParamMap: convertToParamMap(Object.fromEntries(query)),
    } as unknown as ActivatedRouteSnapshot;
    return Promise.resolve(
      TestBed.runInInjectionContext(() =>
        accountGuard(route, { url: `${PAGE}?${query}` } as RouterStateSnapshot)
      )
    );
  };
  const address = (result: unknown): string => {
    expect(result).toBeInstanceOf(RedirectCommand);
    const { redirectTo, navigationBehaviorOptions } = result as RedirectCommand;
    expect(navigationBehaviorOptions?.replaceUrl).toBe(true);
    return TestBed.inject(Router).serializeUrl(redirectTo);
  };

  beforeEach(() => {
    TestBed.resetTestingModule();
    localStorage.clear();
    vi.spyOn(globalThis, 'fetch').mockRejectedValue(new Error('no network in a spec'));
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: AccountService, useValue: { refresh: vi.fn() } },
        {
          provide: HolochainClientService,
          useValue: { isConnected: signal(false), callZome: vi.fn() },
        },
      ],
    });
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    http.verify();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
    localStorage.clear();
  });

  it.each([
    'https://unknown.example',
    'https://doorway-alpha.elohim.host.example',
    'https://doorway-alpha.elohim.host@unknown.example',
    `${location.protocol}//${location.hostname}:1`,
    'not an address',
  ])('asks nobody and signs nobody in for %s, which the app does not know', async doorwayUrl => {
    const opening = open(doorwayUrl);
    await settle();
    http.expectNone(() => true);

    expect(address(await opening)).toBe(SIGN_IN_INSTEAD);
    expect(signedInAs()).toBeNull();
  });

  it('does not take a sign-in from a doorway that is only in the loaded list', async () => {
    const registry = TestBed.inject(DoorwayRegistryService);
    const listed = { ...BOOTSTRAP_DOORWAYS[0], id: 'peer', url: 'https://peer.example' };
    (registry as unknown as { doorwaysSignal: WritableSignal<DoorwayInfo[]> }).doorwaysSignal.set([
      listed,
    ]);
    const opening = open(listed.url);
    await settle();
    http.expectNone(() => true);

    expect(address(await opening)).toBe(SIGN_IN_INSTEAD);
  });

  it.each([
    ['a doorway in the built-in list', 'https://doorway-alpha.elohim.host/'],
    ['the name its accounts carry', 'https://alpha.elohim.host'],
    ['another address it answers at', 'https://doorways.elohim.host'],
    ['the other doorway in the list', 'https://elohim.host'],
  ])('signs the person in through %s', async (_, doorwayUrl) => {
    const opening = open(doorwayUrl);
    await settle();
    http.expectOne(new URL(doorwayUrl).origin + EXCHANGE).flush(person('adam'));

    expect(address(await opening)).toBe(PAGE);
    expect(signedInAs()).toBe('adam');
  });

  it('signs the person in on their own node, through the doorway they use there', async () => {
    TestBed.inject(DoorwayRegistryService).selectDoorway({
      id: 'home',
      name: 'Home',
      url: 'http://doorway.home.example:8888',
      description: '',
      region: 'global',
      operator: '',
      features: [],
      status: 'unknown',
    });
    const opening = open('http://doorway.home.example:8888');
    await settle();
    http.expectOne(`http://doorway.home.example:8888${EXCHANGE}`).flush(person('adam'));

    expect(address(await opening)).toBe(PAGE);
    expect(signedInAs()).toBe('adam');
  });

  it.each(['https://elohim.host', 'https://doorway-alpha.elohim.host'])(
    'signs the person in on their own node, opened by the link, when they use %s there',
    async doorwayUrl => {
      usedBefore(doorwayUrl);
      const opening = open(doorwayUrl);
      await settle();
      http.expectOne(doorwayUrl + EXCHANGE).flush(person('adam'));

      expect(address(await opening)).toBe(PAGE);
      expect(signedInAs()).toBe('adam');
    }
  );

  describe('when the link opens the app and names a doorway only this person uses', () => {
    const HOME = 'https://doorway.home.example';
    let answer: (response: Partial<Response>) => void;

    beforeEach(() => {
      vi.mocked(fetch).mockReturnValue(
        new Promise<Response>(resolve => {
          answer = response => resolve(response as Response);
        })
      );
      usedBefore(HOME);
    });

    it('waits for that doorway to answer for itself, then signs the person in', async () => {
      const opening = open(`${HOME}/threshold/`);
      await settle();
      http.expectNone(() => true);

      answer({ ok: true });
      await settle();
      http.expectOne(HOME + EXCHANGE).flush(person('adam'));

      expect(address(await opening)).toBe(PAGE);
      expect(signedInAs()).toBe('adam');
    });

    it('does not take the sign-in when that doorway does not answer for itself', async () => {
      const opening = open(HOME);
      await settle();
      answer({ ok: false });

      expect(address(await opening)).toBe(SIGN_IN_INSTEAD);
      expect(signedInAs()).toBeNull();
    });

    it('does not wait for ever', async () => {
      vi.useFakeTimers();
      try {
        const opening = open(HOME);
        await vi.advanceTimersByTimeAsync(10_000);

        expect(address(await opening)).toBe(SIGN_IN_INSTEAD);
      } finally {
        vi.useRealTimers();
      }
    });
  });

  it.each([
    ['named', location.origin],
    ['not named', undefined],
  ])('signs the person in through the doorway serving this page, %s', async (_, doorwayUrl) => {
    const opening = open(doorwayUrl);
    await settle();
    http.expectOne((doorwayUrl ?? '') + EXCHANGE).flush(person('adam'));

    expect(address(await opening)).toBe(PAGE);
    expect(signedInAs()).toBe('adam');
    expect(notice()).toBe('signed-in');
  });

  it.each([
    ['this doorway', location.origin],
    ['an address the app does not know', 'https://unknown.example'],
  ])('keeps whoever is signed in when the link names %s', async (_, doorwayUrl) => {
    TestBed.inject(AuthService).setAuthFromResult({ success: true, ...person('adam') });

    const opening = open(doorwayUrl);
    http.expectNone(() => true);

    expect(address(await opening)).toBe(PAGE);
    expect(signedInAs()).toBe('adam');
    expect(notice()).toBe('kept');
  });

  it('keeps someone who signed in while the doorway was answering', async () => {
    const opening = open(location.origin);
    await settle();
    TestBed.inject(AuthService).setAuthFromResult({ success: true, ...person('adam') });
    http.expectOne(location.origin + EXCHANGE).flush(person('ruth'));

    expect(address(await opening)).toBe(PAGE);
    expect(signedInAs()).toBe('adam');
    expect(notice()).toBe('kept');
  });

  it('goes to sign in when the doorway does not accept the code', async () => {
    const opening = open(location.origin);
    await settle();
    http
      .expectOne(location.origin + EXCHANGE)
      .flush({}, { status: 401, statusText: 'Unauthorized' });

    expect(address(await opening)).toBe(`/identity/login?returnUrl=${encodeURIComponent(PAGE)}`);
    expect(signedInAs()).toBeNull();
    expect(notice()).toBeNull();
  });

  describe("in the app on a person's own device, which signs them in itself", () => {
    beforeEach(() => vi.stubGlobal('__TAURI__', {}));

    it('does not take a sign-in from a link', async () => {
      const opening = open('https://doorway-alpha.elohim.host');
      http.expectNone(() => true);

      expect(address(await opening)).toBe(SIGN_IN_INSTEAD);
      expect(signedInAs()).toBeNull();
    });

    it('keeps the person their device signed in', async () => {
      TestBed.inject(AuthService).setTauriSession({
        ...person('adam'),
        doorwayUrl: 'https://doorway-alpha.elohim.host',
      });

      const opening = open('https://doorway-alpha.elohim.host');
      http.expectNone(() => true);

      expect(address(await opening)).toBe(PAGE);
      expect(signedInAs()).toBe('adam');
    });
  });
});
