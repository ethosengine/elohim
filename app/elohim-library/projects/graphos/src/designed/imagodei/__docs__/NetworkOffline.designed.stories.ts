/**
 * Library B designed story — NetworkOffline
 *
 * Scene: §4.2 doorway-unreachable surface. The network connection to the doorway
 * is unavailable. The household cannot complete the portal flow.
 *
 * Design decisions:
 *   1. Trust-indicator is quiet (its accent is faint) — it is still present (the household
 *      knows WHICH doorway they were trying to reach) but clearly inactive.
 *   2. Error region: "your doorway is having trouble..." — warm, not alarming.
 *   3. Retry button rendered in a disabled-during-cooldown state for the screenshot
 *      (debounce prevents hammer-clicking; the button is shown but visually muted).
 *   4. Status link for network diagnostics.
 *
 * Stillness is the Sabbath default. The offline surface does NOT have a spinner
 * or continuous animation — it holds its form and waits.
 *
 * Sources of truth (per elohim-library/CLAUDE.md):
 *   1. Types — AuthorityResolution from elohim-imagodei; authority partially resolved
 *      before connection dropped.
 *   2. Manifest vocabulary — imagodei domain; offline operational state.
 *   3. Brand tokens — projects/graphos/tokens, applied by .storybook/preview.ts.
 *      The story picks a theme with data-theme.
 *
 * Library B boundary: NEVER modifies any primitive's CSS, JSDoc, or tag name.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-imagodei/register';

import type { AuthorityResolution } from 'elohim-imagodei';

// ---------------------------------------------------------------------------
// Brand token declaration — graphos design spec §14
// ---------------------------------------------------------------------------

// Portal-shell tokens — light
const PORTAL_TOKENS_LIGHT = `
  --elohim-portal-padding:      var(--el-space-xl);
`;

// Trust-indicator — quiet for offline state; both accents faint
const TRUST_TOKENS_OFFLINE_LIGHT = `
  --elohim-trust-bg:             color-mix(in srgb, var(--el-stone) 5%, transparent);
  --elohim-trust-fg:             var(--el-stone);
  --elohim-trust-host-accent:    color-mix(in srgb, var(--el-amber) 45%, transparent);
  --elohim-trust-peer-accent:    color-mix(in srgb, var(--el-sky) 45%, transparent);
  --elohim-trust-radius:         var(--el-radius-sm);
  --elohim-trust-padding-block:  0.25rem;
  --elohim-trust-padding-inline: 0.625rem;
`;

// Attestor-row — muted for offline state
const ATTESTOR_TOKENS_OFFLINE_LIGHT = `
  --elohim-attestor-avatar-size:     32px;
  --elohim-attestor-bg:              var(--el-stone);
  --elohim-attestor-ring:            var(--el-cream);
  --elohim-attestor-gap:             -6px;
  --elohim-attestor-overflow-opacity: 0.45;
`;

// Error region (light)
const ERROR_REGION_LIGHT = `
  background: color-mix(in srgb, var(--el-stone) 5%, transparent);
  border: 1px solid var(--el-border);
  border-radius: 8px;
  padding: 24px;
  max-inline-size: 480px;
`;

// Dark mode
const PORTAL_TOKENS_DARK = `
  --elohim-portal-padding:      var(--el-space-xl);
`;

const TRUST_TOKENS_OFFLINE_DARK = `
  --elohim-trust-bg:             color-mix(in srgb, var(--el-starlight) 4%, transparent);
  --elohim-trust-fg:             var(--el-text-muted);
  --elohim-trust-host-accent:    color-mix(in srgb, var(--el-amber) 30%, transparent);
  --elohim-trust-peer-accent:    color-mix(in srgb, var(--el-sky) 30%, transparent);
  --elohim-trust-radius:         var(--el-radius-sm);
  --elohim-trust-padding-block:  0.25rem;
  --elohim-trust-padding-inline: 0.625rem;
`;

const ATTESTOR_TOKENS_OFFLINE_DARK = `
  --elohim-attestor-avatar-size:     32px;
  --elohim-attestor-bg:              color-mix(in srgb, var(--el-stone) 40%, transparent);
  --elohim-attestor-ring:            var(--el-night);
  --elohim-attestor-gap:             -6px;
  --elohim-attestor-overflow-opacity: 0.4;
`;

const ERROR_REGION_DARK = `
  background: color-mix(in srgb, var(--el-starlight) 3%, transparent);
  border: 1px solid var(--el-border);
  border-radius: 8px;
  padding: 24px;
  max-inline-size: 480px;
`;

// ---------------------------------------------------------------------------
// Fixtures — realistic protocol vocabulary
// ---------------------------------------------------------------------------

/**
 * Partially resolved authority — the doorway was identified but connection dropped
 * before credentials could be exchanged. The resolution is available for display
 * but the doorway is unreachable.
 */
