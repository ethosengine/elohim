import { CapabilityAwareElement } from 'elohim-core';
import { css, html, LitElement } from 'lit';
import { property } from 'lit/decorators.js';

export type BloomTier = 'remember' | 'understand' | 'apply' | 'analyze' | 'evaluate' | 'create';

const TIERS: BloomTier[] = ['remember', 'understand', 'apply', 'analyze', 'evaluate', 'create'];

/**
 * Standing ring — Bloom-tier dots indicating capability tier at a glance.
 *
 * Renders six dots, filled as far as the tier reached, showing the cumulative tier at the current Bloom level.
 * Used in member-ring drill-downs and standing-inspector panels.
 *
 * @element elohim-qahal-standing-ring
 *
 * @prop {BloomTier} bloomTier - The tier to render (remember | understand | apply | analyze | evaluate | create)
 *
 * @csspart dot - One tier
 * @csspart reached - A tier at or below the current one
 *
 * @capabilityMaxLens standard
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en
 * @capabilityMaxStimulus still
 * @capabilityTextuality symbolic
 * @capabilityRequiredStandings visitor | engaged | contributor | steward
 * @capabilityContentCertainty observed-private
 * @capabilityStates empty:supported, loading:n/a, error:n/a, stale:supported, contested:n/a, offline:supported, unauthorized:n/a
 */
export class ElohimQahalStandingRing extends CapabilityAwareElement(LitElement) {
  static override readonly styles = css`
    :host {
      display: inline-block;
    }

    [role='img'] {
      display: inline-flex;
      align-items: center;
      gap: 0.125em;
      color: var(--elohim-color-fg-2, color-mix(in oklch, CanvasText 75%, Canvas));
    }

    /* A reached tier is a dot that is all border, so forced colours keep it filled. */
    [part~='dot'] {
      box-sizing: border-box;
      inline-size: 0.5em;
      block-size: 0.5em;
      border: 1px solid currentColor;
      border-radius: 50%;
    }

    [part~='reached'] {
      border-width: 0.25em;
    }
  `;

  @property({ type: String, reflect: true, attribute: 'bloom-tier' })
  bloomTier: BloomTier = 'remember';

  override render() {
    const found = TIERS.indexOf(this.bloomTier);
    const idx = found === -1 ? 1 : found + 1;
    return html`
      <span role="img" aria-label="Bloom tier: ${this.bloomTier} (${idx} of 6)">
        ${TIERS.map(
          (_, i) => html`
            <span part=${i < idx ? 'dot reached' : 'dot'}></span>
          `
        )}
      </span>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-qahal-standing-ring': ElohimQahalStandingRing;
  }
}
