import { provideHttpClient, withInterceptors } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { Location } from '@angular/common';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router } from '@angular/router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { authInterceptor } from '../../core/http/auth.interceptor';
import { IDENTITY_ELEMENTS } from '../../elements/identity-elements';
import { AuthStateService } from '../../services/auth-state.service';
import { AUTH_TOKEN_KEY } from '../../services/doorway-session-token.store';

import { ThresholdLoginComponent } from './threshold-login.component';

/** Let pending zone promises settle so the next HttpClient request is issued. */
const settle = () => new Promise<void>(resolve => setTimeout(resolve, 0));

/** AuthStateService as the component reads it. Nobody is signed in unless `signedIn` says so. */
function authStateStub(
  signedIn: { identifier: string; isSteward?: boolean; token?: string } | null = null
) {
  const isAuthenticated = signal(signedIn !== null);
  const signIn = signal(signedIn ? (signedIn.token ?? 'held-jwt') : null);
  return {
    storeToken: vi.fn((token: string) => {
      isAuthenticated.set(true);
      signIn.set(token);
      return true;
    }),
    init: vi.fn().mockResolvedValue(undefined),
    signIn,
    refresh: vi.fn().mockResolvedValue(undefined),
    isLoading: signal(false),
    isAuthenticated,
    isSteward: signal(signedIn?.isSteward ?? false),
    account: signal(signedIn ? { identifier: signedIn.identifier } : null),
    accountUnread: signal(false),
    sessionEnded: signal(false),
    accountGone: signal(false),
    endSession: vi.fn(),
    shownToken: vi.fn().mockReturnValue(signedIn ? (signedIn.token ?? 'held-jwt') : null),
  };
}

/** The browser shows a page again as it was left, after Back. */
const comeBack = () =>
  window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }));

/**
 * Steward portal-handoff contract (GAP-2c).
 *
 * When /auth/login reports a reachable portalHostUrl, the component mints a
 * single-use transfer code from the EXISTING GET /auth/session-token endpoint
 * (Bearer doorway JWT, 60s TTL, consumed exactly once) and redirects with that
 * code — the doorway JWT must NEVER ride a URL. The issuer origin rides along
 * as doorway_url so the portal's storage can redeem the code server-to-server
 * via GET {doorway_url}/auth/exchange-session. The portal-handoff deliberately
 * REUSES the session-transfer pair rather than minting a parallel mechanism.
 */
describe('ThresholdLoginComponent — steward portal-handoff', () => {
  let httpMock: HttpTestingController;
  let originalLocation: Location;
  let hrefSink: { href: string; origin: string; hostname: string };
  let mockAuthState: ReturnType<typeof authStateStub>;
  let mockRouter: { navigate: ReturnType<typeof vi.fn> };

  const AUTH_RESPONSE_STEWARD = {
    token: 'jwt-secret-never-in-url',
    humanId: 'human-matthew',
    agentPubKey: 'uhCAk-matthew',
    expiresAt: '2026-06-05T00:00:00Z',
    identifier: 'matthew',
    isSteward: true,
    portalHostUrl: 'https://matthew.steward.example/account',
  };

  function setup(params: Record<string, string> = {}): ThresholdLoginComponent {
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      imports: [ThresholdLoginComponent],
      providers: [
        provideHttpClient(withInterceptors([authInterceptor])),
        provideHttpClientTesting(),
        { provide: ActivatedRoute, useValue: { snapshot: { queryParams: params } } },
        { provide: Router, useValue: mockRouter },
        { provide: AuthStateService, useValue: mockAuthState },
        { provide: IDENTITY_ELEMENTS, useValue: () => Promise.resolve(false) },
      ],
    });
    httpMock = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(ThresholdLoginComponent);
    const component = fixture.componentInstance;
    fixture.detectChanges(); // ngOnInit → parseOAuthParams
    component.form.identifier = 'matthew';
    component.form.password = 'pw';
    return component;
  }

  beforeEach(() => {
    mockAuthState = authStateStub();
    mockRouter = { navigate: vi.fn().mockResolvedValue(true) };

    // Stub location so the client-driven redirect is observable and does not
    // navigate the jsdom page (same pattern as elohim-app's security pane spec).
    originalLocation = globalThis.location;
    hrefSink = {
      href: 'https://alpha.elohim.host/threshold/login',
      origin: 'https://alpha.elohim.host',
      hostname: 'alpha.elohim.host',
    };
    Object.defineProperty(globalThis, 'location', {
      value: hrefSink,
      writable: true,
      configurable: true,
    });
  });

  afterEach(() => {
    localStorage.clear();
    Object.defineProperty(globalThis, 'location', {
      value: originalLocation,
      writable: true,
      configurable: true,
    });
    httpMock.verify();
  });

  it('redirects a steward to the portal host with a MINTED code, never the JWT', async () => {
    // Someone else is still signed in here ("Use a different account").
    localStorage.setItem(AUTH_TOKEN_KEY, 'jwt-of-someone-else');
    const component = setup();
    const submit = component.onSubmit();

    httpMock.expectOne('/auth/login').flush(AUTH_RESPONSE_STEWARD);
    await settle(); // let the mint request fire

    const mint = httpMock.expectOne('/auth/session-token');
    expect(mint.request.method).toBe('GET');
    expect(mint.request.headers.get('Authorization')).toBe('Bearer jwt-secret-never-in-url');
    mint.flush({ sessionToken: 'minted-single-use-code', expiresAt: 1780000000 });

    await submit;

    const target = new URL(hrefSink.href);
    expect(target.origin + target.pathname).toBe('https://matthew.steward.example/account');
    expect(target.searchParams.get('session_token')).toBe('minted-single-use-code');
    expect(target.searchParams.get('doorway_url')).toBe('https://alpha.elohim.host');
    // The JWT must appear nowhere in the redirect URL.
    expect(hrefSink.href).not.toContain('jwt-secret-never-in-url');
  });

  it('preserves OAuth params (incl. scope) on the handoff redirect when present', async () => {
    const component = setup({
      client_id: 'elohim-app',
      redirect_uri: 'https://app.example/cb',
      response_type: 'code',
      state: 'xyz-state',
      scope: 'openid profile',
    });
    const submit = component.onSubmit();

    httpMock.expectOne('/auth/login').flush(AUTH_RESPONSE_STEWARD);
    await settle();
    httpMock
      .expectOne('/auth/session-token')
      .flush({ sessionToken: 'minted-code', expiresAt: 1780000000 });
    await submit;

    const target = new URL(hrefSink.href);
    expect(target.searchParams.get('client_id')).toBe('elohim-app');
    expect(target.searchParams.get('redirect_uri')).toBe('https://app.example/cb');
    expect(target.searchParams.get('response_type')).toBe('code');
    expect(target.searchParams.get('state')).toBe('xyz-state');
    expect(target.searchParams.get('scope')).toBe('openid profile');
  });

  it('falls through to local auth when the mint fails (login never blocked)', async () => {
    const component = setup();
    const submit = component.onSubmit();

    httpMock.expectOne('/auth/login').flush(AUTH_RESPONSE_STEWARD);
    await settle();
    httpMock
      .expectOne('/auth/session-token')
      .flush({ error: 'unavailable' }, { status: 503, statusText: 'Service Unavailable' });
    await submit;

    // No portal redirect happened — the JWT was never placed on a URL.
    expect(hrefSink.href).toBe('https://alpha.elohim.host/threshold/login');
    // The local (non-handoff) path completed instead.
    expect(mockAuthState.storeToken).toHaveBeenCalledWith('jwt-secret-never-in-url');
    expect(mockRouter.navigate).toHaveBeenCalledWith(['/account']);
  });

  it('non-steward login never touches the mint endpoint', async () => {
    const component = setup();
    const submit = component.onSubmit();

    httpMock
      .expectOne('/auth/login')
      .flush({ ...AUTH_RESPONSE_STEWARD, isSteward: false, portalHostUrl: undefined });
    await submit;

    httpMock.expectNone('/auth/session-token');
    expect(hrefSink.href).toBe('https://alpha.elohim.host/threshold/login');
    expect(mockAuthState.storeToken).toHaveBeenCalledWith('jwt-secret-never-in-url');
    expect(mockRouter.navigate).toHaveBeenCalledWith(['/account']);
  });
});

