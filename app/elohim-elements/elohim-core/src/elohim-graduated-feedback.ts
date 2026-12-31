import { css, html, LitElement, nothing } from 'lit';
import { property, state } from 'lit/decorators.js';

import { CapabilityAwareElement } from './capability/index.js';

// ── Types ──────────────────────────────────────────────────────────────────────

export type FeedbackContext = 'accuracy' | 'usefulness' | 'proposal' | 'clarity' | 'relevance';

export interface ScalePosition {
  index: number; // 0-1 normalized
  label: string;
  requiresReasoning?: boolean;
}

export interface ScaleDefinition {
  label: string;
  positions: ScalePosition[];
}

export interface GraduatedFeedbackInput {
  context: FeedbackContext;
  position: string;
  positionIndex: number;
  intensity: number;
  reasoning?: string;
}

export type FeedbackDistribution = Record<string, number>;

export type FeedbackContextScales = Record<FeedbackContext, ScaleDefinition>;

const DEFAULT_SCALES: FeedbackContextScales = {
  accuracy: {
    label: 'How accurate is this content?',
    positions: [
      { index: 0, label: 'False' },
      { index: 0.25, label: 'Inaccurate' },
      { index: 0.5, label: 'Uncertain' },
      { index: 0.75, label: 'Mostly Accurate' },
      { index: 1, label: 'Accurate' },
    ],
  },
  usefulness: {
    label: 'How useful did you find this content?',
    positions: [
      { index: 0, label: 'Not Useful' },
      { index: 0.25, label: 'Slightly Useful' },
      { index: 0.5, label: 'Useful' },
      { index: 0.75, label: 'Very Useful' },
      { index: 1, label: 'Transformative' },
    ],
  },
  proposal: {
    label: 'What is your position on this proposal?',
    positions: [
      { index: 0, label: 'Block', requiresReasoning: true },
      { index: 0.25, label: 'Disagree' },
      { index: 0.5, label: 'Abstain' },
      { index: 0.75, label: 'Agree' },
      { index: 1, label: 'Strongly Agree' },
    ],
  },
  clarity: {
    label: 'How clear was this content?',
    positions: [
      { index: 0, label: 'Confusing' },
      { index: 0.25, label: 'Unclear' },
      { index: 0.5, label: 'Adequate' },
      { index: 0.75, label: 'Clear' },
      { index: 1, label: 'Crystal Clear' },
    ],
  },
  relevance: {
    label: 'How relevant is this to your learning goals?',
    positions: [
      { index: 0, label: 'Irrelevant' },
      { index: 0.25, label: 'Tangential' },
      { index: 0.5, label: 'Related' },
      { index: 0.75, label: 'Highly Relevant' },
      { index: 1, label: 'Essential' },
    ],
  },
};

/**
 * One paint for each step of a scale, and the words that read on it. With nothing bound the
 * steps deepen in the page's own ink, so the order shows and no colour takes a side; a brand
 * gives them their hues through `--elohim-feedback-scale-*`.
 */
function stepPaint(index: number): { fill: string; words: string } {
  const step = Math.round(index * 100);
  const ink = Math.round(40 + index * 60);
  return {
    fill: `var(--elohim-feedback-scale-${step}, color-mix(in oklch, CanvasText ${ink}%, Canvas))`,
    words: `var(--elohim-feedback-scale-${step}-fg, ${index === 0 ? 'CanvasText' : 'Canvas'})`,
  };
}

