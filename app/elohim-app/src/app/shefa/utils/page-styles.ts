/** The space around a Shefa page, the same on each of them as on Resources. */
export const SHEFA_PAGE_STYLES = `
  :host {
    display: block;
    box-sizing: border-box;
    inline-size: 100%;
    max-inline-size: var(--el-page-width);
    padding: var(--el-space-lg) var(--el-page-gutter) var(--el-space-2xl);
  }
`;
