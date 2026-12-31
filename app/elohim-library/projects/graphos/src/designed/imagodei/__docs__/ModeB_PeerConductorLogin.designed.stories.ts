/**
 * Library B designed story — ModeB_PeerConductorLogin
 *
 * Scene: Matthew has graduated from doorway-host to peer-conductor. Alpha.elohim.host
 * is still present as the network ingress point — it routes requests to his conductor
 * — but his keys live on his own device. The trust-indicator reflects this: peer-
 * conductor mode, with the addendum "alpha.elohim.host is helping with ingress."
 *
 * The attestor-row is populated with his community witnesses: Susan (qahal-elder),
 * James (intimate-circle), and Marta (recovery-witness). These neighbors have his
 * back — the social trust model is visible, not buried in settings.
 *
 * The login-card renders the peer-conductor copy: "Unlock your conductor."
 *
 * Sources of truth (per elohim-library/CLAUDE.md):
 *   1. Types — AuthorityResolution, AttestorRef, OAuthProviderRef from elohim-imagodei.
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
  OAuthProviderRef,
} from 'elohim-imagodei';

// ---------------------------------------------------------------------------
// Brand token declaration — graphos design spec §14
// ---------------------------------------------------------------------------

// Portal-shell — light mode
const PORTAL_TOKENS_LIGHT = `
  --elohim-portal-padding:      var(--el-space-xl);
`;

// Trust-indicator — peer-conductor; sky-blue accent for peer mode
const TRUST_TOKENS_LIGHT = `
  --elohim-trust-bg:             color-mix(in srgb, var(--el-sky) 8%, transparent);
  --elohim-trust-padding-block:  0.25rem;
  --elohim-trust-padding-inline: 0.625rem;
`;

// Login-card — warm earth forms; terracotta submit button
const LOGIN_TOKENS_LIGHT = `
  --elohim-login-bg:             transparent;
`;

// Attestor-row — warm ring, overlapping chips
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

/**
 * Matthew's aleph-household witnesses. These three neighbors carry his community
 * attestation — they are the social substrate of his security model. Not abstract
 * "contacts" or "friends": each has a named role in the protocol covenant.
 */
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
 * Peer-conductor authority resolution. Alpha.elohim.host acts as network ingress
 * but Matthew's keys are on his own device. Flywheel hint is false — he has
 * already graduated.
 */
const peerConductorResolution: AuthorityResolution = {
  trustMode: 'peer-conductor',
  authority: { label: 'your conductor — alpha.elohim.host is helping with ingress' },
  flywheelHint: false,
  attestors: [susanElder, jamesCircle, martaWitness],
};

const atprotoProvider: OAuthProviderRef = {
  id: 'atproto',
  displayName: 'AT Protocol (Bluesky)',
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
  title: 'Designed/Imagodei/ModeB_PeerConductorLogin',
  parameters: {
    docs: {
      description: {
        component: `
**Unlock your conductor.**

Matthew has graduated from doorway-host to peer-conductor. His keys live on his
own device; alpha.elohim.host routes network ingress but does not hold his credentials.

The trust-indicator carries the peer-conductor glyph (◇) in sky-blue — a cooler accent
than the Harvest Gold of doorway-host mode, signaling a different relationship to the
commons infrastructure. The addendum "alpha.elohim.host is helping with ingress" names
the doorway's limited but honest role.

The attestor-row is populated: Susan (qahal-elder), James (intimate-circle), Marta
(recovery-witness). Three people from Matthew's aleph-household qahal who can vouch
for him. Social trust is visible at the point of entry — not buried in a "security"
settings tab.

The login-card uses peer-conductor copy: "Unlock your conductor."

Library B — primitive untouched; tokens from projects/graphos/tokens.
        `.trim(),
      },
    },
  },
};

export default meta;
type Story = StoryObj;

// ---------------------------------------------------------------------------
// Default — graduated household, login step
// ---------------------------------------------------------------------------