/**
 * <elohim-graduated-feedback> — context-aware scaled feedback primitive.
 *
 * Inspired by Loomio's Gradients of Agreement and Forby's ARCH voting.
 * Positions are context-specific; intensity captures how strongly the
 * respondent feels (ARCH pattern); optional reasoning for deliberative
 * engagement.
 *
 * Service dependencies accepted as callbacks — no Angular DI.
 *
 * An answer counts as given at once, unless the host says it is still saving
 * it. A host that saves calls `preventDefault()` on `feedback-submit` and then
 * `settle(true)` or `settle(false)`; or its `onSubmit` returns a promise. Until
 * then the button reads "Submitting..." and what the person wrote stays.
 *
 * Migrated from GraduatedFeedbackComponent (app/elohim-app/qahal).
 *
 * @element elohim-graduated-feedback
 *
 * @prop {string} entityType - Entity type (e.g. 'content', 'proposal')
 * @prop {string} entityId - Entity ID
 * @prop {FeedbackContext} context - Feedback context determining the scale
 * @prop {boolean} requiresReasoning - Whether reasoning is always required
 * @prop {boolean} showAggregates - Show aggregate distribution
 * @prop {boolean} compact - Compact mode
 * @prop {FeedbackDistribution | null} distribution - Aggregate distribution from parent
 * @prop {number} totalResponses - Total response count for distribution bar
 * @prop {boolean} hasSubmitted - Whether the current user has already submitted
 * @prop {Function | null} onSubmit - Called when user submits feedback; may return a promise that rejects when it was not saved
 *
 * @fires feedback-submit - { detail: GraduatedFeedbackInput }, cancelable: call preventDefault() to answer later with settle()
 * @fires feedback-reset - when form is reset
 *
 * @cssprop --elohim-feedback-padding - Container padding
 * @cssprop --elohim-feedback-label-color - Label text color
 * @cssprop --elohim-feedback-border - Section border
 * @cssprop --elohim-feedback-submit-bg - Submit button background
 * @cssprop --elohim-feedback-submit-fg - Submit button foreground
 * @cssprop --elohim-feedback-submit-radius - Submit button border radius
 * @cssprop --elohim-feedback-distribution-height - Distribution bar height
 * @cssprop --elohim-feedback-position-bg - Resting position button background
 * @cssprop --elohim-feedback-position-fg - Resting position button text color
 * @cssprop --elohim-feedback-position-border - Position button border (FULL shorthand, e.g. `1px solid …` — not a color)
 * @cssprop --elohim-feedback-position-radius - Position button corner radius
 * @cssprop --elohim-feedback-position-active-bg - Selected position button background (uniform override; falls back to the per-slot scale color)
 * @cssprop --elohim-feedback-position-active-fg - Selected position button text color (uniform override; falls back to the per-slot fg)
 * @cssprop --elohim-feedback-scale-0 - Scale color for the 0 position (also -25/-50/-75/-100); drives resting border accent, selected bg, and distribution segments. Unbound, the steps are shades of the text color
 * @cssprop --elohim-feedback-scale-0-fg - Readable text color paired with --elohim-feedback-scale-0 when selected (also -25/-50/-75/-100); bind these in pairs
 * @cssprop --elohim-feedback-accent - Intensity slider accent color
 * @cssprop --elohim-feedback-input-bg - Reasoning field background
 * @cssprop --elohim-feedback-input-fg - Reasoning field text color
 * @cssprop --elohim-feedback-link-fg - "Add reasoning" text color
 *
 * @csspart container - The feedback container
 * @csspart label - The scale label heading
 * @csspart positions - The positions radiogroup
 * @csspart position-btn - Each position button
 * @csspart intensity-section - The intensity slider section
 * @csspart reasoning-section - The reasoning textarea section
 * @csspart submit-section - The submit/reset button section
 * @csspart submit-btn - The submit button
 * @csspart reset-btn - The reset button
 * @csspart aggregate-section - The community aggregate section
 * @csspart distribution-bar - The distribution progress bar
 *
 * @capabilityMaxLens detail
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en, es, he
 * @capabilityMaxStimulus still
 * @capabilityTextuality textual
 * @capabilityRequiredStandings pilot | steward
 * @capabilityContentCertainty not-observed
 * @capabilityStates empty:n/a, loading:n/a, error:n/a, stale:n/a, contested:n/a, offline:n/a
 */
