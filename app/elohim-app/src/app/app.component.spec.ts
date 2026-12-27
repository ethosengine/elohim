import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { NgZone, provideZoneChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter, Router, NavigationEnd } from '@angular/router';

import { Observable, Subject } from 'rxjs';

import { environment } from '../environments/environment';
import { AppComponent } from './app.component';
import { EPR_RESOLUTION_PROVIDER } from './elohim/providers/epr-resolution.provider';
import { HolochainClientService } from './elohim/services/holochain-client.service';
import { ProtocolRouteContextService } from './elohim/services/protocol-route-context.service';
import { AuthService } from './imagodei/services/auth.service';
import { TauriAuthService } from './imagodei/services/tauri-auth.service';
import { BlobBootstrapService } from '@app/lamad/services/blob-bootstrap.service';
import { type Mock, vi } from 'vitest';

// AppComponent installs the ambient EprResolutionProvider on ngOnInit (I2) —
// a stub is enough since these tests don't assert on resolution behavior.
const mockEprResolution = {
  resolveHead: vi.fn().mockResolvedValue({ state: 'missing' }),
  resolveRoute: vi.fn().mockReturnValue(null),
  resolveBody: vi.fn().mockResolvedValue({ state: 'missing' }),
};

describe('AppComponent', () => {
  let routerEventsSubject: Subject<NavigationEnd>;
  let mockRouter: { events: Observable<NavigationEnd>; url: string; navigate: Mock };
  let mockHolochainClient: any;
  let mockAuthService: { isAuthenticated: ReturnType<typeof signal<boolean>> };
  let mockTauriAuth: any;
  let mockBlobBootstrap: any;
  const mockProtocolRouteCtx = {
    isProtocol: () => false,
    cid: () => null,
  };

  let savedDoorwayUrl: string | undefined;

  beforeEach(async () => {
    // AppComponent.testDoorwayConnection() calls native fetch() against
    // environment.client.doorwayUrl during ngOnInit. In jsdom there is no
    // server listening; the fetch would hang or stack up across tests and
    // make async tests that await fixture.whenStable() trip the 10s timeout.
    // Short-circuit the probe by clearing doorwayUrl — testDoorwayConnection
    // returns false immediately when it is missing (see app.component.ts:222-224).
    savedDoorwayUrl = environment.client?.doorwayUrl;
    if (environment.client) {
      environment.client.doorwayUrl = '';
    }

    routerEventsSubject = new Subject();
    mockRouter = {
      events: routerEventsSubject.asObservable(),
      url: '/',
      navigate: vi.fn().mockReturnValue(Promise.resolve(true)),
    };

    mockHolochainClient = {
      connect: vi.fn(),
      isConnected: vi.fn(),
    };
    mockTauriAuth = {
      isTauriEnvironment: vi.fn(),
      initialize: vi.fn(),
      needsLogin: vi.fn(),
      needsUnlock: vi.fn(),
      destroy: vi.fn(),
      status: signal('idle'),
    };
    mockBlobBootstrap = { startBootstrap: vi.fn() };
    mockAuthService = { isAuthenticated: signal(true) };

    // Default mock behavior
    mockHolochainClient.connect.mockReturnValue(Promise.resolve());
    mockHolochainClient.isConnected.mockReturnValue(true);
    mockTauriAuth.isTauriEnvironment.mockReturnValue(false);
    mockTauriAuth.initialize.mockReturnValue(Promise.resolve());
    mockTauriAuth.needsLogin.mockReturnValue(false);
    mockTauriAuth.needsUnlock.mockReturnValue(false);

    await TestBed.configureTestingModule({
      imports: [AppComponent],
      providers: [
        // Mirror app.config.ts. TestBed defaults to zoneless, which masks root
        // propagation failures caused by an implicit-OnPush bundle root.
        provideZoneChangeDetection(),
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: Router, useValue: mockRouter },
        { provide: HolochainClientService, useValue: mockHolochainClient },
        { provide: AuthService, useValue: mockAuthService },
        { provide: TauriAuthService, useValue: mockTauriAuth },
        { provide: BlobBootstrapService, useValue: mockBlobBootstrap },
        { provide: ProtocolRouteContextService, useValue: mockProtocolRouteCtx },
        { provide: EPR_RESOLUTION_PROVIDER, useValue: mockEprResolution },
      ],
    }).compileComponents();
  });

  afterEach(() => {
    // Clean up all component instances and their timers
    TestBed.resetTestingModule();
    vi.unstubAllGlobals();
    // Restore doorwayUrl
    if (environment.client) {
      environment.client.doorwayUrl = savedDoorwayUrl ?? '';
    }
  });

  it('probes the serving doorway during boot even with production build configuration', async () => {
    const origin = 'http://localhost:8890';
    vi.stubGlobal('location', { origin });
    const fetchProbe = vi.fn().mockResolvedValue({ ok: true });
    vi.stubGlobal('fetch', fetchProbe);
    environment.client!.doorwayUrl = 'https://doorway.elohim.host';
    const fixture = TestBed.createComponent(AppComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    expect(fetchProbe).toHaveBeenCalledWith(`${origin}/health`, {
      signal: expect.any(AbortSignal),
    });
    expect(fetchProbe.mock.calls.every(([url]) => url === `${origin}/health`)).toBe(true);
  });

  it('should create the app', () => {
    const fixture = TestBed.createComponent(AppComponent);
    const app = fixture.componentInstance;
    expect(app).toBeTruthy();
  });

  it(`should have the 'elohim-app' title`, () => {
    const fixture = TestBed.createComponent(AppComponent);
    const app = fixture.componentInstance;
    expect(app.title).toEqual('elohim-app');
  });

  it('the skip link moves the keyboard to the main of the page that is showing', () => {
    const fixture = TestBed.createComponent(AppComponent);
    fixture.detectChanges();
    const host = fixture.nativeElement as HTMLElement;
    const skip = host.querySelector<HTMLAnchorElement>('.skip-link')!;
    const press = (): MouseEvent => {
      const click = new MouseEvent('click', { bubbles: true, cancelable: true });
      skip.dispatchEvent(click);
      return click;
    };
    // No main yet: the browser follows the link as before.
    expect(press().defaultPrevented).toBe(false);

    const page = (id: string): HTMLElement => {
      const main = document.createElement('main');
      main.id = id;
      host.append(main);
      return main;
    };
    const first = page('first');
    expect(press().defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(first);
    first.remove();
    const second = page('second');
    press();
    expect(document.activeElement).toBe(second);
  });

  it('should render router outlet', () => {
    const fixture = TestBed.createComponent(AppComponent);
    fixture.detectChanges();
    const compiled = fixture.nativeElement as HTMLElement;
    expect(compiled.querySelector('router-outlet')).toBeTruthy();
  });

  it('does not render the omnibar in the Angular bundle (now native runtime chrome)', () => {
    // The protocol omnibar moved out of the Angular bundle to native runtime chrome
    // rendered server-side by the doorway. The Angular app must render no omnibar.
    const fixture = TestBed.createComponent(AppComponent);
    fixture.detectChanges();
    const compiled = fixture.nativeElement as HTMLElement;
    expect(compiled.querySelector('app-protocol-omni')).toBeFalsy();
  });

  it('should show floating toggle on root landing page (/)', () => {
    mockRouter.url = '/';
    const fixture = TestBed.createComponent(AppComponent);
    const app = fixture.componentInstance;

    app.ngOnInit();

    expect(app.showFloatingToggle).toBe(true);
  });

  it('should hide floating toggle on lamad routes', () => {
    mockRouter.url = '/lamad/home';
    const fixture = TestBed.createComponent(AppComponent);
    const app = fixture.componentInstance;

    app.ngOnInit();

    expect(app.showFloatingToggle).toBe(false);
  });

  it('should hide floating toggle on shefa routes', () => {
    mockRouter.url = '/shefa';
    const fixture = TestBed.createComponent(AppComponent);
    const app = fixture.componentInstance;

    app.ngOnInit();

    expect(app.showFloatingToggle).toBe(false);
  });

  it('should hide floating toggle on qahal routes', () => {
    mockRouter.url = '/qahal';
    const fixture = TestBed.createComponent(AppComponent);
    const app = fixture.componentInstance;

    app.ngOnInit();

    expect(app.showFloatingToggle).toBe(false);
  });

  it('should update showFloatingToggle when navigating away from root', () => {
    mockRouter.url = '/';
    const fixture = TestBed.createComponent(AppComponent);
    const app = fixture.componentInstance;

    app.ngOnInit();
    expect(app.showFloatingToggle).toBe(true);

    routerEventsSubject.next(new NavigationEnd(1, '/lamad/search', '/lamad/search'));

    expect(app.showFloatingToggle).toBe(false);
  });

  it('should update showFloatingToggle when navigating to root', () => {
    mockRouter.url = '/lamad/home';
    const fixture = TestBed.createComponent(AppComponent);
    const app = fixture.componentInstance;

    app.ngOnInit();
    expect(app.showFloatingToggle).toBe(false);

    routerEventsSubject.next(new NavigationEnd(2, '/', '/'));

    expect(app.showFloatingToggle).toBe(true);
  });

  it('should render theme toggle component on root page', () => {
    mockRouter.url = '/';
    const fixture = TestBed.createComponent(AppComponent);
    fixture.componentInstance.ngOnInit();
    fixture.detectChanges();
    const compiled = fixture.nativeElement as HTMLElement;
    expect(compiled.querySelector('app-theme-toggle')).toBeTruthy();
  });

  it('should not render theme toggle component on non-root pages', () => {
    mockRouter.url = '/lamad';
    const fixture = TestBed.createComponent(AppComponent);
    fixture.componentInstance.ngOnInit();
    fixture.detectChanges();
    const compiled = fixture.nativeElement as HTMLElement;
    expect(compiled.querySelector('app-theme-toggle')).toBeFalsy();
  });

  it('renders a post-first-paint route update without a manual change-detection trigger', async () => {
    mockRouter.url = '/lamad';
    const fixture = TestBed.createComponent(AppComponent);
    fixture.autoDetectChanges(true);
    await fixture.whenStable();

    const host = fixture.nativeElement as HTMLElement;
    expect(host.querySelector('app-theme-toggle')).toBeFalsy();

    // This is the browser sequence: Router emits inside Angular's zone after
    // first paint. Do not call detectChanges() after the mutation — doing so
    // would unconditionally check an OnPush root and mask the regression.
    TestBed.inject(NgZone).run(() => {
      routerEventsSubject.next(new NavigationEnd(2, '/', '/'));
    });
    await fixture.whenStable();

    expect(host.querySelector('app-theme-toggle')).toBeTruthy();
  });

  describe('ngOnDestroy', () => {
    it('should clear retry timeout on destroy', () => {
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;
      fixture.detectChanges();

      // Simulate a retry timeout being set
      (app as any).retryTimeoutId = setTimeout(() => {}, 5000);
      const timeoutId = (app as any).retryTimeoutId;

      app.ngOnDestroy();

      expect((app as any).retryTimeoutId).toBeNull();
      expect((app as any).isDestroyed).toBe(true);
    });

    it('should call tauriAuth.destroy on cleanup', () => {
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;
      fixture.detectChanges();

      app.ngOnDestroy();

      expect(mockTauriAuth.destroy).toHaveBeenCalled();
    });

    it('should handle destroy when no retry timeout exists', () => {
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;
      fixture.detectChanges();

      (app as any).retryTimeoutId = null;

      expect(() => app.ngOnDestroy()).not.toThrow();
      expect((app as any).isDestroyed).toBe(true);
    });
  });

  describe('retryConnection', () => {
    it('should reset connection attempt counter', () => {
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;
      fixture.detectChanges();

      // Simulate failed attempts
      (app as any).connectionAttempt = 3;

      app.retryConnection();

      expect((app as any).connectionAttempt).toBe(0);
    });

    it('should clear pending retry timeout', () => {
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;
      fixture.detectChanges();

      // Simulate a pending retry
      (app as any).retryTimeoutId = setTimeout(() => {}, 5000);

      app.retryConnection();

      expect((app as any).retryTimeoutId).toBeNull();
    });

    it('should call blob bootstrap service', async () => {
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;
      fixture.detectChanges();

      app.retryConnection();
      await fixture.whenStable();

      expect(mockBlobBootstrap.startBootstrap).toHaveBeenCalled();
    });

    it('should attempt holochain connection', async () => {
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;
      fixture.detectChanges();

      mockHolochainClient.connect.mockClear();

      app.retryConnection();
      await fixture.whenStable();

      expect(mockHolochainClient.connect).toHaveBeenCalled();
    });
  });

  describe('Tauri environment initialization', () => {
    it('should check for Tauri session when in Tauri environment', async () => {
      mockTauriAuth.isTauriEnvironment.mockReturnValue(true);
      mockTauriAuth.needsLogin.mockReturnValue(false);

      const fixture = TestBed.createComponent(AppComponent);
      fixture.detectChanges();
      await fixture.whenStable();

      expect(mockTauriAuth.initialize).toHaveBeenCalled();
    });

    it('should navigate to login when Tauri session needs login', async () => {
      mockTauriAuth.isTauriEnvironment.mockReturnValue(true);
      mockTauriAuth.needsLogin.mockReturnValue(true);

      const fixture = TestBed.createComponent(AppComponent);
      fixture.detectChanges();
      await fixture.whenStable();

      expect(mockRouter.navigate).toHaveBeenCalledWith(['/identity/login'], {
        queryParams: { launcher: 'true' },
      });
    });

    it('should continue initialization when Tauri session exists', async () => {
      mockTauriAuth.isTauriEnvironment.mockReturnValue(true);
      mockTauriAuth.needsLogin.mockReturnValue(false);

      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      // Spy on the private initializeHolochainConnection so we can verify it was called,
      // or verify via startBootstrap being called after awaiting it directly.
      // The Tauri path calls initializeHolochainConnection which calls initializeContentServices.
      let resolveHolochainInit!: () => void;
      const holochainInitPromise = new Promise<void>(r => (resolveHolochainInit = r));
      const origStartBootstrap = mockBlobBootstrap.startBootstrap;
      mockBlobBootstrap.startBootstrap = vi.fn().mockImplementation(() => {
        origStartBootstrap();
        resolveHolochainInit();
      });

      fixture.detectChanges();
      await Promise.race([holochainInitPromise, new Promise(r => setTimeout(r, 1000))]);

      expect(mockBlobBootstrap.startBootstrap).toHaveBeenCalled();
    });

    it('should skip Tauri check in non-Tauri environment', async () => {
      mockTauriAuth.isTauriEnvironment.mockReturnValue(false);

      const fixture = TestBed.createComponent(AppComponent);
      fixture.detectChanges();
      await fixture.whenStable();

      expect(mockTauriAuth.initialize).not.toHaveBeenCalled();
      expect(mockBlobBootstrap.startBootstrap).toHaveBeenCalled();
    });
  });

  describe('Holochain connection initialization', () => {
    it('should start blob bootstrap on initialization', async () => {
      const fixture = TestBed.createComponent(AppComponent);
      fixture.detectChanges();
      await fixture.whenStable();

      expect(mockBlobBootstrap.startBootstrap).toHaveBeenCalled();
    });

    it('should connect to Holochain when config is available', async () => {
      const fixture = TestBed.createComponent(AppComponent);
      fixture.detectChanges();
      await fixture.whenStable();

      expect(mockHolochainClient.connect).toHaveBeenCalled();
    });

    it('should handle connection failure gracefully', async () => {
      mockHolochainClient.connect.mockReturnValue(Promise.reject(new Error('Connection failed')));

      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      // Test attemptConnection directly without triggering infinite retry
      await (app as any).attemptConnection();

      // Should have incremented attempt counter
      expect((app as any).connectionAttempt).toBe(1);

      // Clean up scheduled timeout
      app.ngOnDestroy();
    });

    it('should reset connection attempt counter on successful connection', async () => {
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      // Simulate previous failed attempts
      (app as any).connectionAttempt = 2;

      // Drive attemptConnection directly rather than through fixture.detectChanges() →
      // ngOnInit + constructor effects, which both fire void initializeHolochainConnection()
      // concurrently and race with each other. The previous test in this block uses the
      // same direct-call pattern.
      mockHolochainClient.connect.mockReturnValue(Promise.resolve());
      mockHolochainClient.isConnected.mockReturnValue(true);
      await (app as any).attemptConnection();

      expect((app as any).connectionAttempt).toBe(0);

      // Clean up
      app.ngOnDestroy();
    });
  });

  describe('Connection retry logic', () => {
    it('should increment attempt counter on connection failure', async () => {
      mockHolochainClient.connect.mockReturnValue(Promise.reject(new Error('Connection failed')));

      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      // Don't call detectChanges - manually test attemptConnection
      (app as any).connectionAttempt = 0;

      // Manually call attemptConnection to test retry logic
      await (app as any).attemptConnection();

      // After first failed attempt, counter should increment
      expect((app as any).connectionAttempt).toBe(1);
    });

    it('should schedule retry timeout on connection failure', async () => {
      mockHolochainClient.connect.mockReturnValue(Promise.reject(new Error('Connection failed')));

      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      // Manually call attemptConnection
      await (app as any).attemptConnection();

      // Retry timeout should be scheduled
      expect((app as any).retryTimeoutId).not.toBeNull();

      // Clean up
      app.ngOnDestroy();
    });

    it('should not schedule retry if component is destroyed', async () => {
      mockHolochainClient.connect.mockReturnValue(Promise.reject(new Error('Connection failed')));

      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      // Mark as destroyed first
      (app as any).isDestroyed = true;

      await (app as any).attemptConnection();

      // Should not schedule retry when destroyed
      expect((app as any).retryTimeoutId).toBeNull();
    });

    it('should handle max retry attempts gracefully', async () => {
      mockHolochainClient.connect.mockReturnValue(Promise.reject(new Error('Connection failed')));

      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      // Simulate being at max attempts (5)
      (app as any).connectionAttempt = 4;

      // Manually call attemptConnection - this will be attempt 5
      await (app as any).attemptConnection();

      // At max attempts, should not schedule retry
      // Counter should reset after max attempts
      expect((app as any).connectionAttempt).toBe(0);
    });
  });

  describe('isRootLandingPage URL parsing', () => {
    it('should handle URLs with query parameters', () => {
      mockRouter.url = '/?theme=dark';
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      app.ngOnInit();

      expect(app.showFloatingToggle).toBe(true);
    });

    it('should handle URLs with fragments', () => {
      mockRouter.url = '/#section1';
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      app.ngOnInit();

      expect(app.showFloatingToggle).toBe(true);
    });

    it('should handle URLs with both query params and fragments', () => {
      mockRouter.url = '/?tab=intro#top';
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      app.ngOnInit();

      expect(app.showFloatingToggle).toBe(true);
    });

    it('should handle empty string as root page', () => {
      mockRouter.url = '';
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      app.ngOnInit();

      expect(app.showFloatingToggle).toBe(true);
    });

    it('should not treat /lamad with query params as root', () => {
      mockRouter.url = '/lamad?filter=new';
      const fixture = TestBed.createComponent(AppComponent);
      const app = fixture.componentInstance;

      app.ngOnInit();

      expect(app.showFloatingToggle).toBe(false);
    });
  });
});
