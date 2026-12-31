import {
  ChangeDetectionStrategy,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  Input,
  OnDestroy,
  OnInit,
  computed,
  inject,
  input,
  isDevMode,
  signal,
} from '@angular/core';
import { Router, RouterLink, RouterLinkActive } from '@angular/router';

// @coverage: 44.6% (2026-02-24)

import { map, takeUntil } from 'rxjs/operators';

import { ELOHIM_IDENTITY_ROUTES, placesFrom, type ElohimContextApp } from 'elohim-core';
import 'elohim-core/register';
import { Subject } from 'rxjs';

import { RunningContextService } from '@app/doorway/services/running-context.service';
import { AgencyBadgeComponent } from '@app/imagodei/components/agency-badge/agency-badge.component';
import { ConnectionIndicatorComponent } from '@app/imagodei/components/connection-indicator/connection-indicator.component';
import { UpgradeModalComponent } from '@app/imagodei/components/upgrade-modal/upgrade-modal.component';
import { AuthService } from '@app/imagodei/services/auth.service';
import { IdentityService } from '@app/imagodei/services/identity.service';
import { UpgradeBannerProvider } from '@app/imagodei/services/providers/upgrade-banner.provider';

import { SessionHuman, SessionHumanService } from '@elohim/identity';

import { environment } from '../../../../environments/environment';
import { DebugModeService } from '../../../services/debug-mode.service';
import {
  AlertBannerComponent,
  AlertData,
  AlertAction,
} from '../../../shared/components/alert-banner';
import { BannerNotice, bannerNoticeToAlertData } from '../../models/banner-notice.model';
import { BannerService } from '../../services/banner.service';
import { EprNavService } from '../../services/epr-nav.service';

import { plannedLast, type PageSection } from './section.model';

export type ContextApp = ElohimContextApp;

/**
 * The frame every elohim-app page sits in: the shared top bar, an optional row
 * or column of the place's own pages, and the one main landmark.
 *
 * The bar is `<elohim-navigator>`, the same element lamad uses. This component
 * only tells it who is signed in and which places exist, and turns what it
 * asks for into navigation, search and sign-out.
 */
@Component({
  selector: 'app-elohim-navigator',
  standalone: true,
  imports: [
    RouterLink,
    RouterLinkActive,
    AgencyBadgeComponent,
    ConnectionIndicatorComponent,
    AlertBannerComponent,
    UpgradeModalComponent,
  ],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './elohim-navigator.component.html',
  // OnPush-unsafe: raw subscribes masked by router co-trigger — see backlog-onpush-eager-debt-inventory
  changeDetection: ChangeDetectionStrategy.Eager,
  styleUrls: ['./elohim-navigator.component.css'],
})
export class ElohimNavigatorComponent implements OnInit, OnDestroy {
  /** The place this page belongs to; leave empty for a page that is in none of them. */
  readonly context = input<ContextApp | ''>('lamad');

  /** Whether to show search. Only for a place that has a search page. */
  @Input() showSearch = false;

  /** The place's own pages. Those that are not built yet are drawn last, under one name. */
  @Input({ transform: plannedLast }) sections: readonly PageSection[] = [];

  /** Name of that navigation, for a person who hears the page. */
  @Input() sectionsLabel = '';

  /** A row under the bar, or a column beside the page. Both are a row on a phone. */
  @Input() sectionsLayout: 'row' | 'column' = 'row';

  @Input() sectionsTestid: string | null = null;

  /** Session human state, for the upgrade offer */
  session: SessionHuman | null = null;

  /** Banner notices mapped to AlertData for the template */
  bannerAlerts: AlertData[] = [];

  /** Active banner notices (kept for delegation) */
  private bannerNotices: BannerNotice[] = [];

  showUpgradeModal = false;

  /** The agency summary reads several services, so it is there only while the menu is open. */
  readonly identityMenuOpen = signal(false);