export class ElohimGraduatedFeedback extends CapabilityAwareElement(LitElement) {
  static override readonly styles = css`
    :host {
      display: block;
    }

    :host([hidden]) {
      display: none;
    }

    .container {
      padding: var(--elohim-feedback-padding, 1rem);
    }

    :host([compact]) .container {
      padding: 0.5rem;
    }

    .feedback-label {
      margin: 0 0 0.75rem;
      font-size: 1rem;
      font-weight: 500;
    }

    .positions {
      display: flex;
      gap: 0.5rem;
      flex-wrap: wrap;
    }

    .position-btn {
      padding-block: 0.5rem;
      padding-inline: 0.75rem;
      border-radius: var(--elohim-feedback-position-radius, 0.375rem);
      cursor: pointer;
      font: inherit;
      font-size: 0.875rem;
      font-weight: 500;
    }

    .position-btn[aria-checked='true'] {
      font-weight: 600;
    }

    .position-btn:focus-visible {
      outline: 2px solid Highlight;
      outline-offset: 2px;
    }

    .intensity-section {
      margin-block-start: 1rem;
    }

    .intensity-label {
      display: block;
      font-size: 0.875rem;
      margin-block-end: 0.25rem;
      color: var(--elohim-feedback-label-color, CanvasText);
    }

    .intensity-slider {
      inline-size: 100%;
      accent-color: var(--elohim-feedback-accent, Highlight);
    }

    .reasoning-section {
      margin-block-start: 1rem;
    }

    .reasoning-label {
      display: block;
      font-size: 0.875rem;
      margin-block-end: 0.25rem;
      color: var(--elohim-feedback-label-color, CanvasText);
    }

    .reasoning-textarea {
      inline-size: 100%;
      padding-block: 0.5rem;
      padding-inline: 0.5rem;
      border: 1px solid
        var(--elohim-feedback-border, color-mix(in oklch, currentColor 25%, transparent));
      border-radius: 0.25rem;
      font: inherit;
      font-size: 0.875rem;
      resize: vertical;
      background: var(--elohim-feedback-input-bg, Canvas);
      color: var(--elohim-feedback-input-fg, CanvasText);
      box-sizing: border-box;
    }

    .toggle-reasoning-btn {
      margin-block-start: 0.5rem;
      padding-block: 0.25rem;
      padding-inline: 0.5rem;
      border: none;
      background: transparent;
      color: var(--elohim-feedback-link-fg, LinkText);
      cursor: pointer;
      font: inherit;
      font-size: 0.813rem;
    }

    .submit-section {
      margin-block-start: 1rem;
      display: flex;
      gap: 0.5rem;
    }

    .submit-btn {
      padding-block: 0.5rem;
      padding-inline: 1rem;
      border: none;
      border-radius: var(--elohim-feedback-submit-radius, 0.25rem);
      background: var(--elohim-feedback-submit-bg, ButtonFace);
      color: var(--elohim-feedback-submit-fg, ButtonText);
      cursor: pointer;
      font: inherit;
      font-size: 0.875rem;
    }

    .submit-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .reset-btn {
      padding-block: 0.5rem;
      padding-inline: 1rem;
      border: 1px solid
        var(--elohim-feedback-border, color-mix(in oklch, currentColor 25%, transparent));
      border-radius: 0.25rem;
      background: transparent;
      cursor: pointer;
      font: inherit;
      font-size: 0.875rem;
    }

    .aggregate-section {
      margin-block-start: 1rem;
      padding-block-start: 0.75rem;
      border-block-start: 1px solid
        var(--elohim-feedback-border, color-mix(in oklch, currentColor 15%, transparent));
    }

    .aggregate-header {
      font-size: 0.813rem;
      color: var(--elohim-feedback-label-color, CanvasText);
      margin: 0 0 0.5rem;
    }

    .distribution-bar {
      display: flex;
      block-size: var(--elohim-feedback-distribution-height, 0.5rem);
      border-radius: 0.25rem;
      overflow: hidden;
    }

    .distribution-segment {
      flex-shrink: 0;
    }

    @media (pointer: coarse) {
      .position-btn,
      .submit-btn,
      .reset-btn {
        min-block-size: 44px;
      }
    }

    @media (forced-colors: active) {
      .position-btn {
        border-color: ButtonText;
        background: ButtonFace;
        color: ButtonText;
      }

      .position-btn[aria-checked='true'] {
        background: Highlight;
        color: HighlightText;
        border-color: Highlight;
      }

      .submit-btn {
        background: ButtonFace;
        color: ButtonText;
        border: 1px solid ButtonText;
      }

      .reasoning-textarea {
        border-color: ButtonText;
        background: Canvas;
        color: CanvasText;
      }
    }
  `;

  @property({ attribute: 'entity-type' }) entityType = 'content';
  @property({ attribute: 'entity-id' }) entityId = '';
  @property() context: FeedbackContext = 'usefulness';
  @property({ type: Boolean }) requiresReasoning = false;
  @property({ type: Boolean }) showAggregates = true;
  @property({ type: Boolean, reflect: true }) compact = false;
  @property({ attribute: false }) distribution: FeedbackDistribution | null = null;
  @property({ type: Number }) totalResponses = 0;
  @property({ type: Boolean }) hasSubmitted = false;
  @property({ attribute: false }) onSubmit:
    | ((feedback: GraduatedFeedbackInput) => void | Promise<unknown>)
    | null = null;

  @state() private selectedPosition: number | null = null;
  @state() private intensity = 5;
  @state() private reasoning = '';
  @state() private isSubmitting = false;
  @state() private showReasoningField = false;

  private get currentScale(): ScaleDefinition {
    return DEFAULT_SCALES[this.context];
  }

