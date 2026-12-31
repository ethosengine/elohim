/**
 * Library B designed stories — elohim-navigator
 *
 * The one top bar, as every place wears it. Values come from projects/graphos/tokens.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import { ELOHIM_IDENTITY_ROUTES, type ElohimContextApp, placesFrom } from 'elohim-core';

import { inBothThemes, inTheme } from '../../foundations/__docs__/theme-frame';

const bar = (context: ElohimContextApp, person: string, search = false) => html`
  <elohim-navigator
    context=${context}
    ?show-search=${search}
    .contextApps=${placesFrom(context)}
    .identityRoutes=${ELOHIM_IDENTITY_ROUTES}
    .isAuthenticated=${person !== ''}
    display-name=${person}
  ></elohim-navigator>
`;

const meta: Meta = {
  title: 'Designed/Core/elohim-navigator',
  parameters: {
    docs: {
      description: {
        component:
          'One quiet row at the top of every place: where you are, how to go elsewhere, and you. ' +
          'Anything that belongs to a single place sits once below it, in `<elohim-subnav>`.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const SignedIn: Story = {
  name: 'Someone signed in',
  decorators: [inBothThemes],
  render: () => bar('shefa', 'Jessica'),
};

export const Visitor: Story = {
  name: 'A visitor',
  decorators: [inBothThemes],
  render: () => bar('community', ''),
};

export const OwnPages: Story = {
  name: 'On the account pages',
  decorators: [inBothThemes],
  render: () => bar('account', 'Jessica'),
};

export const Light: Story = {
  name: 'With search (light)',
  decorators: [inTheme('light')],
  render: () => bar('lamad', 'Jessica', true),
};

export const Dark: Story = {
  name: 'With search (dark)',
  decorators: [inTheme('dark')],
  render: () => bar('lamad', 'Jessica', true),
};

export const Phone: Story = {
  name: 'On a phone',
  decorators: [inBothThemes],
  render: () => html`<div style="inline-size: 20rem;">${bar('lamad', '', true)}</div>`,
};

export const WithSections: Story = {
  name: 'With the pages of a place below it',
  decorators: [inTheme('light')],
  render: () => html`
    ${bar('community', 'Jessica')}
    <elohim-subnav label="Community" style="--elohim-subnav-inset: var(--elohim-nav-inset)">
      <a href="#overview" aria-current="page">Overview</a>
      <a href="#directory">Directory</a>
      <a href="#votes">Votes cast for you</a>
    </elohim-subnav>
  `,
};