export const Default: Story = {
  name: 'Default (graduated peer)',
  decorators: [lightDecorator],
  render: () => {
    return html`
      <elohim-imagodei-portal-shell
        .authority=${peerConductorResolution}
        step="login"
      >
        <elohim-imagodei-trust-indicator
          slot="header"
          trust-mode="peer-conductor"
          authority-label="your conductor — alpha.elohim.host is helping with ingress"
        ></elohim-imagodei-trust-indicator>

        <elohim-imagodei-login-card
          slot="primary"
          remembered-identifier="matthew@alpha.elohim.host"
          trust-mode="peer-conductor"
          allow-password
          .oauthProviders=${[atprotoProvider]}
        ></elohim-imagodei-login-card>

        <span slot="footer">
          Unlocking your conductor at alpha.elohim.host &middot;
          <a href="/identity/recovery" style="color: inherit;">need your recovery witnesses?</a>
        </span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'Graduated household — Mode B, peer-conductor via alpha.elohim.host ingress. ' +
          'The ◇ glyph in sky-blue is the peer-conductor signal. Susan, James, ' +
          'and Marta appear in the attestor-row — their presence communicates "your neighbors ' +
          'are part of how you recover if something goes wrong," not as a technical footnote ' +
          'but as visible social infrastructure. Login-card copy: "Unlock your conductor."',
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
        .authority=${peerConductorResolution}
        step="login"
      >
        <elohim-imagodei-trust-indicator
          slot="header"
          trust-mode="peer-conductor"
          authority-label="your conductor — alpha.elohim.host is helping with ingress"
        ></elohim-imagodei-trust-indicator>

        <elohim-imagodei-login-card
          slot="primary"
          remembered-identifier="matthew@alpha.elohim.host"
          trust-mode="peer-conductor"
          allow-password
          .oauthProviders=${[atprotoProvider]}
        ></elohim-imagodei-login-card>

        <span slot="footer">
          Unlocking your conductor at alpha.elohim.host &middot;
          <a href="/identity/recovery" style="color: inherit;">need your recovery witnesses?</a>
        </span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'Dark / constellation register. The sky-blue peer-conductor accent in dark ' +
          'mode reads as starlight seen through high atmosphere — the same warmth as the light ' +
          'theme but pitched against the Deep Sky background. Vineyard green for the submit ' +
          'button anchors the earth-tone register even in dark mode.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// With-error state (credential failure)
// ---------------------------------------------------------------------------

export const WithCredentialError: Story = {
  name: 'WithCredentialError',
  decorators: [lightDecorator],
  render: () => {
    const el = html`
      <elohim-imagodei-portal-shell
        .authority=${peerConductorResolution}
        step="login"
      >
        <elohim-imagodei-trust-indicator
          slot="header"
          trust-mode="peer-conductor"
          authority-label="your conductor — alpha.elohim.host is helping with ingress"
        ></elohim-imagodei-trust-indicator>

        <elohim-imagodei-login-card
          id="mode-b-login-card-err"
          slot="primary"
          remembered-identifier="matthew@alpha.elohim.host"
          trust-mode="peer-conductor"
          allow-password
        ></elohim-imagodei-login-card>

        <span slot="footer">
          Unlocking your conductor at alpha.elohim.host &middot;
          <a href="/identity/recovery" style="color: inherit;">need your recovery witnesses?</a>
        </span>
      </elohim-imagodei-portal-shell>
    `;
    setTimeout(() => {
      const card = document.getElementById('mode-b-login-card-err');
      if (card && 'setError' in card) {
        (card as unknown as { setError: (msg: string) => void }).setError(
          'conductor key did not match — check your passphrase and try again, or ask Susan, James, or Marta for recovery help'
        );
      }
    }, 50);
    return el;
  },
  parameters: {
    docs: {
      description: {
        story:
          'Credential error state: the conductor rejected the passphrase. The error message ' +
          'names the recovery witnesses by first name — "Susan, James, or Marta" — because ' +
          'the protocol knows who they are. This is the "grandma standard" for recovery: ' +
          '"log in with help from your people." Clay signals caution without aggression.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// RTL canary — Hebrew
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
        .authority=${peerConductorResolution}
        step="login"
      >
        <elohim-imagodei-trust-indicator
          slot="header"
          trust-mode="peer-conductor"
          authority-label="your conductor — alpha.elohim.host is helping with ingress"
        ></elohim-imagodei-trust-indicator>

        <elohim-imagodei-login-card
          slot="primary"
          remembered-identifier="matthew@alpha.elohim.host"
          trust-mode="peer-conductor"
          allow-password
        ></elohim-imagodei-login-card>

        <span slot="footer">alpha.elohim.host &middot; commons</span>
      </elohim-imagodei-portal-shell>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'RTL canary — he-IL locale. The attestor-row mirrors: the first chip (Susan, qahal-elder) ' +
          'appears at inline-start for RTL. The trust-indicator ◇ glyph is at inline-start of the chip. ' +
          'The login-card input label reads right-to-left. Logical properties carry the layout mirror.',
      },
    },
  },
};
