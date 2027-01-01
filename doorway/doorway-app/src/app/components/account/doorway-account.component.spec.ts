import { Location as RouterLocation } from '@angular/common';
import { HttpErrorResponse, provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, provideRouter, Router } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';
import { NEVER, Observable, of, throwError } from 'rxjs';
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from 'vitest';

import type { AccountResponse } from '../../models/doorway.model';
import { AuthStateService } from '../../services/auth-state.service';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import { AUTH_TOKEN_KEY } from '../../services/doorway-session-token.store';

import { ACCOUNT_READY } from './account-ready';
import { DoorwayAccountComponent } from './doorway-account.component';

/** Let every answer, already given by the mocks, travel through its promises. */
const settled = () => new Promise(resolve => setTimeout(resolve));

/**
 * Agency-pipeline coherence (genesis/a2o/features/auth/agency-pipeline-coherence.feature,
 * "Matthew's pipeline shows hosted-steward as an in-between state").
 *
 * doorway/account's pipeline and the elohim-app agency badge must not tell a
 * human two different stories about how far along they are. A steward whose
 * cell is still doorway-hosted is a HOSTED STEWARD: the badge says so, and this
 * page used to tick "Steward" complete and show a banner that named neither the
 * state nor the host.
 */
describe('DoorwayAccountComponent — hosted-steward is an in-between state', () => {
  let fixture: ComponentFixture<DoorwayAccountComponent>;
  let component: DoorwayAccountComponent;
  let originalLocation: Location;

  const BASE_ACCOUNT: AccountResponse = {
    humanId: 'human-matthew',
    agentPubKey: 'uhCAk-matthew-hosted-key',
    identifier: 'matthew@alpha.elohim.host',
    permissionLevel: 'AUTHENTICATED',
    storageBytes: 1024,
    storageLimit: 10_240,
    storagePercent: 10,
    projectionQueries: 5,
    dailyQueryLimit: 100,
    queriesPercent: 5,
    bandwidthBytes: 2048,
    dailyBandwidthLimit: 20_480,
    bandwidthPercent: 10,
    isSteward: false,
    keyExported: true,
    createdAt: '2026-01-01T00:00:00Z',
    lastLoginAt: '2026-09-01T00:00:00Z',
  };

  async function renderWith(
    account: AccountResponse,
    fragment: string | null = null
  ): Promise<void> {
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      imports: [DoorwayAccountComponent],
      providers: [
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ActivatedRoute, useValue: { fragment: of(fragment) } },
        {
          provide: DoorwayAdminService,
          useValue: {
            getAccount: vi.fn().mockReturnValue(of(account)),
            getPortalHostUrl: vi.fn().mockResolvedValue({ hostUrl: null }),
            mintSessionToken: vi.fn(),
          },
        },
      ],
    });

    fixture = TestBed.createComponent(DoorwayAccountComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
    await settled();
    fixture.detectChanges();
  }

  beforeEach(() => {
    // jsdom has no layout, so it has no scrollIntoView either.
    Element.prototype.scrollIntoView = vi.fn();
    originalLocation = globalThis.location;
    Object.defineProperty(globalThis, 'location', {
      value: {
        href: 'https://doorway-alpha.elohim.host/threshold/account',
        origin: 'https://doorway-alpha.elohim.host',
        hostname: 'doorway-alpha.elohim.host',
      },
      writable: true,
      configurable: true,
    });
  });

  afterEach(() => {
    Object.defineProperty(globalThis, 'location', {
      value: originalLocation,
      writable: true,
      configurable: true,
    });
  });

  describe('moving onto a node key', () => {
    beforeEach(() => {
      sessionStorage.clear();
      // The stubbed location names another origin; jsdom refuses a real replaceState to it.
      vi.spyOn(history, 'replaceState').mockImplementation(() => {});
    });

    it.each(['move-to-node', 'graduation'])('opens the move form for a link to #%s', async to => {
      await renderWith({ ...BASE_ACCOUNT, agencyPhase: 'hosted' }, to);
      const panel = fixture.nativeElement.querySelector('[data-testid="move-to-node-panel"]');
      expect(panel.open).toBe(true);
      expect(Element.prototype.scrollIntoView).toHaveBeenCalled();
    });

    it.each([
      { agencyPhase: 'node' as const },
      { agencyPhase: 'doorway' as const },
      { agencyPhase: 'device' as const },
      { agencyPhase: 'hosted' as const, isSteward: true },
      {},
    ])('does not offer a move the doorway would refuse: %o', async account => {
      await renderWith({ ...BASE_ACCOUNT, ...account });
      expect(fixture.nativeElement.querySelector('[data-testid="move-to-node-panel"]')).toBeNull();
    });

    it('challenges with the password and navigates with UTF-8 base64url and return URL', async () => {
      const assign = vi.fn();
      Object.assign(window.location, { assign });
      await renderWith({ ...BASE_ACCOUNT, agencyPhase: 'hosted' });
      const challengeNodeKey = vi.fn().mockResolvedValue({
        challengeId: 'nonce',
        challenge: 'account=Zoë\nnonce=abc',
        expiresAt: '',
      });
      Object.assign(TestBed.inject(DoorwayAdminService), { challengeNodeKey });
      component.nodeAddress = 'https://node.example';
      component.nodePassword = 'secret';
      await component.moveToNode();
      expect(challengeNodeKey).toHaveBeenCalledWith('secret');
      expect(component.nodePassword).toBe('');
      const target = new URL(assign.mock.calls[0][0]);
      expect(target.origin + target.pathname).toBe('https://node.example/consent/account-bind');
      expect(target.searchParams.get('challenge')).toBe('YWNjb3VudD1ab8OrCm5vbmNlPWFiYw');
      expect(target.searchParams.get('return')).toBe(
        'https://doorway-alpha.elohim.host/threshold/account'
      );
      expect(sessionStorage.getItem('elohim.node-key-bind.challengeId')).toBe('nonce');
    });

    it('binds a returned signature as standard base64, replaces the token and keeps both keys at hand', async () => {
      await renderWith({ ...BASE_ACCOUNT, agencyPhase: 'hosted' });
      const bindNodeKey = vi
        .fn()
        .mockResolvedValue({ token: 'new-session', agentPubKey: 'uhCAk-new-node-key' });
      const admin = TestBed.inject(DoorwayAdminService);
      Object.assign(admin, { bindNodeKey });
      vi.mocked(admin.getAccount).mockReturnValue(
        of({ ...BASE_ACCOUNT, agencyPhase: 'node', previousAgentPubKey: 'old-key' })
      );
      sessionStorage.setItem('elohim.node-key-bind.challengeId', 'nonce');
      Object.assign(window.location, {
        hash: '#challengeId=nonce&agentPubKey=uhCAk-new-node-key&signature=-_8',
      });
      const replace = vi.spyOn(history, 'replaceState').mockImplementation(() => {});
      component.ngOnInit();
      await settled();
      fixture.detectChanges();
      expect(bindNodeKey).toHaveBeenCalledWith({
        challengeId: 'nonce',
        agentPubKey: 'uhCAk-new-node-key',
        signature: '+/8=',
      });
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('new-session');
      expect(replace).toHaveBeenCalled();
      const result = fixture.nativeElement.querySelector('[data-testid="move-to-node-result"]');
      expect(result.textContent).toContain('Your account now answers to your own node');
      const keys = result.querySelector('[data-testid="move-to-node-keys"]').textContent;
      expect(keys).toContain('uhCAk-new-node-key');
      expect(keys).toContain('old-key');
      replace.mockRestore();
    });

    it('stays signed out when the person left before the doorway answered', async () => {
      localStorage.setItem(AUTH_TOKEN_KEY, 'old-session');
      onTestFinished(() => localStorage.removeItem(AUTH_TOKEN_KEY));
      await renderWith({ ...BASE_ACCOUNT, agencyPhase: 'hosted' });
      let answer = (_: { token: string; agentPubKey: string }): void => undefined;
      const bindNodeKey = () => new Promise(resolve => (answer = resolve));
      Object.assign(TestBed.inject(DoorwayAdminService), { bindNodeKey });
      sessionStorage.setItem('elohim.node-key-bind.challengeId', 'nonce');
      Object.assign(window.location, { hash: '#challengeId=nonce&agentPubKey=k&signature=-_8' });
      component.ngOnInit();
      TestBed.inject(AuthStateService).clearLocalSession();
      answer({ token: 'new-session', agentPubKey: 'k' });
      await settled();
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
      expect(component.moved()).toBeNull();
    });

    it('drops a returned answer for a move this browser did not start', async () => {
      await renderWith({ ...BASE_ACCOUNT, agencyPhase: 'hosted' });
      const bindNodeKey = vi.fn();
      Object.assign(TestBed.inject(DoorwayAdminService), { bindNodeKey });
      sessionStorage.setItem('elohim.node-key-bind.challengeId', 'mine');
      Object.assign(window.location, {
        hash: '#challengeId=theirs&agentPubKey=uhCAk-their-key&signature=-_8',
      });
      const replace = vi.spyOn(history, 'replaceState').mockImplementation(() => {});
      component.ngOnInit();
      await settled();
      expect(bindNodeKey).not.toHaveBeenCalled();
      expect(component.moveReturnError()).toContain('not for a move started from this browser');
      expect(replace).toHaveBeenCalled();
      expect(sessionStorage.getItem('elohim.node-key-bind.challengeId')).toBeNull();
      replace.mockRestore();
    });

    it('clears the pending move and the fragment on a refusal', async () => {
      sessionStorage.setItem('elohim.node-key-bind.challengeId', 'nonce');
      Object.assign(window.location, { hash: '#refused=DECLINED' });
      const replace = vi.spyOn(history, 'replaceState').mockImplementation(() => {});
      await renderWith({ ...BASE_ACCOUNT, agencyPhase: 'hosted' });
      expect(replace).toHaveBeenCalled();
      expect(sessionStorage.getItem('elohim.node-key-bind.challengeId')).toBeNull();
      replace.mockRestore();
    });

    it('explains a declined fragment', async () => {
      Object.assign(window.location, { hash: '#refused=DECLINED' });
      await renderWith({ ...BASE_ACCOUNT, agencyPhase: 'hosted' });
      expect(
        fixture.nativeElement.querySelector('[data-testid="move-to-node-error"]').textContent
      ).toContain('You declined on your node. Nothing changed.');
    });

    it.each([
      'NO_TOKEN',
      'INVALID_TOKEN',
      'WRONG_PASSWORD',
      'NOT_HOSTED',
      'NO_SESSION',
      'SESSION_NOT_BOUND',
      'PROOF_REFUSED',
      'NOT_A_BIND_CHALLENGE',
      'CHALLENGE_EXPIRED',
      'NO_CONDUCTOR',
      'CHALLENGE_UNKNOWN',
      'CHALLENGE_NOT_YOURS',
      'SAME_KEY',
      'SIGNATURE_INVALID',
      'KEY_MOVED',
      'NOT_STARTED_HERE',
    ])('explains refusal %s in plain words', async code => {
      Object.assign(window.location, { hash: `#refused=${code}` });
      await renderWith({ ...BASE_ACCOUNT, agencyPhase: 'hosted' });
      expect(component.moveReturnError()).toBeTruthy();
      expect(component.moveReturnError()).not.toContain('The move could not be completed');
      expect(component.moveReturnError()).not.toContain(code);
    });
  });

  describe('a steward whose cell is still doorway-hosted', () => {
    beforeEach(async () => {
      await renderWith({ ...BASE_ACCOUNT, isSteward: true, conductorId: 'conductor-alpha-1' });
    });

    it('does NOT mark the Steward step completed', () => {
      const { done, current } = component.journey();
      expect(done.has('steward')).toBe(false);
      expect(current).toBe('steward');
      // Hosted is still done — they did create an account on a doorway.
      expect(done.has('hosted')).toBe(true);
    });

    it('names the state "Hosted Steward" and the doorway host in the banner', () => {
      const banner: HTMLElement | null = fixture.nativeElement.querySelector('.context-banner');
      expect(banner).not.toBeNull();

      const text = (banner?.textContent ?? '').replaceAll(/\s+/g, ' ').trim();
      expect(text).toContain('Hosted Steward');
      expect(text).toContain('Accessing through alpha.elohim.host');
    });

    it('derives the gateway domain the way threshold-login does', () => {
      expect(component.gatewayDomain).toBe('alpha.elohim.host');
    });
  });

  describe('a graduated steward running their own conductor', () => {
    beforeEach(async () => {
      await renderWith({ ...BASE_ACCOUNT, isSteward: true });
    });

    it('marks the Steward step completed and shows no in-between banner', () => {
      expect(component.journey().done.has('steward')).toBe(true);
      expect(fixture.nativeElement.querySelector('.context-banner')).toBeNull();
    });
  });

  describe('a hosted visitor (rendering unchanged)', () => {
    beforeEach(async () => {
      await renderWith({
        ...BASE_ACCOUNT,
        agencyPhase: 'hosted',
        conductorId: 'conductor-alpha-1',
        keyExported: false,
      });
    });

    it('shows no hosted-steward affordance and keeps the graduation CTA', () => {
      expect(fixture.nativeElement.querySelector('.context-banner')).toBeNull();
      expect(fixture.nativeElement.querySelector('.graduation-cta')).not.toBeNull();
      // Someone who has only ever been hosted is AT "Hosted". Their own key is the next step,
      // not where they are. See `accountJourney`, and hosted-human/05-leaving.feature.
      expect(component.journey().current).toBe('hosted');
    });
  });
});

