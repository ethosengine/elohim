import { CommonModule, DOCUMENT, isPlatformBrowser } from '@angular/common';
import {
  CUSTOM_ELEMENTS_SCHEMA,
  ChangeDetectorRef,
  Component,
  DestroyRef,
  ElementRef,
  EventEmitter,
  Input,
  NgZone,
  OnChanges,
  Output,
  PLATFORM_ID,
  SimpleChanges,
  ViewChild,
  inject,
} from '@angular/core';
import { DomSanitizer, SafeResourceUrl } from '@angular/platform-browser';

// @coverage: 80.7% (2026-02-24)

import 'elohim-core/register';

import { ContentNode } from '../../models/content-node.model';

/**
 * HTML5 app content structure for doorway-served apps.
 * When contentFormat is 'html5-app', the content object should have this shape.
 */
export interface Html5AppContent {
  /** App slug for URL namespace (e.g., 'evolution-of-trust') */
  slug: string;
  /** Entry point file within the zip (e.g., 'index.html') */
  entryPoint: string;
  /** Optional fallback URL if doorway is unavailable */
  fallbackUrl?: string;
  /** What the app asks for beyond running its scripts (e.g. 'popups'). */
  capabilities?: string[];
}

/**
 * Which static frame the template draws. Angular refuses a bound `sandbox`
 * (NG0910), so each policy is its own literal iframe:
 * - `open`: the record declares no policy, or declares allow-same-origin.
 * - `sealed`: the record declares a sandbox without allow-same-origin, so the
 *   app gets an origin of its own and cannot reach the page around it.
 * - `sealed-popups`: sealed, and the app asks for popups. A popup keeps the
 *   seal: allow-popups-to-escape-sandbox is never given, because an escaped
 *   window could reopen /apps/<slug> unsealed on the site's own origin.
 */
export type FramePolicy = 'open' | 'sealed' | 'sealed-popups';

const THEME_CHANGED_EVENT = 'elohim-theme-changed';
const DEFAULT_FRAME_TITLE = 'Interactive content';
/** After this long, waiting quietly is no longer an answer. */
const SLOW_AFTER_MS = 10_000;
const RECORD_ID = /^[a-z0-9][a-z0-9-]{0,127}$/;

/** A record a framed app asks the page to open, by name. */
export interface OpenRecordRequest {
  id: string;
  /** The part of the record's page to land on. The page decides which it knows. */
  section: string | null;
}

/**
 * IframeRendererComponent - Renders external content in a sandboxed iframe.
 *
 * Supports two modes:
 * 1. Direct URL mode: content is a URL string (e.g., video-embed format)
 * 2. HTML5 App mode: content is Html5AppContent, served via doorway's /apps/ endpoint
 *
 * For HTML5 apps, the component builds the doorway URL:
 *   `${doorwayUrl}/apps/${slug}/${entryPoint}`
 *
 * The doorway handles zip extraction, caching, and serving with proper headers.
 *
 * Messages between the page and a framed app, both ways, and nothing else:
 * - page to app: `{type: 'elohim:theme', theme: 'light' | 'dark'}`, when the
 *   frame loads and when the page's theme changes. Nothing secret is sent.
 * - app to page: `{type: 'elohim:escape'}`, when Escape is pressed and the app
 *   has nothing of its own open to close. It can only ask to leave Focus.
 * - app to page: `{type: 'elohim:open', id, section?}`, when the reader follows a
 *   link to another record. A tab a sealed app opens is sealed too, and our own
 *   pages cannot start in it, so the page opens it. The app names a record, never
 *   an address, and is heard only just after the reader's own click or key.
 *
 * The frame's size comes from the `--app-frame-*` custom properties when a
 * page around it sets them, and from this component's own defaults otherwise.
 */
