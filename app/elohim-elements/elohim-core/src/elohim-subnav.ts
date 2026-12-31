import { css, html, LitElement } from 'lit';
import { property, query } from 'lit/decorators.js';

export type SubnavOrientation = 'horizontal' | 'vertical';

const CURRENT = "[aria-current]:not([aria-current='false']), [aria-selected='true']";

/**
 * <elohim-subnav> — the one row (or side column) of places within a pillar or
 * a page, below the top bar.
 *
 * The links are the host's own `<a>` elements in the light DOM, so its router
 * keeps working. Mark where the person is with `aria-current="page"`; the
 * element draws that and keeps it in view. A row that does not fit scrolls
 * sideways and fades at the edge where there is more. A column becomes a row
 * on a narrow screen (48rem and below).
 *
 * With `tabs`, the children are `<button role="tab" aria-selected>` that switch
 * views within one page; arrow, Home and End keys then move between them.
 *
 * @element elohim-subnav
 *
 * @prop {string} label - Name read out for this navigation, e.g. "Community". Required.
 * @prop {SubnavOrientation} orientation - horizontal (default) or vertical
 * @prop {boolean} tabs - Children are tabs switching views, not links to other pages
 *
 * @slot - `<a>` links (or `role="tab"` buttons). In a column, any other element is a group label.
 *
 * @cssprop --elohim-subnav-fg - Link color (default: inherit)
 * @cssprop --elohim-subnav-current-fg - Color of the current link and its bar (default: inherit)
 * @cssprop --elohim-subnav-current-bg - Background of the current link (default: transparent)
 * @cssprop --elohim-subnav-hover-bg - Background under the pointer (default: a tenth-strength text color)
 * @cssprop --elohim-subnav-label-fg - Group label color (default: inherit)
 * @cssprop --elohim-subnav-inset - Room before the first and after the last link of a row (default: 0)
 * @cssprop --elohim-subnav-radius - Link corner radius (default: 4px)
 * @cssprop --elohim-focus-ring - Focus outline color shared by the structure elements (default: Highlight)
 *
 * @csspart nav - The scrolling navigation (or tablist) box
 *
 * @capabilityMaxLens simple
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en, es, he
 * @capabilityMaxStimulus still
 * @capabilityTextuality textual, symbolic
 * @capabilityRequiredStandings pilot | steward | elohim-support
 * @capabilityContentCertainty not-observed
 * @capabilityStates empty:n/a, loading:n/a, error:n/a, stale:n/a, contested:n/a, offline:n/a, unauthorized:n/a
 */
export class ElohimSubnav extends LitElement {
  @property() label = '';
  @property({ reflect: true }) orientation: SubnavOrientation = 'horizontal';
  @property({ type: Boolean, reflect: true }) tabs = false;

  @query('[part="nav"]') private readonly row!: HTMLElement | null;

  private resizeObserver?: ResizeObserver;
  private currentObserver?: MutationObserver;

  static override readonly styles = css`
    :host {
      position: relative;
      display: block;
      min-inline-size: 0;
    }

    :host([hidden]) {
      display: none;
    }

    [part='nav'] {
      --_fade-start: 0px;
      --_fade-end: 0px;

      display: flex;
      gap: 0.25rem;
      padding-inline: var(--elohim-subnav-inset, 0);
      overflow-x: auto;
      scrollbar-width: none;
      mask-image: linear-gradient(
        to right,
        transparent calc(var(--_fade-start) / 2),
        black var(--_fade-start),
        black calc(100% - var(--_fade-end)),
        transparent calc(100% - var(--_fade-end) / 2)
      );
    }

    [part='nav'].more-before {
      --_fade-start: 2.5rem;
    }

    [part='nav'].more-after {
      --_fade-end: 2.5rem;
    }

    /* The fade is lost when an item ends just at the edge, so an arrow says it too.
       Left and right, not start and end: they point where the row goes. */
    .hint {
      position: absolute;
      inset-block-start: calc(50% - 0.25rem);
      display: none;
      inline-size: 0.5rem;
      block-size: 0.5rem;
      border: solid var(--elohim-subnav-fg, currentcolor);
      border-width: 2px 2px 0 0;
      pointer-events: none;
    }

    .hint.right {
      right: 0.25rem;
      rotate: 45deg;
    }

    .hint.left {
      left: 0.25rem;
      rotate: -135deg;
    }

    .more-before ~ .hint.left,
    .more-after ~ .hint.right {
      display: block;
    }

    ::slotted(*) {
      flex: none;
    }

    /* Outer page rules beat ::slotted() ones, and both apps reset every element's
       padding and colour links. What the element promises is marked important;
       the custom properties remain the way to change it. */
    ::slotted(a),
    ::slotted(button) {
      display: inline-flex;
      align-items: center;
      gap: 0.5rem;
      box-sizing: border-box;
      min-block-size: 44px;
      margin: 0;
      padding: 0.5rem 1rem !important;
      border: 0 solid transparent;
      border-block-end-width: 2px;
      border-radius: var(--elohim-subnav-radius, 4px);
      background: transparent;
      color: var(--elohim-subnav-fg, inherit) !important;
      font: inherit;
      text-decoration: none !important;
      white-space: nowrap;
      cursor: pointer;
    }

    ::slotted(a:hover),
    ::slotted(button:hover) {
      background: var(--elohim-subnav-hover-bg, color-mix(in oklch, currentColor 10%, transparent));
    }

    ::slotted([aria-current]:not([aria-current='false'])),
    ::slotted([aria-selected='true']) {
      border-color: currentcolor;
      background: var(--elohim-subnav-current-bg, transparent);
      color: var(--elohim-subnav-current-fg, inherit) !important;
      font-weight: 600;
    }

    /* Inside the box: the row clips anything drawn outside it. */
    ::slotted(:focus-visible) {
      outline: 2px solid var(--elohim-focus-ring, Highlight);
      outline-offset: -2px !important;
    }

    :host([orientation='vertical']) ::slotted(:not(a, button)) {
      margin: 0;
      padding: 1rem 1rem 0.25rem !important;
      color: var(--elohim-subnav-label-fg, inherit);
      font-size: 0.875rem;
      font-weight: 600;
    }

    @media (width > 48rem) {
      :host([orientation='vertical']) [part='nav'] {
        flex-direction: column;
        padding-inline: 0;
        overflow-x: visible;
        mask-image: none;
      }

      :host([orientation='vertical']) .hint {
        display: none;
      }

      :host([orientation='vertical']) ::slotted(a),
      :host([orientation='vertical']) ::slotted(button) {
        border-block-end-width: 0;
        border-inline-start-width: 2px;
        white-space: normal;
      }
    }

    @media (width <= 48rem) {
      :host([orientation='vertical']) ::slotted(:not(a, button)) {
        display: none;
      }
    }

    @media (forced-colors: active) {
      ::slotted([aria-current]:not([aria-current='false'])),
      ::slotted([aria-selected='true']) {
        border-color: Highlight;
      }
    }
  `;

