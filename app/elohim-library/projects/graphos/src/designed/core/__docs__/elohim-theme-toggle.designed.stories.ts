/**
 * Library B designed stories — elohim-theme-toggle
 *
 * For a page with no top bar. Everywhere else the choice is in the person's menu.
 * Values come from projects/graphos/tokens.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

import { inBothThemes, inTheme } from '../../foundations/__docs__/theme-frame';

const toggle = () => html`<elohim-theme-toggle></elohim-theme-toggle>`;

const meta: Meta = {
  title: 'Designed/Core/elohim-theme-toggle',
  parameters: {
    docs: {
      description: {
        component:
          'A lamp and a moon. Press to go from the device’s own setting to light, to dark, and back. ' +
          '"Auto" marks the first of the three.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Light: Story = { decorators: [inTheme('light')], render: toggle };

export const Dark: Story = { decorators: [inTheme('dark')], render: toggle };
