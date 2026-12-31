import { aTimeout, expect, fixture, html, waitUntil } from '@open-wc/testing';
import { sendKeys } from '@web/test-runner-commands';

import './register.js';
import type { ElohimSubnav } from './elohim-subnav.js';
import { renderInLocale } from './testing/i18n.js';
import {
  assertThemeContrast,
  axeScanStrict,
  themeFixture,
  type ThemeCell,
} from './testing/theme-contrast.js';
import { resetViewport, setViewportArchetype } from './testing/viewport.js';

const PLACES = ['Security', 'Personal details', 'Your data', 'People', 'Connected apps'];

const accountNav = (current: string, orientation = 'horizontal') => html`
  <elohim-subnav label="Account" orientation=${orientation}>
    ${PLACES.map(
      place => html`
        <a href="#${place}" aria-current=${place === current ? 'page' : 'false'}>${place}</a>
      `
    )}
  </elohim-subnav>
`;

const views = html`
  <elohim-subnav label="Show" tabs>
    <button type="button" role="tab" aria-selected="true">Everyone</button>
    <button type="button" role="tab" aria-selected="false">Households</button>
    <button type="button" role="tab" aria-selected="false">Groups</button>
  </elohim-subnav>
`;

function isInView(el: ElohimSubnav, place: string): boolean {
  const link = [...el.children].find(child => child.textContent === place)!;
  const box = link.getBoundingClientRect();
  const row = el.getBoundingClientRect();
  return box.left >= row.left - 1 && box.right <= row.right + 1;
}

describe('<elohim-subnav>', () => {
  afterEach(resetViewport);

  it('is a named navigation whose links are the host’s own', async () => {
    const el = await fixture<ElohimSubnav>(accountNav('Security'));
    const nav = el.shadowRoot!.querySelector('[role="navigation"]');
    expect(nav?.getAttribute('aria-label')).to.equal('Account');
    expect(el.querySelectorAll(':scope > a')).to.have.lengthOf(PLACES.length);
  });

  it('keeps the current place in view on a phone, on arrival and after moving on', async () => {
    await setViewportArchetype('phone');
    const el = await fixture<ElohimSubnav>(accountNav('Connected apps'));
    await waitUntil(() => isInView(el, 'Connected apps'), 'last place is out of view on arrival');
    await aTimeout(50); // let the first measurements finish, so only the move is under test

    const links = [...el.children];
    links.at(-1)!.setAttribute('aria-current', 'false');
    links[0]!.setAttribute('aria-current', 'page');
    await waitUntil(() => isInView(el, 'Security'), 'first place is out of view after moving');
    expect(document.documentElement.scrollWidth).to.be.at.most(
      document.documentElement.clientWidth
    );
  });

  it('shows an arrow on each side that has more places, and none when all fit', async () => {
    const arrows = (el: ElohimSubnav) =>
      ['left', 'right'].filter(
        side => getComputedStyle(el.shadowRoot!.querySelector(`.hint.${side}`)!).display !== 'none'
      );
    await setViewportArchetype('phone');
    const el = await fixture<ElohimSubnav>(accountNav('Security'));
    await waitUntil(() => arrows(el).join() === 'right', 'no arrow at the end of a cut-off row');
    await aTimeout(50); // a first measurement still to come would bring the current place back
    el.shadowRoot!.querySelector('[part="nav"]')!.scrollLeft = 10_000;
    await waitUntil(() => arrows(el).join() === 'left', 'no arrow back from the far end');

    await setViewportArchetype('desktop');
    await waitUntil(() => arrows(el).length === 0, 'an arrow with nothing beyond it');
  });

  it('is a column beside the content on a desktop and one row above it on a phone', async () => {
    const tops = (el: Element) =>
      new Set([...el.children].map(a => Math.round(a.getBoundingClientRect().top)));
    await setViewportArchetype('desktop');
    const el = await fixture<ElohimSubnav>(accountNav('Security', 'vertical'));
    expect(tops(el).size).to.equal(PLACES.length);

    await setViewportArchetype('phone');
    await aTimeout(50);
    expect(tops(el).size).to.equal(1);
  });

  it('moves between tabs with the arrow, Home and End keys, mirrored in right-to-left text', async () => {
    const el = await fixture<ElohimSubnav>(views);
    expect(el.shadowRoot!.querySelector('[role="tablist"]')).to.exist;
    const focused = () => document.activeElement?.textContent;

    el.querySelector('button')!.focus();
    await sendKeys({ press: 'ArrowRight' });
    expect(focused()).to.equal('Households');
    await sendKeys({ press: 'End' });
    expect(focused()).to.equal('Groups');
    await sendKeys({ press: 'ArrowRight' });
    expect(focused()).to.equal('Everyone');
    await sendKeys({ press: 'ArrowLeft' });
    expect(focused()).to.equal('Groups');

    const hebrew = await renderInLocale<ElohimSubnav>('he', views);
    hebrew.querySelector('button')!.focus();
    await sendKeys({ press: 'ArrowLeft' });
    expect(focused()).to.equal('Households');
  });

  const CELLS: ThemeCell[] = ['system-light', 'system-dark', 'tokens-light', 'tokens-dark'];
  for (const cell of CELLS) {
    it(`is readable and passes axe as links and as tabs in ${cell}`, async () => {
      for (const template of [accountNav('People'), views]) {
        const { el } = await themeFixture<ElohimSubnav>(template, cell);
        await el.updateComplete;
        assertThemeContrast(el);
        await axeScanStrict(el);
      }
    });
  }
});
