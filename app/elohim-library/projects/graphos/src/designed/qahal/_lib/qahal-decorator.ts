/**
 * Shared decorators for Library B Qahal-pillar pattern stories.
 *
 * Each wraps a story in the page ground of one theme. The brand comes from
 * projects/graphos/tokens, which .storybook/preview.ts applies to every Designed
 * story; `data-theme` picks which side of it shows. What is bound here is only the
 * Qahal elements' own surface, which the shared binding does not cover yet, and it
 * is bound once because every token it names answers to the theme.
 */

import { html, type TemplateResult } from 'lit';

const QAHAL_TOKENS = `
  --elohim-color-text:          var(--el-text);
  --elohim-color-text-emphasis: var(--el-action);

  --elohim-qahal-collective-switcher-active-bg:     var(--el-action-soft);
  --elohim-qahal-sidebar-bg:                        var(--el-ground);
  --elohim-qahal-sidebar-border:                    1px solid var(--el-border);
  --elohim-qahal-main-viewer-bg:                    var(--el-ground);
  --elohim-qahal-context-column-bg:                 var(--el-surface);
  --elohim-qahal-context-column-border:             1px solid var(--el-border);
  --elohim-qahal-stream-panel-divider:              1px solid var(--el-border);
  --elohim-qahal-stream-item-acknowledgment-border: 1px dashed var(--el-accent);
  --elohim-qahal-member-ring-fill:                  var(--el-green-light);
  --elohim-qahal-member-ring-track:                 var(--el-surface-3);
  --elohim-qahal-standing-ring-fill:                var(--el-accent);
  --elohim-qahal-provenance-marker-curated-color:   var(--el-action);
  --elohim-qahal-provenance-marker-external-color:  var(--el-text);
  --elohim-qahal-capability-tier-chip-bg:           var(--el-action-soft);
  --elohim-qahal-capability-tier-chip-fg:           var(--el-action);
  --elohim-qahal-co-steward-panel-bg:               var(--el-surface);
  --elohim-qahal-co-steward-panel-accent:           var(--el-rest);
`;

/** Ink on Linen with every edge drawn: what a reader who needs strong contrast sees. */
const QAHAL_TOKENS_HIGH_CONTRAST = `
  ${QAHAL_TOKENS}
  --elohim-color-text:      var(--el-night);
  --elohim-color-border:    var(--el-night);
  --elohim-color-focus:     var(--el-night);

  --elohim-qahal-sidebar-border:        2px solid var(--el-night);
  --elohim-qahal-context-column-bg:     var(--el-ground);
  --elohim-qahal-context-column-border: 2px solid var(--el-night);
  --elohim-qahal-stream-panel-divider:  1px solid var(--el-night);
`;

function onGround(
  theme: 'light' | 'dark',
  tokens: string,
  story: () => unknown,
  color = 'var(--el-text)'
): TemplateResult {
  return html`
    <div
      data-theme=${theme}
      style="${tokens}
        font-family: var(--el-font-ui);
        background: var(--el-ground);
        color: ${color};
        padding: var(--el-space-md);
        min-block-size: 100vh;
      "
    >
      ${story()}
    </div>
  `;
}

export const qahalLightDecorator = (story: () => unknown): TemplateResult =>
  onGround('light', QAHAL_TOKENS, story);

export const qahalDarkDecorator = (story: () => unknown): TemplateResult =>
  onGround('dark', QAHAL_TOKENS, story);

export const qahalHighContrastDecorator = (story: () => unknown): TemplateResult =>
  onGround('light', QAHAL_TOKENS_HIGH_CONTRAST, story, 'var(--el-night)');
