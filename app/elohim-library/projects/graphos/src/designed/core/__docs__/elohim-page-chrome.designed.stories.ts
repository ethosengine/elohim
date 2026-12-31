/**
 * Library B designed stories — elohim-page-chrome
 *
 * The outermost wrapper of a bundle: one bar, then the page. Values come from
 * projects/graphos/tokens.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import { ELOHIM_IDENTITY_ROUTES, ELOHIM_PLACES } from 'elohim-core';

import { inBothThemes, inTheme } from '../../foundations/__docs__/theme-frame';

const page = (heading: string, words: string) => html`
  <section style="max-inline-size: 40rem; padding: var(--el-space-lg) var(--el-space-md);">
    <h1
      style="margin: 0 0 var(--el-space-sm); font: 600 1.75rem/1.25 var(--el-font-display); color: var(--el-text-strong);"
    >
      ${heading}
    </h1>
    <p style="margin: 0; font-family: var(--el-font-body); line-height: 1.7;">${words}</p>
  </section>
`;

const household = page(
  'Your household',
  'Three neighbours lent you a ladder, a tile cutter and an afternoon this month.'
);

const meta: Meta = {
  title: 'Designed/Core/elohim-page-chrome',
  parameters: {
    docs: {
      description: {
        component:
          'A page has one bar. With nothing said, that is `<elohim-default-omnibar>`. A bundle that ' +
          'brings its own puts it in the `omnibar` slot, or sets `own-bar` when the bar lives inside the app.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Light: Story = {
  name: 'The default bar (light)',
  decorators: [inTheme('light')],
  render: () => html`<elohim-page-chrome>${household}</elohim-page-chrome>`,
};

export const Dark: Story = {
  name: 'The default bar (dark)',
  decorators: [inTheme('dark')],
  render: () => html`<elohim-page-chrome>${household}</elohim-page-chrome>`,
};

export const OwnBar: Story = {
  name: 'An app with its own bar',
  decorators: [inBothThemes],
  render: () => html`
    <elohim-page-chrome own-bar>
      <elohim-navigator
        context="lamad"
        .contextApps=${[...ELOHIM_PLACES]}
        .identityRoutes=${ELOHIM_IDENTITY_ROUTES}
      ></elohim-navigator>
      <main>${page('Bread for a crowd', 'Start the evening before. The dough does the work while you sleep.')}</main>
    </elohim-page-chrome>
  `,
};

export const SlottedBar: Story = {
  name: 'A bar in the slot',
  decorators: [inTheme('light')],
  render: () => html`
    <elohim-page-chrome>
      <elohim-subnav slot="omnibar" label="Proposals">
        <a href="#open" aria-current="page">Open</a>
        <a href="#settled">Settled</a>
      </elohim-subnav>
      ${page('Open proposals', 'Moving Tuesday supper to six o’clock. Five of seven households agree.')}
    </elohim-page-chrome>
  `,
};

export const Hebrew: Story = {
  decorators: [inTheme('light')],
  render: () => html`
    <div dir="rtl" lang="he">
      <elohim-page-chrome>${page('הבית שלכם', 'שלושה שכנים השאילו לכם סולם החודש.')}</elohim-page-chrome>
    </div>
  `,
};
