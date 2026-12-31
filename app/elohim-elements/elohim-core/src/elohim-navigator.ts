import { msg, updateWhenLocaleChanges } from '@lit/localize';
import { css, html, LitElement, nothing, svg, type TemplateResult } from 'lit';
import { property, state } from 'lit/decorators.js';
import { live } from 'lit/directives/live.js';

import { CapabilityAwareElement } from './capability/index.js';
import { hasPageInfoChip, placePageInfoChip } from './elohim-navigator-page-info.js';
import { personName } from './elohim-navigator-places.js';
import {
  LOCALE_LABELS,
  SUPPORTED_LOCALES,
  getLocaleStore,
  type ElohimLocale,
} from './localize/locale-store.js';
import { skipToMain } from './skip-to-main.js';
import { getThemeStore, type ElohimTheme } from './theme/theme-store.js';

import type {
  ElohimContextApp,
  ElohimContextAppConfig,
  ElohimIdentityRoutes,
} from './elohim-navigator-places.js';

// ── Types ──────────────────────────────────────────────────────────────────────

export type {
  ElohimContextApp,
  ElohimContextAppConfig,
  ElohimIdentityRoutes,
} from './elohim-navigator-places.js';

export interface ElohimNavigatorSession {
  displayName?: string;
  initials?: string;
  /** Pillar-level stats summary, e.g. "12 explored · 3 paths" */
  statsSummary?: string;
}

export interface ElohimNavigatorBannerItem {
  id: string;
  message: string;
  severity?: 'info' | 'warning' | 'error';
}

type NavigatorMenu = 'places' | 'identity';

/** The home mark: a small constellation, joined by one line. */
const HOME_LINE = 'M5 17l5-9 5.5 6L19 6M10 8l-1-3M15.5 14l1 5';

/** The stars of the home mark, joined by the line above. */
const HOME_STARS = [
  [5, 17, 1.8],
  [10, 8, 2.2],
  [15.5, 14, 2],
  [19, 6, 1.6],
  [16.5, 19, 1.3],
  [9, 5, 1.1],
] as const;

/**
 * <elohim-navigator> — the one top bar, the same in every place.
 *
 * In reading order: the home mark, the place switcher (the place's name and
 * its chevron are one control), an optional search, a status slot for when something needs saying, a box kept
 * free for the runtime's page-info chip, and one identity control. Theme,
 * language, account and sign-out live in the identity menu. Signed out there
 * is one "Sign in" and the same menu under a person icon.
 *
 * All routing is done by emitting events or calling callbacks. The element
 * holds no router state itself — callers handle navigation. Every destination
 * is a real link: a host that handles `navigate` calls `preventDefault()` on
 * the event, and otherwise the browser follows the link.
 *
 * @element elohim-navigator
 *
 * @prop {ElohimContextApp} context - The place this page belongs to
 * @prop {string} contextLabel - Name to show when the page belongs to none of the listed places
 * @prop {boolean} showSearch - Show the search bar
 * @prop {boolean} isAuthenticated - Whether the user is authenticated
 * @prop {string} displayName - Authenticated user display name
 * @prop {string} identifier - Authenticated user identifier (email)
 * @prop {string} identityMode - Identity mode ('hosted' | 'steward' | 'anonymous')
 * @prop {ElohimNavigatorSession | null} session - Session human state
 * @prop {ElohimContextAppConfig[]} contextApps - Host-supplied context apps (§12.3: no app routing baked into primitives). Empty → switcher hidden.
 * @prop {ElohimIdentityRoutes} identityRoutes - Host-supplied identity surface routes; absent entries render no tray item.
 * @prop {ElohimNavigatorBannerItem[]} banners - Active banner notices
 * @prop {string} skipTo - Id of the page's main region. When set, a skip link is the first thing in the bar. An app the doorway serves draws its own link before the bar instead: the doorway's page-info chip looks for one in the document, and goes in front of a link in here.
 * @prop {Function | null} onNavigate - Called with { route } when navigation triggered
 * @prop {Function | null} onSearch - Called with { query } when search submitted
 * @prop {Function | null} onLogout - Called when logout requested
 * @prop {Function | null} onBannerDismiss - Called with { id } when a banner is dismissed
 *
 * @attr {boolean} show-preferences - Show theme + language rows in the identity menu (default true)
 *
 * @slot status - Shown before the identity control, for when something needs saying
 * @slot identity - Host content at the foot of the identity menu (rendered only while it is open)
 * @slot - Page content below the bar
 *
 * @fires navigate - { detail: { route: string } }, cancelable: call preventDefault() to route it yourself
 * @fires search - { detail: { query: string, context: string } }
 * @fires logout - when logout is requested
 * @fires banner-dismiss - { detail: { id: string } }
 * @fires profile-tray-toggle - { detail: { open: boolean } }
 * @fires context-switcher-toggle - { detail: { open: boolean } }
 *
 * @cssprop --elohim-nav-block-size - Height of the bar, its border included (default 3.5rem)
 * @cssprop --elohim-nav-inset - Room between the bar's ends and what it holds (default: 0.5rem to 1rem, with the width)
 * @cssprop --elohim-nav-z - Stacking order of the bar (default 100)
 * @cssprop --elohim-nav-bg - Navigator background
 * @cssprop --elohim-nav-fg - Navigator foreground
 * @cssprop --elohim-nav-muted-fg - Second-rank words in the menus and the search hint (default: the foreground around them; the hint, a lighter one)
 * @cssprop --elohim-nav-border - Navigator border
 * @cssprop --elohim-nav-bubble-bg - Profile bubble background
 * @cssprop --elohim-nav-bubble-fg - Profile bubble foreground
 * @cssprop --elohim-nav-tray-bg - Dropdown tray background (keep it opaque)
 * @cssprop --elohim-nav-tray-fg - Dropdown tray foreground
 * @cssprop --elohim-nav-tray-border - Dropdown tray border
 * @cssprop --elohim-nav-tray-shadow - Dropdown tray shadow
 * @cssprop --elohim-nav-search-bg - Search input background
 * @cssprop --elohim-nav-search-fg - Search input foreground
 * @cssprop --elohim-nav-search-border - Search input border
 * @cssprop --elohim-nav-search-radius - Search input border radius
 * @cssprop --elohim-nav-danger-fg - Destructive tray-item foreground
 * @cssprop --elohim-nav-banner-info-bg - Info banner background
 * @cssprop --elohim-nav-banner-info-fg - Info banner foreground
 * @cssprop --elohim-nav-banner-warning-bg - Warning banner background
 * @cssprop --elohim-nav-banner-warning-fg - Warning banner foreground
 * @cssprop --elohim-nav-banner-error-bg - Error banner background
 * @cssprop --elohim-nav-banner-error-fg - Error banner foreground
 *
 * @csspart nav - The bar
 * @csspart home - The home mark link
 * @csspart identity-section - The left section: home mark and place switcher
 * @csspart search-section - The center search section
 * @csspart actions-section - The right actions section
 * @csspart sign-in - The one sign-in link (signed out)
 * @csspart profile-bubble - The identity button
 * @csspart context-switcher-btn - The place switcher button
 * @csspart profile-tray - The identity menu
 * @csspart context-tray - The places menu
 * @csspart page-info-slot - The box kept free for the runtime's page-info chip
 * @csspart search-input - The search input element
 * @csspart banner - Each banner notice
 *
 * @capabilityMaxLens standard
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en, es, he
 * @capabilityMaxStimulus still
 * @capabilityTextuality textual, symbolic
 * @capabilityRequiredStandings pilot | steward | elohim-support
 * @capabilityContentCertainty not-observed
 * @capabilityStates empty:n/a, loading:n/a, error:n/a, stale:n/a, contested:n/a, offline:n/a
 */
