import { css, html, LitElement } from 'lit';
import { property } from 'lit/decorators.js';

export type PageHeaderVariant = 'page' | 'section';

/**
 * <elohim-page-header> — the top of a page, or of a section within it: its
 * name, one plain line saying what it is for, and what you can do here.
 *
 * Everything is slotted, so the heading is a real `<h1>` or `<h2>` in the
 * document and links keep working with the host's router. The element owns
 * only the arrangement: actions sit beside the heading when there is room and
 * below it when there is not.
 *
 * @element elohim-page-header
 *
 * @prop {PageHeaderVariant} variant - page (default) for the one h1; section for an h2 within the page
 *
 * @slot back - One link to the page above this one
 * @slot heading - The heading element: `<h1 slot="heading">` for a page, `<h2 slot="heading">` for a section
 * @slot purpose - One plain sentence saying what this is for
 * @slot actions - Links or buttons, most important first; plain `<a>` and `<button>` are styled for you
 *
 * @cssprop --elohim-page-header-fg - Heading color (default: inherit)
 * @cssprop --elohim-page-header-purpose-fg - Purpose and back link color (default: inherit)
 * @cssprop --elohim-page-header-font - Heading font family (default: inherit)
 * @cssprop --elohim-page-header-size - Page heading size (default: clamp(1.75rem, 1.4rem + 1.6vw, 2.5rem))
 * @cssprop --elohim-page-header-section-size - Section heading size (default: 1.375rem)
 * @cssprop --elohim-page-header-space - Space below the header (default: 2rem; a section uses half)
 * @cssprop --elohim-page-header-action-bg - Action background (default: ButtonFace)
 * @cssprop --elohim-page-header-action-fg - Action text color (default: ButtonText)
 * @cssprop --elohim-page-header-action-border - Action border (default: 1px solid currentColor)
 * @cssprop --elohim-page-header-action-radius - Action corner radius (default: 4px)
 * @cssprop --elohim-focus-ring - Focus outline color shared by the structure elements (default: Highlight)
 *
 * @csspart header - The arrangement box
 * @csspart text - Back link, heading and purpose
 * @csspart actions - The row of actions
 *
 * @capabilityMaxLens simple
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en, es, he
 * @capabilityMaxStimulus still
 * @capabilityTextuality textual
 * @capabilityRequiredStandings pilot | steward | elohim-support
 * @capabilityContentCertainty not-observed
 * @capabilityStates empty:n/a, loading:n/a, error:n/a, stale:n/a, contested:n/a, offline:n/a, unauthorized:n/a
 */
export class ElohimPageHeader extends LitElement {
  @property({ reflect: true }) variant: PageHeaderVariant = 'page';

  static override readonly styles = css`
    :host {
      display: block;
    }

    :host([hidden]) {
      display: none;
    }

    /* Space inside the box: both apps reset every element's outer margin. */
    [part='header'] {
      display: flex;
      flex-wrap: wrap;
      align-items: flex-end;
      justify-content: space-between;
      gap: 1rem 1.5rem;
      padding-block-end: var(--elohim-page-header-space, 2rem);
    }

    :host([variant='section']) [part='header'] {
      padding-block-end: calc(var(--elohim-page-header-space, 2rem) / 2);
    }

    [part='text'] {
      display: flex;
      flex: 1 1 18rem;
      flex-direction: column;
      align-items: flex-start;
      gap: 0.5rem;
      min-inline-size: 0;
    }

    ::slotted([slot='heading']) {
      max-inline-size: 100%;
      margin: 0;
      color: var(--elohim-page-header-fg, inherit);
      font-family: var(--elohim-page-header-font, inherit);
      font-size: var(--elohim-page-header-size, clamp(1.75rem, 1.4rem + 1.6vw, 2.5rem));
      font-weight: 600;
      line-height: 1.2;
      text-align: start;
      text-wrap: balance;
      overflow-wrap: anywhere;
    }

    :host([variant='section']) ::slotted([slot='heading']) {
      font-size: var(--elohim-page-header-section-size, 1.375rem);
      line-height: 1.3;
    }

    ::slotted([slot='purpose']) {
      max-inline-size: 60ch;
      margin: 0;
      color: var(--elohim-page-header-purpose-fg, inherit);
      line-height: 1.6;
      text-align: start;
    }

    ::slotted([slot='back']) {
      display: inline-flex;
      align-items: center;
      min-block-size: 24px;
      color: var(--elohim-page-header-purpose-fg, inherit);
    }

    [part='actions'] {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 0.5rem;
    }

    /* Outer page rules beat ::slotted() ones, and both apps reset every element's
       padding and colour links. What the element promises is marked important;
       the custom properties remain the way to change it. */
    ::slotted(a[slot='actions']),
    ::slotted(button[slot='actions']) {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 0.5rem;
      box-sizing: border-box;
      min-block-size: 44px;
      padding: 0.5rem 1.25rem !important;
      border: var(--elohim-page-header-action-border, 1px solid currentColor);
      border-radius: var(--elohim-page-header-action-radius, 4px);
      background: var(--elohim-page-header-action-bg, ButtonFace);
      color: var(--elohim-page-header-action-fg, ButtonText) !important;
      font: inherit;
      font-weight: 500;
      text-decoration: none !important;
      cursor: pointer;
    }

    ::slotted(a[slot='actions']:hover),
    ::slotted(button[slot='actions']:hover) {
      filter: brightness(1.08);
    }

    ::slotted(:focus-visible) {
      outline: 2px solid var(--elohim-focus-ring, Highlight);
      outline-offset: 2px;
    }
  `;

  override render() {
    return html`
      <div part="header">
        <div part="text">
          <slot name="back"></slot>
          <slot name="heading"></slot>
          <slot name="purpose"></slot>
        </div>
        <div part="actions"><slot name="actions"></slot></div>
      </div>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-page-header': ElohimPageHeader;
  }
}
