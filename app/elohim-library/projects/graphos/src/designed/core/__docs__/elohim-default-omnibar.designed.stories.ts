/**
 * Library B designed stories — elohim-default-omnibar
 *
 * The bar a bundle gets when it brings none of its own. Values come from
 * projects/graphos/tokens; the session cookie is the element's own source.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

import { inBothThemes, inTheme } from '../../foundations/__docs__/theme-frame';

/** The cookie is read when the element connects, so it is set as the story renders. */
function session(humanId: string | null): void {
  const value = encodeURIComponent(
    JSON.stringify({ humanId, capabilities: ['pilot'], reach: 'standard' })
  );
  document.cookie = humanId
    ? `elohim_session=${value}; path=/; SameSite=Lax`
    : 'elohim_session=; path=/; expires=Thu, 01 Jan 1970 00:00:00 GMT';
}

const omnibar = (humanId: string | null) => {
  session(humanId);
  return html`<elohim-default-omnibar></elohim-default-omnibar>`;
};

const meta: Meta = {
  title: 'Designed/Core/elohim-default-omnibar',
  parameters: {
    docs: {
      description: {
        component:
          'The way home, and the way to yourself. A bundle with its own bar never shows this one.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Visitor: Story = {
  name: 'A visitor',
  decorators: [inBothThemes],
  render: () => omnibar(null),
};

export const SignedIn: Story = {
  name: 'Someone signed in',
  decorators: [inBothThemes],
  render: () => omnibar('matthew.dowell'),
};

export const Light: Story = { decorators: [inTheme('light')], render: () => omnibar(null) };

export const Dark: Story = { decorators: [inTheme('dark')], render: () => omnibar(null) };

export const Hebrew: Story = {
  decorators: [inTheme('light')],
  render: () => html`<div dir="rtl" lang="he">${omnibar(null)}</div>`,
};
