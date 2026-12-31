import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Router, NavigationEnd, ActivatedRoute } from '@angular/router';
import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { signal } from '@angular/core';

import { Subject, of } from 'rxjs';

import { ElohimNavigatorComponent } from './elohim-navigator.component';
import { BannerService } from '@app/elohim/services/banner.service';
import { SessionHumanService } from '@elohim/identity';
import { HolochainClientService } from '@app/elohim/services/holochain-client.service';
import { IdentityService } from '@app/imagodei/services/identity.service';
import { AuthService } from '@app/imagodei/services/auth.service';
import { RunningContextService } from '@app/doorway/services/running-context.service';
import { UpgradeBannerProvider } from '@app/imagodei/services/providers/upgrade-banner.provider';
import { EprNavService } from '@app/elohim/services/epr-nav.service';
import { vi } from 'vitest';

describe('ElohimNavigatorComponent', () => {
  let component: ElohimNavigatorComponent;
  let fixture: ComponentFixture<ElohimNavigatorComponent>;
  let mockSessionHumanService: any;
  let mockRouter: any;
  let mockEprNav: any;
  let mockHolochainService: any;
  let mockIdentityService: any;
  let mockAuthService: any;
  let mockRunningContext: any;
  let mockBannerService: any;
  let mockUpgradeBannerProvider: any;
  let routerEventsSubject: Subject<unknown>;

  beforeEach(async () => {
    routerEventsSubject = new Subject();

    mockSessionHumanService = {
      session$: new Subject(),
      upgradePrompts$: new Subject(),
    };

    mockRouter = {
      navigate: vi.fn(),
      createUrlTree: vi.fn(),
      serializeUrl: vi.fn(),
      events: routerEventsSubject.asObservable(),
      url: '/lamad',
    };
    mockEprNav = {
      navigate: vi.fn(),
      ownsPath: vi.fn(() => true),
      recordHandoff: vi.fn(),
    };
    mockRouter.createUrlTree.mockReturnValue({
      root: {},
      queryParams: {},
      fragment: null,
      queryParamMap: new Map(),
    } as any);
    mockRouter.serializeUrl.mockReturnValue('/lamad');

    mockHolochainService = {
      state: signal('connected'),
      connection: signal({ state: 'connected' }),
      disconnect: vi.fn(),
      connect: vi.fn(),
      getDisplayInfo: vi.fn(),
    };
    mockHolochainService.getDisplayInfo.mockReturnValue({
      state: 'disconnected',
      mode: 'doorway',
      adminUrl: 'ws://localhost:8888',
      appUrl: 'ws://localhost:8888',
      agentPubKey: null,
      cellId: null,
      appId: 'elohim',
      dnaHash: null,
      connectedAt: null,
      hasStoredCredentials: false,
      networkSeed: null,
      error: null,
    });

    mockIdentityService = {
      logout: vi.fn(),
      mode: signal<'anonymous' | 'hosted' | 'steward'>('anonymous'),
      displayName: signal<string | null>(null),
      humanId: signal<string | null>(null),
    };

    mockAuthService = {
      isAuthenticated: vi.fn(),
      identifier: signal<string | null>(null),
      doorwayUrl: signal<string | null>(null),
    };
    mockAuthService.isAuthenticated.mockReturnValue(false);

    mockRunningContext = {
      startPeriodicDetection: vi.fn(),
      stopPeriodicDetection: vi.fn(),
      hasDoorwayCapableNode: vi.fn(),
    };
    mockRunningContext.hasDoorwayCapableNode.mockReturnValue(false);

    mockUpgradeBannerProvider = {
      upgradeModalRequested$: new Subject<void>(),
      providerId: 'upgrade-banner',
      notices$: of([]),
      dismissNotice: vi.fn(),
      handleAction: vi.fn(),
    };

    mockBannerService = {
      registerProvider: vi.fn(),
      unregisterProvider: vi.fn(),
      noticesForContext$: vi.fn(),
      dismissNotice: vi.fn(),
      handleAction: vi.fn(),
    };
    mockBannerService.noticesForContext$.mockReturnValue(of([]));

    await TestBed.configureTestingModule({
      imports: [ElohimNavigatorComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: Router, useValue: mockRouter },
        { provide: ActivatedRoute, useValue: { snapshot: {}, params: of({}) } },
        { provide: SessionHumanService, useValue: mockSessionHumanService },
        { provide: HolochainClientService, useValue: mockHolochainService },
        { provide: IdentityService, useValue: mockIdentityService },
        { provide: AuthService, useValue: mockAuthService },
        { provide: RunningContextService, useValue: mockRunningContext },
        { provide: BannerService, useValue: mockBannerService },
        { provide: UpgradeBannerProvider, useValue: mockUpgradeBannerProvider },
        { provide: EprNavService, useValue: mockEprNav },
      ],
    }).compileComponents();

    fixture = TestBed.createComponent(ElohimNavigatorComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  it('should subscribe to banner notices for context', () => {
    expect(mockBannerService.noticesForContext$).toHaveBeenCalledWith('lamad');
  });

  it('should delegate banner dismiss to BannerService', () => {
    const notice = {
      id: 'test-notice',
      providerId: 'test',
      severity: 'info' as const,
      priority: 'info' as const,
      contexts: ['global' as const],
      title: 'Test',
      dismissible: true,
      createdAt: new Date(),
    };

    // Simulate banner notices being set
    (component as any).bannerNotices = [notice];

    component.onBannerDismissed({ id: 'test-notice', severity: 'info', title: 'Test' });

    expect(mockBannerService.dismissNotice).toHaveBeenCalledWith(notice);
  });

  it('should delegate banner action to BannerService', () => {
    const notice = {
      id: 'test-notice',
      providerId: 'test',
      severity: 'info' as const,
      priority: 'info' as const,
      contexts: ['global' as const],
      title: 'Test',
      dismissible: true,
      createdAt: new Date(),
    };

    (component as any).bannerNotices = [notice];

    component.onBannerAction({
      alert: { id: 'test-notice', severity: 'info', title: 'Test' },
      action: { id: 'learn-more', label: 'Learn More' },
    });

    expect(mockBannerService.handleAction).toHaveBeenCalledWith(notice, 'learn-more');
  });

  it('should open upgrade modal when provider emits', () => {
    expect(component.showUpgradeModal).toBe(false);

    (mockUpgradeBannerProvider.upgradeModalRequested$ as Subject<void>).next();

    expect(component.showUpgradeModal).toBe(true);
  });

  describe('the shared bar', () => {
    const signIn = () => {
      mockIdentityService.mode.set('hosted');
      mockIdentityService.displayName.set('adam@alpha.elohim.host');
    };

    /** Render, let the element draw, and hand back its shadow tree. */
    async function bar(): Promise<ShadowRoot> {
      fixture.detectChanges();
      const nav = (fixture.nativeElement as HTMLElement).querySelector('elohim-navigator')!;
      await nav.updateComplete;
      return nav.shadowRoot!;
    }

    const byTestId = (root: ShadowRoot, id: string) =>
      root.querySelector<HTMLElement>(`[data-testid="${id}"]`);

    it('shows a visitor one sign-in, which comes back to this page', async () => {
      byTestId(await bar(), 'nav-login-button')!.click();
      expect(mockEprNav.navigate).toHaveBeenCalledWith(
        expect.stringMatching(/^\/identity\/login\?returnUrl=/)
      );
    });

    it('shows someone signed in their initial, and no sign-in', async () => {
      signIn();
      const root = await bar();
      expect(byTestId(root, 'nav-login-button')).toBeNull();
      expect(byTestId(root, 'profile-bubble')!.textContent!.trim()).toBe('A');
    });

    it('counts a person as signed in as soon as auth has succeeded', async () => {
      mockAuthService.isAuthenticated.mockReturnValue(true);
      mockIdentityService.mode.set('session'); // the identity state follows a moment later
      expect(byTestId(await bar(), 'nav-login-button')).toBeNull();
    });

    it('goes to a chosen place through the app, not a page load', async () => {
      byTestId(await bar(), 'nav-context-toggle')!.click();
      const link = byTestId(await bar(), 'context-app-shefa')!;
      const click = new MouseEvent('click', { bubbles: true, cancelable: true, composed: true });
      link.dispatchEvent(click);
      expect(mockEprNav.navigate).toHaveBeenCalledWith('/shefa');
      expect(click.defaultPrevented).toBe(true);
    });

    it.each(['doorway', 'account', 'you', 'debug', 'map'] as const)(
      'lists the place a person is in and marks it, wherever that is: %s',
      async here => {
        fixture.componentRef.setInput('context', here);
        byTestId(await bar(), 'nav-context-toggle')!.click();
        const marked = (await bar()).querySelectorAll('[role="menuitem"][aria-current="page"]');
        expect(Array.from(marked, item => item.getAttribute('data-testid'))).toEqual([
          `context-app-${here}`,
        ]);
      }
    );

    it('signs out from the menu and goes home', async () => {
      signIn();
      byTestId(await bar(), 'profile-bubble')!.click();
      byTestId(await bar(), 'logout-button')!.click();
      await fixture.whenStable();
      expect(mockIdentityService.logout).toHaveBeenCalled();
      expect(mockEprNav.navigate).toHaveBeenCalledWith('/');
    });

    it('searches inside the place the person is in', async () => {
      fixture.componentRef.setInput('showSearch', true);
      const input = byTestId(await bar(), 'nav-search-input') as HTMLInputElement;
      input.value = 'a & b';
      input.dispatchEvent(new Event('input'));
      input.form!.requestSubmit();
      expect(mockEprNav.navigate).toHaveBeenCalledWith('/lamad/search?q=a%20%26%20b');
    });
  });
});
