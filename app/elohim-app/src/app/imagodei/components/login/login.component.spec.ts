/**
 * LoginComponent (Lit wrapper) — spec
 *
 * The route is a REDIRECTOR: it discovers which doorway owns the human and
 * hands them to that doorway's portal through OAuth. There is no in-app
 * credential path, so these tests assert the hand-off and its inputs, never a
 * password submission. The Lit elements themselves are not rendered (JSDOM
 * treats custom elements as HTMLElement stubs), so assertions target
 * component state and service call expectations.
 */

import { Location } from '@angular/common';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router, provideRouter } from '@angular/router';
import { signal } from '@angular/core';
import { of } from 'rxjs';
import { vi } from 'vitest';

import { EprNavService } from '@app/elohim/services/epr-nav.service';

import { LoginComponent } from './login.component';
import { AuthService } from '../../services/auth.service';
import { DoorwayRegistryService } from '../../services/doorway-registry.service';
import { OAuthAuthProvider } from '../../services/providers/oauth-auth.provider';

describe('LoginComponent (Lit wrapper)', () => {
  let fixture: ComponentFixture<LoginComponent>;
  let component: LoginComponent;

  let mockAuthService: {
    hasProvider: ReturnType<typeof vi.fn>;
    registerProvider: ReturnType<typeof vi.fn>;
    stillSignedIn: ReturnType<typeof vi.fn>;
    login: ReturnType<typeof vi.fn>;
    identifier: ReturnType<typeof signal<string | null>>;
  };
  let mockOAuthProvider: {
    initiateLogin: ReturnType<typeof vi.fn>;
    initiateRegistration: ReturnType<typeof vi.fn>;
    storeReturnUrl: ReturnType<typeof vi.fn>;
    hasUnfinishedFlow: ReturnType<typeof vi.fn>;
    isFlowInProgress: ReturnType<typeof signal<boolean>>;
  };
  let mockDoorwayRegistry: {
    selectDoorwayByUrl: ReturnType<typeof vi.fn>;
    selectProbedDoorwayUrl: ReturnType<typeof vi.fn>;
    selected: ReturnType<typeof signal<null>>;
    selectedUrl: ReturnType<typeof signal<null>>;
    hasSelection: ReturnType<typeof signal<boolean>>;
  };
  let mockActivatedRoute: { queryParams: ReturnType<typeof of> };
  let nav: { navigate: ReturnType<typeof vi.fn> };
  let router: Router;

  /** Open the page afresh, as a person arriving would. */
  const open = (query: Record<string, string> = {}): ComponentFixture<LoginComponent> => {
    mockActivatedRoute.queryParams = of(query);
    const opened = TestBed.createComponent(LoginComponent);
    opened.detectChanges();
    return opened;
  };

  beforeEach(async () => {
    mockAuthService = {
      hasProvider: vi.fn().mockReturnValue(false),
      registerProvider: vi.fn(),
      stillSignedIn: vi.fn().mockReturnValue(false),
      login: vi.fn().mockResolvedValue({ success: true }),
      identifier: signal(null),
    };

    mockOAuthProvider = {
      initiateLogin: vi.fn(),
      initiateRegistration: vi.fn(),
      storeReturnUrl: vi.fn(),
      hasUnfinishedFlow: vi.fn().mockReturnValue(false),
      isFlowInProgress: signal(false),
    };

    mockDoorwayRegistry = {
      selectDoorwayByUrl: vi.fn(),
      selectProbedDoorwayUrl: vi.fn().mockResolvedValue(true),
      selected: signal(null),
      selectedUrl: signal(null),
      hasSelection: signal(false),
    };

    mockActivatedRoute = { queryParams: of({}) };
    nav = { navigate: vi.fn() };

    await TestBed.configureTestingModule({
      imports: [LoginComponent],
      providers: [
        provideRouter([]),
        { provide: AuthService, useValue: mockAuthService },
        { provide: OAuthAuthProvider, useValue: mockOAuthProvider },
        { provide: DoorwayRegistryService, useValue: mockDoorwayRegistry },
        { provide: ActivatedRoute, useValue: mockActivatedRoute },
        { provide: EprNavService, useValue: nav },
      ],
    }).compileComponents();

    router = TestBed.inject(Router);
    vi.spyOn(router, 'navigate').mockResolvedValue(true);

    fixture = TestBed.createComponent(LoginComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  // ==========================================================================
  // Initial state
  // ==========================================================================

  it('renders the portal-shell at the resolve step initially', () => {
    expect(component.step()).toBe('resolve');
    const shell = fixture.nativeElement.querySelector('elohim-imagodei-portal-shell');
    expect(shell).toBeTruthy();
  });

  describe('sent here by the doorway at this address', () => {
    const answer = (response: Partial<Response>) =>
      vi.spyOn(globalThis, 'fetch').mockResolvedValue(response as Response);

    it('goes back through that doorway once it answers as one, and not twice', async () => {
      const asked = answer({
        ok: true,
        json: () => Promise.resolve({ doorwayId: 'here.example' }),
      });
      const left = vi.spyOn(TestBed.inject(Location), 'replaceState');
      vi.spyOn(router, 'url', 'get').mockReturnValue(
        '/identity/login?doorway=here&returnUrl=%2Fme'
      );
      const page = open({ doorway: 'here', returnUrl: '/me' }).componentInstance;
      expect(page.step()).toBe('login');
      const origin = window.location.origin;
      await vi.waitFor(() =>
        expect(mockOAuthProvider.initiateLogin).toHaveBeenCalledWith(
          origin,
          `${origin}/auth/callback`,
          undefined
        )
      );
      expect(asked).toHaveBeenCalledWith(`${origin}/.well-known/elohim-auth`);
      expect(mockOAuthProvider.storeReturnUrl).toHaveBeenCalledWith('/me');
      // Back must find a page that asks, not one that sends them out again.
      expect(left).toHaveBeenCalledWith('/identity/login?returnUrl=%2Fme');
    });

    it.each([
      ['lets in the person it named, when they are signed in here already', 'ada', 1],
      ['does not let in someone else who is still signed in here', 'wren', 0],
    ])('%s', (_what, login_hint, letIn) => {
      answer({ ok: true, json: () => Promise.resolve({}) });
      mockAuthService.stillSignedIn.mockReturnValue(true);
      mockAuthService.identifier.set('ada');
      open({ doorway: 'here', login_hint });
      expect(nav.navigate).toHaveBeenCalledTimes(letIn);
    });

    it('leaves the chosen doorway alone until they have signed in at this one', async () => {
      answer({ ok: true, json: () => Promise.resolve({ doorwayId: 'here.example' }) });
      mockAuthService.stillSignedIn.mockReturnValue(true);
      mockAuthService.identifier.set('ada');
      open({ doorway: 'here', login_hint: 'wren' });
      await vi.waitFor(() => expect(mockOAuthProvider.initiateLogin).toHaveBeenCalled());
      expect(mockDoorwayRegistry.selectProbedDoorwayUrl).not.toHaveBeenCalled();
    });

    it('asks which doorway when this address is not one', async () => {
      answer({ ok: false });
      const page = open({ doorway: 'here' }).componentInstance;
      await vi.waitFor(() => expect(page.step()).toBe('resolve'));
      expect(mockOAuthProvider.initiateLogin).not.toHaveBeenCalled();
    });
  });

  it('starts with no error message', () => {
    expect(component.errorMessage()).toBe('');
  });

  it('registers NO credential provider — the app is a relying party, not a portal', () => {
    // The one place a hosted human's password is seen is the doorway's own
    // origin. This route must not stand up an in-app credential path at all.
    expect(mockAuthService.registerProvider).not.toHaveBeenCalled();
    expect((component as unknown as Record<string, unknown>)['passwordProvider']).toBeUndefined();
    expect((component as unknown as Record<string, unknown>)['onPasswordSubmit']).toBeUndefined();
  });

  it('renders no login card and no password field', () => {
    const html = fixture.nativeElement.innerHTML as string;
    expect(html).not.toContain('elohim-imagodei-login-card');
    expect(html).not.toContain('allow-password');
    expect(fixture.nativeElement.querySelector('input[type="password"]')).toBeNull();
  });

  it.each([
    ['a page of the other app', '/lamad/path/x?chapter=1#start', '/lamad/path/x?chapter=1#start'],
    ['nowhere in particular', undefined, '/'],
    ['another site', 'https://evil.example/', '/'],
    ['another site behind a backslash', String.raw`/\evil.example`, '/'],
  ])('takes someone already signed in back to %s', (_where, returnUrl, landing) => {
    mockAuthService.stillSignedIn.mockReturnValue(true);

    open(returnUrl === undefined ? {} : { returnUrl });

    expect(nav.navigate).toHaveBeenCalledWith(landing);
    expect(mockOAuthProvider.initiateLogin).not.toHaveBeenCalled();
  });

  it('pre-fills identifier from localStorage', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockReturnValue('matthew@alpha.elohim.host');

    const newFixture = TestBed.createComponent(LoginComponent);
    newFixture.componentInstance.ngOnInit();

    expect(newFixture.componentInstance.identifier()).toBe('matthew@alpha.elohim.host');
  });

  // ==========================================================================
  // Step: resolve → login
  // ==========================================================================

  it('hands off to the doorway portal and stores the identifier on resolved', () => {
    component.onResolved(
      new CustomEvent('resolved', {
        detail: {
          identifier: 'matthew@alpha.elohim.host',
          doorwayUrl: 'https://alpha.elohim.host',
        },
      })
    );

    expect(component.step()).toBe('login');
    expect(component.identifier()).toBe('matthew@alpha.elohim.host');
    // login_hint carries the identifier so the human does not retype it.
    expect(mockOAuthProvider.initiateLogin).toHaveBeenCalledWith(
      'https://alpha.elohim.host',
      expect.stringContaining('/auth/callback'),
      'matthew@alpha.elohim.host'
    );
  });

  it('stores the return URL before leaving for the portal', () => {
    component.onResolved(
      new CustomEvent('resolved', {
        detail: {
          identifier: 'matthew@alpha.elohim.host',
          doorwayUrl: 'https://alpha.elohim.host',
        },
      })
    );

    expect(mockOAuthProvider.storeReturnUrl).toHaveBeenCalled();
  });

  it('adopts the resolved doorway through the PROBED path, not the trusted-only setter', () => {
    component.onResolved(
      new CustomEvent('resolved', {
        detail: {
          identifier: 'matthew@alpha.elohim.host',
          doorwayUrl: 'https://alpha.elohim.host',
        },
      })
    );

    // `selectDoorwayByUrl` accepts only a doorway the app ALREADY trusts, so a
    // host the resolver element legitimately probed would be silently refused
    // by it. The probed path is the one that can adopt a new doorway.
    expect(mockDoorwayRegistry.selectProbedDoorwayUrl).toHaveBeenCalledWith(
      'https://alpha.elohim.host',
      true
    );
    expect(mockDoorwayRegistry.selectDoorwayByUrl).not.toHaveBeenCalled();
  });

  it('selects nothing and redirects nowhere when no doorway declares the typed gateway', () => {
    component.onResolved(
      new CustomEvent('resolved', {
        detail: { identifier: 'someone@x.evil.tld', doorwayUrl: '' },
      })
    );

    // The lookup returns null for an undeclared host, and null is the answer —
    // an unknown host is never invented into a redirect target.
    expect(mockDoorwayRegistry.selectProbedDoorwayUrl).not.toHaveBeenCalled();
    expect(mockDoorwayRegistry.selectDoorwayByUrl).not.toHaveBeenCalled();
    expect(mockOAuthProvider.initiateLogin).not.toHaveBeenCalled();
    expect(component.step()).toBe('resolve');
    expect(component.errorMessage()).toBeTruthy();
  });

  it('clears errorMessage on a successful resolved event', () => {
    component.errorMessage.set('stale error');

    component.onResolved(
      new CustomEvent('resolved', {
        detail: {
          identifier: 'matthew@alpha.elohim.host',
          doorwayUrl: 'https://alpha.elohim.host',
        },
      })
    );

    expect(component.errorMessage()).toBe('');
  });

  // ==========================================================================
  // Step: resolve error
  // ==========================================================================

  it('keeps the form after a failed try, so the person can correct it', () => {
    component.onResolveError(
      new CustomEvent('resolve-error', { detail: { reason: 'We could not find a doorway' } })
    );
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;

    expect(el.querySelector('elohim-imagodei-federated-resolver')).not.toBeNull();
    // The shell hides the form whenever this slot has content; the field says why itself.
    expect(el.querySelector('[slot="error-region"]')).toBeNull();
  });

  describe('looking up the doorway in an address', () => {
    const lookUp = async (
      id: string
    ): Promise<{ ok: boolean; doorwayUrl?: string; reason?: string }> => {
      const field = (fixture.nativeElement as HTMLElement).querySelector(
        'elohim-imagodei-federated-resolver'
      ) as unknown as {
        resolveIdentifier: (
          id: string
        ) => Promise<{ ok: boolean; doorwayUrl?: string; reason?: string }>;
      };
      return field.resolveIdentifier(id);
    };

    afterEach(() => vi.unstubAllGlobals());

    it('accepts a doorway this app has never seen, once that host answers as one', async () => {
      const asked = vi.fn().mockResolvedValue({ ok: true });
      vi.stubGlobal('fetch', asked);

      await expect(lookUp('ruth@doorway.neighbors.example')).resolves.toEqual({
        ok: true,
        doorwayUrl: 'https://doorway.neighbors.example',
      });
      expect(asked.mock.calls[0]?.[0]).toBe(
        'https://doorway.neighbors.example/.well-known/elohim-auth'
      );
    });

    it('names the host it could not find, in words a person can act on', async () => {
      vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('ENOTFOUND')));

      const answer = await lookUp('someone@nowhere.example');

      expect(answer.ok).toBe(false);
      expect(answer.reason).toContain('nowhere.example');
      expect(answer.reason).toContain('after the @');
    });

    it('explains what an address looks like when there is no doorway in it', async () => {
      const answer = await lookUp('ruth');
      expect(answer.ok).toBe(false);
      expect(answer.reason).toMatch(/name@/);
    });
  });

  it('does not advance step on resolve error', () => {
    component.onResolveError(new CustomEvent('resolve-error', { detail: { reason: 'timeout' } }));

    expect(component.step()).toBe('resolve');
  });

  // ==========================================================================
  // A doorway that already proved itself skips the resolver entirely
  // ==========================================================================

  it('redirects on init, with no resolver step, when a doorway is already proven', () => {
    mockDoorwayRegistry.selectedUrl = signal('https://alpha.elohim.host') as ReturnType<
      typeof signal<null>
    >;
    mockOAuthProvider.initiateLogin.mockClear();

    const newFixture = TestBed.createComponent(LoginComponent);
    newFixture.componentInstance.ngOnInit();

    expect(mockOAuthProvider.initiateLogin).toHaveBeenCalledWith(
      'https://alpha.elohim.host',
      expect.stringContaining('/auth/callback'),
      undefined
    );
    expect(newFixture.componentInstance.step()).toBe('login');
  });

  it('carries a remembered identifier as the login hint on the init redirect', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockReturnValue('matthew@alpha.elohim.host');
    mockDoorwayRegistry.selectedUrl = signal('https://alpha.elohim.host') as ReturnType<
      typeof signal<null>
    >;
    mockOAuthProvider.initiateLogin.mockClear();

    const newFixture = TestBed.createComponent(LoginComponent);
    newFixture.componentInstance.ngOnInit();

    expect(mockOAuthProvider.initiateLogin).toHaveBeenCalledWith(
      'https://alpha.elohim.host',
      expect.stringContaining('/auth/callback'),
      'matthew@alpha.elohim.host'
    );
  });

  it('does not bounce a person who came back without signing in to the same doorway', () => {
    mockDoorwayRegistry.selectedUrl = signal('https://alpha.elohim.host') as ReturnType<
      typeof signal<null>
    >;
    mockOAuthProvider.hasUnfinishedFlow.mockReturnValue(true);
    mockOAuthProvider.initiateLogin.mockClear();

    const back = open();
    const el = back.nativeElement as HTMLElement;

    expect(mockOAuthProvider.initiateLogin).not.toHaveBeenCalled();
    const go = el.querySelector<HTMLButtonElement>('[data-testid="resume-handoff"]')!;
    expect(go.textContent).toContain('alpha.elohim.host');
    go.click();
    expect(mockOAuthProvider.initiateLogin).toHaveBeenCalled();
  });

  it('lets a person who came to create an account pick a doorway and create it there', () => {
    const page = open({ create: '1', returnUrl: '/account/security' });
    const el = page.nativeElement as HTMLElement;

    expect(el.querySelector('h1')?.textContent).toContain('Create an account');
    el.querySelector<HTMLButtonElement>('[data-testid="choose-doorway"]')!.click();

    expect(mockOAuthProvider.initiateRegistration).toHaveBeenCalledWith(
      expect.stringMatching(/^https:/),
      expect.stringContaining('/auth/callback'),
      undefined
    );
    expect(mockOAuthProvider.storeReturnUrl).toHaveBeenCalledWith('/account/security');
    expect(mockOAuthProvider.initiateLogin).not.toHaveBeenCalled();
  });

  it('names the tab after what the person came to do', () => {
    open();
    TestBed.tick();
    expect(document.title).toBe('Sign in | Elohim Protocol');

    open({ create: '1' });
    TestBed.tick();
    expect(document.title).toBe('Create an account | Elohim Protocol');
  });

  // ==========================================================================
  // Hand-off failure
  // ==========================================================================

  it('surfaces an error and returns to resolve when the hand-off throws', () => {
    mockOAuthProvider.initiateLogin.mockImplementation(() => {
      throw new Error('sessionStorage unavailable');
    });

    component.redirectToPortal('https://alpha.elohim.host', 'matthew@alpha.elohim.host');

    expect(component.step()).toBe('resolve');
    expect(component.errorMessage()).toContain('could not send you');
    expect(component.errorMessage()).not.toContain('sessionStorage');
  });

  // ==========================================================================
  // Legacy state-machine is gone
  // ==========================================================================

  it('has no currentStep signal (old multi-step machine removed)', () => {
    // The old 7-step LoginStep union is replaced by the 2-value Step type.
    // currentStep was the old signal name — it must not exist.
    expect((component as unknown as Record<string, unknown>)['currentStep']).toBeUndefined();
  });

  it('has no credentials step (old Tauri-specific step removed)', () => {
    // 'credentials' was one of the 7 old LoginStep values.
    // The new Step type only allows 'resolve' | 'login'.
    const validSteps: string[] = ['resolve', 'login'];
    expect(validSteps).toContain(component.step());
  });
  // ==========================================================================
  // Authority pre-fetch — whose address this is, on an ANONYMOUS sign-in page
  // ==========================================================================

  describe('authority pre-fetch', () => {
    let originalLocation: Location;

    /** Reach the private pre-fetch without waiting on ngOnInit's fire-and-forget. */
    const prefetch = (): Promise<void> =>
      (component as unknown as { _prefetchAuthority(): Promise<void> })._prefetchAuthority();

    beforeEach(() => {
      component.authority.set(null);
      originalLocation = globalThis.location;
      Object.defineProperty(globalThis, 'location', {
        value: {
          origin: 'https://doorway-alpha.elohim.host',
          hostname: 'doorway-alpha.elohim.host',
          protocol: 'https:',
          href: 'https://doorway-alpha.elohim.host/identity/login',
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

    const jsonResponse = (body: unknown) => ({ ok: true, json: async () => body });

    it('asks a signed-out visitor nothing only a session could answer, and names the doorway on screen', async () => {
      const fetchMock = vi.fn(async (_url: string) =>
        jsonResponse({ version: 1, doorwayId: 'alpha.elohim.host', portal: '/threshold/login' })
      );
      vi.stubGlobal('fetch', fetchMock);

      await prefetch();

      expect(fetchMock.mock.calls.some(([url]) => url.endsWith('/auth/me'))).toBe(false);
      fixture.detectChanges();
      const servedBy = (fixture.nativeElement as HTMLElement).querySelector(
        '[data-testid="served-by"]'
      );
      expect(servedBy?.textContent?.trim()).toBe('This page comes from alpha.elohim.host');
      // It used to be a button that did nothing.
      expect(servedBy?.closest('button')).toBeNull();
      expect(component.authority()).not.toBeNull();
      expect(component.authority()?.authority.label).toBe('alpha.elohim.host');
      expect(component.authority()?.authority.id).toBe('alpha.elohim.host');
      expect(component.authority()?.trustMode).toBe('doorway-host');
    });

    it.each([
      ['no id', {}],
      ['an id that is not an address', { doorwayId: 'alpha-elohim-host' }],
    ])('names the host the person is at when the doorway declares %s', async (_what, declared) => {
      vi.stubGlobal(
        'fetch',
        vi.fn(async () => jsonResponse({ version: 1, portal: '/threshold/login', ...declared }))
      );

      await prefetch();

      expect(component.authority()?.authority.label).toBe('doorway-alpha.elohim.host');
    });

    it('leaves authority null when the doorway does not answer, so the shell can ask', async () => {
      vi.stubGlobal(
        'fetch',
        vi.fn(async () => {
          throw new Error('offline');
        })
      );

      await prefetch();

      expect(component.authority()).toBeNull();
    });

    it('tolerates window disappearing between awaits — no unhandled rejection, no throw', async () => {
      // The prefetch is fire-and-forget, so `window` can vanish while the answer
      // is in flight (a jsdom teardown). Reading the hostname after the await
      // threw a ReferenceError that escaped as an unhandled rejection.
      const originalWindow = globalThis.window;
      vi.stubGlobal(
        'fetch',
        vi.fn(async () => {
          // Simulate window disappearing while the answer is in flight.
          Reflect.deleteProperty(globalThis, 'window');
          return jsonResponse({ version: 1 });
        })
      );

      try {
        await expect(prefetch()).resolves.toBeUndefined();
      } finally {
        Object.defineProperty(globalThis, 'window', {
          value: originalWindow,
          writable: true,
          configurable: true,
        });
      }

      expect(component.authority()?.authority.label).toBe('doorway-alpha.elohim.host');
    });
  });
});
