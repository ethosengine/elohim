import { msg, updateWhenLocaleChanges } from '@lit/localize';
import {
  css,
  html,
  LitElement,
  nothing,
  svg,
  type PropertyValues,
  type SVGTemplateResult,
} from 'lit';
import { property } from 'lit/decorators.js';

export type StatePanelState =
  | 'loading'
  | 'empty'
  | 'could-not-load'
  | 'not-permitted'
  | 'not-built';

const COULD_NOT_LOAD = 'could-not-load';

interface StateWords {
  heading: string;
  body: string;
}

/**
 * How assistive technology hears each state. A failed load interrupts, because
 * the person was waiting for it; the others are polite. A page that is not
 * built yet has not changed, so it is ordinary text.
 */
const LIVE_ROLE: Record<StatePanelState, 'status' | 'alert' | undefined> = {
  loading: 'status',
  empty: 'status',
  [COULD_NOT_LOAD]: 'alert',
  'not-permitted': 'status',
  'not-built': undefined,
};

/**
 * The marks speak the constellation language (design spec section 6): loading
 * traces a figure, empty is one star with lines waiting to be drawn, could not
 * load is a broken line, not permitted is a star outside a closed circle, not
 * built is a figure only sketched in.
 */
const MARKS: Record<StatePanelState, SVGTemplateResult> = {
  loading: svg`
    <path class="line trace" pathLength="1" d="M10 46 L24 22 L42 30 L54 12" />
    <circle class="node" cx="10" cy="46" r="4" />
    <circle class="node" cx="24" cy="22" r="4" />
    <circle class="node" cx="42" cy="30" r="4" />
    <circle class="node" cx="54" cy="12" r="4" />
  `,
  empty: svg`
    <path class="line dotted" d="M32 24 V8 M40 32 H56 M24 32 H8 M37 38 L49 50 M27 38 L15 50" />
    <circle class="node" cx="32" cy="32" r="6" />
  `,
  [COULD_NOT_LOAD]: svg`
    <path class="line" d="M14 32 H25 M39 32 H50" />
    <path class="line dotted" d="M28 27 L36 37" />
    <circle class="node" cx="12" cy="32" r="5" />
    <circle class="node" cx="52" cy="32" r="5" />
  `,
  'not-permitted': svg`
    <circle class="line" cx="26" cy="32" r="18" />
    <circle class="node" cx="20" cy="28" r="4" />
    <circle class="node" cx="31" cy="37" r="4" />
    <circle class="node hollow" cx="54" cy="32" r="5" />
  `,
  'not-built': svg`
    <path class="line dotted" d="M15 43 L30 20 M34 20 L49 43 M18 47 H46" />
    <circle class="node hollow" cx="32" cy="17" r="5" />
    <circle class="node hollow" cx="13" cy="47" r="5" />
    <circle class="node hollow" cx="51" cy="47" r="5" />
  `,
};

function wordsFor(state: StatePanelState): StateWords {
  switch (state) {
    case 'loading':
      return { heading: msg('Loading'), body: '' };
    case 'empty':
      return { heading: msg('Nothing here yet'), body: '' };
    case 'not-permitted':
      return {
        heading: msg('This is not open to you'),
        body: msg('It is shared with a smaller circle. The person who tends it can let you in.'),
      };
    case 'not-built':
      return {
        heading: msg('Not built yet'),
        body: msg('This page is planned. There is nothing to use here today.'),
      };
    default:
      return {
        heading: msg('This could not be loaded'),
        body: msg('We could not reach it just now. Try again in a moment.'),
      };
  }
}

