import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  OnInit,
  OnDestroy,
  inject,
  effect,
  signal,
} from '@angular/core';
import { RouterOutlet, Router, NavigationEnd, NavigationError } from '@angular/router';

import { filter } from 'rxjs/operators';

import { installEprLinkInterceptor, installEprResolutionProvider } from 'elohim-core';

import { BlobBootstrapService } from '@app/lamad/services/blob-bootstrap.service';

import { environment } from '../environments/environment';

import { EPR_RESOLUTION_PROVIDER } from './elohim/providers/epr-resolution.provider';
import { EprNavService } from './elohim/services/epr-nav.service';
import { HolochainClientService } from './elohim/services/holochain-client.service';
import { resolveDoorwayUrl } from './elohim/utils/runtime-doorway';
import { AuthService } from './imagodei/services/auth.service';
import { TauriAuthService } from './imagodei/services/tauri-auth.service';
import { ThemeService } from './services/theme.service';

// @coverage: 88.4% (2026-02-24)

/** Connection retry configuration */
interface RetryConfig {
  maxAttempts: number;
  baseDelayMs: number;
  maxDelayMs: number;
  backoffMultiplier: number;
}

@Component({
  selector: 'app-root',
  imports: [RouterOutlet],
  templateUrl: './app.component.html',
  styleUrl: './app.component.css',
  // OnPush-unsafe: ROOT view — an OnPush root is never marked dirty, so a global
  // ApplicationRef tick skips it and freezes change detection for the whole
  // non-signal tree. See backlog-onpush-eager-debt-inventory.
  changeDetection: ChangeDetectionStrategy.Eager,
})
export class AppComponent implements OnInit, OnDestroy {
  title = 'elohim-app';

  /**
   * What the first page is doing. The router draws nothing until it has a page,
   * so while there is none the shell says what is happening.
   */
  readonly firstPage = signal<'opening' | 'failed' | 'open'>('opening');

  private readonly eprNav = inject(EprNavService);
  private readonly holochainService = inject(HolochainClientService);
  private readonly blobBootstrap = inject(BlobBootstrapService);
  private readonly authService = inject(AuthService);
  private readonly tauriAuth = inject(TauriAuthService);
  private readonly elRef = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly eprResolution = inject(EPR_RESOLUTION_PROVIDER);

  /** Retry configuration for connection attempts */
  private readonly retryConfig: RetryConfig = {
    maxAttempts: 5,
    baseDelayMs: 1000,
    maxDelayMs: 30000,
    backoffMultiplier: 2,
  };

  /** Track retry state */
  private connectionAttempt = 0;
  private retryTimeoutId: ReturnType<typeof setTimeout> | null = null;
  private isDestroyed = false;
  private holochainInitialized = false;
  /** Teardown for the capture-phase EPR link interceptor installed in ngOnInit. */
  private eprInterceptorCleanup: (() => void) | null = null;
  /** Teardown for the ambient EPR resolution provider installed in ngOnInit. */
  private eprResolutionCleanup: (() => void) | null = null;

  private readonly router = inject(Router);

  /** Held here so that every page carries the person's theme, also the one the server renders. */
  private readonly theme = inject(ThemeService);

  constructor() {
    // Post-unlock trigger (Tauri): when status transitions to 'authenticated' after needs_unlock,
    // initialize Holochain connection (which was deferred during lock gate)
    effect(() => {
      if (this.tauriAuth.status() === 'authenticated' && !this.holochainInitialized) {
        this.holochainInitialized = true;
        void this.initializeHolochainConnection();
      }
    });

    // Post-login trigger (Browser): when auth state transitions to authenticated,
    // initialize Holochain connection (deferred until login for browser visitors)
    effect(() => {
      if (
        !this.tauriAuth.isTauriEnvironment() &&
        this.authService.isAuthenticated() &&
        !this.holochainInitialized
      ) {
        this.holochainInitialized = true;
        void this.initializeHolochainConnection();
      }
    });
  }

