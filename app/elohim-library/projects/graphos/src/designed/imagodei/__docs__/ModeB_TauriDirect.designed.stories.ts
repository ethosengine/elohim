/**
 * Library B designed story — ModeB_TauriDirect
 *
 * Scene: Same household as ModeB_PeerConductorLogin — Matthew's graduated
 * conductor. But here there is no doorway in the picture. The conductor runs
 * directly on this device (Tauri desktop shell). The trust-indicator reads
 * "Your conductor on this device" — no ingress addendum because there is no
 * doorway involved.
 *
 * This composition demonstrates the "same portal, no doorway" property: the
 * visual and interaction contract is identical to the peer-conductor-via-doorway
 * scene, but the authority label communicates a different operational reality.
 * The household does not need to understand the difference technically — the
 * label surfaces it plainly.
 *
 * The attestor-row is populated identically: Susan, James, Marta. Social trust
 * is not a doorway function; it belongs to the qahal regardless of infrastructure.
 *
 * Sources of truth (per elohim-library/CLAUDE.md):
 *   1. Types — AuthorityResolution, AttestorRef from elohim-imagodei.
 *   2. Manifest vocabulary — imagodei domain; peer-conductor trust mode.
 *   3. Brand tokens — projects/graphos/tokens, applied by .storybook/preview.ts.
 *      The story picks a theme with data-theme.
 *
 * Library B boundary: NEVER modifies any primitive's CSS, JSDoc, or tag name.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-imagodei/register';

import type {
  AuthorityResolution,
  AttestorRef,
} from 'elohim-imagodei';

// ---------------------------------------------------------------------------
// Brand token declaration — graphos design spec §14
// ---------------------------------------------------------------------------

// Portal-shell — light mode
const PORTAL_TOKENS_LIGHT = `
  --elohim-portal-padding:      var(--el-space-xl);
`;

// Trust-indicator — peer-conductor direct; sky-blue, no doorway annotation
const TRUST_TOKENS_LIGHT = `
  --elohim-trust-bg:             color-mix(in srgb, var(--el-sky) 8%, transparent);
  --elohim-trust-padding-block:  0.25rem;
  --elohim-trust-padding-inline: 0.625rem;
`;

// Login-card — earth tones, Vineyard green submit
const LOGIN_TOKENS_LIGHT = `
  --elohim-login-bg:             transparent;
`;

// Attestor-row
const ATTESTOR_TOKENS_LIGHT = `
  --elohim-attestor-avatar-size:     32px;
  --elohim-attestor-gap:             -6px;
  --elohim-attestor-overflow-opacity: 0.75;
`;

// Dark mode
const PORTAL_TOKENS_DARK = `
  --elohim-portal-padding:      var(--el-space-xl);
`;

const TRUST_TOKENS_DARK = `
  --elohim-trust-bg:             color-mix(in srgb, var(--el-sky) 10%, transparent);
  --elohim-trust-padding-block:  0.25rem;
  --elohim-trust-padding-inline: 0.625rem;
`;

const LOGIN_TOKENS_DARK = `
  --elohim-login-bg:             transparent;
`;

const ATTESTOR_TOKENS_DARK = `
  --elohim-attestor-avatar-size:     32px;
  --elohim-attestor-gap:             -6px;
  --elohim-attestor-overflow-opacity: 0.75;
`;

// ---------------------------------------------------------------------------
// Fixtures — realistic protocol vocabulary
// ---------------------------------------------------------------------------

const susanElder: AttestorRef = {
  eprRef: 'epr:attestor:susan-qahal-elder-aleph',
  displayName: 'Susan Miller',
  role: 'qahal-elder',
};

const jamesCircle: AttestorRef = {
  eprRef: 'epr:attestor:james-dowell-intimate',
  displayName: 'James Dowell',
  role: 'intimate-circle',
};

const martaWitness: AttestorRef = {
  eprRef: 'epr:attestor:marta-reyes-witness',
  displayName: 'Marta Reyes',
  role: 'recovery-witness',
};

/**
 * Tauri-direct peer-conductor resolution. No doorway in the picture — the
 * conductor lives on THIS device. Flywheel hint is false (already graduated).
 * Authority label is plain: "your conductor on this device."
 */
const tauriDirectResolution: AuthorityResolution = {
  trustMode: 'peer-conductor',
  authority: { label: 'your conductor on this device' },
  flywheelHint: false,
  attestors: [susanElder, jamesCircle, martaWitness],
};

// ---------------------------------------------------------------------------
// Decorators
// ---------------------------------------------------------------------------

