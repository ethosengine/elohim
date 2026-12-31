/**
 * Library B designed story — elohim-epr-popover
 *
 * `<elohim-epr-popover>` in the Elohim brand. The primitive itself is NEVER modified — binding happens via
 * `--elohim-epr-popover-*` and `--elohim-epr-*` CSS custom properties mapped
 * to `--el-*`.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import type { EprHead } from 'elohim-core';

// ---------------------------------------------------------------------------
// Fixture
// ---------------------------------------------------------------------------

const RICH_HEAD: EprHead = {
  version: 1,
  id: 'epr:shefa-stewardship-101',
  content: 'bafybeigdyrztm7vexample0000000000000000000000000000000000000000',
  lamad: {
    title: 'Stewardship 101 — Foundations',
    contentType: 'lesson',
    contentFormat: 'sophia-quiz-json',
    description: 'A foundational lesson on economic stewardship in the Elohim Protocol.',
    tags: ['shefa', 'stewardship', 'rea', 'foundations'],
  },
  shefa: {
    stewards: ['agent-alice-hash', 'agent-bob-hash'],
  },
  qahal: {
    reach: 'household',
    layer: 'constitutional',
  },
  relationships: [],
};

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Core/elohim-epr-popover',
  parameters: {
    docs: {
      description: {
        component:
          'Library B — brand-bound view of `<elohim-epr-popover>`. ' +
          'Colours come from projects/graphos/tokens; the story picks a theme.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Light: Story = {
  name: 'Light (Linen)',
  decorators: [
    story => html`
      <div data-theme="light" style="
        font-family: var(--el-font-ui);
        background: var(--el-ground);
        padding: 2rem;
        inline-size: 360px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-epr-popover
      .head=${RICH_HEAD}
      .visible=${true}
      route="/lamad/stewardship-101"
      style="position: relative; top: auto; left: auto;"
    ></elohim-epr-popover>
  `,
};

export const Dark: Story = {
  name: 'Dark (Night)',
  decorators: [
    story => html`
      <div data-theme="dark" style="
        font-family: var(--el-font-ui);
        background: var(--el-ground);
        color: var(--el-text);
        padding: 2rem;
        inline-size: 360px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-epr-popover
      .head=${RICH_HEAD}
      .visible=${true}
      route="/lamad/stewardship-101"
      style="position: relative; top: auto; left: auto;"
    ></elohim-epr-popover>
  `,
};
