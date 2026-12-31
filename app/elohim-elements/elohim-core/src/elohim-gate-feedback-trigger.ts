import { css, html, LitElement, nothing, type PropertyValues } from 'lit';
import { property, state } from 'lit/decorators.js';

import { CapabilityAwareElement } from './capability/index.js';

// ── Types ──────────────────────────────────────────────────────────────────────

export type GateFeedbackType = 'flag' | 'challenge' | 'feedback' | 'report';

export interface GateFeedbackMenuItem {
  type: GateFeedbackType;
  label: string;
  /** What becomes of the words, said in the dialog before they are written. */
  note?: string;
}

export interface GateFeedbackPostedEvent {
  feedbackType: GateFeedbackType;
  contentId: string;
}

const DEFAULT_MENU_ITEMS: GateFeedbackMenuItem[] = [
  { type: 'flag', label: 'Flag' },
  { type: 'challenge', label: 'Challenge' },
  { type: 'feedback', label: 'Feedback' },
  { type: 'report', label: 'Report Issue' },
];

const MODAL_TITLES: Record<GateFeedbackType, string> = {
  flag: 'Flag Content',
  challenge: 'Challenge Content',
  feedback: 'Share Feedback',
  report: 'Report Issue',
};

const NOT_SENT = 'That was not sent. Your words are still here, so you can try again.';

const MODAL_PLACEHOLDERS: Record<GateFeedbackType, string> = {
  flag: 'Describe the issue...',
  challenge: 'State your case...',
  feedback: 'Share your thoughts...',
  report: 'What happened?',
};

/**
 * <elohim-gate-feedback-trigger> — governance gate feedback trigger primitive.
 *
 * Renders a button that opens a menu of feedback action types (Flag,
 * Challenge, Feedback, Report): a vertical ellipsis, or a button with words on
 * it when `label` is set. Selecting an item opens a dialog with a text area.
 * The dialog is a native modal: it sits above everything on the page, keeps the
 * keyboard inside it, and gives it back to the button when it closes.
 *
 * Service dependencies are accepted as callbacks — no Angular DI. The element
 * dispatches events; callers handle the API submissions.
 *
 * When `onFeedbackSubmit` returns a promise, the words are the person's until it
 * settles: the dialog closes once it resolves, and on a rejection it stays with
 * the text in it and says that nothing was sent.
 *
 * Migrated from GateFeedbackTriggerComponent + GateFeedbackModalComponent
 * (app/elohim-app/elohim/components/gate-feedback/).
 *
 * @element elohim-gate-feedback-trigger
 *
 * @prop {string} contentId - Content ID to attach the feedback to
 * @prop {string} label - Words on the button (default: none, an ellipsis named 'Governance feedback')
 * @prop {GateFeedbackMenuItem[]} menuItems - Menu items to show
 * @prop {Function | null} onFeedbackSubmit - Called with the type, content ID and text; may return a promise
 *
 * @fires feedback-menu-open - when the menu opens
 * @fires feedback-type-selected - { detail: { type: GateFeedbackType } }
 * @fires feedback-submit - { detail: { type, contentId, text } }
 * @fires feedback-closed - when modal is closed
 *
 * @cssprop --elohim-gate-trigger-bg - Trigger button background
 * @cssprop --elohim-gate-trigger-fg - Trigger button icon/text color (preferred; falls back to --elohim-gate-trigger-btn-color)
 * @cssprop --elohim-gate-trigger-border - Trigger button border (FULL shorthand)
 * @cssprop --elohim-gate-trigger-radius - Trigger button corner radius
 * @cssprop --elohim-gate-trigger-hover-fg - Trigger button hover color (preferred; falls back to --elohim-gate-trigger-btn-hover-color)
 * @cssprop --elohim-gate-trigger-btn-color - Trigger button icon color (legacy alias)
 * @cssprop --elohim-gate-trigger-btn-hover-color - Trigger button hover color (legacy alias)
 * @cssprop --elohim-gate-menu-bg - Dropdown menu background
 * @cssprop --elohim-gate-menu-border - Dropdown menu border
 * @cssprop --elohim-gate-menu-radius - Dropdown menu border radius
 * @cssprop --elohim-gate-menu-shadow - Dropdown menu box shadow
 * @cssprop --elohim-gate-menu-fg - Menu item text color
 * @cssprop --elohim-gate-menu-item-hover-bg - Menu item hover background
 * @cssprop --elohim-gate-modal-bg - Modal panel background
 * @cssprop --elohim-gate-modal-fg - Modal panel text color
 * @cssprop --elohim-gate-modal-border - Modal panel border (FULL shorthand)
 * @cssprop --elohim-gate-close-fg - Modal close button color
 * @cssprop --elohim-gate-textarea-bg - Modal textarea background
 * @cssprop --elohim-gate-textarea-fg - Modal textarea text color
 * @cssprop --elohim-gate-textarea-border - Modal textarea border (FULL shorthand)
 * @cssprop --elohim-gate-scrim - Modal overlay scrim color
 * @cssprop --elohim-gate-modal-radius - Modal panel border radius
 * @cssprop --elohim-gate-modal-shadow - Modal panel box shadow
 * @cssprop --elohim-gate-submit-bg - Submit button background
 * @cssprop --elohim-gate-submit-fg - Submit button foreground
 * @cssprop --elohim-gate-submit-radius - Submit button radius
 * @cssprop --elohim-focus-ring - Focus outline color shared by the structure elements (default: Highlight)
 *
 * @csspart trigger-btn - The trigger button
 * @csspart menu - The dropdown menu container
 * @csspart menu-item - Each menu item button
 * @csspart modal-overlay - The dialog itself: it covers the page and draws the scrim
 * @csspart modal-panel - The box that holds the dialog's content
 * @csspart modal-title - The modal heading
 * @csspart modal-textarea - The feedback textarea
 * @csspart submit-btn - The modal submit button
 * @csspart close-btn - The modal close button
 *
 * @capabilityMaxLens standard
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en, es, he
 * @capabilityMaxStimulus still
 * @capabilityTextuality textual
 * @capabilityRequiredStandings pilot | steward
 * @capabilityContentCertainty not-observed
 * @capabilityStates empty:n/a, loading:n/a, error:n/a, stale:n/a, contested:n/a, offline:n/a
 */
