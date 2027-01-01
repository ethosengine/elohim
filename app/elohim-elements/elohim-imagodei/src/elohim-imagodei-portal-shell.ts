import { CapabilityAwareElement } from 'elohim-core';
import { css, html, LitElement, type PropertyValues } from 'lit';
import { property, state } from 'lit/decorators.js';

import './elohim-imagodei-attestor-row.js';
import './elohim-imagodei-trust-indicator.js';
import type { AttestorRef } from './elohim-imagodei-attestor-row.js';
import type { TrustMode } from './elohim-imagodei-trust-indicator.js';

export type PortalStep = 'resolve' | 'login' | 'consent' | 'callback';

export interface AuthorityResolution {
  trustMode: TrustMode;
  authority: { label: string; id?: string };
  flywheelHint?: boolean;
  attestors?: AttestorRef[];
}

/**
 * <elohim-imagodei-portal-shell> — the wizard's outer wrapper for the peer
 * OAuth portal. Renders persistent chrome (trust-indicator + attestor-row in
 * header by default; consumer can override via the `header` slot); slots in
 * the active step element via the `primary` slot.
 *
 * **Authority is host-provided.** The element does NOT fetch. Hosts MUST
 * pre-fetch `/auth/me` (or equivalent) and bind the result to the `authority`
 * property before or immediately after mount. When `authority` is `null` on
 * first render the element emits `authority-needed` so hosts that missed
 * the pre-fetch can respond.
 *
 * NEVER auto-advances steps — consumers set `step` explicitly in response to
 * child events. This keeps the wizard predictable and externally testable.
 *
 * Security framing per spec §0 + §1.1: community-attestation security applies
 * in BOTH trust modes. `trustMode` is OPERATIONAL (which conductor signs for
 * you), not philosophical.
 *
 * @element elohim-imagodei-portal-shell
 *
 * @prop {AuthorityResolution | null} authority - Pre-fetched authority resolution from the host.
 *   When null, the element emits `authority-needed` and renders with placeholder chrome.
 * @prop {PortalStep} step - which wizard step is active; default `resolve`
 * @prop {boolean} flywheelHint - propagated to trust-indicator in doorway-host mode;
 *   may also be carried in the `authority` object (authority.flywheelHint takes precedence)
 *
 * @slot header - defaults to trust-indicator + attestor-row; consumer can override
 * @slot primary - the active step element
 * @slot footer - legal / help text
 * @slot error-region - rendered when error content is provided
 * @slot auth-wall - rendered when the portal itself needs auth (deferred)
 *
 * @fires {CustomEvent<void>} authority-needed - emitted on first render when `authority` is null,
 *   giving hosts that missed the pre-fetch a signal to fetch and bind.
 * @fires {CustomEvent<AuthorityResolution>} authority-resolved - emitted when `authority` property
 *   is set to a non-null value (mirrors the previous resolved event for consumer compatibility).
 * @fires {CustomEvent<{step: PortalStep}>} step-change - emitted when `step` property changes
 *
 * @cssprop --elohim-portal-bg - Portal background (default: Canvas)
 * @cssprop --elohim-portal-fg - Portal foreground / text color (default: CanvasText)
 * @cssprop --elohim-portal-panel-bg - Panel / card background (default: color-mix Canvas/CanvasText)
 * @cssprop --elohim-portal-grid-gap - Gap between grid rows (default: 1rem)
 * @cssprop --elohim-portal-max-inline-size - Max width of the centered column (default: 480px)
 * @cssprop --elohim-portal-padding - Frame padding (default: 1rem)
 * @cssprop --elohim-portal-panel-radius - Panel border radius (default: 8px)
 * @cssprop --elohim-portal-panel-padding - Panel internal padding (default: 1rem)
 * @cssprop --elohim-portal-footer-size - Footer font size (default: 0.75rem)
 *
 * @csspart frame - The outer grid container
 * @csspart header - The header region
 * @csspart primary-region - The main panel containing the primary slot
 * @csspart error-region - The error region container
 * @csspart footer - The footer region
 *
 * @capabilityMaxLens standard
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en, es, he
 * @capabilityMaxStimulus still
 * @capabilityTextuality textual, symbolic
 * @capabilityRequiredStandings any
 * @capabilityContentCertainty observed
 * @capabilityStates empty:designed, loading:designed, error:designed, stale:n/a, contested:n/a, offline:n/a
 */
export class ElohimImagodeiPortalShell extends CapabilityAwareElement(LitElement) {
  static override readonly styles = css`
    :host {
      display: block;
      background: var(--elohim-portal-bg, Canvas);
      color: var(--elohim-portal-fg, CanvasText);
      min-block-size: 100dvh;
    }

    [part='frame'] {
      display: grid;
      grid-template-rows: auto 1fr auto auto;
      gap: var(--elohim-portal-grid-gap, 1rem);
      padding: var(--elohim-portal-padding, 1rem);
      max-inline-size: var(--elohim-portal-max-inline-size, 480px);
      margin-inline: auto;
    }

    [part='header'] {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 0.5rem;
    }

    [part='primary-region'] {
      background: var(--elohim-portal-panel-bg, color-mix(in srgb, Canvas 96%, CanvasText));
      border-radius: var(--elohim-portal-panel-radius, 8px);
      padding: var(--elohim-portal-panel-padding, 1rem);
    }

    [part='footer'] {
      font-size: var(--elohim-portal-footer-size, 0.75rem);
    }

    [part='primary-region'][data-suppressed='true'] {
      display: none;
    }

    [part='error-region'][data-empty='true'] {
      display: none;
    }

    @media (forced-colors: active) {
      :host {
        background: Canvas;
        color: CanvasText;
      }

      [part='primary-region'] {
        background: Canvas;
        border: 1px solid CanvasText;
      }
    }
  `;

