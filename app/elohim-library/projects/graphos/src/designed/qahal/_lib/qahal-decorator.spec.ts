import { html, render, type TemplateResult } from 'lit';
import { describe, expect, it } from 'vitest';

import {
  qahalDarkDecorator,
  qahalHighContrastDecorator,
  qahalLightDecorator,
} from './qahal-decorator';

type Decorator = (story: () => unknown) => TemplateResult;

function wrapperOf(decorator: Decorator): HTMLElement {
  const host = document.createElement('div');
  render(
    decorator(
      () => html`
        <p>The Hardin Street life group</p>
      `
    ),
    host
  );
  return host.querySelector<HTMLElement>('div')!;
}

describe('qahal decorators', () => {
  it.each([
    ['light', qahalLightDecorator],
    ['dark', qahalDarkDecorator],
    ['light', qahalHighContrastDecorator],
  ] as const)('stands the story in the %s theme', (theme, decorator) => {
    const wrapper = wrapperOf(decorator);
    expect(wrapper.dataset['theme']).toBe(theme);
    expect(wrapper.textContent).toContain('The Hardin Street life group');
  });

  it.each([
    ['light', qahalLightDecorator],
    ['dark', qahalDarkDecorator],
    ['high contrast', qahalHighContrastDecorator],
  ] as const)('restates no brand value of its own in %s', (_name, decorator) => {
    const style = wrapperOf(decorator).getAttribute('style') ?? '';
    expect(style).not.toMatch(/--el-[\w-]+\s*:/);
    expect(style).not.toMatch(/#[0-9a-f]{3,8}\b|rgba?\(/i);
  });
});