export class ElohimGateFeedbackTrigger extends CapabilityAwareElement(LitElement) {
  static override readonly styles = css`
    :host {
      display: inline-block;
      position: relative;
    }

    :host([hidden]) {
      display: none;
    }

    .trigger-btn {
      background: var(--elohim-gate-trigger-bg, none);
      border: var(--elohim-gate-trigger-border, none);
      border-radius: var(--elohim-gate-trigger-radius, 0.25rem);
      font-size: 1.25rem;
      cursor: pointer;
      padding-block: 0.25rem;
      padding-inline: 0.5rem;
      line-height: 1;
      color: var(--elohim-gate-trigger-fg, var(--elohim-gate-trigger-btn-color, GrayText));
      min-block-size: 44px;
      min-inline-size: 44px;
      display: inline-flex;
      align-items: center;
      justify-content: center;
    }

    .trigger-btn.labelled {
      border: var(
        --elohim-gate-trigger-border,
        1px solid color-mix(in oklch, currentcolor 45%, transparent)
      );
      border-radius: var(--elohim-gate-trigger-radius, 0.5rem);
      padding-inline: 1rem;
      color: var(--elohim-gate-trigger-hover-fg, CanvasText);
      font: inherit;
      font-size: 0.875rem;
      font-weight: 500;
    }

    .trigger-btn:hover {
      color: var(
        --elohim-gate-trigger-hover-fg,
        var(--elohim-gate-trigger-btn-hover-color, CanvasText)
      );
    }

    .trigger-btn:focus-visible,
    .close-btn:focus-visible,
    .submit-btn:focus-visible {
      outline: 2px solid var(--elohim-focus-ring, Highlight);
      outline-offset: 2px;
    }

    .menu {
      position: absolute;
      inset-block-start: 100%;
      inset-inline-end: 0;
      background: var(--elohim-gate-menu-bg, Canvas);
      border: var(
        --elohim-gate-menu-border,
        1px solid color-mix(in oklch, currentColor 20%, transparent)
      );
      border-radius: var(--elohim-gate-menu-radius, 0.5rem);
      box-shadow: var(--elohim-gate-menu-shadow, 0 2px 8px rgb(0 0 0 / 15%));
      z-index: 100;
      min-inline-size: 140px;
    }

    .menu-item {
      display: block;
      inline-size: 100%;
      background: none;
      border: none;
      padding-block: 0.5rem;
      padding-inline: 1rem;
      text-align: start;
      cursor: pointer;
      font: inherit;
      font-size: 0.875rem;
      color: var(--elohim-gate-menu-fg, CanvasText);
      min-block-size: 44px;
    }

    .menu-item:hover,
    .menu-item:focus {
      background: var(
        --elohim-gate-menu-item-hover-bg,
        color-mix(in oklch, Canvas 90%, CanvasText)
      );
    }

    .menu-item:focus-visible {
      outline: 2px solid var(--elohim-focus-ring, Highlight);
      outline-offset: -2px;
    }

    .modal-overlay {
      position: fixed;
      inset: 0;
      box-sizing: border-box;
      inline-size: 100%;
      block-size: 100%;
      max-inline-size: none;
      max-block-size: none;
      margin: 0;
      padding: 1rem;
      border: 0;
      background: var(--elohim-gate-scrim, rgb(0 0 0 / 50%));
      display: flex;
      align-items: center;
      justify-content: center;
    }

    /* The scrim is the dialog's own ground, so a click on it is a click on the dialog. */
    .modal-overlay::backdrop {
      background: none;
    }

    .modal-panel {
      box-sizing: border-box;
      background: var(--elohim-gate-modal-bg, Canvas);
      border-radius: var(--elohim-gate-modal-radius, 0.75rem);
      padding: 1.5rem;
      inline-size: min(600px, 100%);
      max-block-size: 100%;
      overflow-y: auto;
      box-shadow: var(--elohim-gate-modal-shadow, 0 8px 32px rgb(0 0 0 / 20%));
      border: var(--elohim-gate-modal-border, none);
      color: var(--elohim-gate-modal-fg, CanvasText);
    }

    .modal-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      margin-block-end: 1rem;
    }

    .modal-title {
      margin: 0;
      font-size: 1.25rem;
    }

    .close-btn {
      background: none;
      border: none;
      font-size: 1.5rem;
      cursor: pointer;
      color: var(--elohim-gate-close-fg, GrayText);
      line-height: 1;
      padding-block: 0.25rem;
      padding-inline: 0.25rem;
      min-block-size: 44px;
      min-inline-size: 44px;
      display: inline-flex;
      align-items: center;
      justify-content: center;
    }

    .close-btn:hover {
      color: var(--elohim-gate-modal-fg, CanvasText);
    }

    .modal-textarea {
      inline-size: 100%;
      padding-block: 0.5rem;
      padding-inline: 0.75rem;
      border: var(
        --elohim-gate-textarea-border,
        1px solid color-mix(in oklch, currentcolor 55%, transparent)
      );
      border-radius: 0.25rem;
      font: inherit;
      font-size: 1rem;
      resize: vertical;
      background: var(--elohim-gate-textarea-bg, Canvas);
      color: var(--elohim-gate-textarea-fg, CanvasText);
      box-sizing: border-box;
      min-block-size: 120px;
      margin-block-end: 1rem;
    }

    .modal-note {
      margin: 0;
      margin-block-end: 1rem;
    }

    .submit-btn {
      padding-block: 0.5rem;
      padding-inline: 1rem;
      border: none;
      border-radius: var(--elohim-gate-submit-radius, 0.25rem);
      background: var(--elohim-gate-submit-bg, ButtonFace);
      color: var(--elohim-gate-submit-fg, ButtonText);
      cursor: pointer;
      font: inherit;
      min-block-size: 44px;
    }

    .submit-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .modal-textarea:focus-visible {
      outline: 2px solid var(--elohim-focus-ring, Highlight);
      outline-offset: 1px;
    }

    @media (forced-colors: active) {
      .trigger-btn {
        color: ButtonText;
      }

      .menu {
        border-color: ButtonText;
        background: Canvas;
      }

      .menu-item {
        color: CanvasText;
      }

      .menu-item:hover {
        background: Highlight;
        color: HighlightText;
      }

      .modal-panel {
        border: 1px solid CanvasText;
        background: Canvas;
        color: CanvasText;
      }

      .modal-textarea {
        border-color: ButtonText;
        background: Canvas;
        color: CanvasText;
      }

      .submit-btn {
        background: ButtonFace;
        color: ButtonText;
        border: 1px solid ButtonText;
      }
    }
  `;