  override connectedCallback(): void {
    super.connectedCallback();
    if (typeof ResizeObserver !== 'undefined') {
      this.resizeObserver = new ResizeObserver(() => this.revealCurrent());
      this.resizeObserver.observe(this);
    }
    if (typeof MutationObserver !== 'undefined') {
      this.currentObserver = new MutationObserver(() => this.revealCurrent());
      this.currentObserver.observe(this, {
        subtree: true,
        attributes: true,
        attributeFilter: ['aria-current', 'aria-selected'],
      });
    }
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.resizeObserver?.disconnect();
    this.currentObserver?.disconnect();
  }

  /** Scrolls the row only, never the page. */
  private readonly revealCurrent = (): void => {
    const row = this.row;
    const current = this.querySelector(CURRENT);
    if (row && current && row.scrollWidth > row.clientWidth) {
      const view = row.getBoundingClientRect();
      const item = current.getBoundingClientRect();
      if (item.left < view.left || item.right > view.right) {
        row.scrollLeft += item.left + item.width / 2 - (view.left + view.width / 2);
      }
    }
    this.markOverflow();
  };

  private readonly markOverflow = (): void => {
    const row = this.row;
    if (!row) return;
    const hiddenWidth = row.scrollWidth - row.clientWidth;
    // scrollLeft counts down from zero in right-to-left text.
    const fromLeft =
      getComputedStyle(row).direction === 'rtl' ? hiddenWidth + row.scrollLeft : row.scrollLeft;
    row.classList.toggle('more-before', fromLeft > 1);
    row.classList.toggle('more-after', hiddenWidth - fromLeft > 1);
  };

  private readonly handleKeydown = (event: KeyboardEvent): void => {
    if (!this.tabs) return;
    const items = Array.from(this.querySelectorAll<HTMLElement>('[role="tab"]'));
    const at = items.indexOf(event.target as HTMLElement);
    if (at === -1) return;
    const rtl = getComputedStyle(this).direction === 'rtl';
    const moves: Record<string, number> = {
      ArrowRight: at + (rtl ? -1 : 1),
      ArrowLeft: at + (rtl ? 1 : -1),
      ArrowDown: at + 1,
      ArrowUp: at - 1,
      Home: 0,
      End: items.length - 1,
    };
    const next = moves[event.key];
    const isVerticalKey = event.key === 'ArrowDown' || event.key === 'ArrowUp';
    if (next === undefined || (isVerticalKey && this.orientation !== 'vertical')) return;
    event.preventDefault();
    items.at(next % items.length)?.focus();
  };

  override render() {
    return html`
      <div
        part="nav"
        role=${this.tabs ? 'tablist' : 'navigation'}
        aria-label=${this.label}
        @scroll=${this.markOverflow}
        @keydown=${this.handleKeydown}
      >
        <slot @slotchange=${this.revealCurrent}></slot>
      </div>
      <span class="hint left"></span>
      <span class="hint right"></span>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-subnav': ElohimSubnav;
  }
}