export class ElohimNavigator extends CapabilityAwareElement(LitElement) {
  static override readonly styles = css`
    :host {
      display: block;
      position: sticky;
      inset-block-start: 0;
      z-index: var(--elohim-nav-z, 100);
    }

    :host([hidden]) {
      display: none;
    }

    .nav {
      container: elohim-nav / inline-size;
      box-sizing: border-box;
      block-size: var(--elohim-nav-block-size, 3.5rem);
      background: var(--elohim-nav-bg, Canvas);
      color: var(--elohim-nav-fg, CanvasText);
      border-block-end: var(
        --elohim-nav-border,
        1px solid color-mix(in oklch, currentColor 15%, transparent)
      );
      position: relative;
    }

    .row {
      display: flex;
      align-items: center;
      gap: 0.5rem;
      box-sizing: border-box;
      block-size: 100%;
      padding-inline: var(--elohim-nav-inset, clamp(0.5rem, 2cqi, 1rem));
    }

    .identity-section,
    .actions-section {
      display: flex;
      align-items: center;
      gap: 0.25rem;
      flex-shrink: 0;
    }

    /* A long place name gives way before the bar grows past the screen. */
    .identity-section {
      flex-shrink: 1;
      min-inline-size: 0;
    }

    .actions-section {
      gap: 0.5rem;
      margin-inline-start: auto;
    }

    .anchor {
      position: relative;
      min-inline-size: 0;
    }

    elohim-icon {
      --elohim-icon-size: 1.5rem;
    }

    .chevron {
      --elohim-icon-size: 1.125rem;
    }

    .home svg {
      inline-size: 1.75rem;
      block-size: 1.75rem;
      fill: none;
      stroke: currentcolor;
      stroke-linecap: round;
    }

    .home,
    .icon-btn,
    .profile-bubble {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      box-sizing: border-box;
      flex: none;
      inline-size: 44px;
      block-size: 44px;
      padding: 0;
      border: none;
      border-radius: 50%;
      background: none;
      color: inherit;
      font: inherit;
      cursor: pointer;
    }

    .home circle {
      fill: currentcolor;
      stroke: none;
    }

    .search-section {
      display: flex;
      flex: 1 1 auto;
      justify-content: center;
      min-inline-size: 0;
    }

    .search-form {
      display: flex;
      align-items: center;
      inline-size: 100%;
      max-inline-size: 30rem;
    }

    .search-input {
      flex: 1 1 auto;
      box-sizing: border-box;
      min-inline-size: 0;
      block-size: 2.5rem;
      padding-block: 0;
      padding-inline: 0.75rem;
      border: var(
        --elohim-nav-search-border,
        1px solid color-mix(in oklch, currentColor 25%, transparent)
      );
      border-radius: var(--elohim-nav-search-radius, 4px);
      background: var(--elohim-nav-search-bg, Canvas);
      color: var(--elohim-nav-search-fg, CanvasText);
      font: inherit;
      font-size: 1rem;
    }

    /* A hint, not something already typed. */
    .search-input::placeholder {
      color: var(--elohim-nav-muted-fg, color-mix(in oklch, currentcolor 75%, transparent));
      opacity: 1;
    }

    .search-open {
      display: none;
    }

    .page-info-slot {
      flex: none;
      box-sizing: border-box;
      inline-size: 9.25rem;
      block-size: 2.5rem;
    }

    .sign-in {
      display: inline-flex;
      align-items: center;
      min-block-size: 44px;
      padding-inline: 0.5rem;
      color: inherit;
      font-weight: 600;
      text-underline-offset: 0.2em;
      white-space: nowrap;
    }

    .avatar {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      inline-size: 2.25rem;
      block-size: 2.25rem;
      border-radius: 50%;
      background: var(--elohim-nav-bubble-bg, ButtonFace);
      color: var(--elohim-nav-bubble-fg, ButtonText);
      font-weight: 600;
    }

    .context-switcher-btn {
      display: flex;
      align-items: center;
      gap: 0.375rem;
      min-block-size: 44px;
      padding-block: 0.25rem;
      padding-inline: 0.5rem;
      border: none;
      border-radius: 4px;
      background: none;
      color: inherit;
      font: inherit;
      font-weight: 600;
      white-space: nowrap;
      cursor: pointer;
      max-inline-size: 100%;
    }

    .context-switcher-btn span {
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .context-name {
      padding-inline: 0.5rem;
      font-weight: 600;
    }

    .home:hover,
    .icon-btn:hover,
    .context-switcher-btn:hover,
    .context-switcher-btn[aria-expanded='true'] {
      background: color-mix(in oklch, currentcolor 10%, transparent);
    }

    :is(a, button, input):focus-visible {
      outline: 2px solid currentcolor;
      outline-offset: 2px;
    }

    .skip-link {
      position: absolute;
      inset-block-start: 0.375rem;
      inset-inline-start: 0.5rem;
      z-index: 2;
      padding-block: 0.625rem;
      padding-inline: 1rem;
      border-radius: 4px;
      background: var(--elohim-nav-tray-bg, Canvas);
      color: var(--elohim-nav-tray-fg, CanvasText);
    }

    .skip-link:not(:focus) {
      inline-size: 1px;
      block-size: 1px;
      padding: 0;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .tray {
      position: absolute;
      inset-block-start: calc(100% + 0.375rem);
      z-index: 1;
      box-sizing: border-box;
      inline-size: 19rem;
      max-inline-size: calc(100vw - 1.5rem);
      max-block-size: calc(100dvh - var(--elohim-nav-block-size, 3.5rem) - 1rem);
      overflow-y: auto;
      padding: 0.5rem;
      background: var(--elohim-nav-tray-bg, Canvas);
      color: var(--elohim-nav-tray-fg, CanvasText);
      border: var(
        --elohim-nav-tray-border,
        1px solid color-mix(in oklch, currentColor 20%, transparent)
      );
      border-radius: 0.5rem;
      box-shadow: var(--elohim-nav-tray-shadow, 0 4px 16px rgb(0 0 0 / 15%));
    }

    .profile-tray {
      inset-inline-end: 0;
    }

    .context-tray {
      inset-inline-start: 0;
    }

    .tray-item {
      display: flex;
      align-items: center;
      gap: 0.75rem;
      box-sizing: border-box;
      inline-size: 100%;
      min-block-size: 44px;
      padding-block: 0.5rem;
      padding-inline: 0.75rem;
      border: none;
      border-radius: 4px;
      background: none;
      color: inherit;
      font: inherit;
      text-align: start;
      text-decoration: none;
      cursor: pointer;
    }

    .tray-item:hover,
    .tray-item:focus-visible {
      /* theme-correct hover: derive from the BOUND tray pair, not raw system colors */
      background: color-mix(
        in oklch,
        var(--elohim-nav-tray-bg, Canvas) 88%,
        var(--elohim-nav-tray-fg, CanvasText)
      );
    }

    .tray-item:focus-visible {
      outline-offset: -2px;
    }

    .tray-item[aria-disabled='true'] {
      cursor: default;
    }

    .tray-item[aria-current='page'] {
      font-weight: 600;
      box-shadow: inset 3px 0 0 currentcolor;
    }

    :host(:dir(rtl)) .tray-item[aria-current='page'] {
      box-shadow: inset -3px 0 0 currentcolor;
    }

    .tray-item.danger {
      color: var(--elohim-nav-danger-fg, inherit);
    }

    .row-value,
    .person-identifier,
    .context-app-tagline {
      color: var(--elohim-nav-muted-fg, inherit);
      font-size: 0.875rem;
      font-weight: 400;
    }

    .row-value {
      margin-inline-start: auto;
    }

    .context-app-info,
    .person {
      display: flex;
      flex-direction: column;
      min-inline-size: 0;
    }

    .person {
      padding-block: 0.5rem;
      padding-inline: 0.75rem;
    }

    .person-name {
      font-weight: 600;
    }

    .person-identifier {
      overflow-wrap: anywhere;
    }

    .tray-divider {
      block-size: 1px;
      margin-block: 0.25rem;
      margin-inline: 0.75rem;
      background: color-mix(in oklch, currentcolor 15%, transparent);
    }

    .banner {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 0.5rem;
      padding-block: 0.375rem;
      padding-inline: 1rem;
    }

    .banner-info {
      background: var(--elohim-nav-banner-info-bg, color-mix(in oklch, Canvas 90%, LinkText));
      color: var(--elohim-nav-banner-info-fg, CanvasText);
    }

    /* warning/error were color-mix(in oklch, Canvas 85%, Canvas) — a no-op
     (severity rendered identical to the page). Mark/MarkText is the only
     system pair with highlight semantics; the binding layer overrides with
     real severity colors. */
    .banner-warning {
      background: var(--elohim-nav-banner-warning-bg, Mark);
      color: var(--elohim-nav-banner-warning-fg, MarkText);
    }

    .banner-error {
      background: var(--elohim-nav-banner-error-bg, Mark);
      color: var(--elohim-nav-banner-error-fg, MarkText);
    }

    /* Narrower than a tablet: the chip shows its mark alone and search folds
       to a button that takes the row over while it is open. */
    @container elohim-nav (inline-size <= 56rem) {
      .page-info-slot {
        inline-size: 2.5rem;
      }
    }

    @container elohim-nav (inline-size <= 40rem) {
      .row {
        gap: 0;
      }

      .identity-section,
      .actions-section {
        gap: 0;
      }

      .context-switcher-btn .place-icon {
        display: none;
      }

      .search-open {
        display: inline-flex;
        margin-inline-start: auto;
      }

      .search-open + .actions-section {
        margin-inline-start: 0;
      }

      .search-section {
        display: none;
      }

      .searching .search-section {
        display: flex;
      }

      .searching .identity-section,
      .searching .status,
      .searching .sign-in,
      .searching .identity-anchor {
        display: none;
      }
    }

    @container elohim-nav (inline-size <= 22rem) {
      .row {
        padding-inline: 0.25rem;
      }

      /* Always a way home: it gives up room at its sides and keeps its height. */
      .home {
        inline-size: 2rem;
      }

      .context-switcher-btn,
      .sign-in {
        padding-inline: 0.25rem;
      }

      .context-switcher-btn {
        gap: 0.125rem;
      }

      .chevron {
        --elohim-icon-size: 1rem;
      }

      /* From the bar's edge, so that it ends on the screen. */
      .context-tray {
        inset-inline-start: -2rem;
      }
    }

    @media (forced-colors: active) {
      .nav {
        border-color: ButtonText;
        background: Canvas;
        color: CanvasText;
      }

      .tray {
        border-color: ButtonText;
        background: Canvas;
      }

      .avatar {
        background: ButtonFace;
        color: ButtonText;
        border: 1px solid ButtonText;
      }

      .tray-item:hover {
        background: Highlight;
        color: HighlightText;
      }
    }
  `;

