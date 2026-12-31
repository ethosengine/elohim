import {
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  computed,
  inject,
  OnInit,
  OnDestroy,
} from '@angular/core';
import { RouterOutlet, Router, NavigationEnd } from '@angular/router';

// @coverage: 52.9% (2026-02-24)

import { filter, takeUntil } from 'rxjs/operators';

import { Subject } from 'rxjs';

import 'elohim-core/register';
import { OBSERVATION_BEARER } from '@elohim/rea-runtime';
import { ELOHIM_IDENTITY_ROUTES, ELOHIM_PLACES, skipToMain } from 'elohim-core';

import { LAMAD_IDENTITY, type ILamadIdentity } from '../../interfaces/cross-pillar.interface';

import { DataLoaderService } from '../../services/data-loader.service';

import { RendererInitializerService } from '../../renderers/renderer-initializer.service';

import { SyncProgressComponent } from '../sync-progress/sync-progress.component';

@Component({
  selector: 'app-lamad-layout',
  standalone: true,
  imports: [RouterOutlet, SyncProgressComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './lamad-layout.component.html',
  styleUrls: ['./lamad-layout.component.css'],
  // OnPush-unsafe: ngOnInit subscribe mutation (readiness gate) — see backlog-onpush-eager-debt-inventory
  changeDetection: ChangeDetectionStrategy.Eager,
})
export class LamadLayoutComponent implements OnInit, OnDestroy {
  isReady = false;
  isHomePage = false;

  /** Whether the page now showing brings its own main landmark (the editor). */
  pageHasOwnMain = false;

  /** The search page brings its own search box; a second one in the bar would compete with it. */
  isSearchPage = false;

  /** The shared list of places: the same one every other bundle shows. */
  readonly navigatorApps = [...ELOHIM_PLACES];
  readonly navigatorIdentityRoutes = ELOHIM_IDENTITY_ROUTES;

  /** Who is signed in; also signs the person out. */
  readonly identity: ILamadIdentity = inject(LAMAD_IDENTITY);

  /** The signed-in person's session, shared with the shell; none when nobody is signed in. */
  private readonly sessionToken = inject(OBSERVATION_BEARER, {
    optional: true,
  });

  /**
   * Not `identity.isAuthenticated()`: that is true for a visitor's browsing
   * session as well. Nor the mode alone: it needs a conductor, and this bundle
   * often has none, so a signed-in person would be asked to sign in again.
   */
  readonly signedIn = computed(
    () => !!this.sessionToken?.() || ['hosted', 'steward'].includes(this.identity.mode())
  );

  private readonly destroy$ = new Subject<void>();

  constructor(
    private readonly changeDetector: ChangeDetectorRef,
    private readonly dataLoader: DataLoaderService,
    private readonly router: Router,
    // Injecting RendererInitializerService triggers renderer registration
    private readonly _rendererInit: RendererInitializerService
  ) {}

  ngOnInit(): void {
    // Lightweight check that data layer is accessible
    // Uses checkReadiness() instead of getContentIndex() to avoid loading all content
    this.dataLoader
      .checkReadiness()
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: () => {
          this.isReady = true;
          this.changeDetector.markForCheck();
        },
        error: () => {
          this.isReady = true; // Still mark ready to show error state
          this.changeDetector.markForCheck();
        },
      });

    // Track route for UI state
    this.router.events
      .pipe(
        filter(event => event instanceof NavigationEnd),
        takeUntil(this.destroy$)
      )
      .subscribe(() => {
        this.readAddress();
      });

    this.readAddress();
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  private readAddress(): void {
    this.pageHasOwnMain = /^\/resource\/[^/]+\/edit/.test(this.router.url);
    this.isSearchPage = /^\/search(\?|$)/.test(this.router.url);
    // router.url is already base-stripped (bundle served with <base href="/lamad/">), // route-literal-ok: doc comment describing base-href stripping
    // so the home route is the bare '/'. Tolerate a trailing query string and the
    // empty string the Router reports before the first navigation commits.
    this.isHomePage =
      this.router.url === '/' || this.router.url === '' || this.router.url.startsWith('/?');
  }

  skipToMain(event: Event): void {
    skipToMain(event, 'main-content');
  }

  /**
   * Navigator routes are protocol-absolute. Lamad-owned ones go through this
   * bundle's router (base-href '/lamad/' is stripped); everything else is a // route-literal-ok: doc comment describing base-href stripping
   * cross-bundle handoff to the doorway-projected address.
   */
  onNavigatorNavigate(event: Event): void {
    const route = (event as CustomEvent<{ route?: string }>).detail?.route;
    if (!route) return;
    event.preventDefault(); // this host routes it; the browser must not follow the link too
    // lint-route-literals requires its annotation on the same line as the literal,
    // and the line is over the print width — keep prettier off it.
    // prettier-ignore
    if (route === '/lamad' || route.startsWith('/lamad/')) { // route-literal-ok: own-bundle prefix detection (base-href handoff), not a minted link
      void this.router.navigateByUrl(route.slice('/lamad'.length) || '/'); // route-literal-ok: base-href strip length, not a minted link
    } else {
      globalThis.location.assign(route);
    }
  }

  /** The search box also fires the browser's own `search` event, which has no detail. */
  onNavigatorSearch(event: Event): void {
    const query = (event as CustomEvent<{ query?: string } | null>).detail?.query;
    if (query) void this.router.navigate(['/search'], { queryParams: { q: query } });
  }

  async onNavigatorLogout(): Promise<void> {
    await this.identity.logout?.();
    globalThis.location.assign('/');
  }
}
