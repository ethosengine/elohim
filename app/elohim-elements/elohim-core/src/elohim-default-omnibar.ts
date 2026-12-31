import { css, html, LitElement, nothing } from 'lit';
import { property, state } from 'lit/decorators.js';

import { Session, type CurrentUserView } from './session/session.js';

/**
 * <elohim-default-omnibar> — the fallback omnibar used when a bundle doesn't
 * BYO its own toolbar. Minimal MVP shape: brand mark + auth indicator.
 *
 * The session primitive doesn't poll cookies. On `visibilitychange` the
 * element calls session.refreshFromCookies() so cross-tab auth changes
 * are picked up opportunistically on tab re-focus. Callers may also call
 * session.refreshFromCookies() directly after any auth-related event.
 *
 * @element elohim-default-omnibar
 *
 * @cssprop --elohim-omnibar-bg     - Override background (default: blend of Canvas + currentColor)
 * @cssprop --elohim-omnibar-fg     - Override foreground (default: inherit)
 * @cssprop --elohim-omnibar-border - Override bottom border color
 *
 * @csspart brand     - The brand link home
 * @csspart user      - The user area (name or sign-in link)
 * @csspart user-name - Link to the signed-in person's profile (present only when signed in)
 * @csspart end       - The inline-end cluster (controls + user area)
 *
 * @attr show-theme-toggle - Opt-in: render <elohim-theme-toggle> in the end cluster
 * @attr show-lang-picker  - Opt-in: render <elohim-lang-picker> in the end cluster
 *
 * @capabilityMaxLens standard
 * @capabilityThemes light, dark
 * @capabilityContrast normal, high
 * @capabilityLocales en, es, he
 * @capabilityMaxStimulus still
 * @capabilityTextuality textual, symbolic
 * @capabilityRequiredStandings pilot | steward | elohim-support
 * @capabilityContentCertainty not-observed
 * @capabilityStates empty:n/a, loading:n/a, error:n/a, stale:n/a, contested:n/a, offline:n/a, unauthorized:designed
 */
export class ElohimDefaultOmnibar extends LitElement {
  private readonly _session = new Session();

  @state() private _user: CurrentUserView | null = this._session.currentUser;

  @property({ type: Boolean, attribute: 'show-theme-toggle' }) showThemeToggle = false;
  @property({ type: Boolean, attribute: 'show-lang-picker' }) showLangPicker = false;

  private _unsub?: () => void;

  private readonly _visibilityHandler = () => {
    if (!document.hidden) this._session.refreshFromCookies();
  };

  static override readonly styles = css`
    :host {
      display: flex;
      align-items: center;
      justify-content: space-between;
      box-sizing: border-box;
      min-block-size: 3.5rem;
      padding-block: 0;
      padding-inline: 1rem;
      background: var(--elohim-omnibar-bg, color-mix(in oklch, Canvas 92%, currentColor));
      color: var(--elohim-omnibar-fg, inherit);
      border-block-end: 1px solid
        var(--elohim-omnibar-border, color-mix(in oklch, currentColor 12%, transparent));
    }

    :host([hidden]) {
      display: none;
    }

    .brand {
      font-weight: 600;
      text-decoration: none;
    }

    .end {
      display: inline-flex;
      align-items: center;
      gap: 0.75rem;
    }

    a {
      display: inline-flex;
      align-items: center;
      min-block-size: 44px;
      color: inherit;
      text-underline-offset: 0.2em;
    }

    a:focus-visible {
      outline: 2px solid currentcolor;
      outline-offset: 2px;
    }

    @media (forced-colors: active) {
      :host {
        background: Canvas;
        border-block-end-color: ButtonText;
      }

      a {
        color: LinkText;
      }
    }
  `;

  override connectedCallback(): void {
    super.connectedCallback();
    this._unsub = this._session.subscribe(u => {
      this._user = u;
    });
    document.addEventListener('visibilitychange', this._visibilityHandler);
  }

  override disconnectedCallback(): void {
    super.disconnectedCallback();
    this._unsub?.();
    document.removeEventListener('visibilitychange', this._visibilityHandler);
  }

  private get signInHref(): string {
    const location = globalThis.location;
    const path = location?.pathname ?? '/';
    // Carry only the current origin's relative path through the existing OAuth
    // callback. A protocol-relative return target must never leave this origin.
    const returnUrl =
      path.startsWith('/') && !path.startsWith('//')
        ? `${path}${location?.search ?? ''}${location?.hash ?? ''}`
        : '/';
    return `/identity/login?returnUrl=${encodeURIComponent(returnUrl)}`;
  }

  override render() {
    return html`
      <a class="brand" part="brand" href="/">elohim.host</a>
      <span class="end" part="end">
        ${this.showLangPicker
          ? html`
              <elohim-lang-picker></elohim-lang-picker>
            `
          : nothing}
        ${this.showThemeToggle
          ? html`
              <elohim-theme-toggle></elohim-theme-toggle>
            `
          : nothing}
        <span class="user" part="user">
          ${this._user
            ? html`
                <!-- The session cookie carries an id, not a name; an id is never shown to a person. -->
                <a part="user-name" href="/identity/profile">Your profile</a>
              `
            : html`
                <!-- The app resolver delegates to the doorway portal and restores this page through OAuth. -->
                <a href=${this.signInHref}>Sign in</a>
              `}
        </span>
      </span>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'elohim-default-omnibar': ElohimDefaultOmnibar;
  }
}