  @property({ reflect: true }) context: ElohimContextApp | (string & {}) = 'lamad';
  @property({ attribute: 'context-label' }) contextLabel = '';
  /** Whether this place has a search page to send a search to. */
  @property({ type: Boolean, attribute: 'show-search' }) showSearch = false;
  @property({ type: Boolean, attribute: 'is-authenticated' }) isAuthenticated = false;
  @property({ attribute: 'display-name' }) displayName = '';
  @property() identifier = '';
  @property({ attribute: 'identity-mode' }) identityMode = 'anonymous';
  @property({ attribute: false }) session: ElohimNavigatorSession | null = null;
  /** Host-supplied context apps (§12.3: no app routing baked into primitives). Empty → switcher hidden. */
  @property({ attribute: false }) contextApps: ElohimContextAppConfig[] = [];
  /** Host-supplied identity surface routes; absent entries render no tray item. */
  @property({ attribute: false }) identityRoutes: ElohimIdentityRoutes = {};
  @property({ attribute: false }) banners: ElohimNavigatorBannerItem[] = [];
  @property({ attribute: false }) onNavigate: ((route: string) => void) | null = null;
  @property({ attribute: false }) onSearch: ((query: string, context: string) => void) | null =
    null;
  @property({ attribute: false }) onLogout: (() => void) | null = null;
  @property({ attribute: false }) onBannerDismiss: ((id: string) => void) | null = null;