/**
 * <elohim-state-panel> — what a page or a section shows when it has no content
 * to show, and why. One element, five states a person can tell apart: still
 * loading, nothing here, could not load, not open to you, not built yet.
 *
 * Words belong to the page and stay in the light DOM, so they are readable
 * before the element upgrades (server render), selectable and testable. Leave
 * a slot out and the element supplies plain default words for the state.
 *
 * When the same place moves from one state to another, keep ONE panel and
 * change `state`: the live region then announces the change.
 *
 * @element elohim-state-panel
 *
 * @prop {StatePanelState} state - loading | empty | could-not-load | not-permitted | not-built
 *   (default: loading). An unknown value reads as could-not-load, never as empty.
 * @prop {boolean} compact - For a section or card inside a page: aligned to the start, small mark, less space
 * @prop {boolean} noRetry - (attr `no-retry`) Hide the built-in "Try again" button of could-not-load
 *
 * @fires retry - The person asked to try again (could-not-load only). Bubbles; no detail. The host reloads and sets state="loading".
 *
 * @slot heading - What happened, as a real heading of the right level (`<h2 slot="heading">`) or a `<p>`
 * @slot - One or two plain sentences: why, and what to do next
 * @slot action - Links or buttons for the next step; plain `<a>` and `<button>` are styled for you
 *
 * @cssprop --elohim-state-bg - Panel background (default: transparent)
 * @cssprop --elohim-state-fg - Heading and text color (default: inherit)
 * @cssprop --elohim-state-body-fg - Body sentence color (default: inherit)
 * @cssprop --elohim-state-border - Panel border (default: 0 solid transparent)
 * @cssprop --elohim-state-radius - Panel corner radius (default: 8px)
 * @cssprop --elohim-state-shadow - Panel shadow (default: none)
 * @cssprop --elohim-state-padding - Panel padding (default: 3rem 1.5rem)
 * @cssprop --elohim-state-compact-padding - Padding when compact (default: 1rem)
 * @cssprop --elohim-state-heading-font - Heading font family (default: inherit)
 * @cssprop --elohim-state-node - Color of the stars in the mark (default: currentColor)
 * @cssprop --elohim-state-line - Color of the lines in the mark (default: currentColor)
 * @cssprop --elohim-state-action-bg - Action background (default: ButtonFace)
 * @cssprop --elohim-state-action-fg - Action text color (default: ButtonText)
 * @cssprop --elohim-state-action-border - Action border (default: 1px solid currentColor)
 * @cssprop --elohim-state-action-radius - Action corner radius (default: 4px)
 * @cssprop --elohim-focus-ring - Focus outline color shared by the structure elements (default: Highlight)
 *
 * @csspart panel - The outer box; receives focus when the retry button disappears
 * @csspart mark - The decorative constellation mark
 * @csspart message - The live region holding heading and body
 * @csspart heading - The heading wrapper
 * @csspart body - The body wrapper
 * @csspart actions - The row of next steps
 * @csspart retry - The built-in "Try again" button
 *
 * @capabilityMaxLens simple
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en
 * @capabilityMaxStimulus still
 * @capabilityTextuality textual, symbolic
 * @capabilityRequiredStandings pilot | steward | elohim-support
 * @capabilityContentCertainty not-observed
 * @capabilityStates empty:designed, loading:designed, error:designed, stale:n/a, contested:n/a, offline:designed, unauthorized:designed
 */
export class ElohimStatePanel extends LitElement {
  @property({ reflect: true }) state: StatePanelState = 'loading';
  @property({ type: Boolean, reflect: true }) compact = false;
  @property({ type: Boolean, reflect: true, attribute: 'no-retry' }) noRetry = false;

  private moveFocusAfterUpdate = false;

  constructor() {
    super();
    updateWhenLocaleChanges(this);
  }

  static override readonly styles = css`
    :host {
      display: block;
      color: var(--elohim-state-fg, inherit);
    }

    :host([hidden]) {
      display: none;
    }

    [part='panel'] {
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 1rem;
      padding: var(--elohim-state-padding, 3rem 1.5rem);
      border: var(--elohim-state-border, 0 solid transparent);
      border-radius: var(--elohim-state-radius, 8px);
      background: var(--elohim-state-bg, transparent);
      box-shadow: var(--elohim-state-shadow, none);
      text-align: center;
    }

    [part='panel']:focus-visible,
    [part='retry']:focus-visible,
    ::slotted([slot='action']:focus-visible) {
      outline: 2px solid var(--elohim-focus-ring, Highlight);
      outline-offset: 2px;
    }

    [part='mark'] {
      flex: none;
      inline-size: 4rem;
      block-size: 4rem;
      overflow: visible;
    }

    .line {
      fill: none;
      stroke: var(--elohim-state-line, currentColor);
      stroke-width: 1.5;
      stroke-linecap: round;
    }

    .dotted {
      stroke-dasharray: 0.1 4;
      stroke-width: 2;
    }

    .node {
      fill: var(--elohim-state-node, currentColor);
    }

    .hollow {
      fill: none;
      stroke: var(--elohim-state-node, currentColor);
      stroke-width: 1.5;
    }

    [part='message'] {
      display: flex;
      flex-direction: column;
      gap: 0.5rem;
      max-inline-size: 48ch;
    }

    [part='heading'] p,
    ::slotted([slot='heading']) {
      margin: 0;
      color: inherit;
      font-family: var(--elohim-state-heading-font, inherit);
      font-size: 1.375rem;
      font-weight: 600;
      line-height: 1.3;
      text-wrap: balance;
    }

    [part='body'] {
      color: var(--elohim-state-body-fg, inherit);
      line-height: 1.6;
    }

    [part='body'] p,
    ::slotted(p:not([slot])) {
      margin: 0;
    }

    [part='actions'] {
      display: flex;
      flex-wrap: wrap;
      justify-content: center;
      gap: 0.5rem;
    }

    /* Outer page rules beat ::slotted() ones, and both apps reset every element's
       padding and colour links. What the element promises is marked important;
       the custom properties remain the way to change it. */
    [part='retry'],
    ::slotted(a[slot='action']),
    ::slotted(button[slot='action']) {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      box-sizing: border-box;
      min-block-size: 44px;
      padding: 0.5rem 1.25rem !important;
      border: var(--elohim-state-action-border, 1px solid currentColor);
      border-radius: var(--elohim-state-action-radius, 4px);
      background: var(--elohim-state-action-bg, ButtonFace);
      color: var(--elohim-state-action-fg, ButtonText) !important;
      font: inherit;
      font-weight: 500;
      text-decoration: none !important;
      cursor: pointer;
    }

    [part='retry']:hover,
    ::slotted(a[slot='action']:hover),
    ::slotted(button[slot='action']:hover) {
      filter: brightness(1.08);
    }

    :host([compact]) [part='panel'] {
      flex-flow: row wrap;
      align-items: flex-start;
      padding: var(--elohim-state-compact-padding, 1rem);
      text-align: start;
    }

    :host([compact]) [part='mark'] {
      inline-size: 1.75rem;
      block-size: 1.75rem;
    }

    :host([compact]) [part='message'] {
      flex: 1 1 12rem;
      gap: 0.25rem;
    }

    :host([compact]) [part='heading'] p,
    :host([compact]) ::slotted([slot='heading']) {
      font-size: 1rem;
      line-height: 1.6;
    }

    /* Drawing, not loading: the line is traced from star to star. A short wait
       shows nothing at all, so a fast page does not flash. */
    @media (prefers-reduced-motion: no-preference) and (update: fast) {
      :host([state='loading']) [part='panel'] {
        animation: elohim-state-appear 250ms ease-out 200ms backwards;
      }

      .trace {
        stroke-dasharray: 1;
        animation: elohim-state-trace 2400ms ease-in-out infinite;
      }

      @keyframes elohim-state-appear {
        from {
          opacity: 0;
        }
      }

      @keyframes elohim-state-trace {
        0% {
          stroke-dashoffset: 1;
        }

        70%,
        100% {
          stroke-dashoffset: 0;
        }
      }
    }

    @media (forced-colors: active) {
      [part='panel'] {
        border: 1px solid CanvasText;
      }
    }
  `;