  ngOnInit(): void {
    this.router.events.pipe(filter(event => event instanceof NavigationEnd)).subscribe(() => {
      this.firstPage.set('open');
    });
    this.router.events.pipe(filter(event => event instanceof NavigationError)).subscribe(() => {
      this.firstPage.update(state => (state === 'opening' ? 'failed' : state));
    });

    // Register web+epr protocol handler (browser primitive for EPR links)
    this.registerEprProtocolHandler();

    // Cross-bundle anchors (e.g. /lamad) are EPR-native: capture-phase
    // interception beats stale routerLink 404s; ownsPath derives from the
    // live router config. Explicit install wins over page-chrome's default.
    this.eprInterceptorCleanup = installEprLinkInterceptor({
      explicit: true,
      ownsPath: p => this.eprNav.ownsPath(p),
      beforeCrossBundle: () => this.eprNav.recordHandoff(),
    });

    // Install the ambient EPR resolution provider on the SAME shell root as the
    // interceptor. Every <elohim-*> element beneath app-root resolves through
    // this one provider via @lit/context, replacing per-element `.resolver`
    // hand-wiring — one answer to "what does resolving mean" for the surface.
    this.eprResolutionCleanup = installEprResolutionProvider(
      this.elRef.nativeElement,
      this.eprResolution
    );

    // Initialize auth and connections
    void this.initializeApp();
  }

  /**
   * Register web+epr:// as a custom protocol handler.
   * When a user clicks a web+epr: link outside the app (email, other apps),
   * the browser opens this app's /resolve route.
   */
  private registerEprProtocolHandler(): void {
    try {
      if ('registerProtocolHandler' in navigator) {
        // eslint-disable-next-line no-restricted-syntax -- inside try/catch SSR fallback (navigator being undefined in the V8 SSR runtime is caught below and silently ignored)
        navigator.registerProtocolHandler(
          'web+epr',
          // eslint-disable-next-line no-restricted-syntax -- inside try/catch SSR fallback, only reached in-browser (navigator.registerProtocolHandler check above already gates this line)
          `${globalThis.location.origin}/resolve?uri=%s`
        );
      }
    } catch {
      // Protocol handler registration fails silently in some contexts
      // (e.g., non-HTTPS, cross-origin iframes). Not critical.
    }
  }

  /**
   * Initialize the application - check for Tauri session first, then connections.
   */
  private async initializeApp(): Promise<void> {
    // In Tauri environment, check for existing session first
    if (this.tauriAuth.isTauriEnvironment()) {
      await this.tauriAuth.initialize();

      if (this.tauriAuth.needsLogin()) {
        void this.router.navigate(['/identity/login'], {
          queryParams: { launcher: 'true' },
        });
        return;
      }

      if (this.tauriAuth.needsUnlock()) {
        // Route to lock screen — don't init Holochain yet (deferred until unlock)
        void this.router.navigate(['/identity/login']);
        return;
      }

      // Authenticated (standalone mode) — mark as initialized so effect doesn't double-fire
      this.holochainInitialized = true;
      await this.initializeHolochainConnection();
      return;
    }

    // Browser path: start content services (doorway + blobs), defer Holochain to post-auth.
    // Content is served via the doorway projection tier — no Holochain needed for visitors.
    await this.initializeContentServices();

    // Only connect to Holochain if already authenticated (returning user with valid token)
    if (this.authService.isAuthenticated()) {
      this.holochainInitialized = true;
      await this.initializeHolochainConnection();
    }
    // Otherwise: Holochain connection deferred until login (via browser auth effect)
  }

  ngOnDestroy(): void {
    this.isDestroyed = true;
    if (this.retryTimeoutId) {
      clearTimeout(this.retryTimeoutId);
      this.retryTimeoutId = null;
    }
    // Remove the capture-phase EPR link interceptor listener
    this.eprInterceptorCleanup?.();
    // Detach the ambient EPR resolution provider
    this.eprResolutionCleanup?.();
    // Clean up Tauri event listeners
    this.tauriAuth.destroy();
  }

  /**
   * Initialize content services that work without Holochain.
   * Doorway projection tier serves content for all visitors (authenticated or not).
   */
  private async initializeContentServices(): Promise<void> {
    // Test doorway availability (non-blocking, informational)
    await this.testDoorwayConnection();

    // Start blob bootstrap regardless of connectivity
    // It will serve cached blobs and upgrade to streaming when services connect
    this.blobBootstrap.startBootstrap();
  }

