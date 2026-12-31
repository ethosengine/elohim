/**
 * Library B foundations — colour, type and space
 *
 * The list of tokens is read from the loaded stylesheet when the page opens, and
 * every value is what the browser computes. Nothing is typed in here, so a token
 * added, renamed or changed in projects/graphos/tokens shows up by itself.
 */

import type { Meta, StoryObj } from '@storybook/web-components';
import { html } from 'lit';
import { ref } from 'lit/directives/ref.js';

import 'elohim-core/register';

import { inBothThemes, inTheme } from './theme-frame';

/** Every `--el-*` token declared on :root with its value as written, in the file's own order. */
function tokens(prefix: string): Map<string, string> {
  const found = new Map<string, string>();
  for (const sheet of Array.from(document.styleSheets)) {
    if (sheet.href) continue; // the artifact is an inline sheet; a linked one may not be readable
    for (const rule of Array.from(sheet.cssRules)) {
      if (!(rule instanceof CSSStyleRule) || rule.selectorText !== ':root') continue;
      for (const name of Array.from(rule.style)) {
        if (name.startsWith(prefix)) found.set(name, rule.style.getPropertyValue(name).trim());
      }
    }
  }
  return found;
}

const named = (prefix: string) => [...tokens(prefix).keys()];

function isColour(name: string): boolean {
  const value = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return CSS.supports('color', value);
}

/** Writes what the browser made of a property into the element that follows. */
const say = (property: string) =>
  ref(element => {
    const label = element?.nextElementSibling;
    if (element && label) {
      requestAnimationFrame(() => {
        label.textContent = getComputedStyle(element).getPropertyValue(property);
      });
    }
  });

const list = (items: unknown, columns = '13rem') => html`
  <div
    style="
      display: grid;
      grid-template-columns: repeat(auto-fill, minmax(min(100%, ${columns}), 1fr));
      gap: var(--el-space-sm);
      margin-block-end: var(--el-space-lg);
    "
  >
    ${items}
  </div>
`;

const code = (name: string) => html`
  <code style="font: 0.8125rem/1.5 var(--el-font-mono); color: var(--el-text-strong);">
    ${name}
  </code>
`;

const quiet = 'display: block; font-size: 0.8125rem; color: var(--el-text-muted);';

const title = (text: string, purpose: string) => html`
  <elohim-page-header variant="section">
    <h2 slot="heading">${text}</h2>
    <p slot="purpose">${purpose}</p>
  </elohim-page-header>
`;

const swatches = (names: string[]) =>
  list(
    names.map(
      name => html`
        <div>
          <div
            ${say('background-color')}
            style="block-size: var(--el-space-2xl); border: 1px solid var(--el-border-strong); border-radius: var(--el-radius-md); background-color: var(${name});"
          ></div>
          <span style=${quiet}></span>
          ${code(name)}
        </div>
      `
    )
  );

const meta: Meta = {
  title: 'Designed/Foundations/colour, type and space',
  parameters: {
    docs: {
      description: {
        component:
          'Read live from `projects/graphos/tokens`. How to choose between them is written at the top of `palette.css`.',
      },
    },
  },
};

export default meta;
type Story = StoryObj;

export const Colour: Story = {
  decorators: [inBothThemes],
  render: () => {
    const colours = [...tokens('--el-')].filter(([name]) => isColour(name));
    // A named colour is written as itself; a meaning points at one, by theme.
    const [names, meanings] = [true, false].map(asItself =>
      colours.filter(([, value]) => value.startsWith('#') === asItself).map(([name]) => name)
    );
    return html`
      ${title('What things mean', 'Pages use these. Each answers to the theme it stands in.')}
      ${swatches(meanings)}
      ${title(
        'What the colours are called',
        'The same by day and by night. Reach for a meaning first.'
      )}
      ${swatches(names)}
    `;
  },
};

const SAMPLES: Record<string, string> = {
  '--el-font-display': 'Every line is a promise kept',
  '--el-font-body':
    'You do not need to understand how it works to share bread. You just need to know who is at the table.',
  '--el-font-ui': 'Invite a neighbor',
  '--el-font-mono': 'epr:lamad/manifesto',
};

export const Type: Story = {
  decorators: [inBothThemes],
  render: () => html`
    ${title('Faces', 'Fraunces for headings, DM Sans to act, Source Serif to sit down and read.')}
    ${named('--el-font-').map(
      name => html`
        <div style="margin-block-end: var(--el-space-lg);">
          <p
            ${say('font-family')}
            style="margin: 0; font-family: var(${name}); font-size: 1.5rem; line-height: var(--el-leading-body); color: var(--el-text-strong);"
          >
            ${SAMPLES[name] ?? 'The household keeps its own table'}
          </p>
          <span style=${quiet}></span>
          ${code(name)}
        </div>
      `
    )}
    ${title('Line height', 'Text should breathe.')}
    ${list(
      named('--el-leading-').map(
        name => html`
          <div>
            <p ${say('line-height')} style="margin: 0; line-height: var(${name});">
              Kindness with a spine: it keeps faith, it forgives, and it can still decline.
            </p>
            <span style=${quiet}></span>
            ${code(name)}
          </div>
        `
      )
    )}
  `,
};

export const Space: Story = {
  decorators: [inBothThemes],
  render: () => html`
    ${title('Space', 'In eights. Prefer the larger steps; air is a material.')}
    ${named('--el-space-').map(
      name => html`
        <div
          style="display: grid; grid-template-columns: 9rem 4rem 1fr; align-items: center; gap: var(--el-space-xs); margin-block-end: var(--el-space-xs);"
        >
          ${code(name)}
          <span
            ${ref(element => {
              const bar = element?.nextElementSibling;
              if (!element || !bar) return;
              requestAnimationFrame(() => {
                element.textContent = getComputedStyle(bar).inlineSize;
              });
            })}
            style=${quiet}
          ></span>
          <span
            style="block-size: var(--el-space-sm); inline-size: var(${name}); background: var(--el-accent);"
          ></span>
        </div>
      `
    )}
    <div style="block-size: var(--el-space-lg);"></div>
    ${title('Corners and shadow', 'Soft for what rests, medium for what floats above.')}
    ${list(
      [...named('--el-radius-'), ...named('--el-shadow-')].map(name => {
        const property = name.startsWith('--el-radius-') ? 'border-radius' : 'box-shadow';
        return html`
          <div>
            <div
              ${say(property)}
              style="block-size: var(--el-space-2xl); background: var(--el-surface); border: 1px solid var(--el-border-strong); ${property}: var(${name});"
            ></div>
            <span style="${quiet} margin-block-start: var(--el-space-xs);"></span>
            ${code(name)}
          </div>
        `;
      }),
      '9rem'
    )}
  `,
};

export const ColourOnAPhone: Story = {
  ...Colour,
  decorators: [inTheme('dark')],
  globals: { viewport: { value: 'phone' } },
};