/**
 * Returning a person to the page that sent them here (authGuard's returnUrl) —
 * how the device approval page gets its person back after sign-in.
 */
describe('ThresholdLoginComponent — return to the page that asked', () => {
  let httpMock: HttpTestingController;
  let mockRouter: {
    navigate: ReturnType<typeof vi.fn>;
    navigateByUrl: ReturnType<typeof vi.fn>;
  };

  const AUTH_RESPONSE = {
    token: 'jwt',
    humanId: 'human-matthew',
    agentPubKey: 'uhCAk-matthew',
    expiresAt: '2026-06-05T00:00:00Z',
    identifier: 'matthew',
    isSteward: false,
  };
  const CONSENT_URL = '/consent/device?request=eyJhIjoxfQ';

  function setup(params: Record<string, string>) {
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      imports: [ThresholdLoginComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ActivatedRoute, useValue: { snapshot: { queryParams: params } } },
        { provide: Router, useValue: mockRouter },
        {
          provide: AuthStateService,
          useValue: authStateStub(),
        },
        { provide: IDENTITY_ELEMENTS, useValue: () => Promise.resolve(false) },
      ],
    });
    httpMock = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(ThresholdLoginComponent);
    fixture.detectChanges();
    const component = fixture.componentInstance;
    component.form.identifier = 'matthew';
    component.form.password = 'pw';
    return { fixture, component };
  }

  beforeEach(() => {
    mockRouter = {
      navigate: vi.fn().mockResolvedValue(true),
      navigateByUrl: vi.fn().mockResolvedValue(true),
    };
  });

  afterEach(() => httpMock.verify());

  it('brings the person back to the device approval page after signing in', async () => {
    const { component } = setup({ returnUrl: CONSENT_URL });
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/login').flush(AUTH_RESPONSE);
    await submit;

    expect(mockRouter.navigateByUrl).toHaveBeenCalledWith(CONSENT_URL);
    expect(mockRouter.navigate).not.toHaveBeenCalled();
  });

  it('says why sign-in is needed when a device is waiting, and nothing more', () => {
    const { fixture } = setup({ returnUrl: CONSENT_URL });
    const line = fixture.nativeElement.querySelector(
      '[data-testid="threshold-device-consent-context"]'
    );
    expect(line?.textContent?.trim()).toBe(
      'Sign in to review a device that is asking to act for you.'
    );
  });

  it('shows no device line for an ordinary sign-in', () => {
    const { fixture } = setup({});
    expect(
      fixture.nativeElement.querySelector('[data-testid="threshold-device-consent-context"]')
    ).toBeNull();
  });

  it('ignores a return target that would leave the app', async () => {
    const { component } = setup({ returnUrl: 'https://evil.example/' });
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/login').flush(AUTH_RESPONSE);
    await submit;

    expect(mockRouter.navigateByUrl).not.toHaveBeenCalled();
    expect(mockRouter.navigate).toHaveBeenCalledWith(['/account']);
  });

  it('explains an empty form instead of sending it', () => {
    const { fixture, component } = setup({});
    component.form.identifier = '';
    component.form.password = '';
    void component.onSubmit();
    fixture.detectChanges();

    const identifier: HTMLInputElement = fixture.nativeElement.querySelector('#identifier');
    expect(identifier.getAttribute('aria-invalid')).toBe('true');
    expect(identifier.getAttribute('aria-describedby')).toContain('identifier-error');
    expect(fixture.nativeElement.querySelector('#identifier-error')?.textContent).toContain(
      'Enter your username.'
    );
    httpMock.expectNone('/auth/login');
  });
});

/**
 * The witness trail takes the place of the waiting indicator after the person
 * clicks Sign in — never before, and it never holds navigation back.
 */