  @property({ attribute: 'content-id' }) contentId = '';

  /** Words on the button. Without them it is an ellipsis with a hidden name. */
  @property() label = '';

  @property({ attribute: false })
  menuItems: GateFeedbackMenuItem[] = DEFAULT_MENU_ITEMS;

  @property({ attribute: false })
  onFeedbackSubmit:
    | ((type: GateFeedbackType, contentId: string, text: string) => void | Promise<unknown>)
    | null = null;

  @state() private menuOpen = false;
  @state() private modalOpen = false;
  @state() private activeFeedbackType: GateFeedbackType = 'feedback';
  @state() private feedbackText = '';
  @state() private isSubmitting = false;
  @state() private notSent = false;

  override connectedCallback(): void {
    super.connectedCallback();
    document.addEventListener('pointerdown', this.handleOutsidePointer, true);
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    document.removeEventListener('pointerdown', this.handleOutsidePointer, true);
  }

  protected override willUpdate(changed: PropertyValues): void {
    super.willUpdate(changed);
    // Words about one thing are never sent about the next.
    if (changed.get('contentId')) {
      this.modalOpen = false;
      this.isSubmitting = false;
      this.clearDraft();
    }
  }

  protected override updated(changed: PropertyValues): void {
    super.updated(changed);
    const state = changed as PropertyValues & Map<string, unknown>;
    if (state.has('modalOpen') && this.modalOpen) {
      const dialog = this.renderRoot.querySelector('dialog');
      // Where there is no top layer (a test DOM), the dialog is at least shown.
      if (typeof dialog?.showModal === 'function') dialog.showModal();
      else dialog?.setAttribute('open', '');
      this.renderRoot.querySelector('textarea')?.focus();
    }
    if (state.has('menuOpen') && this.menuOpen) this.items()[0]?.focus();
  }

