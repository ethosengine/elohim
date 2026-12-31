import { css, html, LitElement } from 'lit';
import { property } from 'lit/decorators.js';

export interface CardGridShape {
  columns: number;
  /** No column count avoids a lone last card, so the last card takes the whole row. */
  lastSpans: boolean;
}

/**
 * Choose how many columns to use for `count` cards when `fits` columns fit.
 * A last row holding a single card is never chosen; otherwise prefer few empty
 * places, and give up columns only when that fills the rows better.
 */
export function shapeCardGrid(count: number, fits: number): CardGridShape {
  const most = Math.max(1, fits);
  // One card alone keeps a card's width rather than stretching across the page.
  if (count <= 1) return { columns: Math.min(most, 2), lastSpans: false };
  if (count <= most) return { columns: count, lastSpans: false };

  let best = 0;
  let bestCost = Number.POSITIVE_INFINITY;
  for (let columns = most; columns >= 2; columns--) {
    const inLastRow = count % columns;
    if (inLastRow === 1) continue;
    const emptyPlaces = inLastRow === 0 ? 0 : columns - inLastRow;
    const cost = emptyPlaces + (most - columns);
    if (cost < bestCost) {
      best = columns;
      bestCost = cost;
    }
  }
  return best > 0 ? { columns: best, lastSpans: false } : { columns: most, lastSpans: most > 1 };
}

/**
 * <elohim-card-grid> — cards in even rows. The column count follows the width
 * the grid is given and the number of cards, so the last row never holds one
 * card on its own.
 *
 * Put the cards directly inside: links, articles or framework components. With
 * `surface`, plain children are drawn as cards (corner, shadow, padding); leave
 * it off when each child already draws its own card.
 *
 * For a list of like things add `role="list"` to the element and
 * `role="listitem"` to each child. Not on a child that is itself a link: the
 * role would replace "link", so wrap the link or leave both roles off.
 *
 * @element elohim-card-grid
 *
 * @prop {boolean} surface - Draw each direct child as a card
 *
 * @slot - The cards, as direct children
 *
 * @cssprop --elohim-card-grid-min - Narrowest a card may be before a column is dropped (default: 16rem)
 * @cssprop --elohim-card-grid-gap - Space between cards (default: 1.5rem)
 * @cssprop --elohim-card-bg - Card background when `surface` is set (default: Canvas)
 * @cssprop --elohim-card-fg - Card text color when `surface` is set (default: CanvasText)
 * @cssprop --elohim-card-border - Card border when `surface` is set (default: 1px solid a quarter-strength text color)
 * @cssprop --elohim-card-radius - Card corner radius when `surface` is set (default: 8px)
 * @cssprop --elohim-card-shadow - Card shadow when `surface` is set (default: none)
 * @cssprop --elohim-card-hover-shadow - Shadow of a linked card under the pointer (default: the card shadow)
 * @cssprop --elohim-card-padding - Card padding when `surface` is set (default: 1.5rem)
 * @cssprop --elohim-focus-ring - Focus outline color shared by the structure elements (default: Highlight)
 *
 * @csspart grid - The grid box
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
export class ElohimCardGrid extends LitElement {
  @property({ type: Boolean, reflect: true }) surface = false;

  private resizeObserver?: ResizeObserver;

  static override readonly styles = css`
    :host {
      display: block;
    }

    :host([hidden]) {
      display: none;
    }

    [part='grid'] {
      display: grid;
      grid-template-columns: repeat(
        auto-fill,
        minmax(min(100%, var(--elohim-card-grid-min, 16rem)), 1fr)
      );
      gap: var(--elohim-card-grid-gap, 1.5rem);
    }

    [part='grid'].last-spans ::slotted(:last-child) {
      grid-column: 1 / -1;
    }

    ::slotted(*) {
      min-inline-size: 0;
    }

    /* Outer page rules beat ::slotted() ones, and both apps reset every element's
       padding and colour links. What the element promises is marked important;
       the custom properties remain the way to change it. */
    :host([surface]) ::slotted(*) {
      box-sizing: border-box;
      padding: var(--elohim-card-padding, 1.5rem) !important;
      border: var(
        --elohim-card-border,
        1px solid color-mix(in oklch, currentColor 25%, transparent)
      );
      border-radius: var(--elohim-card-radius, 8px);
      background: var(--elohim-card-bg, Canvas);
      box-shadow: var(--elohim-card-shadow, none);
      color: var(--elohim-card-fg, CanvasText) !important;
      text-decoration: none !important;
    }

    :host([surface]) ::slotted(a:hover) {
      box-shadow: var(--elohim-card-hover-shadow, var(--elohim-card-shadow, none));
    }

    ::slotted(:focus-visible) {
      outline: 2px solid var(--elohim-focus-ring, Highlight);
      outline-offset: 2px;
    }

    @media (forced-colors: active) {
      :host([surface]) ::slotted(*) {
        border: 1px solid CanvasText;
      }
    }
  `;

  override connectedCallback(): void {
    super.connectedCallback();
    if (typeof ResizeObserver !== 'undefined') {
      this.resizeObserver = new ResizeObserver(() => this.arrange());
      this.resizeObserver.observe(this);
    }
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this.resizeObserver?.disconnect();
  }

  private readonly arrange = (): void => {
    const grid = this.renderRoot.querySelector<HTMLElement>('[part="grid"]');
    if (!grid || this.clientWidth === 0) return;
    const cards = Array.from(this.children).filter(card => !card.hasAttribute('hidden'));
    // Let the stylesheet answer "how many fit", so rem, % and calc() all work.
    grid.style.removeProperty('grid-template-columns');
    const fits = getComputedStyle(grid).gridTemplateColumns.split(' ').length;
    const { columns, lastSpans } = shapeCardGrid(cards.length, fits);
    grid.style.setProperty('grid-template-columns', `repeat(${columns}, minmax(0, 1fr))`);
    grid.classList.toggle('last-spans', lastSpans);
  };

  override render() {
    return html`
      <div part="grid"><slot @slotchange=${this.arrange}></slot></div>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-card-grid': ElohimCardGrid;
  }
}
