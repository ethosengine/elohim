/**
 * Library B designed story — elohim-skeleton
 *
 * `<elohim-skeleton>` in the Elohim brand. The primitive itself is never modified.
 *
 * Sources of truth (per elohim-library/CLAUDE.md):
 *   1. Types — elohim-skeleton is a pure layout primitive with no ts-rs view
 *      dependency. Width/height/radius are set as attributes.
 *   2. Manifest vocabulary — none (skeleton carries no content type).
 *   3. Brand tokens — projects/graphos/tokens, applied by .storybook/preview.ts.
 *      The story picks a theme with data-theme.
 *
 * Contextual placements:
 *   - Household dashboard tile loading (avatar + two text lines)
 *   - Lamad concept card loading (card block + title line + body lines)
 *   - Shefa balance summary loading (value block + label line)
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';

// ---------------------------------------------------------------------------
// Decorator factories
// ---------------------------------------------------------------------------

function lightDecorator(story: () => unknown) {
  return html`
    <div
      data-theme="light"
      style="
        font-family: var(--el-font-ui);
        background: var(--el-ground);
        padding: var(--el-space-lg);
        max-inline-size: 480px;
      "
    >
      ${story()}
    </div>
  `;
}

function darkDecorator(story: () => unknown) {
  return html`
    <div
      data-theme="dark"
      style="
        font-family: var(--el-font-ui);
        background: var(--el-ground);
        padding: var(--el-space-lg);
        max-inline-size: 480px;
      "
    >
      ${story()}
    </div>
  `;
}

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Core/elohim-skeleton',
  parameters: {
    docs: {
      description: {
        component: `
\`<elohim-skeleton>\` — Elohim brand-bound loading placeholder.

Warm earth shimmer replaces the generic grey: Harvest Gold at low opacity
slides across a Linen-toned base while the household's content loads. In the
constellation dark mode the shimmer cools to a faint amber trace on Deep Sky.

The shimmer animation is gated behind
\`@media (prefers-reduced-motion: no-preference) and (update: fast)\` — it
does not fire when the household member has requested stillness.

**Token binding:**
| Property | Light | Dark |
|---|---|---|
| \`--elohim-skeleton-bg\` | stone 12% on cream | starlight 10% on night |
| \`--elohim-skeleton-shimmer\` | amber 30% | amber 20% |
| \`--elohim-skeleton-radius\` | 4px | 4px |

Library B — graphos-designer. Primitive untouched.
        `.trim(),
      },
    },
  },
};

export default meta;
type Story = StoryObj;

// ---------------------------------------------------------------------------
// Contextual placement — household dashboard tile loading
// ---------------------------------------------------------------------------

export const HouseholdTileLoading: Story = {
  name: 'HouseholdTileLoading',
  decorators: [lightDecorator],
  render: () => html`
    <div
      style="
        display: flex;
        align-items: flex-start;
        gap: var(--el-space-sm);
        padding: var(--el-space-md);
        background: var(--el-ground);
        border-radius: var(--el-radius-md);
        box-shadow: var(--el-shadow-soft);
      "
    >
      <!-- Avatar circle placeholder -->
      <elohim-skeleton width="48px" height="48px" radius="50%"></elohim-skeleton>
      <!-- Name + role lines -->
      <div style="display: flex; flex-direction: column; gap: 6px; flex: 1; padding-block-start: 4px;">
        <elohim-skeleton width="55%" height="1rem"></elohim-skeleton>
        <elohim-skeleton width="35%" height="0.75rem"></elohim-skeleton>
      </div>
    </div>
  `,
  parameters: {
    docs: {
      description: {
        story:
          'Household dashboard tile loading — avatar circle + name + role line. ' +
          'The warm Harvest Gold shimmer on a Linen background communicates "your ' +
          'household is here, we are just fetching the details." ' +
          'No spinner — stillness is the Sabbath default.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Contextual placement — lamad concept card loading
// ---------------------------------------------------------------------------

export const LamadConceptCardLoading: Story = {
  name: 'LamadConceptCardLoading',
  decorators: [lightDecorator],
  render: () => html`
    <div
      style="
        display: flex;
        flex-direction: column;
        gap: var(--el-space-sm);
        padding: var(--el-space-md);
        background: var(--el-ground);
        border-radius: var(--el-radius-md);
        box-shadow: var(--el-shadow-soft);
        max-inline-size: 380px;
      "
    >
      <!-- Card image / concept cover block -->
      <elohim-skeleton width="100%" height="120px" radius="6px"></elohim-skeleton>
      <!-- Concept title -->
      <elohim-skeleton width="70%" height="1.125rem"></elohim-skeleton>
      <!-- Body text lines -->
      <elohim-skeleton width="100%" height="0.875rem"></elohim-skeleton>
      <elohim-skeleton width="90%" height="0.875rem"></elohim-skeleton>
      <elohim-skeleton width="60%" height="0.875rem"></elohim-skeleton>
    </div>
  `,
  parameters: {
    docs: {
      description: {
        story:
          'Lamad concept card loading — a cover block, title line, and three body lines. ' +
          'This is what a household member sees while the lamad concept resolves from the ' +
          'commons. The shimmer traces the card shape so the content arrives without ' +
          'reflow — no visual "pop" when the real card slots in.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Contextual placement — shefa balance summary loading
// ---------------------------------------------------------------------------

export const ShefaBalanceSummaryLoading: Story = {
  name: 'ShefaBalanceSummaryLoading',
  decorators: [lightDecorator],
  render: () => html`
    <div
      style="
        display: flex;
        flex-direction: column;
        align-items: flex-start;
        gap: var(--el-space-xs);
        padding: var(--el-space-md);
        background: var(--el-ground);
        border-radius: var(--el-radius-md);
        box-shadow: var(--el-shadow-soft);
      "
    >
      <!-- Large value placeholder -->
      <elohim-skeleton width="120px" height="2rem" radius="4px"></elohim-skeleton>
      <!-- Label beneath the value -->
      <elohim-skeleton width="80px" height="0.75rem"></elohim-skeleton>
    </div>
  `,
  parameters: {
    docs: {
      description: {
        story:
          'Shefa balance summary loading — a large value block + label line. ' +
          'This is the skeleton that holds the household\'s stewardship balance ' +
          'while the shefa view resolves from the commons. ' +
          'The wide block prevents layout shift when the currency value arrives.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Light theme (explicit named story)
// ---------------------------------------------------------------------------

export const Light: Story = {
  name: 'Light',
  decorators: [lightDecorator],
  render: () => html`
    <div style="display: flex; flex-direction: column; gap: var(--el-space-sm);">
      <elohim-skeleton width="48px" height="48px" radius="50%"></elohim-skeleton>
      <elohim-skeleton width="200px" height="1rem"></elohim-skeleton>
      <elohim-skeleton width="140px" height="0.875rem"></elohim-skeleton>
      <elohim-skeleton width="100%" height="3rem" radius="6px"></elohim-skeleton>
    </div>
  `,
  parameters: {
    docs: {
      description: {
        story:
          'Light theme — Linen background, stone-tinted skeleton base, Harvest Gold shimmer. ' +
          'The four shapes demonstrate the three common sizes: avatar circle, text lines, card block.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Dark theme (constellation)
// ---------------------------------------------------------------------------

export const Dark: Story = {
  name: 'Dark',
  decorators: [darkDecorator],
  render: () => html`
    <div style="display: flex; flex-direction: column; gap: var(--el-space-sm);">
      <elohim-skeleton width="48px" height="48px" radius="50%"></elohim-skeleton>
      <elohim-skeleton width="200px" height="1rem"></elohim-skeleton>
      <elohim-skeleton width="140px" height="0.875rem"></elohim-skeleton>
      <elohim-skeleton width="100%" height="3rem" radius="6px"></elohim-skeleton>
    </div>
  `,
  parameters: {
    docs: {
      description: {
        story:
          'Constellation dark theme — Deep Sky background, starlight-tinted skeleton ' +
          'base, faint amber shimmer. The skeleton reads like a constellation chart: ' +
          'dim outlines waiting to be filled with light.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// RTL canary
// ---------------------------------------------------------------------------

export const Hebrew: Story = {
  name: 'Hebrew',
  decorators: [
    (story: () => unknown) => html`
      <div
        dir="rtl"
        lang="he"
        data-theme="light"
        style="
          font-family: var(--el-font-ui);
          background: var(--el-ground);
          padding: var(--el-space-lg);
          max-inline-size: 480px;
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <div style="display: flex; align-items: flex-start; gap: var(--el-space-sm);">
      <elohim-skeleton width="48px" height="48px" radius="50%"></elohim-skeleton>
      <div style="display: flex; flex-direction: column; gap: 6px; flex: 1; padding-block-start: 4px;">
        <elohim-skeleton width="55%" height="1rem"></elohim-skeleton>
        <elohim-skeleton width="35%" height="0.75rem"></elohim-skeleton>
      </div>
    </div>
  `,
  parameters: {
    docs: {
      description: {
        story:
          'RTL canary — he-IL locale inside a dir="rtl" container. The skeleton widths use ' +
          'percentages that resolve correctly from the inline-end under RTL. ' +
          'The household avatar and text placeholders mirror naturally.',
      },
    },
  },
};