function lightDecorator(story: () => unknown) {
  return html`
    <div
      data-theme="light"
      style="
        ${PORTAL_TOKENS_LIGHT}
        ${TRUST_TOKENS_LIGHT}
        ${LOGIN_TOKENS_LIGHT}
        ${ATTESTOR_TOKENS_LIGHT}
        font-family: var(--el-font-ui);
        background: var(--el-ground);
        min-block-size: 100vh;
        color: var(--el-text-strong);
      "
    >
      ${story()}
    </div>
  `;
}

function darkDecorator(story: () => unknown) {
  return html`
    <div
      data-theme="dark"
      style="
        ${PORTAL_TOKENS_DARK}
        ${TRUST_TOKENS_DARK}
        ${LOGIN_TOKENS_DARK}
        ${ATTESTOR_TOKENS_DARK}
        font-family: var(--el-font-ui);
        background: var(--el-ground);
        min-block-size: 100vh;
        color: var(--el-text);
      "
    >
      ${story()}
    </div>
  `;
}

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Imagodei/ModeB_TauriDirect',
  parameters: {
    docs: {
      description: {
        component: `
**Your conductor on this device.**

Same graduated household as ModeB_PeerConductorLogin, but running in the Tauri
desktop shell. The conductor runs locally — no doorway in the network path. The
trust-indicator reads "Your conductor on this device" with no ingress addendum,
because there is no ingress helper in this deployment context.

The portal, the form, the attestor-row, and the login-card are identical to the
doorway-ingress variant. This composition proves the "same portal, no doorway"
property: the UI contract is stable across deployment contexts; only the authority
label changes to reflect the actual infrastructure reality.

Susan, James, and Marta appear in the attestor-row regardless of infrastructure.
Social trust is a qahal relationship, not a doorway feature.

Library B — primitive untouched; tokens from projects/graphos/tokens.
        `.trim(),
      },
    },
  },
};

export default meta;
type Story = StoryObj;

// ---------------------------------------------------------------------------
// Default — Tauri direct login, peer-conductor
// ---------------------------------------------------------------------------