const unreachableResolution: AuthorityResolution = {
  trustMode: 'doorway-host',
  authority: { label: 'alpha.elohim.host', id: 'alpha' },
  flywheelHint: false,
  attestors: [
    { eprRef: 'epr:attestor:susan-qahal-elder-aleph', displayName: 'Susan Miller', role: 'qahal-elder' },
    { eprRef: 'epr:attestor:james-dowell-intimate', displayName: 'James Dowell', role: 'intimate-circle' },
    { eprRef: 'epr:attestor:marta-reyes-witness', displayName: 'Marta Reyes', role: 'recovery-witness' },
  ],
};

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Imagodei/NetworkOffline',
  parameters: {
    docs: {
      description: {
        component: `
**Your doorway is having trouble.**

Spec §4.2 network-offline surface. The connection to alpha.elohim.host dropped
before the portal flow could complete. The household cannot proceed, but they
know what happened and what to do.

The trust-indicator is quiet (its accent is faint, its words stay readable) — the authority
was identified, but the relationship is currently inactive. The quiet communicates
"we know who you were trying to reach" without claiming an active authority.

The attestor-row is similarly muted — the witnesses are still named, but the
visual weight is reduced.

The retry button is rendered in a disabled-during-cooldown state for the storybook
snapshot — debounced to prevent hammer-clicking. The button shows but is visually
quieter. A status link (alpha.elohim.host/status) gives the household something
useful to check.

Stillness is the Sabbath default. No spinner. The surface holds its form and waits.

Library B — primitive untouched; tokens from projects/graphos/tokens.
        `.trim(),
      },
    },
  },
};

export default meta;
type Story = StoryObj;

// ---------------------------------------------------------------------------
// Default — offline, light mode
// ---------------------------------------------------------------------------