  /** Id of the page's main region; set it when nothing else on the page offers a skip link. */
  @property({ attribute: 'skip-to' }) skipTo = '';

  /** Render the theme and language rows in the identity menu (on by default). */
  @property({ type: Boolean, attribute: 'show-preferences' }) showPreferences = true;

  @state() private _theme: ElohimTheme = getThemeStore().theme;
  @state() private _locale: ElohimLocale = getLocaleStore().locale;

  private _unsubTheme?: () => void;
  private _unsubLocale?: () => void;

  @state() private _open: NavigatorMenu | null = null;
  @state() private _searching = false;
  @state() private _keepsPageInfo = false;
  @state() private searchQuery = '';

  /** Where to put the keyboard once the menu that just opened has rendered. */
  private _focusOnOpen: 'current' | 'last' | null = null;
  private _resize?: ResizeObserver;
  private _bodyWatch?: MutationObserver;

  constructor() {
    super();
    updateWhenLocaleChanges(this);
  }

  override connectedCallback(): void {
    super.connectedCallback();
    this._unsubTheme = getThemeStore().subscribe(t => {
      this._theme = t;
    });
    this._unsubLocale = getLocaleStore().subscribe(l => {
      this._locale = l;
    });
    document.addEventListener('pointerdown', this._closeOnOutsidePress);
    this._watchPageInfo();
    if (this.hasUpdated) this._observeSize();
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this._unsubTheme?.();
    this._unsubLocale?.();
    document.removeEventListener('pointerdown', this._closeOnOutsidePress);
    this._bodyWatch?.disconnect();
    this._resize?.disconnect();
    if (this._keepsPageInfo) placePageInfoChip(null, false);
  }

