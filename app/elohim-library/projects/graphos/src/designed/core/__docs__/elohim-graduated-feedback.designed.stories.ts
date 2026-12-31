/**
 * Library B designed story — elohim-graduated-feedback
 *
 * Binds the Elohim brand tokens to `<elohim-graduated-feedback>` via
 * story-decorator overrides. The primitive itself is NEVER modified — binding
 * happens via `--elohim-feedback-*` CSS custom properties mapped to `--el-*`.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Core/elohim-graduated-feedback',
  parameters: {
    docs: {
      description: {
        component:
          'Library B — brand-bound view of `<elohim-graduated-feedback>`. ' +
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
        padding: 1.5rem;
        max-inline-size: 500px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`<elohim-graduated-feedback context="usefulness"></elohim-graduated-feedback>`,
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
        max-inline-size: 500px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`<elohim-graduated-feedback context="usefulness"></elohim-graduated-feedback>`,
};

export const ProposalWithAggregates: Story = {
  name: 'Proposal + community distribution (Linen)',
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
    <elohim-graduated-feedback
      context="proposal"
      .totalResponses=${23}
      .distribution=${{
        Block: 1,
        Disagree: 3,
        Abstain: 4,
        Agree: 9,
        'Strongly Agree': 6,
      }}
    ></elohim-graduated-feedback>
  `,
};
