/**
 * Library B designed stories — elohim-page-header, elohim-subnav, elohim-card-grid
 *
 * The three are always met together, so they are shown together: this is how a
 * page is laid out below the top bar. Values come from projects/graphos/tokens.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

import { inBothThemes, inTheme } from '../../foundations/__docs__/theme-frame';

const header = html`
  <elohim-page-header>
    <a slot="back" href="#community" style="color: var(--el-link);">Community</a>
    <h1 slot="heading">Community directory</h1>
    <p slot="purpose">The people and households you share this commons with.</p>
  </elohim-page-header>
`;

const tabs = html`
  <elohim-subnav label="Show" tabs>
    <button type="button" role="tab" aria-selected="true">Everyone</button>
    <button type="button" role="tab" aria-selected="false">Households</button>
    <button type="button" role="tab" aria-selected="false">Groups</button>
  </elohim-subnav>
`;

const PLACES: [string, string][] = [
  ['Garden club', 'Plots, seed swaps and the watering rota for Hardin Street.'],
  ['Tool library', 'Ladders, a tile cutter and the good drill. Borrow and bring back.'],
  ['Tuesday supper', 'A shared table every week. Bring a dish or an extra chair.'],
  ['School run', 'Four households taking turns to walk the children in.'],
  ['Repair evening', 'Lamps, zips and bicycles, first Thursday of the month.'],
  ['Elders’ visits', 'Who is calling on whom, so nobody is missed.'],
  ['Reading circle', 'One chapter a week, with tea.'],
];

const cards = (count: number) => html`
  <elohim-card-grid surface role="list" style="--elohim-card-grid-min: 14rem;">
    ${PLACES.slice(0, count).map(
      ([name, about]) => html`
        <article role="listitem">
          <h3
            style="margin: 0 0 var(--el-space-xs); font: 600 1.125rem/1.3 var(--el-font-display); color: var(--el-text-strong);"
          >
            ${name}
          </h3>
          <p style="margin: 0;">${about}</p>
        </article>
      `
    )}
  </elohim-card-grid>
`;

const meta: Meta = {
  title: 'Designed/Core/page structure',
  parameters: {
    docs: {
      description: {
        component:
          '`elohim-page-header`, `elohim-subnav` and `elohim-card-grid`. One heading, one line of purpose, one row of ' +
          'places, then the cards. Headings are Fraunces; everything a person acts on is DM Sans.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const PageHeader: Story = {
  decorators: [inBothThemes],
  render: () => html`
    <elohim-page-header>
      <h1 slot="heading">What your household holds</h1>
      <p slot="purpose">Tools, rooms and time you keep, and what others may borrow.</p>
      <elohim-button slot="actions" variant="secondary">List something to share</elohim-button>
    </elohim-page-header>
    <elohim-page-header variant="section">
      <h2 slot="heading">Lent out this week</h2>
      <a slot="actions" href="#all" style="color: var(--el-link);">See everything lent</a>
    </elohim-page-header>
  `,
};

export const Row: Story = {
  decorators: [inBothThemes],
  render: () => html`
    <elohim-subnav label="Account">
      <a href="#security" aria-current="page">Security and sign-in</a>
      <a href="#details">Personal details</a>
      <a href="#data">Your data</a>
      <a href="#people">People and sharing</a>
      <a href="#apps">Connected apps</a>
    </elohim-subnav>
  `,
};

export const Column: Story = {
  decorators: [inBothThemes],
  render: () => html`
    <div style="max-inline-size: 15rem;">
      <elohim-subnav label="Household economy" orientation="vertical">
        <a href="#overview" aria-current="page">Overview</a>
        <a href="#resources">Resources</a>
        <a href="#devices">Devices</a>
        <h2>Your neighbors</h2>
        <a href="#cluster">Household devices</a>
        <a href="#peers">Who you are connected to</a>
        <a href="#reciprocity">Giving and receiving</a>
      </elohim-subnav>
    </div>
  `,
};

export const DirectoryPage: Story = {
  name: 'A whole page, light',
  decorators: [inTheme('light')],
  render: () => html`
    ${header}${tabs}
    <div style="block-size: var(--el-space-md);"></div>
    ${cards(7)}
  `,
};

export const DirectoryPageDark: Story = {
  ...DirectoryPage,
  name: 'A whole page, dark',
  decorators: [inTheme('dark')],
};

export const DirectoryPagePhone: Story = {
  ...DirectoryPage,
  name: 'A whole page, on a phone',
  render: () => html`
    ${header}${tabs}
    <div style="block-size: var(--el-space-md);"></div>
    ${cards(4)}
  `,
  globals: { viewport: { value: 'phone' } },
};

export const FourCards: Story = {
  name: 'Four cards: one row, or two by two',
  decorators: [inTheme('light')],
  render: () => cards(4),
};