  protected override firstUpdated(): void {
    this._observeSize();
  }

  protected override updated(): void {
    this._placeChip();
    if (this._focusOnOpen && this._open) {
      const items = this._menuItems();
      const target =
        this._focusOnOpen === 'last'
          ? items.at(-1)
          : (items.find(i => i.getAttribute('aria-current') === 'page') ?? items[0]);
      this._focusOnOpen = null;
      target?.focus();
    }
  }

  /** Close whichever menu is open, leaving the keyboard where it is. */
  closeMenus(): void {
    this._setOpen(null);
  }

  // ── Page-info slot ──────────────────────────────────────────────────────────

  private _watchPageInfo(): void {
    this._keepsPageInfo = hasPageInfoChip();
    if (this._keepsPageInfo) return;
    // The runtime adds its script tag or its chip to the body after the app starts.
    this._bodyWatch = new MutationObserver(() => {
      if (!hasPageInfoChip()) return;
      this._keepsPageInfo = true;
      this._bodyWatch?.disconnect();
    });
    this._bodyWatch.observe(document.body, { childList: true });
  }

  private _observeSize(): void {
    if (typeof ResizeObserver === 'undefined') return;
    this._resize ??= new ResizeObserver(() => this._placeChip());
    const nav = this.renderRoot.querySelector('.nav');
    if (nav) this._resize.observe(nav);
  }

  private _placeChip(): void {
    if (!this._keepsPageInfo) return;
    const box = this.renderRoot.querySelector<HTMLElement>('.page-info-slot');
    placePageInfoChip(box, (box?.getBoundingClientRect().width ?? 0) < 64);
  }

  // ── Menus ───────────────────────────────────────────────────────────────────

  private readonly _closeOnOutsidePress = (e: Event): void => {
    if (!this._open) return;
    const anchor = this.renderRoot.querySelector(`[data-menu="${this._open}"]`);
    if (anchor && !e.composedPath().includes(anchor)) this._setOpen(null);
  };

  private _setOpen(menu: NavigatorMenu | null): void {
    if (menu === this._open) return;
    const before = this._open;
    this._open = menu;
    if (before === 'identity' || menu === 'identity') {
      this._announce('profile-tray-toggle', menu === 'identity');
    }
    if (before === 'places' || menu === 'places') {
      this._announce('context-switcher-toggle', menu === 'places');
    }
  }

  private _announce(type: string, open: boolean): void {
    this.dispatchEvent(new CustomEvent(type, { detail: { open }, bubbles: true, composed: true }));
  }

  private _toggleMenu(menu: NavigatorMenu): void {
    const opening = this._open !== menu;
    this._focusOnOpen = opening ? 'current' : null;
    this._setOpen(opening ? menu : null);
  }

  private _menuItems(): HTMLElement[] {
    return Array.from(this.renderRoot.querySelectorAll<HTMLElement>('[role="menuitem"]'));
  }

  private _onTriggerKeydown(e: KeyboardEvent, menu: NavigatorMenu): void {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    this._focusOnOpen = e.key === 'ArrowUp' ? 'last' : 'current';
    if (this._open === menu) this.requestUpdate();
    else this._setOpen(menu);
  }