@Component({
  selector: 'app-iframe-renderer',
  standalone: true,
  imports: [CommonModule],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <div class="iframe-container" [class.loading]="loading">
      @if (loading || errorMessage) {
        <!-- One panel for waiting, waiting too long, and not getting it -->
        <div class="frame-state">
          <elohim-state-panel
            [attr.state]="errorMessage ? 'could-not-load' : 'loading'"
            [attr.no-retry]="safeUrl ? null : ''"
            (retry)="retry()"
          >
            <p slot="heading">{{ stateHeading }}</p>
            @if (errorMessage) {
              <p>{{ errorMessage }}</p>
            } @else if (slow) {
              <p>It may still open if you wait.</p>
              <button type="button" slot="action" (click)="retry()">Try again</button>
            }
            @if ((errorMessage || slow) && newTabUrl) {
              <a slot="action" [href]="newTabUrl" target="_blank" rel="noopener">
                Open it in a new tab
              </a>
            }
          </elohim-state-panel>
        </div>
      }
      @if (safeUrl) {
        @switch (framePolicy) {
          @case ('sealed') {
            <iframe
              #frame
              [src]="safeUrl"
              [title]="frameTitle"
              sandbox="allow-scripts"
              class="iframe-content"
              [class.hidden]="loading"
              allowfullscreen
              (load)="onIframeLoad()"
              (error)="onIframeError()"
            ></iframe>
          }
          @case ('sealed-popups') {
            <iframe
              #frame
              [src]="safeUrl"
              [title]="frameTitle"
              sandbox="allow-scripts allow-popups"
              class="iframe-content"
              [class.hidden]="loading"
              allowfullscreen
              (load)="onIframeLoad()"
              (error)="onIframeError()"
            ></iframe>
          }
          @default {
            <iframe
              #frame
              [src]="safeUrl"
              [title]="frameTitle"
              sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
              class="iframe-content"
              [class.hidden]="loading"
              allowfullscreen
              (load)="onIframeLoad()"
              (error)="onIframeError()"
            ></iframe>
          }
        }
      }
    </div>
  `,
  styleUrls: ['./iframe-renderer.component.css'],
})
export class IframeRendererComponent implements OnChanges {
  @Input() node!: ContentNode;
  /** The framed app asked to leave Focus (Escape, with nothing of its own open). */
  @Output() readonly leaveFocus = new EventEmitter<void>();
  /** The reader followed a link to another record inside the framed app. */
  @Output() readonly openRecord = new EventEmitter<OpenRecordRequest>();

  @ViewChild('frame') private readonly frame?: ElementRef<HTMLIFrameElement>;

  safeUrl: SafeResourceUrl | null = null;
  loading = true;
  /** Still waiting after {@link SLOW_AFTER_MS}: say so, and offer a way out. */
  slow = false;
  errorMessage: string | null = null;
  fallbackUrl: string | null = null;
  framePolicy: FramePolicy = 'open';
  frameTitle = DEFAULT_FRAME_TITLE;

  private hostsApp = false;
  private frameUrl = '';
  private slowTimer?: ReturnType<typeof setTimeout>;
  /** Counts attempts, so a late answer about an earlier one is ignored. */
  private attempt = 0;
  private readonly cdr = inject(ChangeDetectorRef);
  private readonly zone = inject(NgZone);
  private readonly sanitizer = inject(DomSanitizer);
  private readonly document = inject(DOCUMENT);

  constructor() {
    inject(DestroyRef).onDestroy(() => clearTimeout(this.slowTimer));
    const win = this.document.defaultView;
    if (!win || !isPlatformBrowser(inject(PLATFORM_ID))) return;
    win.addEventListener('message', this.onFrameMessage);
    win.addEventListener(THEME_CHANGED_EVENT, this.onThemeChanged);
    inject(DestroyRef).onDestroy(() => {
      win.removeEventListener('message', this.onFrameMessage);
      win.removeEventListener(THEME_CHANGED_EVENT, this.onThemeChanged);
    });
  }

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['node'] && this.node) {
      this.start();
    }
  }

  /**
   * Where the app can be opened on its own. A sealed app is never offered at our
   * own address: outside its frame it would run unsealed on this site's origin.
   */
  get newTabUrl(): string | null {
    return this.fallbackUrl ?? (this.framePolicy === 'open' ? this.frameUrl || null : null);
  }

  get stateHeading(): string {
    if (this.errorMessage) return 'This app did not open';
    return this.slow ? 'This is taking a while' : 'Opening the app…';
  }

  onIframeLoad(): void {
    this.sendTheme(this.document.documentElement.getAttribute('data-theme'));
    if (this.hostsApp) {
      void this.checkServed(this.attempt);
    } else {
      this.settle();
    }
  }

  onIframeError(): void {
    this.settle('We could not reach it just now. Try again in a moment.');
  }

  retry(): void {
    this.safeUrl = null;
    // The old frame has to leave the page, or asking for the same address does nothing.
    this.cdr.detectChanges();
    this.start();
  }

  private start(): void {
    this.attempt++;
    this.loading = true;
    this.slow = false;
    this.errorMessage = null;
    this.configureIframe();
    clearTimeout(this.slowTimer);
    if (!this.loading || !this.document.defaultView) return;
    // Outside the zone: a wait of ten seconds is not work the page is still doing.
    this.zone.runOutsideAngular(() => {
      this.slowTimer = setTimeout(() => {
        this.slow = this.loading;
        this.cdr.markForCheck();
      }, SLOW_AFTER_MS);
    });
  }

  private settle(problem: string | null = null): void {
    clearTimeout(this.slowTimer);
    this.loading = false;
    this.slow = false;
    this.errorMessage = problem;
    this.cdr.markForCheck();
  }

  /**
   * A frame reports "loaded" for an error page too, so ask for the same address
   * (already held by the browser) and read how it was answered. Not being able
   * to ask says nothing against the app.
   */
  private async checkServed(attempt: number): Promise<void> {
    const status = await fetch(this.frameUrl, { cache: 'force-cache' })
      .then(answer => {
        void answer.body?.cancel();
        return answer.status;
      })
      .catch(() => 200);
    if (attempt !== this.attempt) return;
    if (status < 400) {
      this.settle();
    } else if (status === 404 || status === 410) {
      this.settle('This doorway does not hold its files.');
    } else {
      this.settle('We could not reach it just now. Try again in a moment.');
    }
  }

  private readonly onFrameMessage = (event: MessageEvent<unknown>): void => {
    const app = this.frame?.nativeElement.contentWindow;
    if (!app || event.source !== app) return;
    const said = event.data as { type?: unknown; id?: unknown; section?: unknown } | null;
    if (said?.type === 'elohim:escape') this.leaveFocus.emit();
    if (said?.type !== 'elohim:open' || !this.hostsApp) return;
    if (typeof said.id !== 'string' || !RECORD_ID.test(said.id)) return;
    if (!this.document.defaultView?.navigator.userActivation?.isActive) return;
    this.openRecord.emit({
      id: said.id,
      section: typeof said.section === 'string' ? said.section : null,
    });
  };

  private readonly onThemeChanged = (event: Event): void => {
    const changed = (event as CustomEvent<{ theme?: unknown }>).detail?.theme;
    this.sendTheme(changed ?? this.document.documentElement.getAttribute('data-theme'));
  };

  /**
   * Tell a hosted app which theme the page wears. A sealed frame has no origin
   * to address, hence the '*'; the message says light or dark and nothing else.
   */
  private sendTheme(chosen: unknown): void {
    if (!this.hostsApp) return;
    const deviceIsDark =
      this.document.defaultView?.matchMedia?.('(prefers-color-scheme: dark)').matches ?? false;
    const ofDevice = deviceIsDark ? 'dark' : 'light';
    const theme = chosen === 'light' || chosen === 'dark' ? chosen : ofDevice;
    this.frame?.nativeElement.contentWindow?.postMessage({ type: 'elohim:theme', theme }, '*');
  }

  /** Read the record's declared policy; see {@link FramePolicy}. */
  private policyFor(content: unknown): FramePolicy {
    const declared = this.node.metadata?.securityPolicy?.sandbox;
    if (!Array.isArray(declared) || declared.includes('allow-same-origin')) return 'open';
    const asked = (content as { capabilities?: unknown } | null)?.capabilities;
    return Array.isArray(asked) && asked.includes('popups') ? 'sealed-popups' : 'sealed';
  }

  private configureIframe(): void {
    const { contentFormat, metadata } = this.node;
    let content = this.node.content;

    // Parse JSON string content if needed (API returns content_body as string)
    if (typeof content === 'string') {
      try {
        content = JSON.parse(content) as string | object;
      } catch {
        // Not JSON, keep as string for URL mode below
      }
    }

    this.framePolicy = this.policyFor(content);
    this.frameTitle = this.node.title || DEFAULT_FRAME_TITLE;
    this.hostsApp = false;
    this.frameUrl = '';
    this.fallbackUrl = null;
    this.safeUrl = null;

    // HTML5 App mode: content is Html5AppContent object
    if (contentFormat === 'html5-app' && this.isHtml5AppContent(content)) {
      this.hostsApp = true;
      const url = this.buildHtml5AppUrl(content);
      this.frameUrl = url;
      this.fallbackUrl = content.fallbackUrl ?? null;
      // Security: URL is constructed from trusted doorway endpoint + content metadata
      // eslint-disable-next-line sonarjs/no-angular-bypass-sanitization
      this.safeUrl = this.sanitizer.bypassSecurityTrustResourceUrl(url);
      return;
    }

    // Direct URL mode: content is a string URL
    if (typeof content === 'string' && content.startsWith('http')) {
      this.frameUrl = content;
      // Security: URL comes from trusted content node stored in backend
      // eslint-disable-next-line sonarjs/no-angular-bypass-sanitization
      this.safeUrl = this.sanitizer.bypassSecurityTrustResourceUrl(content);
      return;
    }

    // Legacy mode: check metadata for URL
    // Intentionally untyped: embedUrl/url are legacy metadata fields not in any domain schema
    if (metadata?.['embedUrl'] ?? metadata?.['url']) {
      const url = (metadata['embedUrl'] ?? metadata['url']) as string;
      this.frameUrl = url;
      // Security: URL comes from trusted content metadata stored in backend
      // eslint-disable-next-line sonarjs/no-angular-bypass-sanitization
      this.safeUrl = this.sanitizer.bypassSecurityTrustResourceUrl(url);
      return;
    }

    // Fallback: try to use content as URL string
    const url = typeof content === 'string' ? content : '';
    if (url) {
      // Security: URL comes from trusted content node stored in backend
      // eslint-disable-next-line sonarjs/no-angular-bypass-sanitization
      this.safeUrl = this.sanitizer.bypassSecurityTrustResourceUrl(url);
    } else {
      this.loading = false;
      this.errorMessage = 'Its record does not say where the app is.';
    }
  }

  /**
   * Build the doorway URL for an HTML5 app.
   * Format: ${doorwayUrl}/apps/${slug}/${entryPoint}
   *
   * The frame always shows the bundle the doorway serves and verifies by its hash.
   * `fallbackUrl` only feeds the "open elsewhere" link: the doorway base is the empty
   * string (same origin), so treating "no base" as "use the fallback" framed an outside
   * copy instead of the protocol's own.
   */
  private buildHtml5AppUrl(content: Html5AppContent): string {
    const doorwayUrl = this.resolveDoorwayUrl();
    const { slug, entryPoint } = content;
    return `${doorwayUrl}/apps/${slug}/${entryPoint}`;
  }

  /**
   * Resolve the doorway base URL.
   *
   * Returns empty string (relative URL) for all environments. Doorway serves
   * everything from the same origin — either directly or via ingress proxy.
   * This ensures the service worker can intercept /apps/ requests for ZIP
   * delivery on cold cache.
   */
  private resolveDoorwayUrl(): string {
    return '';
  }

  /**
   * Type guard for Html5AppContent.
   */
  private isHtml5AppContent(content: unknown): content is Html5AppContent {
    if (typeof content !== 'object' || content === null) {
      return false;
    }
    const obj = content as Record<string, unknown>;
    return typeof obj['slug'] === 'string' && typeof obj['entryPoint'] === 'string';
  }
}
