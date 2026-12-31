import { aTimeout, expect, fixture, html, waitUntil } from '@open-wc/testing';

import './register.js';
import { shapeCardGrid, type ElohimCardGrid } from './elohim-card-grid.js';
import {
  assertThemeContrast,
  axeScanStrict,
  themeFixture,
  type ThemeCell,
} from './testing/theme-contrast.js';

const HOUSEHOLDS = ['Dowell', 'Hardin', 'Okafor', 'Reyes', 'Lindqvist', 'Mbeki', 'Novak'];

const gridOf = (count: number, width: string) => html`
  <div style="inline-size: ${width}">
    <elohim-card-grid surface>
      ${HOUSEHOLDS.slice(0, count).map(
        name => html`
          <a href="#${name}">${name} household</a>
        `
      )}
    </elohim-card-grid>
  </div>
`;

async function rowsOf(count: number, width: string): Promise<DOMRect[][]> {
  const wrapper = await fixture<HTMLDivElement>(gridOf(count, width));
  const grid = wrapper.querySelector<ElohimCardGrid>('elohim-card-grid')!;
  await grid.updateComplete;
  await aTimeout(50); // the grid measures itself after layout
  return groupRows(grid);
}

function groupRows(grid: Element): DOMRect[][] {
  const rows = new Map<number, DOMRect[]>();
  for (const card of grid.children) {
    const box = card.getBoundingClientRect();
    rows.set(Math.round(box.top), [...(rows.get(Math.round(box.top)) ?? []), box]);
  }
  return [...rows.values()];
}

describe('<elohim-card-grid>', () => {
  it('never plans a last row holding one card, at any count or width', () => {
    for (let fits = 1; fits <= 6; fits++) {
      for (let count = 2; count <= 40; count++) {
        const { columns, lastSpans } = shapeCardGrid(count, fits);
        const where = `${count} cards where ${fits} fit`;
        expect(columns, where).to.be.within(1, fits);
        const alone = columns > 1 && count % columns === 1;
        expect(alone, where).to.equal(lastSpans);
      }
    }
  });

  it('lays four cards out two by two where three would fit', async () => {
    const rows = await rowsOf(4, '860px');
    expect(rows.map(row => row.length)).to.deep.equal([2, 2]);
  });

  it('gives a card that cannot avoid being last the whole row', async () => {
    const rows = await rowsOf(7, '860px');
    const last = rows.at(-1)!;
    expect(last).to.have.lengthOf(1);
    expect(Math.round(last[0]!.width)).to.equal(860);
  });

  it('stacks cards on a phone width without sideways scrolling', async () => {
    const rows = await rowsOf(3, '240px');
    expect(rows.map(row => row.length)).to.deep.equal([1, 1, 1]);
    for (const [card] of rows) expect(card!.width).to.be.at.most(240);
  });

  it('settles again when a card leaves and the height stays the same', async () => {
    const wrapper = await fixture<HTMLDivElement>(gridOf(4, '860px'));
    const grid = wrapper.querySelector('elohim-card-grid')!;
    await waitUntil(() => groupRows(grid).every(row => row.length === 2));
    grid.lastElementChild!.remove();
    await waitUntil(() => groupRows(grid).length === 1, 'three cards are left two and one');
  });

  const CELLS: ThemeCell[] = ['system-light', 'system-dark', 'tokens-light', 'tokens-dark'];
  for (const cell of CELLS) {
    it(`draws readable cards in ${cell}`, async () => {
      const { el } = await themeFixture(gridOf(3, '600px'), cell);
      assertThemeContrast(el);
      await axeScanStrict(el);
    });
  }
});