  private _onMenuKeydown(e: KeyboardEvent): void {
    if (e.key === 'Escape' && this._open) {
      e.preventDefault();
      e.stopPropagation();
      const trigger = this.renderRoot.querySelector<HTMLElement>(
        `[data-menu="${this._open}"] [aria-haspopup]`
      );
      this._setOpen(null);
      trigger?.focus();
      return;
    }
    const items = this._menuItems();
    const at = items.indexOf(e.target as HTMLElement);
    if (at < 0) return;
    const to: Record<string, number> = {
      ArrowDown: (at + 1) % items.length,
      ArrowUp: (at - 1 + items.length) % items.length,
      Home: 0,
      End: items.length - 1,
    };
    const next = to[e.key];
    if (next === undefined) return;
    e.preventDefault();
    items[next]?.focus();
  }

  /** Tabbing out of a menu closes it. */
  private _onMenuFocusOut(e: FocusEvent): void {
    const to = e.relatedTarget as Node | null;
    const anchor = e.currentTarget as HTMLElement;
    if (to && !anchor.contains(to) && !this.contains(to)) this._setOpen(null);
  }

  // ── Preferences ─────────────────────────────────────────────────────────────

  private cyclePreferenceTheme(): void {
    getThemeStore().cycle(); // the menu stays open so the change is visible
  }

  private cyclePreferenceLocale(): void {
    const i = SUPPORTED_LOCALES.indexOf(this._locale);
    getLocaleStore().set(SUPPORTED_LOCALES[(i + 1) % SUPPORTED_LOCALES.length] as ElohimLocale);
  }

  private _themeLabel(): string {
    const names: Record<ElohimTheme, string> = {
      device: msg('Same as device'),
      light: msg('Light'),
      dark: msg('Dark'),
    };
    return names[this._theme];
  }

  // ── Rendering ───────────────────────────────────────────────────────────────

  private _icon(name: string, extra = ''): TemplateResult {
    return html`
      <elohim-icon class=${extra} name=${name}></elohim-icon>
    `;
  }

  /** A destination in a menu. A link, so it can be opened in a new tab. */
  private _menuLink(testid: string, label: string, route: string | undefined) {
    if (!route) return nothing;
    return html`
      <a
        class="tray-item"
        role="menuitem"
        tabindex="-1"
        data-testid=${testid}
        href=${route}
        @click=${(e: MouseEvent) => this._follow(e, route)}
      >
        ${label}
      </a>
    `;
  }

  private _renderPlace(app: ElohimContextAppConfig): TemplateResult {
    const label = html`
      ${this._icon(app.icon)}
      <span class="context-app-info">
        <span>${app.name}</span>
        <span class="context-app-tagline">
          ${app.available ? app.tagline : msg('Not open yet')}
        </span>
      </span>
    `;
    if (!app.available) {
      return html`
        <div
          class="tray-item"
          role="menuitem"
          tabindex="-1"
          aria-disabled="true"
          data-testid="context-app-${app.id}"
        >
          ${label}
        </div>
      `;
    }
    return html`
      <a
        class="tray-item"
        role="menuitem"
        tabindex="-1"
        aria-current=${app.id === this.context ? 'page' : nothing}
        data-testid="context-app-${app.id}"
        href=${app.route}
        @click=${(e: MouseEvent) => this._follow(e, app.route)}
      >
        ${label}
      </a>
    `;
  }

  private _renderContextSwitcher(currentApp: ElohimContextAppConfig | undefined) {
    const name = currentApp?.name ?? this.contextLabel;
    if (this.contextApps.length === 0) {
      return name
        ? html`
            <span class="context-name">${name}</span>
          `
        : nothing;
    }
    const open = this._open === 'places';
    const label = name ? `${name}: ${msg('go to another place')}` : msg('Go to a place');
    return html`
      <div
        class="anchor"
        data-menu="places"
        @keydown=${this._onMenuKeydown}
        @focusout=${this._onMenuFocusOut}
      >
        <button
          class="context-switcher-btn"
          part="context-switcher-btn"
          type="button"
          data-testid="nav-context-toggle"
          aria-label=${label}
          aria-expanded=${open ? 'true' : 'false'}
          aria-haspopup="menu"
          @click=${() => this._toggleMenu('places')}
          @keydown=${(e: KeyboardEvent) => this._onTriggerKeydown(e, 'places')}
        >
          ${currentApp ? this._icon(currentApp.icon, 'place-icon') : nothing}
          <span data-testid="nav-app-logo">${name || msg('Places')}</span>
          ${this._icon('expand_more', 'chevron')}
        </button>
        ${open
          ? html`
              <div class="tray context-tray" part="context-tray">
                <div role="menu" aria-label=${msg('Places')}>
                  ${this.contextApps.map(app => this._renderPlace(app))}
                </div>
              </div>
            `
          : nothing}
      </div>
    `;
  }