/**
 * Closing a hosted account (genesis/a2o/features/auth/hosted-human/05-leaving.feature,
 * "Closing the account asks the human to confirm, then signs them out") and the
 * hosting strip (07-hosted-by-a-household.feature, "The account page says which
 * household is hosting them").
 *
 * The `data-testid`s asserted here are the ones the committed a2o glue reads
 * (genesis/a2o/steps/ui/hosted-human.steps.ts, `TEST_ID`): account-close-begin,
 * account-close-confirm-input, account-close-confirm, account-close-error,
 * account-hosted-by-household, account-hosted-until.
 *
 * Confirmation is the DOORWAY's judgement, not the page's: the glue's
 * `submitClosure` waits for a `/auth/close-account` response and asserts a 400
 * with `code: CONFIRMATION_MISMATCH` on a wrong identifier. So a mismatch is
 * posted and refused, never pre-judged in TypeScript.
 */
describe('DoorwayAccountComponent — closing an account and the hosting strip', () => {
  let fixture: ComponentFixture<DoorwayAccountComponent>;
  let component: DoorwayAccountComponent;
  let closeAccount: ReturnType<typeof vi.fn>;
  let navigate: ReturnType<typeof vi.fn>;
  let originalLocation: Location;

  /**
   * The generated wire view itself (S2 Task 13b): `displayName`,
   * `hostedCellGrantCid`, `hostedCellValidUntil` and `hostedByHousehold` are
   * all schema-carried now, so the page reads them directly instead of through
   * a hand-written overlay.
   */
  const HOSTED: AccountResponse = {
    humanId: 'human-stranger',
    agentPubKey: 'uhCAk-stranger-hosted-key',
    identifier: 'stranger@alpha.elohim.host',
    permissionLevel: 'AUTHENTICATED',
    storageBytes: 0,
    storageLimit: 10_240,
    storagePercent: 0,
    projectionQueries: 0,
    dailyQueryLimit: 100,
    queriesPercent: 0,
    bandwidthBytes: 0,
    dailyBandwidthLimit: 20_480,
    bandwidthPercent: 0,
    isSteward: false,
    keyExported: false,
  };

  function testId(id: string): HTMLElement | null {
    return fixture.nativeElement.querySelector(`[data-testid="${id}"]`);
  }

  async function renderAccount(account: AccountResponse): Promise<void> {
    TestBed.resetTestingModule();
    closeAccount = vi.fn().mockResolvedValue({
      closed: true,
      cellUninstalled: true,
      alreadyClosed: false,
    });
    TestBed.configureTestingModule({
      imports: [DoorwayAccountComponent],
      providers: [
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        {
          provide: DoorwayAdminService,
          useValue: {
            getAccount: vi.fn().mockReturnValue(of(account)),
            getPortalHostUrl: vi.fn().mockResolvedValue({ hostUrl: null }),
            mintSessionToken: vi.fn(),
            closeAccount,
          },
        },
      ],
    });
    navigate = vi.fn().mockResolvedValue(true);
    vi.spyOn(TestBed.inject(Router), 'navigate').mockImplementation(
      navigate as unknown as Router['navigate']
    );

    fixture = TestBed.createComponent(DoorwayAccountComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
    await settled();
    fixture.detectChanges();
  }

  async function settle(): Promise<void> {
    await settled();
    fixture.detectChanges();
  }

  beforeEach(() => {
    originalLocation = globalThis.location;
    Object.defineProperty(globalThis, 'location', {
      value: {
        href: 'https://doorway-alpha.elohim.host/threshold/account',
        origin: 'https://doorway-alpha.elohim.host',
        hostname: 'doorway-alpha.elohim.host',
      },
      writable: true,
      configurable: true,
    });
    localStorage.setItem(AUTH_TOKEN_KEY, 'a-session-jwt');
  });

  afterEach(() => {
    localStorage.removeItem(AUTH_TOKEN_KEY);
    Object.defineProperty(globalThis, 'location', {
      value: originalLocation,
      writable: true,
      configurable: true,
    });
  });

  describe('the close-account section', () => {
    beforeEach(async () => {
      await renderAccount({ ...HOSTED, conductorId: 'conductor-alpha-1' });
    });

    it('is offered to every signed-in human, below the graduation CTA', () => {
      expect(testId('account-close-begin')).not.toBeNull();
      // The confirmation is a deliberate second step, not a stray input.
      expect(testId('account-close-confirm-input')).toBeNull();
      expect(testId('account-close-confirm')).toBeNull();
    });

    it('asks the human to type their identifier once they begin', async () => {
      testId('account-close-begin')?.click();
      await settle();

      expect(testId('account-close-confirm-input')).not.toBeNull();
      expect(testId('account-close-confirm')).not.toBeNull();
      expect(testId('account-close-error')).toBeNull();
    });

    it('lets the doorway refuse a wrong identifier, and stays signed in', async () => {
      closeAccount.mockRejectedValueOnce(
        new HttpErrorResponse({
          status: 400,
          error: { code: 'CONFIRMATION_MISMATCH', message: 'That is not your identifier.' },
        })
      );
      testId('account-close-begin')?.click();
      await settle();
      component.confirmIdentifier.set('wrong@alpha.elohim.host');
      testId('account-close-confirm')?.click();
      await settle();

      expect(closeAccount).toHaveBeenCalledExactlyOnceWith('wrong@alpha.elohim.host');
      expect(testId('account-close-error')).not.toBeNull();
      expect(navigate).not.toHaveBeenCalled();
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBe('a-session-jwt');
    });

    it('closes, signs the human out locally, and returns to the doorway landing', async () => {
      testId('account-close-begin')?.click();
      await settle();
      component.confirmIdentifier.set('stranger@alpha.elohim.host');
      testId('account-close-confirm')?.click();
      await settle();

      expect(closeAccount).toHaveBeenCalledExactlyOnceWith('stranger@alpha.elohim.host');
      expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
      expect(navigate).toHaveBeenCalledWith(['/']);
      expect(testId('account-close-error')).toBeNull();
    });
  });

  it('sends a person whose account this doorway no longer has to sign in, not to try again', async () => {
    await renderAccount(HOSTED);
    const auth = TestBed.inject(AuthStateService);
    await auth.init();
    // Reached from another page: the header knows them, and this page is only now asking.
    vi.mocked(TestBed.inject(DoorwayAdminService).getAccount).mockReturnValue(
      throwError(
        () =>
          new HttpErrorResponse({
            status: 404,
            error: { error: 'User not found', code: 'USER_NOT_FOUND' },
          })
      )
    );
    const goTo = vi.spyOn(TestBed.inject(Router), 'navigateByUrl').mockResolvedValue(true);
    fixture = TestBed.createComponent(DoorwayAccountComponent);
    await settle();
    await settle();

    expect(auth.isAuthenticated()).toBe(false);
    expect(auth.accountGone()).toBe(true);
    expect(localStorage.getItem(AUTH_TOKEN_KEY)).toBeNull();
    expect(goTo).toHaveBeenCalled();
    expect(String(goTo.mock.calls[0][0])).toMatch(/^\/login/);
  });

  it('says that a new account is ready once, and not again on Back or a reload', async () => {
    await renderAccount(HOSTED);
    vi.restoreAllMocks();
    const router = TestBed.inject(Router);
    const place = TestBed.inject(RouterLocation);
    router.resetConfig([
      { path: 'account', component: DoorwayAccountComponent },
      { path: '**', children: [] },
    ]);
    router.initialNavigation();
    const harness = await RouterTestingHarness.create();
    const notice = () => harness.routeNativeElement?.querySelector('[data-testid="account-ready"]');

    await router.navigate(['/account'], { state: ACCOUNT_READY });
    harness.detectChanges();
    expect(notice()).not.toBeNull();
    // What a reload would start from: the router's own record of the entry, and nothing else.
    expect(place.getState()).toEqual({ navigationId: expect.any(Number) });

    await router.navigateByUrl('/elsewhere');
    place.back();
    await vi.waitFor(() => expect(router.url).toBe('/account'));
    harness.detectChanges();
    expect(harness.routeNativeElement?.querySelector('h1')).not.toBeNull();
    expect(notice()).toBeNull();
  });

  it('shows nothing of one person to the next who signs in from another tab', async () => {
    await renderAccount(HOSTED);
    await TestBed.inject(AuthStateService).init();
    const next = { ...HOSTED, humanId: 'human-wren', identifier: 'wren@alpha.elohim.host' };
    vi.mocked(TestBed.inject(DoorwayAdminService).getAccount).mockReturnValue(of(next));
    localStorage.setItem(AUTH_TOKEN_KEY, 'wrens-jwt');
    globalThis.dispatchEvent(new StorageEvent('storage', { key: AUTH_TOKEN_KEY }));
    await vi.waitFor(() => {
      fixture.detectChanges();
      expect(testId('account-identifier')?.textContent).toContain('wren');
    });
    expect(fixture.nativeElement.textContent).not.toContain('stranger');
  });

  describe('the way to a person’s own node, when another tab signs someone else in', () => {
    const node = 'http://strangers-node.example';

    async function renderWithNode(): Promise<DoorwayAdminService> {
      await renderAccount(HOSTED);
      const admin = TestBed.inject(DoorwayAdminService);
      vi.mocked(admin.getPortalHostUrl).mockResolvedValue({
        reachable: true,
        hostUrl: node,
        allHosts: [],
      });
      vi.mocked(admin.mintSessionToken).mockResolvedValue({ sessionToken: 'code' } as never);
      await TestBed.inject(AuthStateService).init();
      await component.portalHost.load();
      fixture.detectChanges();
      return admin;
    }

    it('asks for a code only with the sign-in the node was found with', async () => {
      const admin = await renderWithNode();
      testId('portal-host-redirect')!.click();
      await settle();
      expect(admin.mintSessionToken).toHaveBeenCalledExactlyOnceWith('a-session-jwt');
      const target = new URL(globalThis.location.href);
      expect(target.origin).toBe(node);
      expect(target.searchParams.get('session_token')).toBe('code');
      // The node asks this doorway whose code it is, so it has to know which one.
      expect(target.searchParams.get('doorway_url')).toBe('https://doorway-alpha.elohim.host');
    });

    it('asks for none before the browser has told this tab', async () => {
      const admin = await renderWithNode();
      localStorage.setItem(AUTH_TOKEN_KEY, 'wrens-jwt');
      testId('portal-host-redirect')!.click();
      await settle();
      expect(admin.mintSessionToken).not.toHaveBeenCalled();
    });

    it.each<[string, Observable<AccountResponse>]>([
      ['cannot be read', throwError(() => new HttpErrorResponse({ status: 503 }))],
      ['is slow to arrive', NEVER],
      ['has the same humanId', of({ ...HOSTED, identifier: 'wren@alpha.elohim.host' })],
    ])('leaves nothing of this person on the page when the next account %s', async (_, answer) => {
      const admin = await renderWithNode();
      vi.mocked(admin.getAccount).mockReturnValue(answer);
      vi.mocked(admin.getPortalHostUrl).mockResolvedValue({ reachable: false, allHosts: [] });
      localStorage.setItem(AUTH_TOKEN_KEY, 'wrens-jwt');
      globalThis.dispatchEvent(new StorageEvent('storage', { key: AUTH_TOKEN_KEY }));
      await settle();
      await settle();
      expect(fixture.nativeElement.textContent).not.toContain('stranger');
      expect(testId('portal-host-redirect')).toBeNull();
    });
  });

  describe('the hosted-by-a-household strip', () => {
    it('names the hosting household and the date the hosting is promised until', async () => {
      await renderAccount({
        ...HOSTED,
        conductorId: 'conductor-alpha-1',
        hostedByHousehold: 'The Ellis Household',
        hostedCellGrantCid: 'uhCEkHostedCellGrantHandleThatIsNotAName0000',
        hostedCellValidUntil: '2026-10-11T00:00:00Z',
      });

      const household = testId('account-hosted-by-household');
      const until = testId('account-hosted-until');
      expect(household?.textContent?.trim()).toBe('The Ellis Household');
      expect(until?.textContent?.trim()).toBeTruthy();
      // Never the opaque notary handle for the promise.
      expect(household?.textContent?.trim()).not.toMatch(/^u[A-Za-z0-9_-]{40,}$/);
    });

    it('names the household, never the machine it runs on', async () => {
      await renderAccount({
        ...HOSTED,
        conductorId: 'conductor-alpha-1',
        hostedCellValidUntil: '2026-10-11T00:00:00Z',
      });

      // A conductor id is a MACHINE. The wire carries no household name here,
      // so the row is absent rather than standing in the machine's name —
      // `07-hosted-by-a-household.feature` asks for the name a person uses.
      expect(testId('account-hosted-by-household')).toBeNull();
      expect(testId('account-hosted-until')?.textContent?.trim()).toBeTruthy();
    });

    it('is absent — not blank — when the account response carries no hosting facts', async () => {
      await renderAccount(HOSTED);

      expect(testId('account-hosted-by-household')).toBeNull();
      expect(testId('account-hosted-until')).toBeNull();
    });

    it('shows only the promised-until row when the household is not yet named', async () => {
      await renderAccount({ ...HOSTED, hostedCellValidUntil: '2026-10-11T00:00:00Z' });

      expect(testId('account-hosted-by-household')).toBeNull();
      expect(testId('account-hosted-until')?.textContent?.trim()).toBeTruthy();
    });
  });
});

/**
 * The agency pipeline a hosted human actually sees
 * (genesis/a2o/features/auth/hosted-human/05-leaving.feature, "A newcomer creates
 * an account, is hosted as themselves, and closes it again").
 *
 * Two claims the household run 20260911T041337Z-faca0d95 measured RED at once:
 *
 *  1. ONE BAD INSTANT MUST NOT BLANK THE PAGE. Angular's `DatePipe` THROWS `NG02100` on
 *     a string it cannot parse, and a throw part-way through a template abandons
 *     everything below it. The a2o glue reads `.step` / `.step-label` and found NO steps
 *     at all, which is what a crashed render looks like from outside.
 *
 *  2. "HOSTED" IS THE STEP A HOSTED HUMAN IS AT. The story calls it "the first
 *     stage of agency"; the pipeline marks the stage the human is IN, not the
 *     next gate they could pass. This is the axis `agency-pipeline-coherence.feature`
 *     left open — 05-leaving, which is not @wip, decides it for the stage.
 */
describe('DoorwayAccountComponent — the agency pipeline a hosted human sees', () => {
  let fixture: ComponentFixture<DoorwayAccountComponent>;
  let originalLocation: Location;

  /** A freshly registered hosted human, exactly as `/auth/account` answers. */
  const FRESHLY_HOSTED: AccountResponse = {
    humanId: 'human-newcomer',
    agentPubKey: 'uhCAk-newcomer-hosted-key',
    identifier: 'newcomer@alpha.elohim.host',
    permissionLevel: 'AUTHENTICATED',
    storageBytes: 0,
    storageLimit: 104_857_600,
    storagePercent: 0,
    projectionQueries: 0,
    dailyQueryLimit: 1000,
    queriesPercent: 0,
    bandwidthBytes: 0,
    dailyBandwidthLimit: 524_288_000,
    bandwidthPercent: 0,
    conductorId: 'conductor-0',
    isSteward: false,
    keyExported: false,
    displayName: 'Newcomer',
    createdAt: '2026-09-11T04:36:34Z',
    lastLoginAt: '2026-09-11T04:36:34Z',
  };

  /** What the a2o glue reads: every `.step`, its label, and its classes. */
  function pipelineSteps(): { label: string; classes: string[] }[] {
    return [...fixture.nativeElement.querySelectorAll('.step')].map((step: HTMLElement) => ({
      label: step.querySelector<HTMLElement>('.step-label')?.textContent?.trim() ?? '',
      classes: [...step.classList],
    }));
  }

  async function renderAccount(account: AccountResponse): Promise<void> {
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      imports: [DoorwayAccountComponent],
      providers: [
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        {
          provide: DoorwayAdminService,
          useValue: {
            getAccount: vi.fn().mockReturnValue(of(account)),
            getPortalHostUrl: vi.fn().mockResolvedValue({ hostUrl: null }),
            mintSessionToken: vi.fn(),
            closeAccount: vi.fn(),
          },
        },
      ],
    });

    fixture = TestBed.createComponent(DoorwayAccountComponent);
    fixture.detectChanges();
    await settled();
    fixture.detectChanges();
  }

  beforeEach(() => {
    originalLocation = globalThis.location;
    Object.defineProperty(globalThis, 'location', {
      value: {
        href: 'https://doorway-alpha.elohim.host/threshold/account',
        origin: 'https://doorway-alpha.elohim.host',
        hostname: 'doorway-alpha.elohim.host',
      },
      writable: true,
      configurable: true,
    });
  });

  afterEach(() => {
    Object.defineProperty(globalThis, 'location', {
      value: originalLocation,
      writable: true,
      configurable: true,
    });
  });

  it('marks "Hosted" as the step a freshly hosted human is at', async () => {
    await renderAccount(FRESHLY_HOSTED);
    const steps = pipelineSteps();

    expect(steps.map(step => step.label)).toEqual([
      'Hosted',
      'Your own key',
      'Your own device',
      'Steward',
    ]);
    const hosted = steps.find(step => step.label === 'Hosted');
    expect(hosted?.classes).toContain('current');
    // Exactly one step is where the human IS.
    expect(steps.filter(step => step.classes.includes('current'))).toHaveLength(1);
  });

  it('marks no step after the current one completed', async () => {
    await renderAccount(FRESHLY_HOSTED);
    const steps = pipelineSteps();
    const current = steps.findIndex(step => step.classes.includes('current'));

    expect(current).toBeGreaterThanOrEqual(0);
    expect(steps.slice(current + 1).every(step => !step.classes.includes('completed'))).toBe(true);
  });

  it('still renders the page when the doorway sends an instant nobody can read', async () => {
    await renderAccount({
      ...FRESHLY_HOSTED,
      createdAt: 'last Tuesday',
      lastLoginAt: 'last Tuesday',
    });

    expect(pipelineSteps().map(step => step.label)).toContain('Hosted');
    // Everything below the bad row survives it.
    expect(fixture.nativeElement.querySelector('.gauge-grid')).not.toBeNull();
    expect(fixture.nativeElement.querySelector('.close-account')).not.toBeNull();
    // The unreadable instant is said to be unknown, not silently shown as blank.
    const text = (fixture.nativeElement.textContent ?? '').replaceAll(/\s+/g, ' ');
    expect(text).toMatch(/Member since\s*Not recorded/);
  });

  it('says that use is not measured instead of showing a zero nobody counted', async () => {
    await renderAccount(FRESHLY_HOSTED);
    const usage: string = fixture.nativeElement.querySelector('.usage-section').textContent;

    expect(usage).toContain('does not measure yet how much you use');
    expect(usage).toContain('Up to 100 MB');
    expect(usage).toContain('Up to 1,000 a day');
    expect(usage).not.toContain('%');
  });

  it('says so when the person’s own node could not be opened', async () => {
    localStorage.setItem(AUTH_TOKEN_KEY, 'a-session-jwt');
    onTestFinished(() => localStorage.removeItem(AUTH_TOKEN_KEY));
    await renderAccount(FRESHLY_HOSTED);
    const admin = TestBed.inject(DoorwayAdminService);
    vi.mocked(admin.getPortalHostUrl).mockResolvedValue({
      reachable: true,
      hostUrl: 'https://my-node.example',
      allHosts: ['https://my-node.example'],
    });
    vi.mocked(admin.mintSessionToken).mockRejectedValue(new HttpErrorResponse({ status: 503 }));
    await fixture.componentInstance.portalHost.load();
    fixture.detectChanges();
    const button: HTMLButtonElement = fixture.nativeElement.querySelector(
      '[data-testid="portal-host-redirect"]'
    );
    button.click();
    await settled();
    fixture.detectChanges();

    const card = button.closest('section');
    expect(card?.querySelector('[role="alert"]')?.textContent).toContain(
      "We couldn't open your node just now."
    );
    expect(button.textContent).toContain('Try again');
  });

  it('reads a hosted human’s promised-until date off the wire', async () => {
    await renderAccount({ ...FRESHLY_HOSTED, hostedCellValidUntil: '2026-10-11T04:36:33Z' });

    const until: HTMLElement | null = fixture.nativeElement.querySelector(
      '[data-testid="account-hosted-until"]'
    );
    expect(until?.textContent?.trim()).toBeTruthy();
  });
});