  override render() {
    return html`
      <button
        class="trigger-btn ${this.label ? 'labelled' : ''}"
        part="trigger-btn"
        type="button"
        aria-label=${this.label ? nothing : 'Governance feedback'}
        aria-expanded=${this.menuOpen ? 'true' : 'false'}
        aria-haspopup="menu"
        data-testid="feedback-trigger-btn"
        @click=${this.toggleMenu}
      >
        ${this.label ||
        html`
          <elohim-icon name="more_vert"></elohim-icon>
        `}
      </button>

      ${this.menuOpen
        ? html`
            <div
              class="menu"
              part="menu"
              role="menu"
              aria-label=${this.label || 'Governance feedback'}
              data-testid="feedback-trigger-menu"
              @keydown=${this.handleMenuKeydown}
              @focusout=${this.handleMenuFocusOut}
            >
              ${this.menuItems.map(
                item => html`
                  <button
                    class="menu-item"
                    part="menu-item"
                    type="button"
                    role="menuitem"
                    tabindex="-1"
                    data-testid="feedback-menu-item-${item.type}"
                    @click=${() => this.openModal(item.type)}
                  >
                    ${item.label}
                  </button>
                `
              )}
            </div>
          `
        : nothing}
      ${this.modalOpen ? this.renderModal() : nothing}
    `;
  }

  private renderModal() {
    const title = MODAL_TITLES[this.activeFeedbackType];
    const placeholder = MODAL_PLACEHOLDERS[this.activeFeedbackType];
    const note = this.menuItems.find(({ type }) => type === this.activeFeedbackType)?.note;

    return html`
      <dialog
        class="modal-overlay"
        part="modal-overlay"
        data-testid="feedback-modal-backdrop"
        aria-labelledby="gate-modal-title"
        @click=${this.handleOverlayClick}
        @keydown=${this.handleModalKeydown}
        @cancel=${(e: Event) => {
          e.preventDefault();
          this.closeModal();
        }}
      >
        <div class="modal-panel" part="modal-panel" data-testid="feedback-modal-panel">
          <div class="modal-header">
            <h3
              id="gate-modal-title"
              class="modal-title"
              part="modal-title"
              data-testid="feedback-modal-title"
            >
              ${title}
            </h3>
            <button
              class="close-btn"
              part="close-btn"
              type="button"
              aria-label="Close"
              data-testid="feedback-modal-close"
              @click=${this.closeModal}
            >
              <elohim-icon name="close"></elohim-icon>
            </button>
          </div>
          ${note
            ? html`
                <p id="gate-modal-note" class="modal-note" data-testid="feedback-modal-note">
                  ${note}
                </p>
              `
            : nothing}
          <textarea
            class="modal-textarea"
            part="modal-textarea"
            aria-labelledby="gate-modal-title"
            aria-describedby=${note ? 'gate-modal-note' : nothing}
            ?readonly=${this.isSubmitting}
            placeholder=${placeholder}
            data-testid="feedback-modal-textarea"
            .value=${this.feedbackText}
            @input=${(e: Event) => {
              this.feedbackText = (e.target as HTMLTextAreaElement).value;
            }}
          ></textarea>
          ${this.notSent
            ? html`
                <p class="modal-note" role="alert" data-testid="feedback-modal-not-sent">
                  ${NOT_SENT}
                </p>
              `
            : nothing}
          <button
            class="submit-btn"
            part="submit-btn"
            type="button"
            ?disabled=${!this.feedbackText.trim() || this.isSubmitting}
            data-testid="feedback-modal-submit"
            @click=${this.submitFeedback}
          >
            ${this.isSubmitting ? 'Submitting...' : 'Submit'}
          </button>
        </div>
      </dialog>
    `;
  }

