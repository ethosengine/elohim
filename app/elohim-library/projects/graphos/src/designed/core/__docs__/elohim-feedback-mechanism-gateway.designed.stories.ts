/**
 * Library B designed story — elohim-feedback-mechanism-gateway
 *
 * Binds the Elohim brand tokens to `<elohim-feedback-mechanism-gateway>` via
 * story-decorator overrides. The primitive itself is NEVER modified — binding
 * happens via `--elohim-gateway-*` CSS custom properties mapped to `--el-*`.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import type { AccumulationStatus } from 'elohim-core';

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const SENSEMAKING: AccumulationStatus = {
  readyForSensemaking: true,
  controversyDetected: false,
  settled: false,
};

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Core/elohim-feedback-mechanism-gateway',
  parameters: {
    docs: {
      description: {
        component:
          'Library B — brand-bound view of `<elohim-feedback-mechanism-gateway>`. ' +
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
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-feedback-mechanism-gateway
      .selection=${{ level: 1, renderTarget: 'angular' }}
      .accumulationStatus=${SENSEMAKING}
    >
      <div slot="reactions" style="padding: 0.5rem; font-size: 0.875rem; color: var(--el-text);">
        [reactions slot]
      </div>
    </elohim-feedback-mechanism-gateway>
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
    <elohim-feedback-mechanism-gateway
      .selection=${{ level: 1, renderTarget: 'angular' }}
      .accumulationStatus=${SENSEMAKING}
    >
      <div slot="reactions" style="padding: 0.5rem; font-size: 0.875rem; color: var(--el-text);">
        [reactions slot]
      </div>
    </elohim-feedback-mechanism-gateway>
  `,
};