describe('ThresholdLoginComponent — witness trail while signing in', () => {
  let httpMock: HttpTestingController;
  let navigate: ReturnType<typeof vi.fn>;

  const AUTH_RESPONSE = {
    token: 'jwt',
    humanId: 'human-matthew',
    agentPubKey: 'uhCAk-matthew',
    expiresAt: '2026-06-05T00:00:00Z',
    identifier: 'matthew',
    isSteward: false,
  };

  /** `loader` stands in for the lazily loaded element bundle. */
  function setup(loader: () => Promise<boolean>) {
    navigate = vi.fn().mockResolvedValue(true);
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      imports: [ThresholdLoginComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ActivatedRoute, useValue: { snapshot: { queryParams: {} } } },
        { provide: Router, useValue: { navigate, navigateByUrl: vi.fn() } },
        {
          provide: AuthStateService,
          useValue: authStateStub(),
        },
        { provide: IDENTITY_ELEMENTS, useValue: loader },
      ],
    });
    httpMock = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(ThresholdLoginComponent);
    fixture.detectChanges();
    const component = fixture.componentInstance;
    component.form.identifier = 'matthew';
    component.form.password = 'pw';
    return { fixture, component };
  }

  const trailIn = (fixture: { nativeElement: HTMLElement }) =>
    fixture.nativeElement.querySelector('elohim-imagodei-witness-trail') as
      | (HTMLElement & { steps?: unknown })
      | null;

  afterEach(() => httpMock.verify());

  it('renders no trail before the person submits, and loads nothing', () => {
    const loader = vi.fn().mockResolvedValue(true);
    const { fixture, component } = setup(loader);

    expect(trailIn(fixture)).toBeNull();
    expect(component.trailSteps()).toBeNull();
    expect(loader).not.toHaveBeenCalled();
  });

  it('shows only the doorway checking the password while the request is in flight', async () => {
    const { fixture, component } = setup(() => Promise.resolve(true));
    const submit = component.onSubmit();
    await settle();
    fixture.detectChanges();

    const working = [
      {
        id: 'doorway-check',
        act: 'checked',
        relation: 'your-doorway',
        label: component.gatewayDomain(),
        state: 'working',
      },
    ];
    expect(component.trailSteps()).toEqual(working);
    expect(trailIn(fixture)?.steps).toEqual(working);
    expect(trailIn(fixture)?.getAttribute('layout')).toBe('list');
    expect(
      fixture.nativeElement.querySelector('[data-testid="threshold-submit"]').textContent
    ).toContain('Signing in…');

    httpMock.expectOne('/auth/login').flush(AUTH_RESPONSE);
    await submit;
    expect(component.trailSteps()).toEqual([{ ...working[0], state: 'done' }]);
  });

  it('takes the trail away when sign-in fails, so that the error is the only explanation', async () => {
    const { fixture, component } = setup(() => Promise.resolve(true));
    const submit = component.onSubmit();
    await settle();
    httpMock
      .expectOne('/auth/login')
      .flush({ error: 'Invalid credentials' }, { status: 401, statusText: 'Unauthorized' });
    await submit;
    fixture.detectChanges();

    expect(
      fixture.nativeElement.querySelector('[data-testid="threshold-error"]').textContent
    ).toContain('That name and password don’t match');
    expect(trailIn(fixture)).toBeNull();
  });

  it('shows nothing when the element has not loaded before the request finishes', async () => {
    const { fixture, component } = setup(() => new Promise<boolean>(() => undefined));
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/login').flush(AUTH_RESPONSE);
    await submit;
    fixture.detectChanges();

    expect(component.trailElementReady()).toBe(false);
    expect(trailIn(fixture)).toBeNull();
  });

  it.each([
    ['absent (never loads)', () => new Promise<boolean>(() => undefined)],
    ['present (loaded)', () => Promise.resolve(true)],
  ])('navigates as soon as sign-in succeeds with the element %s', async (_label, loader) => {
    const { component } = setup(loader);
    const submit = component.onSubmit();
    expect(navigate).not.toHaveBeenCalled();

    httpMock.expectOne('/auth/login').flush(AUTH_RESPONSE);
    await submit; // resolves the moment navigation is issued — nothing awaits the trail

    expect(navigate).toHaveBeenCalledTimes(1);
    expect(navigate).toHaveBeenCalledWith(['/account']);
  });

  it('sends one request even if the person clicks twice', async () => {
    const { component } = setup(() => Promise.resolve(true));
    const first = component.onSubmit();
    const second = component.onSubmit();
    httpMock.expectOne('/auth/login').flush(AUTH_RESPONSE);
    await Promise.all([first, second]);
  });
});

/**
 * Already signed in here: an app that sends a hosted human over gets one
 * deliberate click instead of a second password (06-reaching-the-app.feature,
 * "one deliberate click"). The click is the consent — nothing is authorized
 * before it — and the form stays one choice away.
 */