  /**
   * Initialize Holochain connection for agent-centric data.
   *
   * Architecture:
   * - CONTENT: Served from doorway projection (SQLite) or local storage (Tauri)
   *   - ElohimClient handles mode-aware routing automatically
   *   - App works fully offline with cached/local content
   *
   * - AGENT DATA: Holochain DHT (identity, attestations, points)
   *   - Optional - app degrades gracefully without it
   *   - Uses exponential backoff retry for connection
   *
   * Graceful degradation scenarios:
   * - Doorway + Holochain: Full functionality
   * - Doorway only: Content works, agent features degraded
   * - Tauri (local): Full offline functionality via local SQLite
   * - Neither: Cached content only, no writes
   */
  private async initializeHolochainConnection(): Promise<void> {
    // Ensure content services are running (idempotent for Tauri path)
    await this.initializeContentServices();

    // Only attempt Holochain connection if config exists
    // Holochain is only for agent-centric data (identity, attestations, points)
    if (!environment.holochain?.adminUrl) {
      // Holochain config not found - running in content-only mode
      return;
    }

    await this.attemptConnection();
  }

  /**
   * Test doorway projection API availability.
   * Non-blocking - returns false on any error.
   */
  private async testDoorwayConnection(): Promise<boolean> {
    const doorwayUrl = environment.client?.doorwayUrl;
    if (!doorwayUrl) {
      return false;
    }

    try {
      const controller = new AbortController();
      const timeoutId = setTimeout(() => controller.abort(), 3000);

      const response = await fetch(`${resolveDoorwayUrl(doorwayUrl)}/health`, {
        signal: controller.signal,
      });

      clearTimeout(timeoutId);
      return response.ok;
    } catch {
      // Silent fail - graceful degradation
      return false;
    }
  }

  /**
   * Attempt Holochain connection with retry support.
   * Holochain is used for agent-centric data only (identity, attestations, points).
   */
  private async attemptConnection(): Promise<void> {
    if (this.isDestroyed) return;

    this.connectionAttempt++;
    const { maxAttempts, baseDelayMs, maxDelayMs, backoffMultiplier } = this.retryConfig;

    try {
      // Connection attempt ${this.connectionAttempt}/${maxAttempts}

      // Attempt full connection (admin + app interface)
      await this.holochainService.connect();

      if (this.holochainService.isConnected()) {
        // Connection successful - reset retry counter
        this.connectionAttempt = 0;
      }
    } catch {
      if (this.connectionAttempt < maxAttempts) {
        // Calculate delay with exponential backoff + deterministic jitter
        const exponentialDelay =
          baseDelayMs * Math.pow(backoffMultiplier, this.connectionAttempt - 1);
        // Use deterministic jitter based on attempt number (avoids Math.random)
        const jitter = (this.connectionAttempt * 200) % 1000;
        const delay = Math.min(exponentialDelay + jitter, maxDelayMs);
        // Schedule retry
        this.retryTimeoutId = setTimeout(() => {
          if (!this.isDestroyed) {
            void this.attemptConnection();
          }
        }, delay);
      } else {
        // Max retries reached - log and continue without throwing
        // Reset for potential future reconnection attempts
        this.connectionAttempt = 0;
      }
    }
  }

  /**
   * Public method to manually retry connection (can be called from UI)
   */
  public retryConnection(): void {
    // Reset counter for fresh retry sequence
    this.connectionAttempt = 0;

    // Cancel any pending retry
    if (this.retryTimeoutId) {
      clearTimeout(this.retryTimeoutId);
      this.retryTimeoutId = null;
    }

    // Attempt connection
    void this.initializeHolochainConnection();
  }

  /**
   * Move the keyboard to the page's main content. Pages come and go under this
   * shell and few carry the id the link names, so look for the main that is
   * there now, or for the element with that id where the main is inside an
   * element's shadow; with neither, let the browser follow the link.
   */
  skipToMain(event: Event): void {
    const main = this.elRef.nativeElement.querySelector<HTMLElement>(
      'main, [role="main"], #main-content'
    );
    if (!main) return;
    event.preventDefault();
    if (!main.hasAttribute('tabindex')) main.setAttribute('tabindex', '-1');
    main.focus();
  }
}
