import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import {
  ChangeDetectionStrategy,
  Component,
  NgZone,
  provideZoneChangeDetection,
  signal,
} from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { provideRouter, Router, NavigationEnd, NavigationError } from '@angular/router';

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

  it('puts the chosen theme on a page that has no theme button of its own', () => {
    localStorage.setItem('elohim-theme', 'dark');
    document.documentElement.removeAttribute('data-theme');
    mockRouter.url = '/shefa';
    try {
      TestBed.createComponent(AppComponent).detectChanges();
      expect(document.documentElement.getAttribute('data-theme')).toBe('dark');
    } finally {
      localStorage.removeItem('elohim-theme');
    }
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

  it('says a page is opening until it has, and says so when it cannot', () => {
    mockRouter = Object.assign(mockRouter, { url: '/', navigated: false });
    const fixture = TestBed.createComponent(AppComponent);
    const status = (): string =>
      fixture.nativeElement.querySelector('[data-testid="page-opening"]')?.textContent ?? '';

    fixture.detectChanges();
    expect(status()).toContain('Opening');

    routerEventsSubject.next(
      new NavigationError(1, '/identity/profile', new Error('chunk')) as never
    );
    fixture.detectChanges();
    expect(status()).toContain('could not open');

    routerEventsSubject.next(new NavigationEnd(2, '/identity/profile', '/identity/profile'));
    fixture.detectChanges();
    expect(status()).toBe('');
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
});

/** A page that changes the way most of the app does: no signal, no markForCheck. */
@Component({
  template: `
    <span data-testid="probe">{{ value }}</span>
  `,
  changeDetection: ChangeDetectionStrategy.Eager,
})
class PlainPageComponent {
  value = 'before';
}

describe('AppComponent as the root view', () => {
  // An OnPush root is skipped by the zone's tick, and every page under it freezes. Calling
  // detectChanges() after the change would hide that, so nothing here does.
  it('lets a page show a change made after first paint', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('offline')));
    TestBed.configureTestingModule({
      providers: [
        provideZoneChangeDetection(),
        provideRouter([{ path: '**', component: PlainPageComponent }]),
        { provide: HolochainClientService, useValue: {} },
        { provide: AuthService, useValue: { isAuthenticated: signal(false) } },
        {
          provide: TauriAuthService,
          useValue: { isTauriEnvironment: () => false, status: signal('idle'), destroy: vi.fn() },
        },
        { provide: BlobBootstrapService, useValue: { startBootstrap: vi.fn() } },
        { provide: EPR_RESOLUTION_PROVIDER, useValue: mockEprResolution },
      ],
    });
    const fixture = TestBed.createComponent(AppComponent);
    fixture.autoDetectChanges(true);
    await TestBed.inject(Router).navigateByUrl('/shefa');
    await fixture.whenStable();
    const host = fixture.nativeElement as HTMLElement;
    const page = fixture.debugElement.query(By.directive(PlainPageComponent));
    expect(host.querySelector('[data-testid="probe"]')!.textContent).toBe('before');

    TestBed.inject(NgZone).run(() => {
      (page.componentInstance as PlainPageComponent).value = 'after';
    });
    await fixture.whenStable();

    expect(host.querySelector('[data-testid="probe"]')!.textContent).toBe('after');
    vi.unstubAllGlobals();
  });
});