describe('ThresholdLoginComponent — continue as the person already signed in', () => {
  let httpMock: HttpTestingController;
  let originalLocation: Location;
  let originalFetch: typeof globalThis.fetch;
  let hrefSink: { href: string; origin: string; hostname: string };
  let fetchMock: ReturnType<typeof vi.fn>;

  const OAUTH = {
    client_id: 'elohim-app',
    redirect_uri: 'https://alpha.elohim.host/auth/callback',
    response_type: 'code',
    state: 'app-state',
  };

  function setup(
    params: Record<string, string>,
    signedIn: Parameters<typeof authStateStub>[0] = { identifier: 'linnet' }
  ) {
    TestBed.resetTestingModule();
    const authState = authStateStub(signedIn);
    TestBed.configureTestingModule({
      imports: [ThresholdLoginComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ActivatedRoute, useValue: { snapshot: { queryParams: params } } },
        { provide: Router, useValue: { navigate: vi.fn(), navigateByUrl: vi.fn() } },
        { provide: AuthStateService, useValue: authState },
        { provide: IDENTITY_ELEMENTS, useValue: () => Promise.resolve(false) },
      ],
    });
    httpMock = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(ThresholdLoginComponent);
    fixture.detectChanges();
    return { fixture, component: fixture.componentInstance, authState };
  }

  const el = (fixture: { nativeElement: HTMLElement }, testid: string) =>
    fixture.nativeElement.querySelector(`[data-testid="${testid}"]`) as HTMLElement | null;

  beforeEach(() => {
    originalLocation = globalThis.location;
    originalFetch = globalThis.fetch;
    hrefSink = {
      href: 'https://alpha.elohim.host/threshold/login',
      origin: 'https://alpha.elohim.host',
      hostname: 'alpha.elohim.host',
    };
    Object.defineProperty(globalThis, 'location', {
      value: hrefSink,
      writable: true,
      configurable: true,
    });
    fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: () =>
        Promise.resolve({ redirect_uri: `${OAUTH.redirect_uri}?code=c1&state=app-state` }),
    });
    globalThis.fetch = fetchMock as unknown as typeof globalThis.fetch;
  });

  afterEach(() => {
    Object.defineProperty(globalThis, 'location', {
      value: originalLocation,
      writable: true,
      configurable: true,
    });
    globalThis.fetch = originalFetch;
    httpMock.verify();
  });

  it('names who is signed in and asks for no password', () => {
    const { fixture } = setup(OAUTH);
    expect(el(fixture, 'threshold-continue-identifier')?.textContent?.trim()).toBe('linnet');
    expect(el(fixture, 'threshold-continue-submit')?.textContent).toContain('Continue to Elohim');
    expect(el(fixture, 'threshold-password')).toBeNull();
  });

  it('hands nothing to the app until the person clicks', () => {
    setup(OAUTH);
    expect(fetchMock).not.toHaveBeenCalled();
    expect(hrefSink.href).toBe('https://alpha.elohim.host/threshold/login');
  });

  it('the click authorizes with the held session and returns to the app', async () => {
    const { component } = setup(OAUTH, { identifier: 'linnet', token: 'held-session' });
    await component.onContinue();

    expect(fetchMock).toHaveBeenCalledTimes(1);
    const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    const target = new URL(url);
    expect(target.pathname).toBe('/auth/authorize');
    expect(target.searchParams.get('client_id')).toBe('elohim-app');
    expect(target.searchParams.get('state')).toBe('app-state');
    expect((init.headers as Record<string, string>)['Authorization']).toBe('Bearer held-session');
    expect(hrefSink.href).toBe(`${OAUTH.redirect_uri}?code=c1&state=app-state`);
    // The held session never rides a URL.
    expect(hrefSink.href).not.toContain('held-session');
  });

  it('sends nobody the page did not name, when another tab has signed someone else in', async () => {
    const { fixture, component, authState } = setup(OAUTH);
    authState.shownToken.mockReturnValue(null);
    authState.refresh.mockImplementation(() => {
      authState.account.set({ identifier: 'wren' });
      return Promise.resolve();
    });
    await component.onContinue();
    fixture.detectChanges();

    expect(fetchMock).not.toHaveBeenCalled();
    expect(el(fixture, 'threshold-continue-identifier')?.textContent?.trim()).toBe('wren');
    expect(el(fixture, 'threshold-error')?.textContent).toContain('Check the name');
  });

  it('offers the way on again, as whoever is signed in now, when the person comes Back', async () => {
    const { fixture, component, authState } = setup(OAUTH);
    await component.onContinue();
    fixture.detectChanges();
    expect(el(fixture, 'threshold-continue-submit')).toBeNull(); // on the way to the app

    authState.init.mockImplementation(async () => authState.account.set({ identifier: 'wren' }));
    comeBack();
    await settle();
    fixture.detectChanges();
    expect(el(fixture, 'threshold-continue-submit')).not.toBeNull();
    expect(el(fixture, 'threshold-continue-identifier')?.textContent?.trim()).toBe('wren');
  });

  it('a different account shows the form and keeps the request', () => {
    const { fixture, component } = setup(OAUTH);
    el(fixture, 'threshold-use-another-account')?.click();
    fixture.detectChanges();

    expect(el(fixture, 'threshold-continue')).toBeNull();
    expect(el(fixture, 'threshold-password')).not.toBeNull();
    expect(component.oauthParams()?.state).toBe('app-state');
    expect(fetchMock).not.toHaveBeenCalled();
  });

  // The doorway answers a sign-in that has ended with a redirect, not with a 401.
  it('a lapsed session falls back to the form and says why', async () => {
    fetchMock.mockResolvedValueOnce({ ok: false, status: 0, type: 'opaqueredirect' });
    const { fixture, component, authState } = setup(OAUTH);
    authState.endSession.mockImplementation(() => {
      authState.isAuthenticated.set(false);
      authState.sessionEnded.set(true);
    });
    await component.onContinue();
    fixture.detectChanges();

    expect((fetchMock.mock.calls[0] as [string, RequestInit])[1].redirect).toBe('manual');
    expect(el(fixture, 'threshold-session-ended')?.textContent).toContain('Sign in again');
    expect(el(fixture, 'threshold-password')).not.toBeNull();
  });

  it('says that the account is gone, not that the sign-in ended', () => {
    const { fixture, authState } = setup(OAUTH, null);
    authState.sessionEnded.set(true);
    authState.accountGone.set(true);
    fixture.detectChanges();
    expect(el(fixture, 'threshold-session-ended')?.textContent?.trim()).toBe(
      'This doorway no longer has the account you were signed in to. You can sign in with another account, or create one.'
    );
  });

  it('keeps the offer, and does not blame the session, when the doorway is out of reach', async () => {
    fetchMock.mockRejectedValueOnce(new TypeError('Failed to fetch'));
    const { fixture, component, authState } = setup(OAUTH);
    await component.onContinue();
    fixture.detectChanges();

    expect(el(fixture, 'threshold-error')?.textContent).toContain('couldn’t reach your doorway');
    expect(el(fixture, 'threshold-continue-submit')).not.toBeNull();
    expect(authState.endSession).not.toHaveBeenCalled();
  });

  it('stops offering when the doorway refuses the app itself', async () => {
    fetchMock.mockResolvedValueOnce({ ok: false, status: 400 });
    const { fixture, component } = setup(OAUTH);
    await component.onContinue();
    fixture.detectChanges();

    expect(el(fixture, 'threshold-unknown-app')?.textContent).toContain('doesn’t know the app');
    expect(el(fixture, 'threshold-continue-submit')).toBeNull();
    expect(el(fixture, 'threshold-password')).toBeNull();
  });

  it.each([
    ['signed in', { identifier: 'linnet' }],
    ['signed out', null],
  ])('offers an app it has no name for nothing to someone %s', (_who, signedIn) => {
    const { fixture } = setup({ ...OAUTH, client_id: 'evil-app' }, signedIn);
    expect(el(fixture, 'threshold-unknown-app')).not.toBeNull();
    expect(el(fixture, 'threshold-continue-submit')).toBeNull();
    expect(el(fixture, 'threshold-password')).toBeNull();
    expect((fixture.nativeElement as HTMLElement).textContent).not.toContain('evil-app');
  });

  it('offers their account, not an empty form, when no app is asking', () => {
    const { fixture } = setup({});
    expect(el(fixture, 'threshold-signed-in')?.textContent).toContain('linnet');
    expect(el(fixture, 'threshold-password')).toBeNull();

    el(fixture, 'threshold-use-another-account')?.click();
    fixture.detectChanges();
    expect(el(fixture, 'threshold-password')).not.toBeNull();
  });

  it('asks for the password again when a device approval sent them', () => {
    const { fixture } = setup({ returnUrl: '/consent/device?request=eyJhIjoxfQ' });
    expect(el(fixture, 'threshold-password')).not.toBeNull();
  });

  it('makes no offer when nobody is signed in here', () => {
    const { fixture } = setup(OAUTH, null);
    expect(el(fixture, 'threshold-continue')).toBeNull();
    expect(el(fixture, 'threshold-password')).not.toBeNull();
  });

  it('makes no offer to a steward, whose own portal answers for their key', () => {
    const { fixture } = setup(OAUTH, { identifier: 'matthew', isSteward: true });
    expect(el(fixture, 'threshold-continue')).toBeNull();
    expect(el(fixture, 'threshold-password')).not.toBeNull();
  });
});