  // eslint-disable-next-line sonarjs/function-return-type -- a step, or none while nothing is chosen
  private get selectedPositionData(): ScalePosition | null {
    if (this.selectedPosition === null) return null;
    return this.currentScale.positions.find(p => p.index === this.selectedPosition) ?? null;
  }

  private get reasoningIsRequired(): boolean {
    if (this.requiresReasoning) return true;
    if (this.selectedPositionData?.requiresReasoning) return true;
    if (this.selectedPosition !== null && this.selectedPosition <= 0.25) return true;
    return false;
  }

  private get canSubmit(): boolean {
    if (this.selectedPosition === null) return false;
    if (this.reasoningIsRequired && !this.reasoning.trim()) return false;
    return true;
  }

  override render() {
    const scale = this.currentScale;
    const tabbableIndex = this.selectedPosition ?? scale.positions[0]?.index;

    return html`
      <div class="container" part="container">
        <h4 class="feedback-label" part="label">${scale.label}</h4>

        <div
          class="positions"
          part="positions"
          role="radiogroup"
          aria-label="${scale.label}"
          @keydown=${this.onRadioKeydown}
        >
          ${scale.positions.map(position => {
            const selected = this.selectedPosition === position.index;
            const { fill, words } = stepPaint(position.index);
            return html`
              <button
                class="position-btn"
                part="position-btn"
                type="button"
                role="radio"
                aria-checked=${selected ? 'true' : 'false'}
                aria-label="${position.label}"
                tabindex=${position.index === tabbableIndex ? '0' : '-1'}
                data-position-index="${position.index}"
                data-testid="position-${position.label.toLowerCase().replace(/\s+/g, '-')}"
                style="
                  border: var(--elohim-feedback-position-border, 2px solid ${fill});
                  background-color: ${selected
                  ? `var(--elohim-feedback-position-active-bg, ${fill})`
                  : 'var(--elohim-feedback-position-bg, transparent)'};
                  color: ${selected
                  ? `var(--elohim-feedback-position-active-fg, ${words})`
                  : 'var(--elohim-feedback-position-fg, CanvasText)'};
                "
                @click=${() => this.selectPosition(position)}
              >
                ${position.label}
              </button>
            `;
          })}
        </div>

        ${this.renderIntensitySection()} ${this.renderReasoningSection()}
        ${this.renderSubmitSection()}
        ${this.showAggregates && this.totalResponses > 0 && this.distribution
          ? this.renderAggregates()
          : nothing}
      </div>
    `;
  }

  private renderIntensitySection(): unknown {
    if (this.selectedPosition === null) return nothing;
    return html`
      <div class="intensity-section" part="intensity-section">
        <label class="intensity-label" for="intensity-slider-${this.entityId}">
          Intensity: ${this.getIntensityLabel()} (${this.intensity}/10)
        </label>
        <input
          id="intensity-slider-${this.entityId}"
          class="intensity-slider"
          type="range"
          min="1"
          max="10"
          .value=${String(this.intensity)}
          data-testid="intensity-slider"
          @input=${(e: Event) => {
            this.intensity = Number((e.target as HTMLInputElement).value);
          }}
        />
      </div>
    `;
  }

  private renderReasoningSection(): unknown {
    if (this.showReasoningField || this.reasoningIsRequired) {
      const reasoningLabel = this.reasoningIsRequired
        ? 'Reasoning (required)'
        : 'Reasoning (optional)';
      return html`
        <div class="reasoning-section" part="reasoning-section">
          <label class="reasoning-label" for="reasoning-text-${this.entityId}">
            ${reasoningLabel}
          </label>
          <textarea
            id="reasoning-text-${this.entityId}"
            class="reasoning-textarea"
            placeholder="Share your thinking..."
            rows="3"
            data-testid="reasoning-textarea"
            .value=${this.reasoning}
            @input=${(e: Event) => {
              this.reasoning = (e.target as HTMLTextAreaElement).value;
            }}
          ></textarea>
        </div>
      `;
    }
    if (this.selectedPosition === null) return nothing;
    return html`
      <button
        class="toggle-reasoning-btn"
        type="button"
        data-testid="toggle-reasoning-btn"
        @click=${this.toggleReasoning}
      >
        Add reasoning
      </button>
    `;
  }

