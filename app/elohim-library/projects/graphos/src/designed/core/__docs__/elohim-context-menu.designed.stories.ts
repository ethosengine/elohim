/**
 * Library B designed stories — elohim-context-menu
 *
 * What a link offers beyond being followed. Values come from projects/graphos/tokens.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import type { ContextMenuItem } from 'elohim-core';

import { inBothThemes, inTheme } from '../../foundations/__docs__/theme-frame';

const LINK_ITEMS: ContextMenuItem[] = [
  { id: 'open', label: 'Open' },
  { id: 'about', label: 'Who made this' },
  { id: 'copy', label: 'Copy link' },
];

const LESSON_ITEMS: ContextMenuItem[] = [
  { id: 'open', label: 'Open the lesson' },
  { id: 'practice', label: 'Practise', disabled: true },
  { id: 'copy', label: 'Copy link' },
];

const menu = (items: ContextMenuItem[]) => html`
  <elohim-context-menu .open=${true} .items=${items} style="position: static;"></elohim-context-menu>
`;

const meta: Meta = {
  title: 'Designed/Core/elohim-context-menu',
  parameters: {
    docs: {
      description: {
        component:
          'A small drawer beside the thing it belongs to: a few plain verbs, arrow keys to move, ' +
          'Escape to close. It opens in place, and only unfolds for people who have not asked for less motion.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Light: Story = { decorators: [inTheme('light')], render: () => menu(LINK_ITEMS) };

export const Dark: Story = { decorators: [inTheme('dark')], render: () => menu(LINK_ITEMS) };

export const WithDisabledItem: Story = {
  name: 'With something not possible yet',
  decorators: [inBothThemes],
  render: () => menu(LESSON_ITEMS),
};

export const Hebrew: Story = {
  decorators: [inTheme('light')],
  render: () => html`
    <div dir="rtl" lang="he">
      ${menu([
        { id: 'open', label: 'פתח' },
        { id: 'copy', label: 'העתק קישור' },
      ])}
    </div>
  `,
};

export const Interactive: Story = {
  name: 'Opened from a link',
  decorators: [inTheme('light')],
  render: () => html`
    <div style="position: relative; min-block-size: 12rem;">
      <button
        type="button"
        style="min-block-size: 44px; padding: 0; border: 0; background: none; font: inherit; color: var(--el-link); text-decoration: underline; cursor: pointer;"
        @click=${(e: Event) => {
          const target = (e.currentTarget as HTMLElement).nextElementSibling as HTMLElement & {
            open: boolean;
          };
          target.open = !target.open;
        }}
      >
        Bread for a crowd
      </button>
      <elohim-context-menu .items=${LINK_ITEMS}></elohim-context-menu>
    </div>
  `,
};
