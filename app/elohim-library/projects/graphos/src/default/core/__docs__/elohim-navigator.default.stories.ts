/**
 * Library A default story — elohim-navigator
 *
 * Proves the element works as a blank-slate primitive: no brand tokens bound,
 * CSS system colors as defaults, override surface honest.
 *
 * <elohim-navigator> is the one top bar. Every place in the app wears it.
 * The host says which places exist and who is signed in; the bar asks for
 * everything else by event.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import {
  ELOHIM_IDENTITY_ROUTES,
  ELOHIM_PLACES,
  type ElohimNavigatorBannerItem,
} from 'elohim-core';

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

/** The shared lists every host passes; the element itself holds no address. */
const CONTEXT_APPS = [...ELOHIM_PLACES];
const IDENTITY_ROUTES = ELOHIM_IDENTITY_ROUTES;

const INFO_BANNER: ElohimNavigatorBannerItem = {
  id: 'system-notice-1',
  message: 'Protocol maintenance window tonight at 23:00 UTC.',
  severity: 'info',
};

const WARNING_BANNER: ElohimNavigatorBannerItem = {
  id: 'upgrade-notice-1',
  message: 'A new version of the protocol is available. Please restart your node.',
  severity: 'warning',
};

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Default/Core/elohim-navigator',
  parameters: {
    docs: {
      description: {
        component: `
\`<elohim-navigator>\` is the one top bar. It is a single row at every width.

In order: the home mark, the name of this place (press it for the other places),
search where a place has it, a status when something needs saying, then one control
for the person. Theme, language, account and sign-out are in that person's menu.

- Places come from the host as \`.contextApps\`; \`placesFrom(here)\` is the shared list, with the place you are in always on it. With none, the name is plain text.
- Identity pages come from the host as \`.identityRoutes\`; \`ELOHIM_IDENTITY_ROUTES\` is the shared set. A route left out has no item.
- \`context-label\` names a page that is in none of the places, such as "Account".
- \`skip-to\` is the id of the main region; the bar then starts with a skip link.
- Slots: \`status\` in the row, \`identity\` at the foot of the person's menu.

Destinations are real links. Each fires a cancelable \`navigate\`; a host with its own
router cancels it and routes. \`search\`, \`logout\` and \`banner-dismiss\` ask the host to act.

**Override surface:** \`--elohim-nav-*\`.
        `.trim(),
      },
    },
  },
};

export default meta;
type Story = StoryObj;

// ---------------------------------------------------------------------------
// Authenticated / unauthenticated
// ---------------------------------------------------------------------------

export const Authenticated: Story = {
  name: 'Authenticated',
  render: () => html`
    <elohim-navigator
      context="lamad"
      .contextApps=${CONTEXT_APPS}
      .identityRoutes=${IDENTITY_ROUTES}
      .isAuthenticated=${true}
      display-name="Alice"
      identifier="alice.pilot"
    ></elohim-navigator>
  `,
};

export const Unauthenticated: Story = {
  name: 'Unauthenticated',
  render: () => html`
    <elohim-navigator
      context="lamad"
      .contextApps=${CONTEXT_APPS}
      .identityRoutes=${IDENTITY_ROUTES}
      .isAuthenticated=${false}
    ></elohim-navigator>
  `,
  parameters: {
    docs: {
      description: { story: 'Nobody signed in: one "Sign in", and a person icon whose menu still holds theme and language.' },
    },
  },
};

// ---------------------------------------------------------------------------
// Context variants
// ---------------------------------------------------------------------------

export const ShefaContext: Story = {
  name: 'ShefaContext (active)',
  render: () => html`
    <elohim-navigator
      context="shefa"
      .contextApps=${CONTEXT_APPS}
      .identityRoutes=${IDENTITY_ROUTES}
      .isAuthenticated=${true}
      display-name="Bob"
    ></elohim-navigator>
  `,
};

export const WithSearch: Story = {
  name: 'WithSearch',
  render: () => html`
    <elohim-navigator
      context="lamad"
      show-search
      .contextApps=${CONTEXT_APPS}
      .identityRoutes=${IDENTITY_ROUTES}
      .isAuthenticated=${true}
      display-name="Carol"
    ></elohim-navigator>
  `,
};

// ---------------------------------------------------------------------------
// Banner notices
// ---------------------------------------------------------------------------

export const WithInfoBanner: Story = {
  name: 'WithInfoBanner',
  render: () => html`
    <elohim-navigator
      context="lamad"
      .contextApps=${CONTEXT_APPS}
      .banners=${[INFO_BANNER]}
    ></elohim-navigator>
  `,
};