  private _renderPerson(name: string) {
    if (!this.isAuthenticated) return nothing;
    const identifier = this.identifier
      ? html`
          <span class="person-identifier">${this.identifier}</span>
        `
      : nothing;
    return html`
      <div class="person">
        <span class="person-name">${name || msg('Signed in')}</span>
        ${identifier}
      </div>
      <div class="tray-divider"></div>
    `;
  }

  private _renderIdentityMenu(name: string): TemplateResult {
    const routes = this.identityRoutes;
    return html`
      <div class="tray profile-tray" part="profile-tray" data-testid="profile-tray">
        ${this._renderPerson(name)}
        <div role="menu" aria-label=${msg('You')}>
          ${this.isAuthenticated
            ? html`
                ${this._menuLink('nav-identity-link', msg('Your profile'), routes.profile)}
                ${this._menuLink('nav-learning-link', msg('Your learning'), routes.learning)}
                ${this._menuLink('nav-account-link', msg('Account and security'), routes.account)}
              `
            : this._menuLink(
                'nav-signup-button',
                msg('Create an account'),
                this._withReturn(routes.register ?? '')
              )}
          ${this.showPreferences ? this._renderPreferenceTrayRows() : nothing}
          ${this.isAuthenticated
            ? html`
                <button
                  class="tray-item danger"
                  type="button"
                  role="menuitem"
                  tabindex="-1"
                  data-testid="logout-button"
                  @click=${this.handleLogout}
                >
                  ${msg('Sign out')}
                </button>
              `
            : nothing}
        </div>
        <slot name="identity"></slot>
      </div>
    `;
  }

  private _renderPreferenceTrayRows(): TemplateResult {
    return html`
      <button
        class="tray-item"
        type="button"
        role="menuitem"
        tabindex="-1"
        data-testid="nav-theme-toggle"
        @click=${this.cyclePreferenceTheme}
      >
        ${msg('Appearance')}
        <span class="row-value">${this._themeLabel()}</span>
      </button>
      <button
        class="tray-item"
        type="button"
        role="menuitem"
        tabindex="-1"
        data-testid="nav-language"
        @click=${this.cyclePreferenceLocale}
      >
        ${msg('Language')}
        <span class="row-value">${LOCALE_LABELS[this._locale]}</span>
      </button>
    `;
  }

  private _renderSearch(place: string) {
    if (!this.showSearch) return nothing;
    const label = place ? `${msg('Search')} ${place}` : msg('Search');
    return html`
      <search class="search-section" part="search-section">
        <form class="search-form" @submit=${this.handleSearch}>
          <input
            class="search-input"
            part="search-input"
            type="search"
            name="search"
            data-testid="nav-search-input"
            placeholder=${label}
            aria-label=${label}
            .value=${this.searchQuery}
            @input=${(e: Event) => {
              this.searchQuery = (e.target as HTMLInputElement).value;
            }}
            @keydown=${(e: KeyboardEvent) => {
              if (e.key === 'Escape' && this._searching) this._setSearching(false);
            }}
          />
          <button
            class="icon-btn"
            type="submit"
            data-testid="nav-search-submit"
            aria-label=${msg('Search')}
          >
            ${this._icon('search')}
          </button>
        </form>
      </search>
      <button
        class="icon-btn search-open"
        type="button"
        data-testid="nav-search-open"
        aria-label=${this._searching ? msg('Close search') : label}
        aria-expanded=${this._searching ? 'true' : 'false'}
        @click=${() => this._setSearching(!this._searching)}
      >
        ${this._icon(this._searching ? 'close' : 'search')}
      </button>
    `;
  }

  private _setSearching(on: boolean): void {
    this._searching = on;
    void this.updateComplete.then(() => {
      this.renderRoot.querySelector<HTMLElement>(on ? '.search-input' : '.search-open')?.focus();
    });
  }

  private _renderSignIn() {
    const route = this.identityRoutes.login;
    if (this.isAuthenticated || !route) return nothing;
    return html`
      <a
        class="sign-in"
        part="sign-in"
        data-testid="nav-login-button"
        href=${live(this._withReturn(route))}
        @pointerdown=${this._refreshReturn}
        @focus=${this._refreshReturn}
        @click=${(e: MouseEvent) => this._follow(e, this._withReturn(route))}
      >
        ${msg('Sign in')}
      </a>
    `;
  }