export const Default: Story = {
  name: 'Default (offline)',
  decorators: [
    (story: () => unknown) => html`
      <div
        data-theme="light"
        style="
          ${PORTAL_TOKENS_LIGHT}
          font-family: var(--el-font-ui);
          background: var(--el-ground);
          min-block-size: 100vh;
          color: var(--el-text-strong);
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => {
    return html`
      <elohim-imagodei-portal-shell
        .authority=${unreachableResolution}
      >
        <!-- Trust-indicator, quiet: its tokens carry a faint accent -->
        <div slot="header" style="
          ${TRUST_TOKENS_OFFLINE_LIGHT}
          ${ATTESTOR_TOKENS_OFFLINE_LIGHT}
          display: contents;
        ">
          <elohim-imagodei-trust-indicator
            trust-mode="doorway-host"
            authority-label="alpha.elohim.host"
          ></elohim-imagodei-trust-indicator>
        </div>

        <p slot="primary" style="display: none;"></p>

        <div slot="error-region" role="alert" style="${ERROR_REGION_LIGHT}">
          <p style="
            font-family: var(--el-font-display);
            font-size: 1.125rem;
            font-weight: 500;
            color: var(--el-text);
            margin-block: 0 var(--el-space-sm);
            line-height: 1.35;
          ">
            Your doorway is having trouble.
          </p>

          <p style="
            font-family: var(--el-font-body);
            font-size: 0.9375rem;
            color: var(--el-text);
            margin-block: 0 var(--el-space-md);
            line-height: 1.65;
          ">
            alpha.elohim.host is not reachable right now. Your data is safe —
            this is a network connection issue, not a loss of your account.
          </p>

          <div style="
            display: flex;
            flex-direction: column;
            gap: var(--el-space-xs);
          ">
            <!-- Retry button in cooldown state — debounced, visually muted -->
            <button
              type="button"
              disabled
              aria-label="Retry connection to alpha.elohim.host (available in a few seconds)"
              style="
                font-family: var(--el-font-ui);
                font-size: 0.9375rem;
                font-weight: 600;
                color: var(--el-linen);
                background: var(--el-stone);
                border: none;
                border-radius: var(--el-radius-md);
                padding: 0.625rem 1.25rem;
                cursor: not-allowed;
                opacity: 0.55;
                inline-size: fit-content;
              "
            >Retry (cooling down…)</button>

            <a
              href="https://alpha.elohim.host/status"
              target="_blank"
              rel="noopener noreferrer"
              style="
                font-family: var(--el-font-ui);
                font-size: 0.9375rem;
                color: var(--el-text);
                text-decoration: underline;
                text-underline-offset: 2px;
              "
            >Check alpha.elohim.host status</a>
          </div>
        </div>

        <span slot="footer">
          alpha.elohim.host &middot; commons &middot;
          <a href="/identity/recovery" style="color: inherit;">identity recovery</a>
        </span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'Network-offline surface — §4.2. Trust-indicator with a faint accent — quiet ' +
          'but present. The household knows "we were trying to reach alpha.elohim.host." ' +
          'The retry button is in cooldown state: disabled, visually muted (stone background ' +
          'at 0.55 opacity). No spinner. The error copy is calm: "your data is safe — this ' +
          'is a network connection issue." The status link is actionable and static.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Dark theme
// ---------------------------------------------------------------------------

export const Dark: Story = {
  name: 'Dark (constellation)',
  decorators: [
    (story: () => unknown) => html`
      <div
        data-theme="dark"
        style="
          ${PORTAL_TOKENS_DARK}
          font-family: var(--el-font-ui);
          background: var(--el-ground);
          min-block-size: 100vh;
          color: var(--el-text);
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => {
    return html`
      <elohim-imagodei-portal-shell
        .authority=${unreachableResolution}
      >
        <div slot="header" style="
          ${TRUST_TOKENS_OFFLINE_DARK}
          ${ATTESTOR_TOKENS_OFFLINE_DARK}
          display: contents;
        ">
          <elohim-imagodei-trust-indicator
            trust-mode="doorway-host"
            authority-label="alpha.elohim.host"
          ></elohim-imagodei-trust-indicator>
        </div>

        <p slot="primary" style="display: none;"></p>

        <div slot="error-region" role="alert" style="${ERROR_REGION_DARK}">
          <p style="
            font-family: var(--el-font-display);
            font-size: 1.125rem;
            font-weight: 500;
            color: var(--el-text);
            margin-block: 0 var(--el-space-sm);
            line-height: 1.35;
          ">
            Your doorway is having trouble.
          </p>

          <p style="
            font-family: var(--el-font-body);
            font-size: 0.9375rem;
            color: var(--el-text);
            margin-block: 0 var(--el-space-md);
            line-height: 1.65;
          ">
            alpha.elohim.host is not reachable right now. Your data is safe.
          </p>

          <div style="
            display: flex;
            flex-direction: column;
            gap: var(--el-space-xs);
          ">
            <button
              type="button"
              disabled
              style="
                font-family: var(--el-font-ui);
                font-size: 0.9375rem;
                font-weight: 600;
                color: color-mix(in srgb, var(--el-starlight) 40%, transparent);
                background: color-mix(in srgb, var(--el-stone) 30%, transparent);
                border: 1px solid var(--el-border);
                border-radius: var(--el-radius-md);
                padding: 0.625rem 1.25rem;
                cursor: not-allowed;
                inline-size: fit-content;
              "
            >Retry (cooling down…)</button>

            <a
              href="https://alpha.elohim.host/status"
              target="_blank"
              rel="noopener noreferrer"
              style="
                font-family: var(--el-font-ui);
                font-size: 0.9375rem;
                color: var(--el-text);
                text-decoration: underline;
                text-underline-offset: 2px;
              "
            >Check alpha.elohim.host status</a>
          </div>
        </div>

        <span slot="footer">
          alpha.elohim.host &middot;
          <a href="/identity/recovery" style="color: inherit;">identity recovery</a>
        </span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'Dark constellation register, offline. The faint accent on the trust-indicator ' +
          'is more dramatic against Deep Sky — the header region feels genuinely quiet, ' +
          'as if the doorway has receded into the background. The error region is a barely-visible ' +
          'panel: presence without assertion. Stillness as the default state.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Retry available — after cooldown, button is active
// ---------------------------------------------------------------------------

export const RetryAvailable: Story = {
  name: 'RetryAvailable',
  decorators: [
    (story: () => unknown) => html`
      <div
        data-theme="light"
        style="
          ${PORTAL_TOKENS_LIGHT}
          font-family: var(--el-font-ui);
          background: var(--el-ground);
          min-block-size: 100vh;
          color: var(--el-text-strong);
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => {
    return html`
      <elohim-imagodei-portal-shell
        .authority=${unreachableResolution}
      >
        <div slot="header" style="
          ${TRUST_TOKENS_OFFLINE_LIGHT}
          ${ATTESTOR_TOKENS_OFFLINE_LIGHT}
          display: contents;
        ">
          <elohim-imagodei-trust-indicator
            trust-mode="doorway-host"
            authority-label="alpha.elohim.host"
          ></elohim-imagodei-trust-indicator>
        </div>

        <p slot="primary" style="display: none;"></p>

        <div slot="error-region" role="alert" style="${ERROR_REGION_LIGHT}">
          <p style="
            font-family: var(--el-font-display);
            font-size: 1.125rem;
            font-weight: 500;
            color: var(--el-text);
            margin-block: 0 var(--el-space-sm);
            line-height: 1.35;
          ">
            Your doorway is having trouble.
          </p>

          <p style="
            font-family: var(--el-font-body);
            font-size: 0.9375rem;
            color: var(--el-text);
            margin-block: 0 var(--el-space-md);
            line-height: 1.65;
          ">
            alpha.elohim.host is not reachable right now. Your data is safe.
          </p>

          <div style="
            display: flex;
            flex-direction: column;
            gap: var(--el-space-xs);
          ">
            <!-- Retry button: cooldown cleared, ready to attempt again -->
            <button
              type="button"
              style="
                font-family: var(--el-font-ui);
                font-size: 0.9375rem;
                font-weight: 600;
                color: var(--el-on-action);
                background: var(--el-action);
                border: none;
                border-radius: var(--el-radius-md);
                padding: 0.625rem 1.25rem;
                cursor: pointer;
                inline-size: fit-content;
              "
            >Try again</button>

            <a
              href="https://alpha.elohim.host/status"
              target="_blank"
              rel="noopener noreferrer"
              style="
                font-family: var(--el-font-ui);
                font-size: 0.9375rem;
                color: var(--el-text);
                text-decoration: underline;
                text-underline-offset: 2px;
              "
            >Check alpha.elohim.host status</a>
          </div>
        </div>

        <span slot="footer">
          alpha.elohim.host &middot;
          <a href="/identity/recovery" style="color: inherit;">identity recovery</a>
        </span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'Retry-available state: the debounce cooldown has cleared. The button label changes ' +
          'from "Retry (cooling down…)" to "Try again"; the button becomes active (Vineyard green, ' +
          'not the muted stone). The trust-indicator remains quiet — the authority is still ' +
          'unresolved. One well-placed affordance, not a wall of buttons.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Peer-conductor offline — different trust mode, same offline posture
// ---------------------------------------------------------------------------

export const PeerConductorOffline: Story = {
  name: 'PeerConductorOffline',
  decorators: [
    (story: () => unknown) => html`
      <div
        data-theme="light"
        style="
          ${PORTAL_TOKENS_LIGHT}
          font-family: var(--el-font-ui);
          background: var(--el-ground);
          min-block-size: 100vh;
          color: var(--el-text-strong);
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => {
    const peerOfflineResolution: AuthorityResolution = {
      trustMode: 'peer-conductor',
      authority: { label: 'your conductor on this device' },
      flywheelHint: false,
      attestors: [
        { eprRef: 'epr:attestor:susan-qahal-elder-aleph', displayName: 'Susan Miller', role: 'qahal-elder' },
        { eprRef: 'epr:attestor:james-dowell-intimate', displayName: 'James Dowell', role: 'intimate-circle' },
        { eprRef: 'epr:attestor:marta-reyes-witness', displayName: 'Marta Reyes', role: 'recovery-witness' },
      ],
    };

    const peerTrustOfflineTokens = `
      --elohim-trust-bg:             color-mix(in srgb, var(--el-sky) 4%, transparent);
      --elohim-trust-fg:             var(--el-stone);
      --elohim-trust-host-accent:    color-mix(in srgb, var(--el-amber) 45%, transparent);
      --elohim-trust-peer-accent:    color-mix(in srgb, var(--el-sky) 35%, transparent);
      --elohim-trust-radius:         var(--el-radius-sm);
      --elohim-trust-padding-block:  0.25rem;
      --elohim-trust-padding-inline: 0.625rem;
    `;

    return html`
      <elohim-imagodei-portal-shell
        .authority=${peerOfflineResolution}
      >
        <div slot="header" style="
          ${peerTrustOfflineTokens}
          display: contents;
        ">
          <elohim-imagodei-trust-indicator
            trust-mode="peer-conductor"
            authority-label="your conductor on this device"
          ></elohim-imagodei-trust-indicator>
        </div>

        <p slot="primary" style="display: none;"></p>

        <div slot="error-region" role="alert" style="${ERROR_REGION_LIGHT}">
          <p style="
            font-family: var(--el-font-display);
            font-size: 1.125rem;
            font-weight: 500;
            color: var(--el-text);
            margin-block: 0 var(--el-space-sm);
            line-height: 1.35;
          ">
            Your conductor is not responding.
          </p>

          <p style="
            font-family: var(--el-font-body);
            font-size: 0.9375rem;
            color: var(--el-text);
            margin-block: 0 var(--el-space-md);
            line-height: 1.65;
          ">
            The conductor process on this device is unreachable. It may have
            stopped or the port may be blocked. Your data is safe.
          </p>

          <div style="
            display: flex;
            flex-direction: column;
            gap: var(--el-space-xs);
          ">
            <button
              type="button"
              disabled
              style="
                font-family: var(--el-font-ui);
                font-size: 0.9375rem;
                font-weight: 600;
                color: var(--el-linen);
                background: var(--el-stone);
                border: none;
                border-radius: var(--el-radius-md);
                padding: 0.625rem 1.25rem;
                cursor: not-allowed;
                opacity: 0.5;
                inline-size: fit-content;
              "
            >Retry (cooling down…)</button>

            <a
              href="/identity/recovery"
              style="
                font-family: var(--el-font-ui);
                font-size: 0.9375rem;
                color: var(--el-text);
                text-decoration: underline;
                text-underline-offset: 2px;
              "
            >Get help from Susan, James, or Marta</a>
          </div>
        </div>

        <span slot="footer">
          Your device &middot;
          <a href="/identity/recovery" style="color: inherit;">identity recovery</a>
        </span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'Peer-conductor offline: the trust-indicator shows ◇ "your conductor on this device" ' +
          'with a faint accent. The error copy changes: "the conductor process on this device is ' +
          'unreachable" — a more local explanation than the doorway-unreachable variant. ' +
          'The recovery link names the witnesses by first name: "Get help from Susan, James, ' +
          'or Marta." The same warm stillness, different infrastructure context.',
      },
    },
  },
};