  readonly identityRoutes = ELOHIM_IDENTITY_ROUTES;

  readonly identityService = inject(IdentityService);
  readonly authService = inject(AuthService);
  private readonly runningContext = inject(RunningContextService);
  private readonly debugMode = inject(DebugModeService);
  private readonly sessionHumanService = inject(SessionHumanService);
  private readonly router = inject(Router);
  private readonly bannerService = inject(BannerService);
  private readonly upgradeBannerProvider = inject(UpgradeBannerProvider);
  private readonly eprNav = inject(EprNavService);

  private readonly destroy$ = new Subject<void>();

  /** The places this person can go, and the one they are in. */
  readonly contextApps = computed(() => {
    const also: ContextApp[] = [];
    if (this.runningContext.hasDoorwayCapableNode() || isDevMode()) also.push('doorway');
    if (this.debugMode.navVisible() || environment.features?.showDebug) also.push('debug');
    return placesFrom(this.context(), also);
  });

  /**
   * Signed in, as the identity layer or the auth layer sees it. Auth succeeds
   * a moment before the identity state follows, so either one is enough.
   */
  readonly isAuthenticated = computed(() => {
    const mode = this.identityService.mode();
    return mode === 'hosted' || mode === 'steward' || this.authService.isAuthenticated();
  });

  ngOnInit(): void {
    // Learn whether this person runs a doorway
    this.runningContext.startPeriodicDetection();

    this.sessionHumanService.session$.pipe(takeUntil(this.destroy$)).subscribe(session => {
      this.session = session;
    });

    this.bannerService
      .noticesForContext$(this.context() as 'global' | 'lamad' | 'shefa' | 'qahal' | 'doorway')
      .pipe(
        map(notices => {
          this.bannerNotices = notices;
          return notices.map(bannerNoticeToAlertData);
        }),
        takeUntil(this.destroy$)
      )
      .subscribe(alerts => {
        this.bannerAlerts = alerts;
      });

    this.upgradeBannerProvider.upgradeModalRequested$
      .pipe(takeUntil(this.destroy$))
      .subscribe(() => {
        this.showUpgradeModal = true;
      });
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
    this.runningContext.stopPeriodicDetection();
  }

  // =========================================================================
  // What the bar asks for
  // =========================================================================

  /** A destination in the bar was chosen. Take it over from the browser. */
  onNavigate(event: Event): void {
    const route = (event as CustomEvent<{ route?: string }>).detail?.route;
    if (!route) return;
    event.preventDefault();
    this.eprNav.navigate(route);
  }

  /** The search box also fires the browser's own `search` event, which has no detail. */
  onSearch(event: Event): void {
    const query = (event as CustomEvent<{ query?: string } | null>).detail?.query;
    if (!query) return;
    this.eprNav.navigate(`/${this.context()}/search?q=${encodeURIComponent(query)}`);
  }

  onIdentityMenuToggle(event: Event): void {
    this.identityMenuOpen.set((event as CustomEvent<{ open: boolean }>).detail.open);
  }

  async onLogout(): Promise<void> {
    await this.identityService.logout();
    this.eprNav.navigate('/');
  }

  // =========================================================================
  // Notices and the upgrade offer
  // =========================================================================

  closeUpgradeModal(): void {
    this.showUpgradeModal = false;
  }

  goToRegister(): void {
    const returnUrl = encodeURIComponent(this.router.url);
    this.eprNav.navigate(`${this.identityRoutes.register}?returnUrl=${returnUrl}`);
  }

  onBannerDismissed(alert: AlertData): void {
    const notice = this.bannerNotices.find(n => n.id === alert.id);
    if (notice) {
      this.bannerService.dismissNotice(notice);
    }
  }

  onBannerAction(event: { alert: AlertData; action: AlertAction }): void {
    const notice = this.bannerNotices.find(n => n.id === event.alert.id);
    if (notice) {
      this.bannerService.handleAction(notice, event.action.id);
    }
  }
}
