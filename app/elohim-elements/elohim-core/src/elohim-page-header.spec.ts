import { expect, fixture, html } from '@open-wc/testing';

import './register.js';
import type { ElohimPageHeader } from './elohim-page-header.js';
import {
  assertThemeContrast,
  axeScanStrict,
  themeFixture,
  type ThemeCell,
} from './testing/theme-contrast.js';
import {
  assertInlineWithinViewport,
  resetViewport,
  setViewportArchetype,
} from './testing/viewport.js';

const directory = html`
  <elohim-page-header>
    <a slot="back" href="#community">Community</a>
    <h1 slot="heading">Neighborhood directory of households and gatherings</h1>
    <p slot="purpose">The people and households you share this commons with.</p>
    <a slot="actions" href="#invite">Invite a neighbor</a>
    <button slot="actions" type="button">Change how the directory is arranged</button>
  </elohim-page-header>
`;

function boxes(el: Element) {
  const box = (selector: string) => el.querySelector(selector)!.getBoundingClientRect();
  return { heading: box('h1'), purpose: box('p'), action: box('[slot="actions"]') };
}

describe('<elohim-page-header>', () => {
  afterEach(resetViewport);

  it('puts actions beside the heading on a wide screen and below it on a phone, with nothing cut off', async () => {
    await setViewportArchetype('desktop');
    const el = await fixture<ElohimPageHeader>(directory);
    const wide = boxes(el);
    expect(wide.action.left).to.be.at.least(wide.heading.right);
    expect(wide.action.bottom).to.be.at.most(wide.purpose.bottom + 1);

    await setViewportArchetype('phone-small');
    const narrow = boxes(el);
    expect(narrow.action.top).to.be.at.least(narrow.purpose.bottom);
    for (const child of el.children) assertInlineWithinViewport(child);
  });

  const CELLS: ThemeCell[] = ['system-light', 'system-dark', 'tokens-light', 'tokens-dark'];
  for (const cell of CELLS) {
    it(`is readable and passes axe in ${cell}`, async () => {
      const { el } = await themeFixture<ElohimPageHeader>(directory, cell);
      await el.updateComplete;
      assertThemeContrast(el);
      await axeScanStrict(el);
    });
  }
});
