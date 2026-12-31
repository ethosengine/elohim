/** Library A default story — elohim-card-grid, with nothing bound. */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

const NAMES = [
  'Dowell',
  'Hardin',
  'Okafor',
  'Reyes',
  'Lindqvist',
  'Mbeki',
  'Novak',
  'Tanaka',
  'Weiss',
  'Haddad',
];

const grid = (count: number) => html`
  <elohim-card-grid surface>
    ${NAMES.slice(0, count).map(
      name => html`
        <a href="#${name}">${name} household</a>
      `
    )}
  </elohim-card-grid>
`;

const meta: Meta = {
  title: 'Default/Core/elohim-card-grid',
  argTypes: { count: { control: { type: 'range', min: 1, max: 10 } } },
  args: { count: 5 },
  render: ({ count }) => grid(count as number),
  parameters: {
    docs: {
      description: {
        component:
          'Cards in even rows. The column count follows the width and the number of cards, so the last ' +
          'row never holds one card on its own. Drag `count` and the window width to see it choose. ' +
          'With `surface` plain children are drawn as cards; leave it off when each child draws its own.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Five: Story = {};

export const EveryCount: Story = {
  render: () => html`
    <div style="display: grid; gap: 2.5rem; max-inline-size: 60rem;">
      ${NAMES.map((_, i) => grid(i + 1))}
    </div>
  `,
};

export const Phone: Story = { globals: { viewport: { value: 'phone' } } };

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
      <elohim-card-grid surface>
        <a href="#a">משק בית דאוול</a>
        <a href="#b">משק בית הרדין</a>
        <a href="#c">משק בית אוקפור</a>
      </elohim-card-grid>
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
          --elohim-card-bg: #0b2447;
          --elohim-card-fg: #f5efe7;
          --elohim-card-border: 3px double #f0c05a;
          --elohim-card-radius: 0;
          --elohim-card-padding: 2rem 1rem;
          --elohim-card-grid-min: 10rem;
          --elohim-card-grid-gap: 0.5rem;
          font-family: ui-monospace, monospace;
        "
      >
        ${story()}
      </div>
    `,
  ],
};
