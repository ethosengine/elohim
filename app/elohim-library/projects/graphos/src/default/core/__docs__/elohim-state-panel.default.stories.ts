/**
 * Library A default story — elohim-state-panel
 *
 * What a page or section shows when it has no content to show, with nothing
 * bound: system colors, inherited type, the element's own default words.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

const STATES = ['loading', 'empty', 'could-not-load', 'not-permitted', 'not-built'] as const;

const meta: Meta = {
  title: 'Default/Core/elohim-state-panel',
  argTypes: { state: { control: 'select', options: STATES }, compact: { control: 'boolean' } },
  args: { state: 'empty', compact: false },
  render: ({ state, compact }) => html`
    <elohim-state-panel state=${state} ?compact=${compact}></elohim-state-panel>
  `,
  parameters: {
    docs: {
      description: {
        component: `
Five states a person must be able to tell apart: still loading, nothing here,
could not load, not open to you, not built yet. Leave a slot out and the element
supplies plain words. Only \`could-not-load\` offers "Try again" (the \`retry\` event).

When one place moves between states, keep one panel and change \`state\`, so the
live region announces it.
        `.trim(),
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Loading: Story = { args: { state: 'loading' } };
export const Empty: Story = { args: { state: 'empty' } };
export const CouldNotLoad: Story = { args: { state: 'could-not-load' } };
export const NotPermitted: Story = { args: { state: 'not-permitted' } };
export const NotBuilt: Story = { args: { state: 'not-built' } };

export const PageWords: Story = {
  render: () => html`
    <elohim-state-panel state="empty">
      <h2 slot="heading">No gatherings planned</h2>
      <p>When your household or a group plans one, it appears here.</p>
      <a slot="action" href="#plan">Plan a gathering</a>
      <a slot="action" href="#groups">See the groups</a>
    </elohim-state-panel>
  `,
};

export const Compact: Story = {
  render: () => html`
    <div style="display: grid; gap: 1rem; max-inline-size: 24rem;">
      ${STATES.map(
        state => html`
          <elohim-state-panel compact state=${state}></elohim-state-panel>
        `
      )}
    </div>
  `,
};

export const Dark: Story = {
  args: { state: 'could-not-load' },
  decorators: [
    story => html`
      <div style="color-scheme: dark; background: Canvas; color: CanvasText;">${story()}</div>
    `,
  ],
};

export const RTLCanary: Story = {
  render: () => html`
    <div dir="rtl" lang="he">
      <elohim-state-panel compact state="empty">
        <p slot="heading">אין מפגשים מתוכננים</p>
        <p>כשמשק הבית שלך יתכנן מפגש, הוא יופיע כאן.</p>
        <a slot="action" href="#plan">לתכנן מפגש</a>
      </elohim-state-panel>
    </div>
  `,
};

export const Unstyled: Story = {
  name: 'Unstyled (blank-slate proof)',
  args: { state: 'could-not-load' },
  decorators: [
    story => html`
      <div style="all: initial;">${story()}</div>
    `,
  ],
};

export const CustomTheme: Story = {
  name: 'CustomTheme (override-surface proof)',
  args: { state: 'could-not-load' },
  decorators: [
    story => html`
      <div
        style="
          --elohim-state-bg: #0b2447;
          --elohim-state-fg: #f5efe7;
          --elohim-state-body-fg: #c8d6ea;
          --elohim-state-border: 3px double #f0c05a;
          --elohim-state-radius: 0;
          --elohim-state-node: #f0c05a;
          --elohim-state-line: #7fa3d1;
          --elohim-state-action-bg: #f0c05a;
          --elohim-state-action-fg: #0b2447;
          --elohim-state-action-radius: 0;
          font-family: ui-monospace, monospace;
        "
      >
        ${story()}
      </div>
    `,
  ],
};
