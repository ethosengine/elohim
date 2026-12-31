/**
 * Library B designed story — elohim-epr-relationships-panel
 *
 * Binds the Elohim brand tokens to `<elohim-epr-relationships-panel>` via
 * story-decorator overrides. The primitive itself is NEVER modified — binding
 * happens via `--elohim-epr-panel-*` CSS custom properties mapped to `--el-*`.
 *
 * Sources of truth:
 *   1. Types — `EprRelationship` from `elohim-core`.
 *   2. Manifest vocabulary — relationship types PREREQUISITE, TEACHES, CONTAINS,
 *      REFERENCES are the protocol vocabulary declared in the lamad manifest.
 *   3. Brand tokens — projects/graphos/tokens, applied by .storybook/preview.ts.
 *      The story picks a theme with data-theme.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import type { EprRelationship } from 'elohim-core';

// ---------------------------------------------------------------------------
// Fixtures
// ---------------------------------------------------------------------------

const RELATIONSHIPS: EprRelationship[] = [
  { type: 'PREREQUISITE', target: 'epr:foundations-of-shefa', label: 'Foundations of Shefa' },
  { type: 'PREREQUISITE', target: 'epr:intro-to-rea', label: 'Introduction to REA' },
  { type: 'TEACHES', target: 'epr:household-budgeting', label: 'Household Budgeting' },
  { type: 'TEACHES', target: 'epr:stewardship-basics', label: 'Stewardship Basics' },
  { type: 'CONTAINS', target: 'epr:quiz-shefa-1', label: 'Shefa Quiz #1' },
  { type: 'REFERENCES', target: 'epr:glossary-rea', label: 'REA Glossary' },
];

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Core/elohim-epr-relationships-panel',
  parameters: {
    docs: {
      description: {
        component:
          'Library B — brand-bound view of `<elohim-epr-relationships-panel>`. ' +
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
        padding: var(--el-space-md);
        max-inline-size: 640px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-epr-relationships-panel .relationships=${RELATIONSHIPS}></elohim-epr-relationships-panel>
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
        padding: var(--el-space-md);
        max-inline-size: 640px;
      ">
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-epr-relationships-panel .relationships=${RELATIONSHIPS}></elohim-epr-relationships-panel>
  `,
};