  private items(): HTMLElement[] {
    return Array.from(this.renderRoot.querySelectorAll<HTMLElement>('.menu-item'));
  }

  /** The keyboard goes back to the button that opened the menu or the dialog. */
  private async returnFocus(): Promise<void> {
    await this.updateComplete;
    this.renderRoot.querySelector<HTMLElement>('.trigger-btn')?.focus();
  }

  private toggleMenu(): void {
    this.menuOpen = !this.menuOpen;
    if (this.menuOpen) {
      this.dispatchEvent(new CustomEvent('feedback-menu-open', { bubbles: true, composed: true }));
    }
  }

  private openModal(type: GateFeedbackType): void {
    this.activeFeedbackType = type;
    this.menuOpen = false;
    this.modalOpen = true;

    this.dispatchEvent(
      new CustomEvent('feedback-type-selected', {
        detail: { type },
        bubbles: true,
        composed: true,
      })
    );
  }

  private clearDraft(): void {
    this.feedbackText = '';
    this.notSent = false;
  }

  private closeModal(): void {
    this.modalOpen = false;
    // Closed while it is on its way, the words wait until the answer is known.
    if (!this.isSubmitting) this.clearDraft();
    void this.returnFocus();
    this.dispatchEvent(new CustomEvent('feedback-closed', { bubbles: true, composed: true }));
  }

  private handleOverlayClick(e: MouseEvent): void {
    if (e.target === e.currentTarget) {
      this.closeModal();
    }
  }

  /** Escape closes this dialog and nothing behind it. */
  private handleModalKeydown(e: KeyboardEvent): void {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    this.closeModal();
  }

  private handleMenuKeydown(e: KeyboardEvent): void {
    const items = this.items();
    const at = items.indexOf(e.target as HTMLElement);
    const to: Record<string, number> = {
      ArrowDown: (at + 1) % items.length,
      ArrowUp: (at - 1 + items.length) % items.length,
      Home: 0,
      End: items.length - 1,
    };
    if (e.key === 'Escape') {
      this.menuOpen = false;
      void this.returnFocus();
    } else if (to[e.key] !== undefined) {
      items[to[e.key] ?? 0]?.focus();
    } else {
      return;
    }
    e.preventDefault();
    e.stopPropagation();
  }

  private handleMenuFocusOut(e: FocusEvent): void {
    const next = e.relatedTarget as Node | null;
    // Leaving for nothing at all is a click on the page, or the window losing focus.
    if (next && !this.renderRoot.contains(next)) this.menuOpen = false;
  }

  private readonly handleOutsidePointer = (e: Event): void => {
    if (this.menuOpen && !e.composedPath().includes(this)) this.menuOpen = false;
  };

  private async submitFeedback(): Promise<void> {
    const text = this.feedbackText.trim();
    if (!text || this.isSubmitting) return;
    const { activeFeedbackType: type, contentId } = this;

    this.isSubmitting = true;
    this.notSent = false;
    // A caller that promises nothing is done at once.
    let answer: void | Promise<unknown>;
    try {
      answer = this.onFeedbackSubmit?.(type, contentId, text);
    } catch (error) {
      answer = Promise.reject(error);
    }
    this.dispatchEvent(
      new CustomEvent('feedback-submit', {
        detail: { type, contentId, text },
        bubbles: true,
        composed: true,
      })
    );

    if (answer) {
      const sent = await answer.then(
        () => true,
        () => false
      );
      if (this.contentId !== contentId) return;
      if (!sent) {
        this.isSubmitting = false;
        this.notSent = true;
        this.modalOpen = true;
        // The button that had the keyboard was switched off while the words were on their way.
        await this.updateComplete;
        this.renderRoot.querySelector('textarea')?.focus();
        return;
      }
    }

    this.isSubmitting = false;
    if (this.modalOpen) this.closeModal();
    else this.clearDraft();
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-gate-feedback-trigger': ElohimGateFeedbackTrigger;
  }
}
