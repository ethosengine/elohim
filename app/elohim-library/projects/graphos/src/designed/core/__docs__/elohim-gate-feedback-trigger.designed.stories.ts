/**
 * Library B designed story — elohim-gate-feedback-trigger
 *
 * Binds the Elohim brand tokens to `<elohim-gate-feedback-trigger>` via
 * story-decorator overrides. The primitive itself is NEVER modified — binding
 * happens via `--elohim-gate-trigger-*` and `--elohim-gate-modal-*` CSS custom
 * properties mapped to `--el-*`.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Core/elohim-gate-feedback-trigger',
  parameters: {
    docs: {
      description: {
        component:
          'Library B — brand-bound view of `<elohim-gate-feedback-trigger>`. ' +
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
        display: flex;
        justify-content: flex-end;
        min-block-size: 200px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`<elohim-gate-feedback-trigger content-id="designed-content-1"></elohim-gate-feedback-trigger>`,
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
        display: flex;
        justify-content: flex-end;
        min-block-size: 200px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`<elohim-gate-feedback-trigger content-id="designed-content-2"></elohim-gate-feedback-trigger>`,
};