export const WithWarningBanner: Story = {
  name: 'WithWarningBanner',
  render: () => html`
    <elohim-navigator
      context="lamad"
      .contextApps=${CONTEXT_APPS}
      .banners=${[WARNING_BANNER]}
    ></elohim-navigator>
  `,
};

export const WithMultipleBanners: Story = {
  name: 'WithMultipleBanners',
  render: () => html`
    <elohim-navigator
      context="lamad"
      .contextApps=${CONTEXT_APPS}
      .banners=${[INFO_BANNER, WARNING_BANNER]}
    ></elohim-navigator>
  `,
};

// ---------------------------------------------------------------------------
// Interactive
// ---------------------------------------------------------------------------

export const Interactive: Story = {
  name: 'Interactive (callbacks)',
  render: () => {
    const onNavigate = (route: string) =>
      // eslint-disable-next-line no-console
      console.log('navigate:', route);
    const onLogout = () =>
      // eslint-disable-next-line no-console
      console.log('logout');
    const onBannerDismiss = (id: string) =>
      // eslint-disable-next-line no-console
      console.log('banner-dismiss:', id);
    return html`
      <elohim-navigator
        context="lamad"
        show-search
        .contextApps=${CONTEXT_APPS}
        .identityRoutes=${IDENTITY_ROUTES}
        .isAuthenticated=${true}
        display-name="Dave"
        .banners=${[INFO_BANNER]}
        .onNavigate=${onNavigate}
        .onLogout=${onLogout}
        .onBannerDismiss=${onBannerDismiss}
      ></elohim-navigator>
    `;
  },
  parameters: {
    docs: {
      description: {
        story:
          'All callbacks wired — navigate, logout, banner-dismiss events are logged to the console.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Theme canaries
// ---------------------------------------------------------------------------

export const Dark: Story = {
  name: 'Dark',
  decorators: [
    story => html`
      <div style="background: #0d1117; color-scheme: dark;">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-navigator
      context="lamad"
      .contextApps=${CONTEXT_APPS}
      .identityRoutes=${IDENTITY_ROUTES}
      .isAuthenticated=${true}
      display-name="Alice"
    ></elohim-navigator>
  `,
};

export const RTLCanary: Story = {
  name: 'RTLCanary',
  decorators: [
    story => html`
      <div dir="rtl" lang="he">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-navigator
      context="lamad"
      .contextApps=${CONTEXT_APPS}
      .identityRoutes=${IDENTITY_ROUTES}
      .isAuthenticated=${true}
      display-name="עלי"
    ></elohim-navigator>
  `,
};

// ---------------------------------------------------------------------------
// Blank-slate and override-surface proofs
// ---------------------------------------------------------------------------

export const Unstyled: Story = {
  name: 'Unstyled (blank-slate proof)',
  decorators: [story => html`<div style="all: initial; display: block;">${story()}</div>`],
  render: () => html`<elohim-navigator context="lamad" .contextApps=${CONTEXT_APPS}></elohim-navigator>`,
  parameters: {
    docs: {
      description: {
        story: 'Wrapped in `style="all: initial;"`. Proves the nav renders with zero external tokens.',
      },
    },
  },
};

export const CustomTheme: Story = {
  name: 'CustomTheme (override-surface proof)',
  decorators: [
    story => html`
      <div
        style="
          --elohim-nav-bg: #0f172a;
          --elohim-nav-fg: #e2e8f0;
          --elohim-nav-border: 1px solid #334155;
          --elohim-nav-bubble-bg: #1e293b;
          --elohim-nav-bubble-fg: #f1f5f9;
          --elohim-nav-banner-info-bg: #1e3a8a;
          --elohim-nav-banner-info-fg: #dbeafe;
          --elohim-nav-tray-shadow: 0 4px 12px rgba(2, 6, 23, 0.6);
          font-family: ui-sans-serif, sans-serif;
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-navigator
      context="shefa"
      show-search
      .contextApps=${CONTEXT_APPS}
      .identityRoutes=${IDENTITY_ROUTES}
      .isAuthenticated=${true}
      display-name="Eve"
      .banners=${[INFO_BANNER]}
    ></elohim-navigator>
  `,
  parameters: {
    docs: {
      description: {
        story: 'Deliberately non-Elohim slate-blue theme. Proves the override surface is honest.',
      },
    },
  },
};
