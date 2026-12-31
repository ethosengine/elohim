/**
 * Library B designed story — elohim-content-analytics
 *
 * Binds the Elohim brand tokens to `<elohim-content-analytics>` via
 * story-decorator overrides. The primitive itself is NEVER modified — binding
 * happens via `--elohim-analytics-*` CSS custom properties mapped to `--el-*`.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import type { ContentAnalyticsMetrics } from 'elohim-core';

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const RICH_METRICS: ContentAnalyticsMetrics = {
  viewCount: 1_247,
  completionCount: 834,
  completionRate: 67,
};

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Core/elohim-content-analytics',
  parameters: {
    docs: {
      description: {
        component:
          'Library B — brand-bound view of `<elohim-content-analytics>`. ' +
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
        max-inline-size: 420px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () =>
    html`<elohim-content-analytics
      style="display: block; border-block-start: 2px solid var(--el-amber);"
      .metrics=${RICH_METRICS}
    ></elohim-content-analytics>`,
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
        max-inline-size: 420px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () =>
    html`<elohim-content-analytics
      style="display: block; border-block-start: 2px solid var(--el-amber);"
      .metrics=${RICH_METRICS}
    ></elohim-content-analytics>`,
};
