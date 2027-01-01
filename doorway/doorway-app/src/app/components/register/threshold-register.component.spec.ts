import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router } from '@angular/router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { AuthStateService } from '../../services/auth-state.service';

import { ThresholdRegisterComponent } from './threshold-register.component';

function authStateStub(identifier: string | null = null) {
  return {
    storeToken: vi.fn().mockReturnValue(true),
    refresh: vi.fn().mockResolvedValue(undefined),
    init: vi.fn().mockResolvedValue(undefined),
    isLoading: signal(false),
    isAuthenticated: signal(identifier !== null),
    account: signal(identifier ? { identifier } : null),
    storedToken: vi.fn().mockReturnValue(null),
  };
}

/**
 * Registration wire-shape contract.
 *
 * doorway's `RegisterRequest` is `#[serde(rename_all = "camelCase")]`
 * (doorway-service/src/routes/auth_routes.rs). Unknown keys deserialize into
 * serde defaults SILENTLY — so a snake_case body posted a Display Name the
 * doorway never saw, and the new profile was named after the identifier's
 * local-part instead. These tests pin the camelCase body so that regression
 * cannot return unnoticed.
 */
describe('ThresholdRegisterComponent — /auth/register wire shape', () => {
  let httpMock: HttpTestingController;
  let originalLocation: Location;
  let locationSink: { href: string; origin: string; hostname: string };
  let mockAuthState: ReturnType<typeof authStateStub>;
  let mockRouter: { navigate: ReturnType<typeof vi.fn>; navigateByUrl: ReturnType<typeof vi.fn> };
  let page: HTMLElement;

  const AUTH_RESPONSE = {
    token: 'issued-token',
    humanId: 'human-ada',
    agentPubKey: 'uhCAk-ada',
    expiresAt: '2026-06-05T00:00:00Z',
    identifier: 'ada@alpha.elohim.host',
    isSteward: false,
  };

  function setup(params: Record<string, string> = {}): ThresholdRegisterComponent {
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      imports: [ThresholdRegisterComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: ActivatedRoute, useValue: { snapshot: { queryParams: params } } },
        { provide: Router, useValue: mockRouter },
        { provide: AuthStateService, useValue: mockAuthState },
      ],
    });
    httpMock = TestBed.inject(HttpTestingController);
    const fixture = TestBed.createComponent(ThresholdRegisterComponent);
    const component = fixture.componentInstance;
    page = fixture.nativeElement as HTMLElement;
    document.body.append(page);
    fixture.detectChanges();
    return component;
  }

  beforeEach(() => {
    mockAuthState = authStateStub();
    mockRouter = {
      navigate: vi.fn().mockResolvedValue(true),
      navigateByUrl: vi.fn().mockResolvedValue(true),
    };

    originalLocation = globalThis.location;
    locationSink = {
      href: 'https://doorway-alpha.elohim.host/threshold/register',
      origin: 'https://doorway-alpha.elohim.host',
      hostname: 'doorway-alpha.elohim.host',
    };
    Object.defineProperty(globalThis, 'location', {
      value: locationSink,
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

  it('posts camelCase keys so the typed Display Name actually reaches the doorway', async () => {
    const component = setup();
    component.form.displayName = 'Ada Lovelace';
    component.form.email = 'ada';
    component.form.password = 'a-long-enough-secret';
    component.form.confirmPassword = 'a-long-enough-secret';

    const submit = component.onSubmit();
    const req = httpMock.expectOne('/auth/register');

    expect(req.request.method).toBe('POST');
    const body = req.request.body as Record<string, unknown>;

    expect(body['displayName']).toBe('Ada Lovelace');
    expect(body['identifierType']).toBe('email');
    expect(body['identifier']).toBe('ada');
    expect(Object.keys(body).sort()).toEqual([
      'agentPubKey',
      'displayName',
      'humanId',
      'identifier',
      'identifierType',
      'password',
    ]);

    // The snake_case shape serde silently discards must never come back.
    for (const dropped of ['display_name', 'identifier_type', 'human_id', 'agent_pub_key']) {
      expect(body[dropped]).toBeUndefined();
    }

    req.flush(AUTH_RESPONSE);
    await submit;

    expect(mockRouter.navigate).toHaveBeenCalledWith(['/account'], {
      state: { accountReady: true },
    });
  });

  it('never shows a "creating your identity" step — the doorway creates it inside /auth/register', async () => {
    const component = setup();
    component.form.displayName = 'Ada Lovelace';
    component.form.email = 'ada';
    component.form.password = 'a-long-enough-secret';
    component.form.confirmPassword = 'a-long-enough-secret';

    const submit = component.onSubmit();

    // The only in-flight state is the real one: the HTTP call now pending.
    expect(component.state()).toBe('registering');

    httpMock.expectOne('/auth/register').flush(AUTH_RESPONSE);
    await submit;
  });

  function fill(component: ThresholdRegisterComponent, changes: Partial<typeof component.form>) {
    component.form = {
      displayName: 'Ada Lovelace',
      email: 'ada',
      password: 'a-long-enough-secret',
      confirmPassword: 'a-long-enough-secret',
      ...changes,
    };
  }

  it('sends the name alone when a person types their whole address here', async () => {
    const component = setup();
    fill(component, { email: 'ada@alpha.elohim.host' });
    const submit = component.onSubmit();
    const sent = httpMock.expectOne('/auth/register');
    expect((sent.request.body as { identifier: string }).identifier).toBe('ada');
    sent.flush(AUTH_RESPONSE);
    await submit;
  });

  it.each([
    ['another address', { email: 'ada@gmail.com' }, 'email'],
    ['a name of only spaces', { displayName: '   ' }, 'displayName'],
    ['a short password', { password: 'short', confirmPassword: 'short' }, 'password'],
    ['two different passwords', { confirmPassword: 'another-secret' }, 'confirmPassword'],
  ])('sends nothing and goes to the field to correct: %s', async (_what, changes, field) => {
    const component = setup();
    fill(component, changes);
    await component.onSubmit();
    httpMock.expectNone('/auth/register');
    expect(document.activeElement?.id).toBe(field);
    expect(page.querySelector('.field-error')?.textContent?.trim()).toBeTruthy();
  });

  it('says that the account is made when this browser does not keep the sign-in', async () => {
    mockAuthState.storeToken.mockReturnValue(false);
    const component = setup();
    component.form = {
      displayName: 'Ada',
      email: 'ada',
      password: 'a-long-enough-secret',
      confirmPassword: 'a-long-enough-secret',
    };
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/register').flush(AUTH_RESPONSE);
    await submit;
    expect(component.busy()).toBe(false);
    expect(component.error()).toContain('Your account is made');
  });

  it('returns the person to the page they were on, with the name they came with', async () => {
    const back = '/consent/device?request=eyJhIjoxfQ';
    const component = setup({ returnUrl: back, login_hint: 'ada@alpha.elohim.host' });
    expect(component.form.email).toBe('ada');
    fill(component, {});
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/register').flush(AUTH_RESPONSE);
    await submit;
    expect(mockRouter.navigateByUrl).toHaveBeenCalledWith(back);
  });

  it('keeps them on the way to an account when they choose a different doorway', () => {
    setup({ login_hint: 'ada' });
    const link = page.querySelector('a[href*="/threshold/doorways"]')?.getAttribute('href') ?? '';
    const carried = new URL(link, 'https://alpha.elohim.host').searchParams;
    expect(Object.fromEntries(carried)).toEqual({ for: 'register', login_hint: 'ada' });
  });

  const asked = (redirect_uri: string) => ({ client_id: 'elohim-app', state: 's1', redirect_uri });
  const words = (selector: string) =>
    page.querySelector(selector)?.textContent?.replace(/\s+/g, ' ').trim();

  // The page has a link back to an app on this same origin only.
  it.each([
    [
      'https://doorway-alpha.elohim.host/auth/callback',
      'Go back to Elohim and choose your doorway there.',
    ],
    [
      'https://app.example/auth/callback',
      'Use your browser’s Back button to return to Elohim, then choose your doorway there.',
    ],
  ])('tells them how to choose another doorway in the app that waits: %s', (address, how) => {
    setup(asked(address));
    expect(words('#username-hint')).toContain(`Want it somewhere else? ${how}`);
    expect(page.querySelector('a[href*="/threshold/doorways"]')).toBeNull();
  });

  it('offers the way on, not an empty form, when the person comes Back from the app', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue({
      ok: true,
      json: () => Promise.resolve({ redirect_uri: '/auth/callback?code=c1' }),
    } as Response);
    // Someone signed in here already, who asked to make one more account.
    mockAuthState = authStateStub('wren@alpha.elohim.host');
    const component = setup(asked('https://doorway-alpha.elohim.host/auth/callback'));
    component.makeAnotherAccount();
    fill(component, {});
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/register').flush(AUTH_RESPONSE);
    await submit;
    expect(locationSink.href).toBe('/auth/callback?code=c1');

    mockAuthState.init.mockImplementation(async () =>
      mockAuthState.account.set({ identifier: AUTH_RESPONSE.identifier })
    );
    window.dispatchEvent(new PageTransitionEvent('pageshow', { persisted: true }));
    await vi.waitFor(() =>
      expect(document.activeElement).toBe(
        page.querySelector('[data-testid="threshold-register-go-on"]')
      )
    );
    expect(page.textContent).toContain('You are signed in as ada@alpha.elohim.host');
    expect(component.form.password).toBe('');
    fetchMock.mockRestore();
  });

  it('names the host of an app that is not on this origin', () => {
    setup(asked('https://app.example/auth/callback'));
    expect(words('.oauth-info')).toBe('Create an account to continue to Elohim at app.example.');
    mockAuthState = authStateStub('ada@alpha.elohim.host');
    setup(asked('https://app.example/auth/callback'));
    expect(words('[data-testid="threshold-register-go-on"]')).toBe(
      'Continue to Elohim at app.example'
    );
  });

  it('leaves for another host only through the page that asks first', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockRejectedValue(new TypeError('not now'));
    const app = asked('https://app.example/auth/callback');
    const component = setup(app);
    fill(component, {});
    const submit = component.onSubmit();
    httpMock.expectOne('/auth/register').flush(AUTH_RESPONSE);
    await submit;
    expect(fetchMock).not.toHaveBeenCalled();
    expect(mockRouter.navigate).toHaveBeenCalledWith(['/login'], {
      queryParams: { ...app, response_type: 'code' },
      state: { accountReady: true },
    });
    fetchMock.mockRestore();
  });

  it('makes no account for an app that gave no web page to go back to', () => {
    setup(asked('mailto:ada@app.example'));
    expect(words('[role="alert"]')).toContain('didn’t give a web page to take you back to');
    expect(page.querySelector('form')).toBeNull();
  });

  it('offers someone already signed in their account before a new one', () => {
    mockAuthState = authStateStub('ada@alpha.elohim.host');
    setup();
    expect(page.textContent).toContain('You are signed in as ada@alpha.elohim.host');
    expect(page.querySelector('form')).toBeNull();
  });

  it('names the gateway domain the account is actually created at', () => {
    const component = setup();
    // doorway-alpha.elohim.host is the doorway; accounts live at alpha.elohim.host.
    expect(component.gatewayDomain()).toBe('alpha.elohim.host');
  });
});
