/**
 * The structure elements dress the page's own links, buttons and cards through
 * ::slotted(). A rule in the page outranks those, and both apps open with a
 * reset on every element and a colour on every link. This holds the four
 * elements to their look on a real page, where Storybook alone would not show
 * the loss: buttons with no padding, green words on a green button.
 */
import { expect, html } from '@open-wc/testing';

import './register.js';
import { assertThemeContrast, themeFixture } from './testing/theme-contrast.js';

let appRules = '';

/** Space between an element's edge and its words, on the tighter of the two sides. */
function roomAroundWords(el: Element): number {
  const words = document.createRange();
  words.selectNodeContents(el);
  const text = words.getBoundingClientRect();
  const box = el.getBoundingClientRect();
  return Math.min(text.left - box.left, text.top - box.top);
}

const ELEMENTS = {
  'elohim-state-panel': html`
    <elohim-state-panel state="empty">
      <h2 slot="heading">No tools listed</h2>
      <a class="dressed" slot="action" href="#add">List a tool</a>
    </elohim-state-panel>
  `,
  'elohim-page-header': html`
    <elohim-page-header>
      <h1 slot="heading">What your household holds</h1>
      <a class="dressed" slot="actions" data-primary href="#add">List a tool</a>
      <button class="dressed" slot="actions">Print the list</button>
    </elohim-page-header>
  `,
  'elohim-card-grid': html`
    <elohim-card-grid surface>
      <a class="dressed" href="#garden">Garden club</a>
      <a class="dressed" href="#supper">Tuesday supper</a>
    </elohim-card-grid>
  `,
  'elohim-subnav': html`
    <elohim-subnav label="Community">
      <a class="dressed" href="#people" aria-current="page">People</a>
      <a class="dressed" href="#groups">Groups</a>
    </elohim-subnav>
  `,
};

describe('structure elements inside the apps’ own page rules', () => {
  before(async () => {
    const response = await fetch(new URL('../base.scss', import.meta.url));
    // The file is plain CSS except for Sass line comments.
    const lines = (await response.text()).split('\n');
    const base = lines.filter(line => !line.trimStart().startsWith('//')).join('\n');
    expect(base).to.contain('padding: 0');
    appRules = base;
  });

  for (const [name, template] of Object.entries(ELEMENTS)) {
    for (const theme of ['light', 'dark'] as const) {
      it(`<${name}> keeps its spacing and readable words, ${theme}`, async () => {
        const { el, wrapper } = await themeFixture(template, `tokens-${theme}`);
        const page = document.createElement('style');
        page.textContent = appRules;
        wrapper.append(page);
        for (const dressed of el.querySelectorAll('.dressed')) {
          expect(roomAroundWords(dressed), dressed.textContent!).to.be.at.least(8);
        }
        assertThemeContrast(el);
      });
    }
  }
});
