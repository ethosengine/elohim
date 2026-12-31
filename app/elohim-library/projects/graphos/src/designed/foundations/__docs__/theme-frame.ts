/**
 * Puts a Designed story on the page ground in one theme, or in both side by side.
 *
 * The brand itself comes from projects/graphos/tokens, which .storybook/preview.ts
 * applies to every Designed story. A story picks a theme here and binds nothing.
 */
import { html, type TemplateResult } from 'lit';

export type StoryTheme = 'light' | 'dark';

const frame = (theme: StoryTheme, content: unknown): TemplateResult => html`
  <div
    data-theme=${theme}
    style="
      box-sizing: border-box;
      min-inline-size: 0;
      padding: var(--el-space-lg);
      background: var(--el-ground);
      color: var(--el-text);
      font-family: var(--el-font-ui);
      line-height: var(--el-leading-body);
    "
  >
    ${content}
  </div>
`;

export const inTheme = (theme: StoryTheme) => (story: () => unknown) => frame(theme, story());

export const inBothThemes = (story: () => unknown) => html`
  <div
    style="display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 24rem), 1fr));"
  >
    ${frame('light', story())} ${frame('dark', story())}
  </div>
`;