export const Default: Story = {
  name: 'Default (Tauri direct)',
  decorators: [lightDecorator],
  render: () => {
    return html`
      <elohim-imagodei-portal-shell
        .authority=${tauriDirectResolution}
        step="login"
      >
        <elohim-imagodei-trust-indicator
          slot="header"
          trust-mode="peer-conductor"
          authority-label="your conductor on this device"
        ></elohim-imagodei-trust-indicator>

        <elohim-imagodei-login-card
          slot="primary"
          remembered-identifier="matthew@alpha.elohim.host"
          trust-mode="peer-conductor"
          allow-password
        >
          <div slot="unlock-prompt" style="
            padding: var(--el-space-sm);
            border: 1px solid var(--el-border);
            border-radius: var(--el-radius-md);
            font-size: 0.875rem;
            color: var(--el-text);
            background: var(--el-ground);
            margin-block-end: var(--el-space-xs);
          ">
            <strong style="color: var(--el-green-deep);">Biometric unlock available.</strong>
            Use your fingerprint to unlock without a passphrase.
            <br>
            <button
              type="button"
              style="
                margin-block-start: var(--el-space-xs);
                font-family: var(--el-font-ui);
                font-size: 0.875rem;
                color: var(--el-green-deep);
                background: transparent;
                border: 1px solid var(--el-green-deep);
                border-radius: var(--el-radius-sm);
                padding: 0.25rem 0.75rem;
                cursor: pointer;
              "
            >Use biometrics</button>
          </div>
        </elohim-imagodei-login-card>

        <span slot="footer">
          Running on this device &middot;
          <a href="/identity/recovery" style="color: inherit;">need your recovery witnesses?</a>
        </span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'Tauri direct — the conductor is local, no doorway present. The trust-indicator ' +
          'shows ◇ "Your conductor on this device" — a clean peer-conductor claim with no ' +
          'ingress addendum. The unlock-prompt slot carries a biometric affordance from the ' +
          'Tauri shell. Same attestor-row (Susan, James, Marta) as the doorway-ingress scene ' +
          '— social trust persists across deployment contexts.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Dark theme
// ---------------------------------------------------------------------------

export const Dark: Story = {
  name: 'Dark (constellation)',
  decorators: [darkDecorator],
  render: () => {
    return html`
      <elohim-imagodei-portal-shell
        .authority=${tauriDirectResolution}
        step="login"
      >
        <elohim-imagodei-trust-indicator
          slot="header"
          trust-mode="peer-conductor"
          authority-label="your conductor on this device"
        ></elohim-imagodei-trust-indicator>

        <elohim-imagodei-login-card
          slot="primary"
          remembered-identifier="matthew@alpha.elohim.host"
          trust-mode="peer-conductor"
          allow-password
        ></elohim-imagodei-login-card>

        <span slot="footer">
          Running on this device &middot;
          <a href="/identity/recovery" style="color: inherit;">need your recovery witnesses?</a>
        </span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'Dark / constellation register. The trust-indicator ◇ in sky-blue on Deep Sky ' +
          'background reads with calm authority — no urgency, no drama. The attestors\' ' +
          'avatar chips use Vineyard green backgrounds on Deep Sky rings: ' +
          'a quiet signal that your people are here.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Side-by-side comparison: Tauri-direct vs doorway-ingress
// ---------------------------------------------------------------------------

export const SideBySideComparison: Story = {
  name: 'SideBySide (Tauri vs doorway)',
  decorators: [
    (story: () => unknown) => html`
      <div
        data-theme="light"
        style="
          font-family: var(--el-font-ui);
          background: var(--el-ground);
          padding: var(--el-space-lg);
          display: flex;
          flex-wrap: wrap;
          gap: var(--el-space-lg);
          align-items: flex-start;
          color: var(--el-text-strong);
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <div style="flex: 1; min-inline-size: 320px;">
      <p style="
        font-family: var(--el-font-body);
        font-size: 0.8125rem;
        color: var(--el-text);
        margin-block: 0 var(--el-space-xs);
        font-weight: 500;
      ">Tauri direct (no doorway)</p>

      <div style="
        ${PORTAL_TOKENS_LIGHT}
        ${TRUST_TOKENS_LIGHT}
        ${LOGIN_TOKENS_LIGHT}
        ${ATTESTOR_TOKENS_LIGHT}
        background: var(--el-surface);
        border-radius: var(--el-radius-lg);
        padding: var(--el-space-lg);
        box-shadow: var(--el-shadow-soft);
      ">
        <elohim-imagodei-trust-indicator
          trust-mode="peer-conductor"
          authority-label="your conductor on this device"
        ></elohim-imagodei-trust-indicator>
        <div style="margin-block-start: var(--el-space-sm); font-size: 0.9rem; color: var(--el-text);">
          No ingress addendum — conductor is purely local.
        </div>
      </div>
    </div>

    <div style="flex: 1; min-inline-size: 320px;">
      <p style="
        font-family: var(--el-font-body);
        font-size: 0.8125rem;
        color: var(--el-text);
        margin-block: 0 var(--el-space-xs);
        font-weight: 500;
      ">Via doorway ingress</p>

      <div style="
        ${PORTAL_TOKENS_LIGHT}
        ${TRUST_TOKENS_LIGHT}
        ${LOGIN_TOKENS_LIGHT}
        ${ATTESTOR_TOKENS_LIGHT}
        background: var(--el-surface);
        border-radius: var(--el-radius-lg);
        padding: var(--el-space-lg);
        box-shadow: var(--el-shadow-soft);
      ">
        <elohim-imagodei-trust-indicator
          trust-mode="peer-conductor"
          authority-label="your conductor — alpha.elohim.host is helping with ingress"
        ></elohim-imagodei-trust-indicator>
        <div style="margin-block-start: var(--el-space-sm); font-size: 0.9rem; color: var(--el-text);">
          Ingress addendum names alpha.elohim.host's limited role.
        </div>
      </div>
    </div>
  `,
  parameters: {
    docs: {
      description: {
        story:
          'Trust-indicator comparison: same peer-conductor mode, two different deployment ' +
          'contexts. The ◇ glyph is identical; the authority label is the only difference. ' +
          '"Same portal, no doorway" — the household experiences the same credential surface ' +
          'in both contexts. The label communicates operational reality without requiring the ' +
          'household to understand infrastructure.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// RTL canary
// ---------------------------------------------------------------------------

export const Hebrew: Story = {
  name: 'Hebrew (RTL canary)',
  decorators: [
    (story: () => unknown) => html`
      <div
        dir="rtl"
        lang="he"
        data-theme="light"
        style="
          ${PORTAL_TOKENS_LIGHT}
          ${TRUST_TOKENS_LIGHT}
          ${LOGIN_TOKENS_LIGHT}
          ${ATTESTOR_TOKENS_LIGHT}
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
        .authority=${tauriDirectResolution}
        step="login"
      >
        <elohim-imagodei-trust-indicator
          slot="header"
          trust-mode="peer-conductor"
          authority-label="your conductor on this device"
        ></elohim-imagodei-trust-indicator>

        <elohim-imagodei-login-card
          slot="primary"
          remembered-identifier="matthew@alpha.elohim.host"
          trust-mode="peer-conductor"
          allow-password
        ></elohim-imagodei-login-card>

        <span slot="footer">Running on this device &middot; commons</span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'RTL canary — he-IL locale, Tauri-direct context. The authority label "your conductor ' +
          'on this device" should render right-to-left in the trust-indicator chip. The attestor-row ' +
          'mirrors; the login-card input label reads RTL. No ingress addendum to complicate the ' +
          'label reversal.',
      },
    },
  },
};
