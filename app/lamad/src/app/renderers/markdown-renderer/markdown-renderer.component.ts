import { CommonModule, DOCUMENT } from '@angular/common';
import {
  Component,
  Input,
  OnChanges,
  SimpleChanges,
  Output,
  EventEmitter,
  AfterViewInit,
  ElementRef,
  ViewChild,
  OnDestroy,
  inject,
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  CUSTOM_ELEMENTS_SCHEMA,
  signal,
} from '@angular/core';
import { DomSanitizer, SafeHtml } from '@angular/platform-browser';
import { Router } from '@angular/router';

// @coverage: 72.8% (2026-02-24)

import hljs from 'highlight.js';
import { Marked } from 'marked';
import { markedHighlight } from 'marked-highlight';
import { firstValueFrom, Subscription } from 'rxjs';

import 'elohim-core/register';

import {
  LAMAD_EPR_RESOLVER,
  LAMAD_EPR_NAV,
  LAMAD_EPR_RESOLUTION_PROVIDER,
  type ILamadEprResolver,
  type ILamadEprNav,
  type LamadStepRef,
  type LamadCrossPathMatch,
} from '../../interfaces/cross-pillar.interface';
import { LAMAD_STORAGE_CLIENT } from '../../interfaces/storage.interface';
import { parseEpr, eprToUniversalHref } from '@elohim/service';

import type { ElohimEprPopover, EprHead } from 'elohim-core';

import { isConceptNode } from '../../generated/content-node-types';
import { ContentNode } from '../../models/content-node.model';
import { PathContextService } from '../../services/path-context.service';
import { PathService } from '../../services/path.service';

import { type ReadingContents, ReadingContentsService } from './reading-contents.service';

/**
 * Table of Contents entry extracted from markdown headings.
 */
export interface TocEntry {
  id: string;
  text: string;
  level: number;
}

const EPR_ANCHOR_SELECTOR = 'a[data-epr]';
const SECTION_ANCHOR_SELECTOR = 'a[data-section]';

/** Fewer headings than this are read at a glance; a list of them is only in the way. */
const TOC_MIN_HEADINGS = 3;
/** Width at which Contents and a full reading line fit side by side. */
const TOC_BESIDE_PX = 800;
/** A heading counts as the one being read once it is this close to the top. */
const READING_LINE_PX = 140;

/** How long the page above a section may still be growing after it was followed. */
const ARRIVAL_SETTLES_MS = 5000;
/** Any of these means the reader has taken over the scrolling. */
const READER_MOVES = ['wheel', 'touchstart', 'pointerdown', 'keydown'] as const;

