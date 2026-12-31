/** Library A default story — elohim-page-header, with nothing bound. */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

const directory = html`
  <elohim-page-header>
    <a slot="back" href="#community">Community</a>
    <h1 slot="heading">Community directory</h1>
    <p slot="purpose">The people and households you share this commons with.</p>
    <a slot="actions" href="#invite">Invite a neighbor</a>
  </elohim-page-header>
`;

const meta: Meta = {
  title: 'Default/Core/elohim-page-header',
  render: () => directory,
  parameters: {
    docs: {
      description: {
        component:
          'The name of a page or section, one plain line saying what it is for, and what you can do here. ' +
          'Everything is slotted, so the heading is a real h1 or h2 and links stay with the host router.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Page: Story = {};

export const HeadingOnly: Story = {
  render: () => html`
    <elohim-page-header><h1 slot="heading">Settings</h1></elohim-page-header>
  `,
};

export const Section: Story = {
  render: () => html`
    <elohim-page-header variant="section">
      <h2 slot="heading">Households</h2>
      <a slot="actions" href="#all">See all</a>
    </elohim-page-header>
  `,
};

export const Phone: Story = { globals: { viewport: { value: 'phone-small' } } };

export const Dark: Story = {
  decorators: [
    story => html`
      <div style="color-scheme: dark; background: Canvas; color: CanvasText;">${story()}</div>
    `,
  ],
};

export const RTLCanary: Story = {
  render: () => html`
    <div dir="rtl" lang="he">
      <elohim-page-header>
        <a slot="back" href="#community">קהילה</a>
        <h1 slot="heading">מדריך הקהילה</h1>
        <p slot="purpose">האנשים ומשקי הבית שאיתך בקהילה.</p>
        <a slot="actions" href="#invite">להזמין שכן</a>
      </elohim-page-header>
    </div>
  `,
};

export const Unstyled: Story = {
  name: 'Unstyled (blank-slate proof)',
  decorators: [
    story => html`
      <div style="all: initial;">${story()}</div>
    `,
  ],
};

export const CustomTheme: Story = {
  name: 'CustomTheme (override-surface proof)',
  decorators: [
    story => html`
      <div
        style="
          --elohim-page-header-fg: #f0c05a;
          --elohim-page-header-purpose-fg: #c8d6ea;
          --elohim-page-header-font: ui-monospace, monospace;
          --elohim-page-header-size: 1.5rem;
          padding: 1rem;
          background: #0b2447;
          color: #f5efe7;
        "
      >
        <style>
          .custom a {
            color: #f0c05a;
          }
        </style>
        <div class="custom">${story()}</div>
      </div>
    `,
  ],
};