  /**
   * Pre-fetched authority resolution provided by the host. The host MUST call
   * `GET /auth/me` (the doorway endpoint) and bind the parsed result here.
   * When null, the element emits `authority-needed` once and renders with
   * placeholder chrome until the host provides a value.
   */
  @property({ attribute: false }) authority: AuthorityResolution | null = null;

  /** The currently active wizard step. Consumers set this; the shell never changes it internally. */
  @property() step: PortalStep = 'resolve';

  /**
   * Fallback flywheel hint. When the `authority` property is provided, the
   * value from `authority.flywheelHint` takes precedence over this attribute.
   */
  @property({ attribute: 'flywheel-hint', type: Boolean }) flywheelHint = false;

  @state() private _trustMode: TrustMode = 'doorway-host';
  @state() private _authorityLabel = '';
  @state() private _attestors: AttestorRef[] = [];
  @state() private _hasErrorContent = false;

  /** Track whether we have already emitted authority-needed for this mount. */
  private _authorityNeededFired = false;

  override firstUpdated(changed: PropertyValues): void {
    super.firstUpdated?.(changed);
    if (this.authority === null && !this._authorityNeededFired) {
      this._authorityNeededFired = true;
      this.dispatchEvent(
        new CustomEvent('authority-needed', {
          bubbles: true,
          composed: true,
        })
      );
    }
  }

  /** Before the render, so the header never shows the previous authority. */
  protected override willUpdate(changed: PropertyValues): void {
    super.willUpdate?.(changed);
    if (changed.has('authority') && this.authority !== null) {
      this._applyAuthority(this.authority);
    }
  }

  protected override updated(changed: PropertyValues): void {
    super.updated?.(changed);

    if (changed.has('authority') && this.authority !== null) {
      this.dispatchEvent(
        new CustomEvent('authority-resolved', {
          detail: this.authority,
          bubbles: true,
          composed: true,
        })
      );
    }

    if (changed.has('step')) {
      this.dispatchEvent(
        new CustomEvent('step-change', {
          detail: { step: this.step },
          bubbles: true,
          composed: true,
        })
      );
    }

    // Always re-propagate context when anything relevant changes.
    this._propagateContextToSlots();
  }

  private _applyAuthority(res: AuthorityResolution): void {
    this._trustMode = res.trustMode;
    this._authorityLabel = res.authority.label;
    this._attestors = res.attestors ?? [];
    if (res.flywheelHint !== undefined) {
      this.flywheelHint = res.flywheelHint;
    }
  }

  private _propagateContextToSlots(): void {
    const slot = this.shadowRoot?.querySelector('slot[name="primary"]') as HTMLSlotElement | null;
    if (!slot) return;
    for (const node of slot.assignedElements()) {
      (node as unknown as Record<string, unknown>)['trustMode'] = this._trustMode;
      (node as unknown as Record<string, unknown>)['authority'] = { label: this._authorityLabel };
    }
  }

  private readonly _onSlotChange = (): void => {
    this._propagateContextToSlots();
  };

  /**
   * Error content suppresses the primary panel ("renders error-region INSTEAD
   * of the primary step"). Slot-assignment state, not CSS :empty — a region
   * that wraps a <slot> is never :empty, so the CSS-only collapse was dead.
   */
  private readonly _onErrorSlotChange = (e: Event): void => {
    const slot = e.target as HTMLSlotElement;
    this._hasErrorContent = slot
      .assignedNodes({ flatten: true })
      .some(n => n.nodeType === Node.ELEMENT_NODE || (n.textContent ?? '').trim().length > 0);
  };

  override render() {
    return html`
      <div part="frame" class="frame">
        <header part="header">
          <slot name="header">
            <elohim-imagodei-trust-indicator
              trust-mode=${this._trustMode}
              authority-label=${this._authorityLabel}
              ?flywheel-hint=${this.flywheelHint}
            ></elohim-imagodei-trust-indicator>
            <elohim-imagodei-attestor-row
              .attestors=${this._attestors}
            ></elohim-imagodei-attestor-row>
          </slot>
        </header>

        <main part="primary-region" data-suppressed=${this._hasErrorContent ? 'true' : 'false'}>
          <slot name="primary" @slotchange=${this._onSlotChange}></slot>
        </main>

        <div part="error-region" data-empty=${this._hasErrorContent ? 'false' : 'true'}>
          <slot name="error-region" @slotchange=${this._onErrorSlotChange}></slot>
        </div>

        <footer part="footer">
          <slot name="footer"></slot>
        </footer>

        <slot name="auth-wall"></slot>
      </div>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-imagodei-portal-shell': ElohimImagodeiPortalShell;
  }
}