/**
 * A person may type "ada" or the whole address. A whole address used to leave a button
 * that did nothing, and typed quickly it was sent with letters missing.
 */
describe('ThresholdLoginComponent — what a person types, and what they are told', () => {
  let httpMock: HttpTestingController;
  let originalLocation: Location;
  const navigate = vi.fn();
  const SESSION = {
    token: 'jwt',
    humanId: 'h',
    agentPubKey: 'k',
    expiresAt: 1,
    identifier: 'ada@alpha.elohim.host',
    isSteward: false,
  };
  const DOORWAYS = {
    self_id: 'alpha',
    total: 2,
    doorways: [
      { id: 'alpha', url: 'https://doorway-alpha.elohim.host', tier: '', capabilities: [] },
      { id: 'apex', url: 'https://doorway.example', tier: '', capabilities: [] },
    ],
  };

  const listing = (urls: string[]) => ({
    self_id: null,
    total: urls.length,
    doorways: urls.map(url => ({ id: url, url, tier: '', capabilities: [] })),
  });

  function setup(params: Record<string, string> = {}) {
    navigate.mockReset();
    TestBed.resetTestingModule();
    const authState = authStateStub();
    TestBed.configureTestingModule({
      imports: [ThresholdLoginComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ActivatedRoute, useValue: { snapshot: { queryParams: params } } },
        { provide: Router, useValue: { navigate, navigateByUrl: vi.fn() } },
        { provide: AuthStateService, useValue: authState },
        { provide: IDENTITY_ELEMENTS, useValue: () => Promise.resolve(false) },
      ],
    });
    httpMock = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(ThresholdLoginComponent);
    document.body.append(fixture.nativeElement as HTMLElement);
    fixture.detectChanges();
    const page = fixture.nativeElement as HTMLElement;
    return { fixture, component: fixture.componentInstance, page, authState };
  }

  /** Type as a person does: one input event for each letter. */
  function type(page: HTMLElement, id: string, text: string) {
    const input = page.querySelector<HTMLInputElement>(`#${id}`)!;
    for (const letter of text) {
      input.value += letter;
      input.dispatchEvent(new Event('input'));
    }
    return input;
  }

  beforeEach(() => {
    originalLocation = globalThis.location;
    Object.defineProperty(globalThis, 'location', {
      value: {
        href: 'https://alpha.elohim.host/threshold/login',
        origin: 'https://alpha.elohim.host',
        hostname: 'alpha.elohim.host',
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
    httpMock.verify();
  });

  afterEach(() => vi.useRealTimers());

  it('signs in with a whole address typed letter by letter', async () => {
    const { fixture, page } = setup();
    await settle(); // ngModel writes its first value after the page is drawn
    const field = type(page, 'identifier', 'ada@alpha.elohim.host');
    type(page, 'password', 'pw');
    fixture.detectChanges();
    await fixture.whenStable();
    expect(field.value).toBe('ada@alpha.elohim.host');

    page.querySelector<HTMLButtonElement>('[data-testid="threshold-submit"]')!.click();
    const sent = httpMock.expectOne('/auth/login');
    expect((sent.request.body as { identifier: string }).identifier).toBe('ada');
    sent.flush(SESSION);
    await settle();
    expect(navigate).toHaveBeenCalledWith(['/account']);
  });

  it('fills in only the name from an address the app passed on', () => {
    const { component } = setup({ login_hint: 'ada@alpha.elohim.host' });
    expect(component.form.identifier).toBe('ada');
  });

  it('leads to the doorway an address belongs to, and sends no password here', async () => {
    const { component, page } = setup();
    component.form = { identifier: 'ada@doorway.example', password: 'pw' };
    const submit = component.onSubmit();
    httpMock.expectOne('/api/v1/federation/doorways').flush(DOORWAYS);
    await submit;

    httpMock.expectNone('/auth/login');
    expect(
      page.querySelector<HTMLAnchorElement>('[data-testid="threshold-other-doorway"]')?.href
    ).toBe('https://doorway.example/threshold/login?login_hint=ada');
    expect(document.activeElement?.id).toBe('identifier');
  });

  it.each([
    ['the doorway at that very address', ['https://doorway-wren.example', 'https://wren.example']],
    ['the only one that claims it, by its real address', ['https://doorway-wren.example']],
  ])('leads to %s', async (_what, urls) => {
    const { component, page } = setup();
    component.form = { identifier: 'ada@wren.example', password: 'pw' };
    const submit = component.onSubmit();
    httpMock.expectOne('/api/v1/federation/doorways').flush(listing(urls));
    await submit;

    const link = page.querySelector<HTMLAnchorElement>('[data-testid="threshold-other-doorway"]');
    const real = new URL(urls[urls.length - 1]);
    expect(new URL(link!.href).host).toBe(real.host);
    expect(link!.textContent.trim()).toBe(`Sign in at ${real.host}`);
  });

  it('does not choose between two doorways that claim the same accounts', async () => {
    const { component, page } = setup();
    component.form = { identifier: 'ada@wren.example', password: 'pw' };
    const submit = component.onSubmit();
    httpMock
      .expectOne('/api/v1/federation/doorways')
      .flush(listing(['https://doorway-wren.example', 'https://doorway-wren.example:8443']));
    await submit;
    expect(page.querySelector('[data-testid="threshold-other-doorway"]')).toBeNull();
    expect(page.textContent).toContain('More than one doorway says it keeps accounts at');
  });

  it('forgets what it learned about a name once the person has typed another', async () => {
    const { fixture, component, page } = setup({ login_hint: 'ada@doorway.example' });
    const lookup = httpMock.expectOne('/api/v1/federation/doorways');
    component.form = { identifier: 'ada', password: 'pw' };
    lookup.flush(DOORWAYS);
    await settle();
    fixture.detectChanges();
    expect(page.querySelector('[data-testid="threshold-other-doorway"]')).toBeNull();

    const submit = component.onSubmit();
    httpMock.expectOne('/auth/login').flush(SESSION);
    await submit;
    expect(navigate).toHaveBeenCalledWith(['/account']);
  });

  // The app is waiting for an answer from this doorway, and can use no other's.
  it("never hands an app's request to another doorway, and says where to choose it", async () => {
    const app = { client_id: 'elohim-app', state: 's1', redirect_uri: 'https://app.example/cb' };
    const { component, page } = setup(app);
    component.form = { identifier: 'ada@doorway.example', password: 'pw' };
    const submit = component.onSubmit();
    httpMock.expectOne('/api/v1/federation/doorways').flush(DOORWAYS);
    await submit;

    httpMock.expectNone('/auth/login');
    expect(page.querySelector('#identifier-error')?.textContent?.trim()).toBe(
      'That account lives at doorway.example. Use your browser’s Back button to return to Elohim, then choose doorway.example there.'
    );
    for (const link of page.querySelectorAll('a')) {
      const there = new URL(link.getAttribute('href')!, 'https://alpha.elohim.host');
      expect(there.origin).toBe('https://alpha.elohim.host');
    }
  });

  it('says it is looking for a doorway while it looks', async () => {
    const { fixture, component, page } = setup();
    const button = page.querySelector('[data-testid="threshold-submit"]')!;
    const status = page.querySelector('form [role="status"]');
    expect(status?.textContent?.trim()).toBe('');

    component.form = { identifier: 'ada@doorway.example', password: 'pw' };
    const submit = component.onSubmit();
    fixture.detectChanges();
    expect(button.textContent?.trim()).toBe('Looking for your doorway…');
    expect(status?.textContent?.trim()).toBe('Looking for your doorway…');

    void component.onSubmit(); // a second press asks nothing new
    httpMock.expectOne('/api/v1/federation/doorways').flush(DOORWAYS);
    await submit;
    fixture.detectChanges();
    expect(button.textContent?.trim()).toBe('Sign in');
    expect(status?.textContent?.trim()).toBe('');
  });

  it('signs in with a corrected name without waiting for the look-up of the old one', async () => {
    const { fixture, component, page } = setup();
    await settle();
    const field = type(page, 'identifier', 'ada@doorway.example');
    type(page, 'password', 'pw');
    const first = component.onSubmit();
    const lookup = httpMock.expectOne('/api/v1/federation/doorways');

    field.value = '';
    type(page, 'identifier', 'wren');
    const second = component.onSubmit();
    const sent = httpMock.expectOne('/auth/login');
    expect((sent.request.body as { identifier: string }).identifier).toBe('wren');

    lookup.flush(DOORWAYS);
    await first;
    fixture.detectChanges();
    expect(page.querySelector('[data-testid="threshold-other-doorway"]')).toBeNull();
    sent.flush(SESSION);
    await second;
    expect(navigate).toHaveBeenCalledWith(['/account']);
  });

  it('stops waiting for a list of doorways that never comes, and says so', async () => {
    vi.useFakeTimers();
    const { component, page } = setup();
    component.form = { identifier: 'ada@doorway.example', password: 'pw' };
    const submit = component.onSubmit();
    httpMock.expectOne('/api/v1/federation/doorways');
    await vi.advanceTimersByTimeAsync(10_000);
    await submit;

    expect(page.querySelector('#identifier-error')?.textContent).toContain(
      'We couldn’t look for a doorway at doorway.example just now.'
    );
    expect(document.activeElement?.id).toBe('identifier');
  });

  it('forgets the last name with it when the person chooses a different account', async () => {
    const { fixture, component, page } = setup({ login_hint: 'ada@doorway.example' });
    httpMock.expectOne('/api/v1/federation/doorways').flush(DOORWAYS);
    await settle();
    component.useAnotherAccount();
    fixture.detectChanges();
    expect(page.querySelector('#identifier-error')).toBeNull();
    expect(page.querySelector('#identifier')?.getAttribute('aria-invalid')).toBeNull();
  });

  it('makes no link from an address no listed doorway answers for', async () => {
    const { fixture, page } = setup({ login_hint: 'ada@evil.example' });
    httpMock.expectOne('/api/v1/federation/doorways').flush(DOORWAYS);
    await settle();
    fixture.detectChanges();
    expect(page.textContent).toContain('We don’t know a doorway at evil.example.');
    expect(page.innerHTML).not.toContain('//evil.example');
  });

  it.each([
    ['an empty form', '', '', 'identifier'],
    ['a name with spaces', 'ada lovelace', 'pw', 'identifier'],
    ['no password', 'ada', '', 'password'],
  ])('takes the person to the field to correct: %s', async (_what, identifier, password, field) => {
    const { component, page } = setup();
    component.form = { identifier, password };
    await component.onSubmit();
    httpMock.expectNone('/auth/login');
    expect(document.activeElement?.id).toBe(field);
    expect(page.querySelector(`#${field}-error`)?.textContent?.trim()).toBeTruthy();
  });

  it('does not hang when the account cannot be read after a correct password', async () => {
    const { fixture, component, page, authState } = setup();
    authState.refresh.mockImplementation(() => {
      authState.isAuthenticated.set(true);
      authState.accountUnread.set(true);
      return Promise.resolve();
    });
    component.form = { identifier: 'ada', password: 'pw' };
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/login').flush(SESSION);
    await submit;
    fixture.detectChanges();

    expect(navigate).not.toHaveBeenCalled();
    expect(page.textContent).toContain('You are signed in, but we couldn’t load your account.');

    authState.refresh.mockImplementation(() => {
      authState.accountUnread.set(false);
      return Promise.resolve();
    });
    page.querySelector<HTMLButtonElement>('[data-testid="threshold-retry"]')!.click();
    await settle();
    expect(navigate).toHaveBeenCalledWith(['/account']);
  });

  it('says so when this browser does not let the page keep the sign-in', async () => {
    const { component, page, authState } = setup();
    authState.storeToken.mockReturnValue(false);
    component.form = { identifier: 'ada', password: 'pw' };
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/login').flush(SESSION);
    await submit;
    expect(component.busy()).toBe(false);
    expect(page.querySelector('[role="alert"]')?.textContent).toContain('Your password is right');
  });

  it('goes back to the form when another tab signs out before the account is read', async () => {
    const { component, page, authState } = setup();
    authState.refresh.mockImplementation(async () => authState.isAuthenticated.set(false));
    component.form = { identifier: 'ada', password: 'pw' };
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/login').flush(SESSION);
    await submit;
    expect(navigate).not.toHaveBeenCalled();
    expect(component.busy()).toBe(false);
    expect(page.querySelector('[role="alert"]')?.textContent).toContain('signed out here');
  });

  it('lets the next password typed take the place of a refused one', async () => {
    const { component, page } = setup();
    component.form = { identifier: 'ada', password: 'wrong' };
    await settle();
    page.querySelector<HTMLInputElement>('#password')!.value = 'wrong';
    const submit = component.onSubmit();
    httpMock
      .expectOne('/auth/login')
      .flush({ error: 'no' }, { status: 401, statusText: 'Unauthorized' });
    await submit;
    const field = document.activeElement as HTMLInputElement;
    expect(field.id).toBe('password');
    expect([field.selectionStart, field.selectionEnd]).toEqual([0, 'wrong'.length]);
  });

  it('keeps the page and the name a person came with when they go to create an account', () => {
    const { page } = setup({
      returnUrl: '/consent/device?request=eyJhIjoxfQ',
      login_hint: 'ada',
    });
    for (const link of ['threshold-register-link', 'threshold-different-doorway-hint']) {
      const href = page.querySelector(`[data-testid="${link}"]`)?.getAttribute('href') ?? '';
      const carried = new URL(href, 'https://alpha.elohim.host').searchParams;
      expect(carried.get('returnUrl')).toBe('/consent/device?request=eyJhIjoxfQ');
      expect(carried.get('login_hint')).toBe('ada');
    }
  });

  // The page has a link back to an app on this same origin only.
  it.each([
    ['https://alpha.elohim.host/auth/callback', 'Go back to Elohim and choose your doorway there.'],
    [
      'https://app.example/auth/callback',
      'Use your browser’s Back button to return to Elohim, then choose your doorway there.',
    ],
  ])('tells someone with an account elsewhere how to choose it: %s', (redirect_uri, how) => {
    const { page } = setup({ client_id: 'elohim-app', state: 's', redirect_uri });
    const hint = page.querySelector('#identifier-hint')?.textContent?.replace(/\s+/g, ' ').trim();
    expect(hint).toContain(`Account somewhere else? ${how}`);
    expect(page.querySelector('[data-testid="threshold-different-doorway-hint"]')).toBeNull();
  });

  it('links back to the app only on this same origin', () => {
    const app = (redirect_uri: string) => ({ client_id: 'elohim-app', state: 's', redirect_uri });
    const back = (page: HTMLElement) => page.querySelector('[data-testid="threshold-back-to-app"]');
    expect(back(setup(app('https://alpha.elohim.host/auth/callback')).page)).not.toBeNull();
    expect(back(setup(app('https://evil.example/auth/callback')).page)).toBeNull();
  });
});

/**
 * When the app is on another origin its host stands beside its name, and the person goes there
 * by pressing a button that says so.
 */
describe('ThresholdLoginComponent — an app at another host', () => {
  let httpMock: HttpTestingController;
  let originalLocation: Location;
  let originalFetch: typeof globalThis.fetch;
  let hrefSink: { href: string; origin: string; hostname: string };
  let fetchMock: ReturnType<typeof vi.fn>;

  const HERE = 'https://doorway-alpha.elohim.host/threshold/login';
  const ask = (redirect_uri: string) => ({ client_id: 'elohim-app', state: 's1', redirect_uri });
  const ELSEWHERE = ask('https://app.example:8443/auth/callback');

  function setup(
    params: Record<string, string>,
    signedIn: Parameters<typeof authStateStub>[0] = null,
    handedOver: Record<string, unknown> = {}
  ) {
    TestBed.resetTestingModule();
    const history = {
      getState: () => handedOver,
      path: () => '/login',
      replaceState: (_path: string, _query: string, state: typeof handedOver) =>
        (handedOver = state),
    };
    const authState = authStateStub(signedIn);
    TestBed.configureTestingModule({
      imports: [ThresholdLoginComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ActivatedRoute, useValue: { snapshot: { queryParams: params } } },
        { provide: Router, useValue: { navigate: vi.fn(), navigateByUrl: vi.fn() } },
        { provide: Location, useValue: history },
        { provide: AuthStateService, useValue: authState },
        { provide: IDENTITY_ELEMENTS, useValue: () => Promise.resolve(false) },
      ],
    });
    httpMock = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(ThresholdLoginComponent);
    const page = fixture.nativeElement as HTMLElement;
    document.body.append(page);
    fixture.detectChanges();
    const words = (selector: string) =>
      page.querySelector(selector)?.textContent?.replace(/\s+/g, ' ').trim();
    return { fixture, component: fixture.componentInstance, authState, page, words };
  }

  /** Give a right password; the doorway then says who that is. */
  async function signIn(at: ReturnType<typeof setup>, isSteward = false) {
    at.authState.refresh.mockImplementation(() => {
      at.authState.account.set({ identifier: 'ada@alpha.elohim.host' });
      at.authState.isSteward.set(isSteward);
      at.authState.shownToken.mockReturnValue('jwt');
      return Promise.resolve();
    });
    at.component.form = { identifier: 'ada', password: 'pw' };
    const submit = at.component.onSubmit();
    httpMock.expectOne('/auth/login').flush({ token: 'jwt', isSteward });
    await submit;
    at.fixture.detectChanges();
  }

  beforeEach(() => {
    originalLocation = globalThis.location;
    originalFetch = globalThis.fetch;
    hrefSink = { href: HERE, origin: new URL(HERE).origin, hostname: new URL(HERE).hostname };
    Object.defineProperty(globalThis, 'location', {
      value: hrefSink,
      writable: true,
      configurable: true,
    });
    fetchMock = vi.fn((url: string) => {
      const back = new URL(url).searchParams.get('redirect_uri');
      return Promise.resolve({
        ok: true,
        json: () => Promise.resolve({ redirect_uri: `${back}?code=c1` }),
      });
    });
    globalThis.fetch = fetchMock as unknown as typeof globalThis.fetch;
  });

  afterEach(() => {
    Object.defineProperty(globalThis, 'location', {
      value: originalLocation,
      writable: true,
      configurable: true,
    });
    globalThis.fetch = originalFetch;
    httpMock.verify();
  });

  it('names the host above the form and on the button that goes there', () => {
    expect(setup(ELSEWHERE).words('.oauth-info')).toBe(
      'Sign in to continue to Elohim at app.example:8443.'
    );
    const { words } = setup(ELSEWHERE, { identifier: 'ada' });
    expect(words('[data-testid="threshold-continue-submit"]')).toBe(
      'Continue to Elohim at app.example:8443'
    );
    expect(words('h1')).toBe('Continue to Elohim at app.example:8443');
  });

  it.each([
    ['https://alpha.elohim.host.app.example/cb', 'alpha.elohim.host.app.example'],
    ['https://alpha.elohim.host@app.example/cb', 'app.example'],
    ['https://alpha.elohim.host/auth/callback', 'alpha.elohim.host'],
  ])('names the host the browser would open for %s', (address, host) => {
    const { words } = setup(ask(address), { identifier: 'ada' });
    expect(words('[data-testid="threshold-continue-submit"]')).toBe(
      `Continue to Elohim at ${host}`
    );
  });

  it.each([
    ['a person hosted here', false],
    ['a steward whose own portal is out of reach', true],
  ])('asks %s before it leaves for that host, after a password too', async (_who, isSteward) => {
    const at = setup(ELSEWHERE);
    await signIn(at, isSteward);
    expect(fetchMock).not.toHaveBeenCalled();
    expect(hrefSink.href).toBe(HERE);
    expect(at.words('[data-testid="threshold-continue-identifier"]')).toBe('ada@alpha.elohim.host');

    const button = at.page.querySelector<HTMLButtonElement>(
      '[data-testid="threshold-continue-submit"]'
    )!;
    expect(button.textContent).toContain('app.example:8443');
    expect(document.activeElement).toBe(button);
    button.click();
    await settle();
    expect(hrefSink.href).toBe('https://app.example:8443/auth/callback?code=c1');
  });

  it('asks a steward for their password again once the sign-in is not the one they gave', async () => {
    const at = setup(ELSEWHERE);
    await signIn(at, true);
    expect(at.page.querySelector('[data-testid="threshold-continue-submit"]')).not.toBeNull();
    at.authState.signIn.set('made-in-another-tab');
    at.fixture.detectChanges();
    expect(at.page.querySelector('[data-testid="threshold-continue-submit"]')).toBeNull();
    expect(at.page.querySelector('#password')).not.toBeNull();
  });

  it('says that a new account is ready, and puts the person at the button that goes on', () => {
    const { page } = setup(ELSEWHERE, { identifier: 'ada' }, { accountReady: true });
    const [first, second] = page.querySelectorAll('[data-testid="threshold-continue"] p');
    expect(first.textContent?.trim()).toBe('Your account is ready.');
    expect(second.textContent).toContain('Signed in as');
    expect(document.activeElement).toBe(
      page.querySelector('[data-testid="threshold-continue-submit"]')
    );
    expect(setup(ELSEWHERE, { identifier: 'ada' }).page.textContent).not.toContain('is ready');
  });

  it('goes straight on after a password when the app is on this same origin', async () => {
    const at = setup(ask('https://doorway-alpha.elohim.host/auth/callback'));
    expect(at.words('.oauth-info')).toBe('Sign in to continue to Elohim.');
    await signIn(at);
    expect(hrefSink.href).toBe('https://doorway-alpha.elohim.host/auth/callback?code=c1');
  });

  it.each([
    ['another kind of address', 'mailto:ada@app.example'],
    ['no address', 'https://'],
    ['an address no browser writes', 'https:app.example/cb'],
  ])('offers no way on, and asks for no password, for %s', (_what, address) => {
    for (const signedIn of [null, { identifier: 'ada' }]) {
      const { page, words } = setup(ask(address), signedIn);
      expect(words('[role="alert"]')).toContain('didn’t give a web page to take you back to');
      expect(page.querySelector('button')).toBeNull();
      expect(page.querySelector('#password')).toBeNull();
    }
  });
});