  /** The host's own words for a slot; whitespace between tags does not count. */
  private hasContent(slot: string): boolean {
    return Array.from(this.childNodes).some(node =>
      node instanceof Element
        ? (node.getAttribute('slot') ?? '') === slot
        : slot === '' && node.nodeType === Node.TEXT_NODE && Boolean(node.textContent?.trim())
    );
  }

  private get known(): StatePanelState {
    return this.state in MARKS ? this.state : COULD_NOT_LOAD;
  }

  private readonly handleSlotChange = (): void => {
    this.requestUpdate();
  };

  private readonly handleRetry = (): void => {
    this.dispatchEvent(new CustomEvent('retry', { bubbles: true, composed: true }));
  };

  protected override willUpdate(changed: PropertyValues<this>): void {
    if (changed.has('state')) {
      this.moveFocusAfterUpdate =
        this.shadowRoot?.activeElement?.getAttribute('part') === 'retry' &&
        this.known !== COULD_NOT_LOAD;
    }
  }

  protected override updated(): void {
    // The button the person just pressed is gone; without this, keyboard and
    // screen reader users are thrown back to the top of the document.
    if (this.moveFocusAfterUpdate) {
      this.moveFocusAfterUpdate = false;
      this.renderRoot.querySelector<HTMLElement>('[part="panel"]')?.focus();
    }
  }

  override render() {
    const state = this.known;
    const words = wordsFor(state);
    const showRetry = state === COULD_NOT_LOAD && !this.noRetry;
    const showBody = this.hasContent('') || words.body !== '';
    return html`
      <div part="panel" tabindex="-1">
        <svg part="mark" viewBox="0 0 64 64" aria-hidden="true" focusable="false">
          ${MARKS[state]}
        </svg>
        <div part="message" role=${LIVE_ROLE[state] ?? nothing}>
          <div part="heading">
            <slot name="heading" @slotchange=${this.handleSlotChange}></slot>
            ${this.hasContent('heading')
              ? nothing
              : html`
                  <p>${words.heading}</p>
                `}
          </div>
          <div part="body" ?hidden=${!showBody}>
            <slot @slotchange=${this.handleSlotChange}></slot>
            ${this.hasContent('') || !words.body
              ? nothing
              : html`
                  <p>${words.body}</p>
                `}
          </div>
        </div>
        <div part="actions" ?hidden=${!showRetry && !this.hasContent('action')}>
          ${showRetry
            ? html`
                <button part="retry" type="button" @click=${this.handleRetry}>
                  ${msg('Try again')}
                </button>
              `
            : nothing}
          <slot name="action" @slotchange=${this.handleSlotChange}></slot>
        </div>
      </div>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-state-panel': ElohimStatePanel;
  }
}
