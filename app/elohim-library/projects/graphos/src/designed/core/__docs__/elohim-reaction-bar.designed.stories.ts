/**
 * Library B designed story — elohim-reaction-bar
 *
 * `<elohim-reaction-bar>` in the Elohim brand. The primitive itself is NEVER modified — binding happens via
 * `--elohim-reaction-*` CSS custom properties mapped to `--el-*`.
 *
 * Sources of truth:
 *   1. Types — `ReactionConstraints`, `ReactionCount` from `elohim-core`.
 *   2. Manifest vocabulary — reaction types are protocol vocabulary.
 *   3. Brand tokens — projects/graphos/tokens, applied by .storybook/preview.ts.
 *      The story picks a theme with data-theme.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import type { ReactionConstraints } from 'elohim-core';

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Core/elohim-reaction-bar',
  parameters: {
    docs: {
      description: {
        component:
          'Library B — brand-bound view of `<elohim-reaction-bar>`. ' +
          'Colours come from projects/graphos/tokens; the story picks a theme.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

// ---------------------------------------------------------------------------
// Stories
// ---------------------------------------------------------------------------

export const Light: Story = {
  name: 'Light (Linen)',
  decorators: [
    story => html`
      <div data-theme="light" style="
        font-family: var(--el-font-ui);
        background: var(--el-ground);
        padding: 1.5rem;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-reaction-bar
      .showCounts=${true}
      .counts=${[{ type: 'moved', count: 14 }, { type: 'grateful', count: 7 }, { type: 'inspired', count: 22 }]}
      .userReactions=${['moved']}
    ></elohim-reaction-bar>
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
        padding: 1.5rem;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-reaction-bar
      .showCounts=${true}
      .counts=${[{ type: 'moved', count: 14 }, { type: 'grateful', count: 7 }]}
      .userReactions=${['grateful']}
    ></elohim-reaction-bar>
  `,
};

const MEDIATED_CONSTRAINTS: ReactionConstraints = {
  permittedTypes: ['moved', 'uncomfortable'],
  mediatedTypes: [
    {
      type: 'uncomfortable',
      constitutionalReasoning:
        'Expressing discomfort shapes the governance of this content. Proceed only if ' +
        'you can speak to why this content creates discomfort for you or others.',
      proceedBehavior: { visibleToOthers: true },
    },
  ],
};

export const MediatedLight: Story = {
  name: 'Mediated (terracotta register, Linen)',
  decorators: [
    story => html`
      <div data-theme="light" style="
        font-family: var(--el-font-ui);
        background: var(--el-ground);
        padding: 1.5rem;
        max-inline-size: 500px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <p style="font-size: 0.875rem; color: var(--el-text); margin: 0 0 0.5rem;">
      The mediated reaction carries the terracotta indicator — earthy caution, never
      alarm-red. Click "uncomfortable" to open the constitutional-reasoning dialog
      (mediation surface bound to linen/stone with a warm night scrim).
    </p>
    <elohim-reaction-bar .constraints=${MEDIATED_CONSTRAINTS}></elohim-reaction-bar>
  `,
};