  private renderSubmitSection(): unknown {
    if (this.selectedPosition === null) return nothing;
    let submitLabel = 'Submit';
    if (this.isSubmitting) {
      submitLabel = 'Submitting...';
    } else if (this.hasSubmitted) {
      submitLabel = 'Update Feedback';
    }
    return html`
      <div class="submit-section" part="submit-section">
        <button
          class="submit-btn"
          part="submit-btn"
          type="button"
          ?disabled=${!this.canSubmit || this.isSubmitting}
          data-testid="submit-feedback-btn"
          @click=${this.submit}
        >
          ${submitLabel}
        </button>
        ${this.hasSubmitted
          ? html`
              <button
                class="reset-btn"
                part="reset-btn"
                type="button"
                data-testid="reset-feedback-btn"
                @click=${this.reset}
              >
                Reset
              </button>
            `
          : nothing}
      </div>
    `;
  }

  private renderAggregates() {
    const scale = this.currentScale;
    const total = this.totalResponses;
    const dist = this.distribution!;

    return html`
      <div class="aggregate-section" part="aggregate-section">
        <p class="aggregate-header">
          Community response (${total} ${total === 1 ? 'response' : 'responses'})
        </p>
        <div class="distribution-bar" part="distribution-bar">
          ${scale.positions.map((position): unknown => {
            const count = dist[position.label] ?? 0;
            const pct = total > 0 ? (count / total) * 100 : 0;
            if (pct === 0) return nothing;
            return html`
              <div
                class="distribution-segment"
                style="width: ${pct}%; background-color: ${stepPaint(position.index).fill};"
                title="${position.label}: ${Math.round(pct)}%"
              ></div>
            `;
          })}
        </div>
      </div>
    `;
  }

  private selectPosition(position: ScalePosition): void {
    this.selectedPosition = position.index;
    if (position.requiresReasoning || this.requiresReasoning || position.index <= 0.25) {
      this.showReasoningField = true;
    }
  }

  /** APG radio-group pattern: arrows move focus AND selection (roving tabindex). */
  private onRadioKeydown(e: KeyboardEvent): void {
    const forward = e.key === 'ArrowRight' || e.key === 'ArrowDown';
    const backward = e.key === 'ArrowLeft' || e.key === 'ArrowUp';
    if (!forward && !backward) return;
    const positions = this.currentScale.positions;
    const first = positions[0];
    if (!first) return;
    e.preventDefault();
    const currentIndex = this.selectedPosition ?? first.index;
    const at = positions.findIndex(p => p.index === currentIndex);
    const next = positions[(at + (forward ? 1 : -1) + positions.length) % positions.length];
    if (!next) return;
    this.selectPosition(next);
    void this.updateComplete.then(() => {
      this.shadowRoot
        ?.querySelector<HTMLButtonElement>(`[data-position-index='${next.index}']`)
        ?.focus();
    });
  }

  private toggleReasoning(): void {
    this.showReasoningField = !this.showReasoningField;
  }

  private submit(): void {
    if (!this.canSubmit || this.isSubmitting) return;

    const positionData = this.selectedPositionData!;
    const feedback: GraduatedFeedbackInput = {
      context: this.context,
      position: positionData.label,
      positionIndex: positionData.index,
      intensity: this.intensity,
      reasoning: this.reasoning.trim() || undefined,
    };

    this.isSubmitting = true;

    const saving = this.onSubmit?.(feedback);
    const answered = this.dispatchEvent(
      new CustomEvent('feedback-submit', {
        detail: feedback,
        bubbles: true,
        composed: true,
        cancelable: true,
      })
    );

    if (saving instanceof Promise) {
      saving.then(
        () => this.settle(true),
        () => this.settle(false)
      );
    } else if (answered) {
      this.settle(true);
    }
  }

  /** The host's word on the answer it is saving: kept, or not kept so that the person can try again. */
  settle(saved: boolean): void {
    if (!this.isSubmitting) return;
    this.isSubmitting = false;
    if (saved) this.hasSubmitted = true;
  }

  private reset(): void {
    this.selectedPosition = null;
    this.intensity = 5;
    this.reasoning = '';
    this.showReasoningField = false;
    this.hasSubmitted = false;

    this.dispatchEvent(
      new CustomEvent('feedback-reset', {
        bubbles: true,
        composed: true,
      })
    );
  }

  private getIntensityLabel(): string {
    if (this.intensity <= 2) return 'Slightly';
    if (this.intensity <= 4) return 'Moderately';
    if (this.intensity <= 6) return 'Fairly';
    if (this.intensity <= 8) return 'Strongly';
    return 'Very Strongly';
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-graduated-feedback': ElohimGraduatedFeedback;
  }
}
