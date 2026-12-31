/**
 * Library B designed story — elohim-icon, the icon catalogue
 *
 * Renders the mapping itself, not a copy of it: a concept added to `elohim-core/icons` appears
 * here, and a drawing the face lacks shows as an empty square.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import {
  ICON_CONCEPTS,
  ICON_GLYPHS,
  REACH_ICONS,
  REACTION_ICONS,
  type IconName,
} from 'elohim-core/icons';
import { html } from 'lit';

import 'elohim-core/register';

import { CONTENT_TYPE_ICONS } from '../../../../../../../lamad/src/app/utils/content-icons';

const meta: Meta = {
  title: 'Designed/Core/elohim-icon',
  parameters: {
    docs: {
      description: {
        component:
          'One drawing per idea, everywhere it appears. Prefer a concept to a drawing, so that ' +
          'changing the drawing changes it on every page.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

const words = (name: string) => name.replaceAll(/[-_]/g, ' ');

function sheet(icons: Readonly<Record<string, IconName>>) {
  return html`
    <ul
      style="display: grid; grid-template-columns: repeat(auto-fill, minmax(9rem, 1fr)); gap: 1.5rem 1rem; margin: 0; padding: 0; list-style: none"
    >
      ${Object.entries(icons).map(
        ([idea, name]) => html`
          <li style="display: grid; justify-items: center; gap: 0.5rem; text-align: center">
            <elohim-icon
              name=${name}
              style="--elohim-icon-size: 2rem; --elohim-icon-color: var(--el-accent-text)"
            ></elohim-icon>
            <span style="font-size: 0.875rem">${words(idea)}</span>
          </li>
        `
      )}
    </ul>
  `;
}

/** The same sheet on the light page and on the dark one. */
function onBothPages(icons: Readonly<Record<string, IconName>>) {
  return html`
    ${['light', 'dark'].map(
      theme => html`
        <div
          data-theme=${theme}
          style="background: var(--el-surface); color: var(--el-text); font-family: var(--el-font-ui); padding: 2rem"
        >
          ${sheet(icons)}
        </div>
      `
    )}
  `;
}

export const Concepts: Story = { render: () => onBothPages(ICON_CONCEPTS) };

export const ContentTypes: Story = { render: () => onBothPages(CONTENT_TYPE_ICONS) };

export const Reach: Story = { render: () => onBothPages(REACH_ICONS) };

export const Reactions: Story = { render: () => onBothPages(REACTION_ICONS) };

export const EveryDrawing: Story = {
  render: () => onBothPages(Object.fromEntries(ICON_GLYPHS.map(name => [name, name]))),
};
