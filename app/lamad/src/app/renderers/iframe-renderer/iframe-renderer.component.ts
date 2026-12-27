import { CommonModule, DOCUMENT, isPlatformBrowser } from '@angular/common';
import {
  Component,
  DestroyRef,
  ElementRef,
  EventEmitter,
  Input,
  OnChanges,
  Output,
  PLATFORM_ID,
  SimpleChanges,
  ViewChild,
  inject,
} from '@angular/core';
import { DomSanitizer, SafeResourceUrl } from '@angular/platform-browser';

// @coverage: 80.7% (2026-02-24)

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
  template: `
    <div class="iframe-container" [class.loading]="loading">
      @if (loading) {
        <div class="loading-overlay">
          <div class="spinner"></div>
          <p>Loading application...</p>
        </div>
      }
      @if (errorMessage) {
        <div class="error-overlay">
          <p class="error-message">{{ errorMessage }}</p>
          @if (fallbackUrl) {
            <a [href]="fallbackUrl" target="_blank" rel="noopener" class="fallback-link">
              Open in new tab
            </a>
          }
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
  errorMessage: string | null = null;
  fallbackUrl: string | null = null;
  framePolicy: FramePolicy = 'open';
  frameTitle = DEFAULT_FRAME_TITLE;

  private hostsApp = false;
  private readonly sanitizer = inject(DomSanitizer);
  private readonly document = inject(DOCUMENT);

  constructor() {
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
      this.loading = true;
      this.errorMessage = null;
      this.configureIframe();
    }
  }

  onIframeLoad(): void {
    this.loading = false;
    this.sendTheme(this.document.documentElement.getAttribute('data-theme'));
  }

  onIframeError(): void {
    this.loading = false;
    this.errorMessage = 'Failed to load application';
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

    // HTML5 App mode: content is Html5AppContent object
    if (contentFormat === 'html5-app' && this.isHtml5AppContent(content)) {
      this.hostsApp = true;
      const url = this.buildHtml5AppUrl(content);
      this.fallbackUrl = content.fallbackUrl ?? null;
      // Security: URL is constructed from trusted doorway endpoint + content metadata
      // eslint-disable-next-line sonarjs/no-angular-bypass-sanitization
      this.safeUrl = this.sanitizer.bypassSecurityTrustResourceUrl(url);
      return;
    }

    // Direct URL mode: content is a string URL
    if (typeof content === 'string' && content.startsWith('http')) {
      // Security: URL comes from trusted content node stored in backend
      // eslint-disable-next-line sonarjs/no-angular-bypass-sanitization
      this.safeUrl = this.sanitizer.bypassSecurityTrustResourceUrl(content);
      return;
    }

    // Legacy mode: check metadata for URL
    // Intentionally untyped: embedUrl/url are legacy metadata fields not in any domain schema
    if (metadata?.['embedUrl'] ?? metadata?.['url']) {
      const url = (metadata['embedUrl'] ?? metadata['url']) as string;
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
      this.errorMessage = 'No content URL available';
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
