/** Library A default story — elohim-subnav, with nothing bound. */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

const account = (orientation: string) => html`
  <elohim-subnav label="Account" orientation=${orientation}>
    <a href="#security" aria-current="page">Security and sign-in</a>
    <a href="#details">Personal details</a>
    <a href="#data">Your data</a>
    <a href="#people">People and sharing</a>
    <a href="#apps">Connected apps</a>
  </elohim-subnav>
`;

/** The host owns which tab is selected; this is the least a host does. */
function select(event: Event): void {
  const pressed = event.target as HTMLElement;
  if (pressed.getAttribute('role') !== 'tab') return;
  pressed
    .parentElement!.querySelectorAll('[role="tab"]')
    .forEach(tab => tab.setAttribute('aria-selected', String(tab === pressed)));
}

const meta: Meta = {
  title: 'Default/Core/elohim-subnav',
  render: () => account('horizontal'),
  parameters: {
    docs: {
      description: {
        component:
          'The one row, or side column, of places within a pillar or page. Links are the host’s own; ' +
          '`aria-current="page"` marks where the person is and the row keeps it in view. ' +
          'With `tabs`, children are `role="tab"` buttons switching views, and arrow keys move between them.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Row: Story = {};

export const Column: Story = {
  render: () => html`
    <div style="max-inline-size: 16rem;">${account('vertical')}</div>
  `,
};

export const Tabs: Story = {
  render: () => html`
    <elohim-subnav label="Show" tabs @click=${select}>
      <button type="button" role="tab" aria-selected="true">Everyone</button>
      <button type="button" role="tab" aria-selected="false">Households</button>
      <button type="button" role="tab" aria-selected="false">Groups</button>
    </elohim-subnav>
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
    <div dir="rtl" lang="he" style="max-inline-size: 20rem;">
      <elohim-subnav label="חשבון">
        <a href="#security">אבטחה וכניסה</a>
        <a href="#details">פרטים אישיים</a>
        <a href="#data">המידע שלך</a>
        <a href="#people" aria-current="page">אנשים ושיתוף</a>
      </elohim-subnav>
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
          --elohim-subnav-fg: #c8d6ea;
          --elohim-subnav-current-fg: #0b2447;
          --elohim-subnav-current-bg: #f0c05a;
          --elohim-subnav-hover-bg: #17406d;
          --elohim-subnav-radius: 0;
          padding: 1rem;
          background: #0b2447;
          font-family: ui-monospace, monospace;
        "
      >
        ${story()}
      </div>
    `,
  ],
};