/** `./name.md` or `name.md`, with an optional `#section`: a document beside this one. */
const SIBLING_DOC = /^(?:\.\/)?([\w-]+)\.md(?:#(.+))?$/;
/** An address that stands on its own: a scheme, the site root, a section, or a query. */
const OWN_ADDRESS = /^(?:[a-z][a-z\d+.-]*:|\/|#|\?)/i;
const UNSAFE_SCHEME = /^\s*(?:javascript|data|vbscript):/i;

function escapeHtml(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('"', '&quot;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;');
}

@Component({
  selector: 'app-markdown-renderer',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule],
  template: `
    <div
      #wrapperEl
      class="markdown-wrapper"
      [class.embedded]="embedded"
      [class.toc-gutter]="tocGutter"
      [class.toc-beside]="tocBeside"
      [class.has-toc]="showToc"
    >
      <!-- Click anywhere beside the open drawer to put it away -->
      <div *ngIf="showToc && tocVisible" class="toc-backdrop" (click)="closeToc()"></div>

      <!-- Contents: a column beside the text where there is room, else a drawer -->
      <nav
        *ngIf="showToc"
        #tocEl
        id="markdown-contents"
        class="toc-sidebar"
        aria-label="Contents"
        [class.toc-visible]="tocVisible"
      >
        <div class="toc-header">
          <span>Contents</span>
          <button
            #tocCloseEl
            type="button"
            class="toc-close"
            aria-label="Close contents"
            (click)="closeToc()"
            data-testid="markdown-toc-close"
          >
            <elohim-icon name="close"></elohim-icon>
          </button>
        </div>
        <button *ngIf="placedByPage" type="button" class="toc-top" (click)="backToTop()">
          <elohim-icon name="arrow_upward"></elohim-icon>
          Back to top
        </button>
        <ul class="toc-list">
          <li
            *ngFor="let entry of tocEntries"
            [class]="'toc-level-' + entry.level"
            [class.toc-active]="activeHeadingId === entry.id"
          >
            <a
              [href]="sectionHref(entry.id)"
              [attr.aria-current]="activeHeadingId === entry.id ? 'location' : null"
              (click)="onSectionLink($event, entry.id)"
            >
              {{ entry.text }}
            </a>
          </li>
        </ul>
      </nav>

      <article #contentEl class="markdown-content">
        <div [innerHTML]="renderedContent"></div>
      </article>

      <div *ngIf="(showToc || showBackToTop) && !placedByPage" class="reading-tools">
        <button
          *ngIf="showToc"
          #tocToggleEl
          type="button"
          class="reading-tool toc-toggle"
          aria-controls="markdown-contents"
          [attr.aria-expanded]="tocVisible"
          (click)="toggleToc()"
          data-testid="markdown-toc-toggle"
        >
          <elohim-icon name="format_list_bulleted"></elohim-icon>
          Contents
        </button>
        <button
          *ngIf="showBackToTop"
          type="button"
          class="reading-tool back-to-top"
          aria-label="Back to top"
          title="Back to top"
          (click)="scrollToTop()"
          data-testid="markdown-back-to-top"
        >
          <elohim-icon name="arrow_upward"></elohim-icon>
        </button>
      </div>
    </div>
  `,
  // OnPush-unsafe: fire-and-forget async ngOnChanges + scroll listener — see backlog-onpush-eager-debt-inventory
  changeDetection: ChangeDetectionStrategy.Eager,
  styleUrls: ['./markdown-renderer.component.css'],
})
export class MarkdownRendererComponent implements OnChanges, AfterViewInit, OnDestroy {
  @Input() node!: ContentNode;
  /** When true, the renderer fits its parent: Contents is always a drawer, never a column. */
  @Input() embedded = false;

  /**
   * The page around this one already shows the record's title as its h1. A leading
   * heading that repeats it is dropped, and any other h1 moves down a level with
   * everything under it. An embedded lesson always has such a title.
   */
  @Input() titleShown = false;

  /**
   * Wide-screen Contents placement. When the host reserves a left gutter
   * (--markdown-toc-gutter on an ancestor) the TOC parks there as a sticky
   * in-flow column instead of the floating toggle + overlay.
   */
  @Input() tocGutter = false;
  /** Path steps for context-aware EPR link resolution (provided by path step view) */
  @Input() pathSteps: LamadStepRef[] = [];
  @Output() tocGenerated = new EventEmitter<TocEntry[]>();

  @ViewChild('contentEl') contentEl!: ElementRef<HTMLElement>;
  @ViewChild('wrapperEl') private readonly wrapperEl?: ElementRef<HTMLElement>;
  @ViewChild('tocEl') private readonly tocEl?: ElementRef<HTMLElement>;
  @ViewChild('tocCloseEl')
  private readonly tocCloseEl?: ElementRef<HTMLElement>;
  @ViewChild('tocToggleEl')
  private readonly tocToggleEl?: ElementRef<HTMLElement>;

  renderedContent: SafeHtml = '';
  tocEntries: TocEntry[] = [];
  activeHeadingId = '';
  showBackToTop = false;
  /** Contents has room to stand beside the text (measured, not guessed from the window). */
  tocBeside = false;

  private readonly drawerOpen = signal(false);
  private readonly contents = inject(ReadingContentsService);
  private readonly offered: ReadingContents = {
    open: this.drawerOpen.asReadonly(),
    toggle: opener => this.toggleToc(opener),
  };
  /** Gives the page behind the open drawer back. */
  private releasePage?: () => void;
  private tocOpener?: HTMLElement;
  private stopArriving?: () => void;

  private readonly marked: Marked;
  private readonly document = inject(DOCUMENT);
  private scrollListener?: (e: Event) => void;
  private linkClickListener?: (e: Event) => void;
  private popoverKeyListener?: (e: KeyboardEvent) => void;
  private widthWatcher?: ResizeObserver;
  /** What scrolls this text: null for the window, else the element around it (Focus). */
  private scroller: Element | null = null;
  /** This page's own address without a section, for links to its headings. */
  private pageAddress = '';
  private headingElements: HTMLElement[] = [];
  private readonly cdr = inject(ChangeDetectorRef);
  private readonly storageClient = inject(LAMAD_STORAGE_CLIENT);
  private readonly eprResolver: ILamadEprResolver = inject(LAMAD_EPR_RESOLVER);
  private readonly eprNav: ILamadEprNav = inject(LAMAD_EPR_NAV);
  // I2: route minting for the hover popover flows through the single ambient
  // provider. The HyperCard `resolveInContext` (click navigation) and the
  // three-pillar `resolveEprHead` (popover head) stay on eprResolver, layered ON
  // this provider — deliberately not part of the provider contract.
  private readonly eprResolution = inject(LAMAD_EPR_RESOLUTION_PROVIDER);
  private readonly pathContext = inject(PathContextService);
  private readonly pathService = inject(PathService);
  private readonly router = inject(Router);
  // The preview is an <elohim-epr-popover> appended to <body>, so it floats above
  // every stacking context around the text.
  private activePopover: ElohimEprPopover | null = null;
  /** Listener cleanup callbacks for the active popover (mouseenter, dismiss, navigate). */
  private popoverCleanup: (() => void)[] = [];
  private popoverSub: Subscription | null = null;
  private eprHoverListener?: (e: Event) => void;
  private eprLeaveListener?: (e: Event) => void;
  private hoveredEprAnchor: HTMLAnchorElement | null = null;
  private popoverShowTimer: ReturnType<typeof setTimeout> | null = null;
  private popoverDismissTimer: ReturnType<typeof setTimeout> | null = null;

  /** Prefetched cross-path matches, keyed by content ID. */
  private readonly crossPathCache = new Map<string, LamadCrossPathMatch[]>();

  private readonly sanitizer = inject(DomSanitizer);

  constructor() {
    // Configure marked with syntax highlighting
    this.marked = new Marked(
      markedHighlight({
        langPrefix: 'hljs language-',
        highlight(code, lang) {
          const language = hljs.getLanguage(lang) ? lang : 'plaintext';
          return hljs.highlight(code, { language }).value;
        },
      })
    );

    // Configure marked options
    this.marked.setOptions({
      gfm: true,
      breaks: false,
    });

    const image = (src: string): string => this.resolveBlobUrl(src);
    const anchor = (href: string, title: string, inner: string): string =>
      this.renderLink(href, title, inner);

    this.marked.use({
      renderer: {
        image(token) {
          const title = token.title ? ` title="${escapeHtml(token.title)}"` : '';
          return `<img src="${escapeHtml(image(token.href))}" alt="${escapeHtml(token.text)}"${title}>`;
        },
        link(token) {
          const title = token.title ? ` title="${escapeHtml(token.title)}"` : '';
          return anchor(token.href ?? '', title, this.parser.parseInline(token.tokens));
        },
      },
    });
  }

  /**
   * One link of the document. Every address is written out in full, because the
   * page's <base> would otherwise send "#section" and "./name.md" to the site root;
   * a relative path that names nothing we can open stays as plain words.
   */
  private renderLink(href: string, title: string, inner: string): string {
    if (href.startsWith('epr:')) {
      return this.recordLink(href, eprToUniversalHref(parseEpr(href)), title, inner);
    }
    const sibling = SIBLING_DOC.exec(href);
    if (sibling) {
      const [, id, section] = sibling;
      const address = eprToUniversalHref({ id, tier: 'head' }) + (section ? `#${section}` : '');
      return this.recordLink(`epr:${id}`, address, title, inner);
    }
    if (href.startsWith('#')) {
      const id = href.slice(1);
      return `<a href="${escapeHtml(this.sectionHref(id))}" data-section="${escapeHtml(id)}"${title}>${inner}</a>`;
    }
    if (!OWN_ADDRESS.test(href) || UNSAFE_SCHEME.test(href)) return inner;
    return `<a href="${escapeHtml(href)}"${title}>${inner}</a>`;
  }

  private recordLink(epr: string, address: string, title: string, inner: string): string {
    return `<a href="${escapeHtml(address)}" data-epr="${escapeHtml(epr)}" class="epr-link-inline"${title}>${inner}</a>`;
  }

  /** The full address of one heading on this page. */
  sectionHref(id: string): string {
    return `${this.pageAddress}#${id}`;
  }

  get tocVisible(): boolean {
    return this.drawerOpen();
  }

  /** The page around this text draws the Contents button in its own bar. */
  get placedByPage(): boolean {
    return this.embedded && this.showToc && this.contents.placed();
  }

  get showToc(): boolean {
    return this.tocEntries.length >= TOC_MIN_HEADINGS;
  }

  /**
   * Resolve blob URL references to full URLs.
   * Transforms /blob/hash and blob/hash to strategy-aware full URLs.
   */
  private resolveBlobUrl(url: string): string {
    if (!url) return url;

    // Already a full URL - pass through
    if (url.startsWith('http://') || url.startsWith('https://') || url.startsWith('data:')) {
      return url;
    }

    // Handle /blob/{hash} format
    if (url.startsWith('/blob/')) {
      const blobCid = url.slice(6);
      return this.storageClient.getBlobUrl(blobCid);
    }

    // Handle blob/{hash} format (no leading slash)
    if (url.startsWith('blob/')) {
      const blobCid = url.slice(5);
      return this.storageClient.getBlobUrl(blobCid);
    }

    // Not a blob URL, return as-is
    return url;
  }

  ngOnChanges(changes: SimpleChanges): void {
    if ((changes['node'] || changes['titleShown']) && this.node) {
      void this.renderMarkdown();
    }
  }

  ngAfterViewInit(): void {
    this.setupScrollListener();
    this.setupLinkClickHandler();
    this.setupEprPreviewHandlers();
    this.watchWidth();
  }

  ngOnDestroy(): void {
    this.destroyPopover();
    this.putDrawerAway();
    this.stopArriving?.();
    if (this.contents.current() === this.offered) this.contents.current.set(null);
    this.widthWatcher?.disconnect();
    if (this.scrollListener) {
      window.removeEventListener('scroll', this.scrollListener, {
        capture: true,
      });
    }
    const el = this.contentEl?.nativeElement;
    if (!el) return;
    if (this.linkClickListener) el.removeEventListener('click', this.linkClickListener);
    if (this.popoverKeyListener) el.removeEventListener('keydown', this.popoverKeyListener);
    if (this.eprHoverListener) {
      el.removeEventListener('mouseover', this.eprHoverListener);
      el.removeEventListener('focusin', this.eprHoverListener);
    }
    if (this.eprLeaveListener) {
      el.removeEventListener('mouseout', this.eprLeaveListener);
      el.removeEventListener('focusout', this.eprLeaveListener);
    }
  }

  /** Opening the drawer takes the keyboard into it; closing gives it back. */
  toggleToc(opener?: HTMLElement): void {
    if (this.tocVisible) {
      this.closeToc();
      return;
    }
    this.tocOpener = opener ?? this.tocToggleEl?.nativeElement;
    this.drawerOpen.set(true);
    this.releasePage = this.holdPage();
    this.focusSoon(() => this.tocCloseEl?.nativeElement);
    this.cdr.markForCheck();
  }

  closeToc(): void {
    if (!this.tocVisible) return;
    this.putDrawerAway();
    this.focusSoon(() => this.tocOpener);
  }

  /** Close it without saying where the keyboard goes next. */
  private putDrawerAway(): void {
    this.releasePage?.();
    this.releasePage = undefined;
    this.drawerOpen.set(false);
    this.cdr.markForCheck();
  }

  /**
   * While the drawer is open nothing behind it takes a click or the keyboard, and Escape
   * closes it from anywhere, before the page's Focus hears it.
   */
  private holdPage(): () => void {
    const held: Element[] = [];
    let part: Element | null = this.tocEl?.nativeElement ?? null;
    while (part && part !== this.document.body) {
      for (const beside of part.parentNode?.children ?? []) {
        if (beside === part || beside.matches('[inert], .toc-backdrop')) continue;
        beside.setAttribute('inert', '');
        held.push(beside);
      }
      // The page's bar is drawn in the shadow root this text is slotted into.
      const root: Node = part.getRootNode();
      part =
        part.assignedSlot ?? part.parentElement ?? (root instanceof ShadowRoot ? root.host : null);
    }
    const onKey = (event: KeyboardEvent): void => {
      if (event.key !== 'Escape') return;
      event.preventDefault();
      event.stopPropagation();
      this.closeToc();
    };
    const win = this.document.defaultView;
    win?.addEventListener('keydown', onKey, true);
    return () => {
      win?.removeEventListener('keydown', onKey, true);
      for (const beside of held) beside.removeAttribute('inert');
    };
  }

  /** A plain click moves within the page; Ctrl, Shift and middle clicks stay the browser's. */
  onSectionLink(event: MouseEvent, id: string): void {
    if (this.opensElsewhere(event)) return;
    this.scrollToHeading(event, id);
  }

  scrollToHeading(event: Event, id: string): void {
    event.preventDefault();
    const element = this.document.getElementById(id);
    if (!element) return;
    this.putDrawerAway();
    element.scrollIntoView({
      behavior: this.prefersStill() ? 'auto' : 'smooth',
      block: 'start',
    });
    // The keyboard continues from the section, not from Contents.
    element.setAttribute('tabindex', '-1');
    element.focus({ preventScroll: true });
    this.activeHeadingId = id;
    const win = this.document.defaultView;
    win?.history.replaceState(win.history.state, '', this.sectionHref(id));
  }

  scrollToTop(): void {
    const target: Element | Window = this.scroller ?? window;
    target.scrollTo({
      top: 0,
      behavior: this.prefersStill() ? 'auto' : 'smooth',
    });
  }

  /** From Contents: the reader is at the start again, and so is the keyboard. */
  backToTop(): void {
    this.closeToc();
    this.scrollToTop();
  }

  private prefersStill(): boolean {
    return !!this.document.defaultView?.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
  }

  private opensElsewhere(event: MouseEvent): boolean {
    return event.button > 0 || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey;
  }

  private focusSoon(target: () => HTMLElement | undefined): void {
    setTimeout(() => target()?.focus({ preventScroll: true }), 0);
  }

  /** The room is the renderer's own, so a rail beside it counts and the window does not. */
  private watchWidth(): void {
    const el = this.wrapperEl?.nativeElement;
    const Observer = this.document.defaultView?.ResizeObserver;
    if (!el || !Observer) return;
    this.widthWatcher = new Observer(() => {
      // Made wide enough, the open drawer becomes a column, and the page is free again.
      const nav = this.tocEl?.nativeElement;
      if (this.tocVisible && nav && getComputedStyle(nav).position !== 'fixed') {
        this.putDrawerAway();
      }
      const beside = !this.embedded && el.clientWidth >= TOC_BESIDE_PX;
      if (beside === this.tocBeside) return;
      this.tocBeside = beside;
      if (beside) this.putDrawerAway();
      this.cdr.markForCheck();
    });
    this.widthWatcher.observe(el);
  }

  private async renderMarkdown(): Promise<void> {
    if (typeof this.node.content !== 'string') {
      console.warn('Markdown renderer expects string content');
      return;
    }

    this.destroyPopover();
    this.stopArriving?.();
    this.putDrawerAway();

    const here = this.document.location;
    this.pageAddress = here ? `${here.pathname}${here.search}` : '';

    // Parse markdown to HTML
    let html = await this.marked.parse(this.node.content);

    // Post-process to transform any raw HTML img src attributes
    html = this.boxWideBlocks(this.transformHtmlImageUrls(html));

    if (this.embedded || this.titleShown) html = this.underPageTitle(html);
    const { processedHtml, toc } = this.processHeadings(html);

    this.tocEntries = toc;
    // Security: HTML is generated from trusted markdown content stored in backend
    // eslint-disable-next-line sonarjs/no-angular-bypass-sanitization
    this.renderedContent = this.sanitizer.bypassSecurityTrustHtml(processedHtml);
    // The parse resolves outside any check; inside an OnPush host (the EPR focal slot) nothing
    // else would re-check this view, and the article would stay empty.
    this.cdr.markForCheck();
    this.tocGenerated.emit(toc);
    if (this.embedded) this.contents.current.set(this.showToc ? this.offered : null);

    // Update heading elements after view updates
    setTimeout(() => {
      this.cacheHeadingElements();
      this.arriveAtSection();
    }, 0);

    // Prefetch cross-path data for EPR links found in the markdown
    this.prefetchCrossPathData(this.node.content);
  }

  /** The text arrives after the page does, so an address with a section is followed now. */
  private arriveAtSection(): void {
    const asked = this.document.location?.hash.slice(1);
    if (!asked) return;
    const entry = this.tocEntries.find(
      ({ id }) => id === asked || encodeURIComponent(id) === asked
    );
    if (!entry) return;
    const heading = this.document.getElementById(entry.id);
    if (heading) this.stopArriving = this.arriveAt(heading);
    this.activeHeadingId = entry.id;
  }

  /**
   * Bring a heading to the top and keep it there while images, fonts and late answers
   * change the page above it. The reader's first move ends it.
   */
  private arriveAt(heading: HTMLElement): () => void {
    let arriving = true;
    const bring = (): void => {
      if (arriving) heading.scrollIntoView?.({ block: 'start', behavior: 'instant' });
    };
    bring();
    const win = this.document.defaultView;
    if (!win?.ResizeObserver) return () => undefined;
    const watcher = new win.ResizeObserver(bring);
    const stop = (): void => {
      arriving = false;
      watcher.disconnect();
      win.clearTimeout(timer);
      for (const move of READER_MOVES) win.removeEventListener(move, stop, true);
    };
    const timer = win.setTimeout(stop, ARRIVAL_SETTLES_MS);
    for (const move of READER_MOVES) {
      win.addEventListener(move, stop, { capture: true, passive: true });
    }
    watcher.observe(this.document.body);
    if (this.wrapperEl) watcher.observe(this.wrapperEl.nativeElement);
    void this.document.fonts?.ready.then(bring);
    return stop;
  }

  /** The page holds the one h1: drop a heading that repeats it, and set the rest below it. */
  private underPageTitle(html: string): string {
    const rest = this.dropLeadingTitle(html);
    if (!/<h1\b/i.test(rest)) return rest;
    return rest.replaceAll(
      /<(\/?)h([1-5])\b/gi,
      (_match, close: string, level: string) => `<${close}h${Number(level) + 1}`
    );
  }

  /**
   * Drop a leading <h1> that says the node's title again, whole or as its first
   * part ("Succession Without Conquest" under "Succession Without Conquest: Why…"),
   * and then a <p> that merely repeats the description. Both are already on the
   * page. A heading that says anything else is kept.
   */
  private dropLeadingTitle(html: string): string {
    const match = /^\s*<h1\b[^>]*>([\s\S]*?)<\/h1>\s*/i.exec(html);
    if (!match) return html;
    const heading = this.foldText(match[1]);
    if (!heading || !this.foldText(this.node?.title ?? '').startsWith(heading)) return html;
    const rest = html.slice(match[0].length);

    const paragraph = /^\s*<p\b[^>]*>([\s\S]*?)<\/p>\s*/i.exec(rest);
    // The description is markdown source; reduce `[label](url)` to its label so
    // it compares against the rendered paragraph's text.
    const description = this.foldText(
      (this.node?.description ?? '').replaceAll(/\[([^\]]*)\]\([^)]*\)/g, '$1')
    );
    return paragraph && description && this.foldText(paragraph[1]) === description
      ? rest.slice(paragraph[0].length)
      : rest;
  }

  /**
   * Tables and code keep their own width and scroll inside their own box, which
   * takes the keyboard so the arrow keys can reach the end of a line.
   */
  private boxWideBlocks(html: string): string {
    let tables = 0;
    return html
      .replaceAll(/<table\b[\s\S]*?<\/table>/gi, table => {
        tables++;
        // A header cell with no words heads nothing.
        const cells = table.replaceAll(/<th\b[^>]*>\s*<\/th>/gi, '<td></td>');
        return `<div class="table-wrapper" tabindex="0" role="group" aria-label="Table ${tables}">${cells}</div>`;
      })
      .replaceAll(/<pre>/gi, '<pre tabindex="0" role="group" aria-label="Code">');
  }

  /** Tag-stripped, whitespace-collapsed, case-folded text for equality checks. */
  private foldText(html: string): string {
    return this.stripHtmlTags(html).replaceAll(/\s+/g, ' ').trim().toLowerCase();
  }

  /**
   * Transform image src attributes in raw HTML to resolve blob URLs.
   * Handles <img src="/blob/..."> patterns that bypass marked's renderer.
   */
  private transformHtmlImageUrls(html: string): string {
    // Match img tags with src attributes containing blob paths
    // Using negated character class without + to avoid backtracking
    return html.replaceAll(
      /<img([^>]*?)\ssrc=["'](\/?blob\/[^"']*?)["']([^>]*?)>/gi,
      (_match, before, src, after) => {
        const resolvedSrc = this.resolveBlobUrl(src);
        return `<img${before} src="${resolvedSrc}"${after}>`;
      }
    );
  }

  private processHeadings(html: string): {
    processedHtml: string;
    toc: TocEntry[];
  } {
    const toc: TocEntry[] = [];
    const usedIds = new Set<string>();

    // Regex to find headings
    const headingRegex = /<h([1-6])([^>]*)>(.*?)<\/h\1>/gi;

    const processedHtml = html.replaceAll(headingRegex, (_match, level, attrs, content) => {
      // Strip HTML tags from content for TOC text
      // Use a helper function to avoid regex backtracking issues
      const text = this.stripHtmlTags(content).trim();

      // Generate unique ID
      const id = this.generateId(text);
      let uniqueId = id;
      let counter = 1;
      while (usedIds.has(uniqueId)) {
        uniqueId = `${id}-${counter}`;
        counter++;
      }
      usedIds.add(uniqueId);

      // Add to TOC
      toc.push({
        id: uniqueId,
        text,
        level: Number.parseInt(level, 10),
      });

      // Return heading with ID and anchor link
      const href = escapeHtml(this.sectionHref(uniqueId));
      return `<h${level}${attrs} id="${uniqueId}" class="heading-anchor">${content}<a href="${href}" data-section="${uniqueId}" class="anchor-link" aria-label="Link to this section">#</a></h${level}>`;
    });

    return { processedHtml, toc };
  }

  /**
   * Strip HTML tags from a string without using regex backtracking.
   * Uses DOM parser for reliable tag stripping.
   */
  private stripHtmlTags(html: string): string {
    // Use DOM to safely strip HTML tags - avoids regex backtracking
    const doc = new DOMParser().parseFromString(html, 'text/html');
    return doc.body.textContent ?? '';
  }

  private generateId(text: string): string {
    return text
      .toLowerCase()
      .replaceAll(/[^\w\s-]/g, '')
      .replaceAll(/\s+/g, '-')
      .replaceAll(/-+/g, '-')
      .substring(0, 50);
  }

  /**
   * Links in the text carry real addresses, so a new tab or a copied link works.
   * A plain click on a record or a section is handled here, inside the app.
   */
  private setupLinkClickHandler(): void {
    if (!this.contentEl) return;

    this.linkClickListener = (e: Event) => {
      if (this.opensElsewhere(e as MouseEvent)) return;
      const target = e.target as HTMLElement;

      const section = target.closest<HTMLAnchorElement>(SECTION_ANCHOR_SELECTOR);
      if (section) {
        this.scrollToHeading(e, section.dataset['section'] ?? '');
        return;
      }

      const record = target.closest<HTMLAnchorElement>(EPR_ANCHOR_SELECTOR);
      const eprUri = record?.dataset['epr'];
      if (!record || !eprUri) return;
      e.preventDefault();
      void this.resolveAndNavigate(eprUri, record.hash);
    };

    this.contentEl.nativeElement.addEventListener('click', this.linkClickListener);
  }

  /**
   * Resolve an EPR URI with cross-path context and navigate.
   * Uses prefetched cross-path data when available, falls back to fetch.
   */
  private async resolveAndNavigate(eprUri: string, section = ''): Promise<void> {
    const ctx = this.pathContext.currentContext;
    const currentPathId = ctx?.pathId ?? null;

    const ref = parseEpr(eprUri);
    let crossPathMatches = this.crossPathCache.get(ref.id);

    // Fall back to live fetch if not prefetched
    if (crossPathMatches === undefined && currentPathId) {
      crossPathMatches = await firstValueFrom(
        this.pathService.findContentInPaths(ref.id, currentPathId)
      );
    }

    const resolved = this.eprResolver.resolveInContext(
      eprUri,
      currentPathId,
      this.pathSteps,
      crossPathMatches
    );

    this.destroyPopover();
    if (resolved.route) {
      void this.router.navigate(resolved.route);
    } else {
      this.eprNav.navigate(resolved.href + (resolved.href.includes('#') ? '' : section));
    }
  }

  /**
   * Scan markdown for epr: URIs and prefetch cross-path data for each.
   * This makes click resolution instant instead of waiting for an API call.
   */
  private prefetchCrossPathData(markdown: string): void {
    const ctx = this.pathContext.currentContext;
    const currentPathId = ctx?.pathId ?? null;
    if (!currentPathId) return;

    this.crossPathCache.clear();

    // Find all epr: URIs in the markdown source
    const eprPattern = /epr:([a-z0-9][\w-]*)/gi;
    const contentIds = new Set<string>();
    let match: RegExpExecArray | null;
    while ((match = eprPattern.exec(markdown)) !== null) {
      contentIds.add(match[1]);
    }

    // Prefetch cross-path matches for each unique content ID
    for (const contentId of contentIds) {
      this.pathService.findContentInPaths(contentId, currentPathId).subscribe(matches => {
        this.crossPathCache.set(contentId, matches);
      });
    }
  }

  /**
   * Preview the record a link names, for a pointer resting on it or the keyboard
   * reaching it, after a short delay. Escape puts the preview away.
   */
  private setupEprPreviewHandlers(): void {
    if (!this.contentEl) return;
    const el = this.contentEl.nativeElement;

    this.eprHoverListener = (e: Event) => {
      const anchor = (e.target as HTMLElement).closest<HTMLAnchorElement>(EPR_ANCHOR_SELECTOR);
      if (!anchor || anchor === this.hoveredEprAnchor) return;
      // A mouse press focuses the link too; that is a click, not a request for a preview.
      if (e.type === 'focusin' && !anchor.matches(':focus-visible')) return;

      this.hoveredEprAnchor = anchor;

      // Cancel any pending dismiss
      if (this.popoverDismissTimer) {
        clearTimeout(this.popoverDismissTimer);
        this.popoverDismissTimer = null;
      }

      // Debounce show to avoid flashing on quick mouse movements
      if (this.popoverShowTimer) clearTimeout(this.popoverShowTimer);
      this.popoverShowTimer = setTimeout(() => {
        this.showPopover(anchor);
      }, 300);
    };

    this.eprLeaveListener = (e: Event) => {
      const me = e as MouseEvent | FocusEvent;
      const anchor = (me.target as HTMLElement).closest<HTMLAnchorElement>(EPR_ANCHOR_SELECTOR);
      if (!anchor) return;

      // Ignore if moving to a child within the same anchor
      const related = me.relatedTarget as HTMLElement | null;
      if (related && anchor.contains(related)) return;

      this.hoveredEprAnchor = null;

      // Cancel pending show
      if (this.popoverShowTimer) {
        clearTimeout(this.popoverShowTimer);
        this.popoverShowTimer = null;
      }

      // Delay dismiss to allow mouse to reach the popover
      this.scheduleDismiss();
    };

    el.addEventListener('mouseover', this.eprHoverListener);
    el.addEventListener('mouseout', this.eprLeaveListener);
    el.addEventListener('focusin', this.eprHoverListener);
    el.addEventListener('focusout', this.eprLeaveListener);

    this.popoverKeyListener = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || !this.activePopover) return;
      e.stopPropagation();
      this.destroyPopover();
    };
    el.addEventListener('keydown', this.popoverKeyListener);
  }

  private showPopover(anchor: HTMLAnchorElement): void {
    const eprUri = anchor.dataset['epr'];
    if (!eprUri) return;

    // Clean up any existing popover
    this.destroyPopover();
    this.hoveredEprAnchor = anchor; // Restore — destroyPopover clears it

    // Route (in-bundle) or universal href (cross-bundle) for the preview's
    // "Open" link — minted through the ambient EprResolutionProvider (I2). resolveRoute
    // returns null only for blob tier; fall back to the universal address there.
    const routing = this.eprResolution.resolveRoute(eprUri);
    const route = routing?.route ?? null;
    const href = routing?.href ?? eprToUniversalHref(parseEpr(eprUri));
    // Joined string form of the in-bundle route; null when cross-bundle (the
    // popover's href property carries the universal address independently).
    const routeHref = route ? '/' + route.filter(Boolean).join('/').replace(/^\/+/, '') : null;

    // Fetch EPR Head metadata
    this.popoverSub = this.eprResolver.resolveEprHead(eprUri).subscribe(head => {
      if (!head) return;

      // Position below the anchor
      const rect = anchor.getBoundingClientRect();
      const position = { top: rect.bottom + 8, left: rect.left };

      const popover = this.document.createElement('elohim-epr-popover') as ElohimEprPopover;
      // Cast through unknown — the Lit element's EprHead structural type
      // matches the resolver's EprHead at runtime; both have version, id,
      // content, lamad, shefa, qahal, relationships, and optional author/
      // updated. Slice 2.5 (storage-client EprHead export) will collapse
      // the two declarations.
      popover.head = head as unknown as EprHead;
      popover.position = position;
      popover.route = routeHref; // already null when cross-bundle
      popover.href = href;
      popover.visible = true;

      // Cancel pending dismiss when mouse enters the popover panel.
      const onEnter = (): void => {
        if (this.popoverDismissTimer) {
          clearTimeout(this.popoverDismissTimer);
          this.popoverDismissTimer = null;
        }
      };
      // The Lit element fires 'epr-popover-dismiss' on mouseleave / Escape.
      const onDismiss = (): void => this.destroyPopover();
      // 'epr-popover-navigate' fires when "Open" inside the popover is clicked. We honor it by routing via Angular Router
      // (the resolved route) and dismissing.
      const onNavigate = (): void => {
        this.destroyPopover();
        if (route) {
          void this.router.navigate(route);
        } else if (href) {
          this.eprNav.navigate(href);
        }
      };

      popover.addEventListener('mouseenter', onEnter);
      popover.addEventListener('epr-popover-dismiss', onDismiss);
      popover.addEventListener('epr-popover-navigate', onNavigate);

      this.popoverCleanup = [
        () => popover.removeEventListener('mouseenter', onEnter),
        () => popover.removeEventListener('epr-popover-dismiss', onDismiss),
        () => popover.removeEventListener('epr-popover-navigate', onNavigate),
      ];

      this.document.body.appendChild(popover);
      this.activePopover = popover;
    });
  }

  private scheduleDismiss(): void {
    if (this.popoverDismissTimer) clearTimeout(this.popoverDismissTimer);
    this.popoverDismissTimer = setTimeout(() => {
      this.destroyPopover();
    }, 200);
  }

  private destroyPopover(): void {
    if (this.popoverShowTimer) {
      clearTimeout(this.popoverShowTimer);
      this.popoverShowTimer = null;
    }
    if (this.popoverDismissTimer) {
      clearTimeout(this.popoverDismissTimer);
      this.popoverDismissTimer = null;
    }
    if (this.popoverSub) {
      this.popoverSub.unsubscribe();
      this.popoverSub = null;
    }
    if (this.activePopover) {
      for (const off of this.popoverCleanup) off();
      this.popoverCleanup = [];
      this.activePopover.remove();
      this.activePopover = null;
    }
    this.hoveredEprAnchor = null;
  }

  /**
   * Scroll events do not bubble, so they are caught on the way down: the window
   * scrolls this text normally, and the page's own frame does in Focus.
   */
  private setupScrollListener(): void {
    this.scrollListener = (e: Event) => {
      const target = e.target;
      const el = this.contentEl?.nativeElement;
      if (target instanceof Element && target !== this.document.documentElement) {
        if (!el || target === el || !target.contains(el)) return;
        this.scroller = target;
      } else {
        this.scroller = null;
      }
      const before = [this.showBackToTop, this.activeHeadingId];
      this.showBackToTop = (this.scroller?.scrollTop ?? window.scrollY) > 300;
      this.updateActiveHeading();
      // The page around this one looks only when told, and a scroll tells it nothing.
      if (before[0] !== this.showBackToTop || before[1] !== this.activeHeadingId) {
        this.cdr.markForCheck();
      }
    };

    window.addEventListener('scroll', this.scrollListener, {
      capture: true,
      passive: true,
    });
  }

  private cacheHeadingElements(): void {
    this.headingElements = this.tocEntries
      .map(entry => this.document.getElementById(entry.id))
      .filter((el): el is HTMLElement => el !== null);
  }

  private updateActiveHeading(): void {
    if (this.headingElements.length === 0) return;
    const line = (this.scroller?.getBoundingClientRect().top ?? 0) + READING_LINE_PX;
    const reading =
      this.headingElements.filter(el => el.getBoundingClientRect().top <= line).at(-1) ??
      this.headingElements[0];
    if (reading.id === this.activeHeadingId) return;
    this.activeHeadingId = reading.id;
    this.keepPlaceInView(reading.id);
  }

  /** Contents scrolls by itself, so the marked entry is kept inside its window. */
  private keepPlaceInView(id: string): void {
    const nav = this.tocEl?.nativeElement;
    if (!nav || !this.tocBeside) return;
    const entry =
      nav.querySelectorAll<HTMLElement>('li')[this.tocEntries.findIndex(e => e.id === id)];
    if (!entry) return;
    const box = nav.getBoundingClientRect();
    const row = entry.getBoundingClientRect();
    if (row.top < box.top || row.bottom > box.bottom) {
      nav.scrollTop += row.top - box.top - box.height / 2;
    }
  }
}