  override render() {
    const currentApp = this.contextApps.find(a => a.id === this.context);
    const name = this.isAuthenticated
      ? personName(this.displayName || this.session?.displayName, this.identifier)
      : '';
    const initials = this.session?.initials ?? name.charAt(0).toUpperCase();
    const identityOpen = this._open === 'identity';
    const face = initials
      ? html`
          <span>${initials}</span>
        `
      : this._icon('person');

    return html`
      <div>
        <header class="nav" part="nav">
          ${this.skipTo
            ? html`
                <a class="skip-link" href="#${this.skipTo}" @click=${this._skip}>
                  ${msg('Skip to main content')}
                </a>
              `
            : nothing}
          <div class="row ${this._searching ? 'searching' : ''}">
            <nav
              class="identity-section"
              part="identity-section"
              aria-label=${msg('Elohim Protocol')}
            >
              <a
                class="home"
                part="home"
                href="/"
                data-testid="nav-protocol-link"
                aria-label=${msg('Elohim Protocol home')}
                @click=${(e: MouseEvent) => this._follow(e, '/')}
              >
                <svg viewBox="0 0 24 24" aria-hidden="true">
                  <path d=${HOME_LINE}></path>
                  ${HOME_STARS.map(([x, y, r]) => svg`<circle cx=${x} cy=${y} r=${r}></circle>`)}
                </svg>
              </a>
              ${this._renderContextSwitcher(currentApp)}
            </nav>

            ${this._renderSearch(currentApp?.name ?? '')}

            <div class="actions-section" part="actions-section">
              <span class="status"><slot name="status"></slot></span>
              ${this._keepsPageInfo
                ? html`
                    <span class="page-info-slot" part="page-info-slot"></span>
                  `
                : nothing}
              ${this._renderSignIn()}
              <div
                class="anchor identity-anchor"
                data-menu="identity"
                @keydown=${this._onMenuKeydown}
                @focusout=${this._onMenuFocusOut}
              >
                <button
                  class="profile-bubble"
                  part="profile-bubble"
                  type="button"
                  aria-label=${name ? `${name}: ${msg('your menu')}` : msg('Your menu')}
                  aria-expanded=${identityOpen ? 'true' : 'false'}
                  aria-haspopup="menu"
                  data-testid="profile-bubble"
                  @click=${() => this._toggleMenu('identity')}
                  @keydown=${(e: KeyboardEvent) => this._onTriggerKeydown(e, 'identity')}
                >
                  ${this.isAuthenticated
                    ? html`
                        <span class="avatar">${face}</span>
                      `
                    : this._icon('person')}
                </button>
                ${identityOpen ? this._renderIdentityMenu(name) : nothing}
              </div>
            </div>
          </div>
        </header>

        ${this.banners.map(
          banner => html`
            <div
              class="banner banner-${banner.severity ?? 'info'}"
              part="banner"
              role="alert"
              data-testid="banner-${banner.id}"
            >
              <span>${banner.message}</span>
              <button
                class="icon-btn"
                type="button"
                aria-label=${msg('Dismiss')}
                @click=${() => this.dismissBanner(banner.id)}
              >
                ${this._icon('close')}
              </button>
            </div>
          `
        )}

        <!-- Page content a host chooses to wrap. Without this slot wrapped
             content is in the DOM and invisible (the 2026-05-30 regression). -->
        <slot part="content"></slot>
      </div>
    `;
  }

  // ── Navigation ──────────────────────────────────────────────────────────────

  /** A sign-in or sign-up address, carrying the page the person is on so they come back to it. */
  private _withReturn(route: string): string {
    if (!route || route.includes('returnUrl=')) return route;
    const { pathname, search, hash } = globalThis.location;
    // A protocol-relative return target must never leave this origin.
    const here = pathname.startsWith('//') ? '/' : `${pathname}${search}${hash}`;
    return `${route}${route.includes('?') ? '&' : '?'}returnUrl=${encodeURIComponent(here)}`;
  }

  /** The page can change under the bar without a render, so read it at the moment of use. */
  private _refreshReturn(e: Event): void {
    (e.currentTarget as HTMLAnchorElement).setAttribute(
      'href',
      this._withReturn(this.identityRoutes.login ?? '')
    );
  }

  private _follow(e: MouseEvent, route: string): void {
    // A click meant for a new tab or window belongs to the browser.
    if (e.button !== 0 || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
    this._setOpen(null);
    if (this.onNavigate) {
      e.preventDefault();
      this.onNavigate(route);
      return;
    }
    const unhandled = this.dispatchEvent(
      new CustomEvent('navigate', {
        detail: { route },
        bubbles: true,
        composed: true,
        cancelable: true,
      })
    );
    if (!unhandled) e.preventDefault();
  }

  private _skip(e: Event): void {
    skipToMain(e, this.skipTo, this.getRootNode() as Document | ShadowRoot);
  }

  private handleSearch(e?: Event): void {
    e?.preventDefault();
    const query = this.searchQuery.trim();
    if (!query) return;
    if (this.onSearch) {
      this.onSearch(query, this.context);
    }
    this.dispatchEvent(
      new CustomEvent('search', {
        detail: { query, context: this.context },
        bubbles: true,
        composed: true,
      })
    );
    if (this._searching) this._setSearching(false);
  }

  private handleLogout(): void {
    this._setOpen(null);
    if (this.onLogout) {
      this.onLogout();
    }
    this.dispatchEvent(new CustomEvent('logout', { bubbles: true, composed: true }));
  }

  private dismissBanner(id: string): void {
    if (this.onBannerDismiss) {
      this.onBannerDismiss(id);
    }
    this.dispatchEvent(
      new CustomEvent('banner-dismiss', {
        detail: { id },
        bubbles: true,
        composed: true,
      })
    );
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-navigator': ElohimNavigator;
  }
}
