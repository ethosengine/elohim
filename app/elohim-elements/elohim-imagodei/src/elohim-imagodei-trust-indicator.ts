import { CapabilityAwareElement, type IconName } from 'elohim-core';
import { css, html, LitElement, nothing } from 'lit';
import { property } from 'lit/decorators.js';

export type TrustMode = 'doorway-host' | 'peer-conductor';

/**
 * The mode words. A host replaces either through `strings` when its
 * own words are truer for the person in front of it; the English defaults
 * fill whatever is not supplied.
 */
export interface TrustIndicatorStrings {
  /** Lead words in `doorway-host` mode, before the authority label. */
  hostedLabel: string;
  /** Lead words in `peer-conductor` mode, before the authority label. */
  ownNodeLabel: string;
}

export const TRUST_INDICATOR_STRINGS_EN: TrustIndicatorStrings = {
  hostedLabel: 'This page comes from',
  ownNodeLabel: 'Your conductor —',
};

/**
 * <elohim-imagodei-trust-indicator> — a small line saying where this page
 * comes from, or whose device holds the key. Two modes, two glyphs, two
 * accent colors. It is text: a host that opens something from it sets
 * `interactive`, and only then is it a button that says it was pressed.
 *
 * Security framing: the trust mode is OPERATIONAL (which conductor signs
 * for you), NOT philosophical. Both modes carry the same community-attested
 * security; the difference is where the conductor-compute lives. Avoid any
 * crypto-bro/sovereign-key framing — see spec §0 + §1.1.
 *
 * @element elohim-imagodei-trust-indicator
 *
 * @prop {TrustMode} trustMode - 'doorway-host' | 'peer-conductor'
 * @prop {string} authorityLabel - human-readable authority description
 * @prop {boolean} flywheelHint - say that the person can move to their own node (doorway-host only)
 * @prop {boolean} interactive - be a button, for a host that listens to `trust-indicator-tap` (default: false)
 * @prop {Partial<TrustIndicatorStrings>} strings - Replace the mode words (property only)
 *
 * @fires {CustomEvent<{trustMode: TrustMode, authorityLabel: string}>} trust-indicator-tap - Pressed (only when `interactive`)
 *
 * @cssprop --elohim-trust-bg - Chip background color (default: transparent)
 * @cssprop --elohim-trust-fg - Chip foreground / text color (default: inherit)
 * @cssprop --elohim-trust-border - Chip border (overrides the per-mode accent)
 * @cssprop --elohim-trust-host-accent - Border accent for doorway-host mode
 * @cssprop --elohim-trust-peer-accent - Border accent for peer-conductor mode
 * @cssprop --elohim-trust-radius - Border radius (default: 999px pill)
 * @cssprop --elohim-trust-padding-block - Block-axis padding
 * @cssprop --elohim-trust-padding-inline - Inline-axis padding
 * @cssprop --elohim-trust-hint-size - Font size for the flywheel hint span
 *
 * @csspart mode - The outer element (a button when `interactive`); carries data-mode attribute
 * @csspart glyph - The mode-differentiating icon span (aria-hidden)
 * @csspart label - The text content span
 * @csspart flywheel-hint - The "you can move to your own node" hint span; absent when not shown
 *
 * @capabilityMaxLens standard
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en, es, he
 * @capabilityMaxStimulus still
 * @capabilityTextuality textual, symbolic
 * @capabilityRequiredStandings any
 * @capabilityContentCertainty observed
 * @capabilityStates empty:n/a, loading:n/a, error:n/a, stale:n/a, contested:n/a, offline:n/a
 */
export class ElohimImagodeiTrustIndicator extends CapabilityAwareElement(LitElement) {
  static override readonly styles = css`
    :host {
      display: inline-block;
      font: inherit;
    }

    [part='mode'] {
      display: inline-flex;
      align-items: center;
      gap: 0.5rem;
      padding-block: var(--elohim-trust-padding-block, 0.25rem);
      padding-inline: var(--elohim-trust-padding-inline, 0.625rem);
      border: var(
        --elohim-trust-border,
        1px solid color-mix(in srgb, currentColor 25%, transparent)
      );
      border-radius: var(--elohim-trust-radius, 999px);
      background: var(--elohim-trust-bg, transparent);
      color: var(--elohim-trust-fg, inherit);
      font: inherit;
      text-align: start;
    }

    button {
      cursor: pointer;
    }

    button:hover,
    button:focus-visible {
      background: color-mix(in srgb, currentColor 6%, transparent);
      outline: none;
    }

    button:focus-visible {
      outline: 2px solid currentColor;
      outline-offset: 2px;
    }

    [data-mode='doorway-host'] {
      border-color: var(
        --elohim-trust-host-accent,
        color-mix(in srgb, currentColor 30%, transparent)
      );
    }

    [data-mode='peer-conductor'] {
      border-color: var(
        --elohim-trust-peer-accent,
        color-mix(in srgb, currentColor 30%, transparent)
      );
    }

    [part='flywheel-hint'] {
      font-size: var(--elohim-trust-hint-size, 0.75rem);
      margin-inline-start: 0.25rem;
    }

    @media (forced-colors: active) {
      [part='mode'] {
        border: 1px solid CanvasText;
        background: Canvas;
        color: CanvasText;
      }

      button:hover,
      button:focus-visible {
        background: Highlight;
        color: HighlightText;
        outline: 2px solid ButtonText;
      }
    }
  `;

  @property({ attribute: 'trust-mode' }) trustMode: TrustMode = 'doorway-host';
  @property({ attribute: 'authority-label' }) authorityLabel = '';
  @property({ attribute: 'flywheel-hint', type: Boolean }) flywheelHint = false;
  /** Be a button that emits `trust-indicator-tap`; plain text otherwise. */
  @property({ type: Boolean }) interactive = false;
  /** Replace the mode words; unspecified keys use the English defaults. */
  @property({ attribute: false }) strings: Partial<TrustIndicatorStrings> = {};

  override render() {
    const isDoorwayHost = this.trustMode === 'doorway-host';
    const modeIcon: IconName = isDoorwayHost ? 'door_front' : 'dns';
    const words = { ...TRUST_INDICATOR_STRINGS_EN, ...this.strings };
    const modeLabel = isDoorwayHost ? words.hostedLabel : words.ownNodeLabel;
    const content = html`
      <elohim-icon part="glyph" name=${modeIcon}></elohim-icon>
      <span part="label">
        <strong>${modeLabel}</strong>
        ${this.authorityLabel}
      </span>
      ${this.flywheelHint && isDoorwayHost
        ? html`
            <span part="flywheel-hint">You can move to your own node</span>
          `
        : nothing}
    `;

    return this.interactive
      ? html`
          <button type="button" part="mode" data-mode=${this.trustMode} @click=${this._onTap}>
            ${content}
          </button>
        `
      : html`
          <span part="mode" data-mode=${this.trustMode}>${content}</span>
        `;
  }

  private readonly _onTap = () => {
    this.dispatchEvent(
      new CustomEvent('trust-indicator-tap', {
        detail: { trustMode: this.trustMode, authorityLabel: this.authorityLabel },
        bubbles: true,
        composed: true,
      })
    );
  };
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-imagodei-trust-indicator': ElohimImagodeiTrustIndicator;
  }
}
