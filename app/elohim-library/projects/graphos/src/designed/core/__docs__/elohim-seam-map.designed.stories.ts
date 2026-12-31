/**
 * Library B designed story — elohim-seam-map
 *
 * `<elohim-seam-map>` in the Elohim brand. The primitive itself is NEVER modified — binding happens via
 * `--elohim-seam-map-*` CSS custom properties mapped to `--el-*` tokens.
 *
 * Design language:
 * - Dots are constellation nodes: amber = active/full, green-light = resting/partial,
 *   green-deep = host glow, stone-at-15% = dim/empty star.
 * - Golden-hour rule: amber accent border-block-start on the map container.
 * - Dark = constellation mode: night bg, starlight fg, dots glow.
 * - No danger red: state-color uses clay (earthy caution).
 * - Track bands: subtle warm tints via color-mix — t1 green-deep (notary trust),
 *   t2 sky (flow), t3 amber (edge), t4 plum (projection).
 *
 * component-architect follow-ups:
 * - `--elohim-seam-map-header-font` (or equivalent) does not exist; setting
 *   `font-family` on the wrapper cascades into the shadow DOM for body text but
 *   cannot target the header row independently with a display font (Fraunces).
 *   A `--elohim-seam-map-header-font` cssprop would unlock that binding.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';

import 'elohim-core/register';
import { DEFAULT_SEAM_MAP } from 'elohim-core';
import type { SeamMap } from 'elohim-core';

// ---------------------------------------------------------------------------
// Fixture — trimmed map (HARD budget constraint: ≤6 devices / ≤5 seams)
// ---------------------------------------------------------------------------

const trimmedMap: SeamMap = {
  ...DEFAULT_SEAM_MAP,
  devices: DEFAULT_SEAM_MAP.devices.slice(0, 6),
  seams: DEFAULT_SEAM_MAP.seams.slice(0, 5),
  routing: DEFAULT_SEAM_MAP.routing.slice(0, 4),
};

// ---------------------------------------------------------------------------
// Meta
// ---------------------------------------------------------------------------

const meta: Meta = {
  title: 'Designed/Core/elohim-seam-map',
  parameters: {
    docs: {
      description: {
        component:
          'Library B — brand-bound view of `<elohim-seam-map>`. ' +
          'Colours come from projects/graphos/tokens; the story picks a theme.' +
          'Constellation dot language: amber = active seam, green = resting, clay = caution state.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

// ---------------------------------------------------------------------------
// Story 1: Light (Linen)
// ---------------------------------------------------------------------------

export const Light: Story = {
  name: 'Light (Linen)',
  decorators: [
    story => html`
      <div
        data-theme="light" style="
          font-family: var(--el-font-ui);
          background: var(--el-ground);
          padding: 1.5rem;
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-seam-map
      style="display: block; border-block-start: 2px solid var(--el-amber);"
      .data=${trimmedMap}
      .profile=${{
        lens: 'standard',
        theme: 'light',
        contrast: 'normal',
        locale: 'en',
        stimulus: 'still',
        textuality: 'textual',
        standings: [],
        lock: { kind: 'pilot' },
        origin: 'pilot',
      }}
    ></elohim-seam-map>
  `,
  parameters: {
    docs: {
      description: {
        story:
          'Linen register — warm earth tones. Amber dots mark active seams (constellation nodes). ' +
          'Track bands carry subtle warm tints: green-deep (T1 notary trust), sky (T2 substrate flow), ' +
          'amber (T3 edge), plum (T4 doorway projection). Golden-hour amber border-block-start.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Story 2: Dark (Constellation)
// ---------------------------------------------------------------------------

export const Dark: Story = {
  name: 'Dark (Constellation)',
  decorators: [
    story => html`
      <div
        data-theme="dark" style="
          font-family: var(--el-font-ui);
          background: var(--el-ground);
          color: var(--el-text);
          padding: 1.5rem;
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-seam-map
      style="display: block; border-block-start: 2px solid var(--el-amber);"
      .data=${trimmedMap}
      .profile=${{
        lens: 'standard',
        theme: 'dark',
        contrast: 'normal',
        locale: 'en',
        stimulus: 'still',
        textuality: 'textual',
        standings: [],
        lock: { kind: 'pilot' },
        origin: 'pilot',
      }}
    ></elohim-seam-map>
  `,
  parameters: {
    docs: {
      description: {
        story:
          'Constellation mode — night sky with amber-glow active nodes and starlight resting nodes. ' +
          'Track bands are warm tints over the night base. ' +
          'State-color uses clay (earthy caution) rather than danger red. ' +
          'color-scheme: dark set on the wrapper.',
      },
    },
  },
};

// ---------------------------------------------------------------------------
// Story 3: Light (Linen) · seam selected  [MANDATORY — detail-panel detector]
// ---------------------------------------------------------------------------

export const LightWithPanel: Story = {
  name: 'Light (Linen) · seam selected',
  decorators: [
    story => html`
      <div
        data-theme="light" style="
          font-family: var(--el-font-ui);
          background: var(--el-ground);
          padding: 1.5rem;
        "
      >
        ${story()}
      </div>
    `,
  ],
  render: () => html`
    <elohim-seam-map
      style="display: block; border-block-start: 2px solid var(--el-amber);"
      .data=${trimmedMap}
      .profile=${{
        lens: 'standard',
        theme: 'light',
        contrast: 'normal',
        locale: 'en',
        stimulus: 'still',
        textuality: 'textual',
        standings: [],
        lock: { kind: 'pilot' },
        origin: 'pilot',
      }}
    ></elohim-seam-map>
  `,
  play: async ({ canvasElement }: { canvasElement: HTMLElement }) => {
    await new Promise(resolve => setTimeout(resolve, 100));
    const el = canvasElement.querySelector('elohim-seam-map');
    if (!el?.shadowRoot) return;
    const firstCell = el.shadowRoot.querySelector<HTMLElement>('.seam-title-cell');
    if (!firstCell) return;
    firstCell.focus();
    firstCell.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, composed: true })
    );
  },
  parameters: {
    docs: {
      description: {
        story:
          'Light theme with the detail panel opened via keyboard (Enter on first seam row). ' +
          'Light theme is the authoritative detector: dark color-scheme fallbacks can mask unbound ' +
          'detail-* properties. All 6 detail-* bindings (bg, border, heading-color, body-color, ' +
          'label-color, state-color) are exercised here. ' +
          'Verifies: warm linen panel, green-deep headings, clay state-color (no danger red).',
      },
    },
  },
};
