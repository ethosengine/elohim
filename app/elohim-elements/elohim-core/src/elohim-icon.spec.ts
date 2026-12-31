import { aTimeout, elementUpdated, expect, fixture, html, waitUntil } from '@open-wc/testing';
import axe from 'axe-core';

import './register.js';
import type { ElohimIcon } from './elohim-icon.js';

function glyphOf(icon: ElohimIcon): HTMLElement {
  const glyph = icon.shadowRoot?.querySelector<HTMLElement>('[part="glyph"]');
  if (!glyph) throw new Error('icon has no glyph part');
  return glyph;
}

/** The text the browser would paint for the drawing: '' when the box is empty. */
function painted(icon: ElohimIcon): string {
  const { content } = getComputedStyle(glyphOf(icon), '::before');
  return /^"([^"]*)"/.exec(content)?.[1] ?? '';
}

async function loadIconFace(): Promise<void> {
  const link = document.createElement('link');
  link.rel = 'stylesheet';
  link.href = '/icons/elohim-icons.css';
  const loaded = new Promise((resolve, reject) => {
    link.addEventListener('load', resolve, { once: true });
    link.addEventListener('error', reject, { once: true });
  });
  document.head.append(link);
  await loaded;
}

describe('<elohim-icon>', () => {
  // Runs first: the page has not declared the face yet.
  it('is an empty box of the same size when the icon face is missing, never the word', async () => {
    const icon = await fixture<ElohimIcon>(html`
      <elohim-icon name="cloud_sync" style="font-size: 20px"></elohim-icon>
    `);
    await aTimeout(100);
    expect(painted(icon)).to.equal('');
    expect(icon.getBoundingClientRect().width).to.equal(25);
    expect(icon.getBoundingClientRect().height).to.equal(25);
  });

  describe('with the shipped face', () => {
    before(loadIconFace);

    async function drawn(name: string): Promise<ElohimIcon> {
      const icon = await fixture<ElohimIcon>(html`
        <elohim-icon name=${name} style="font-size: 20px"></elohim-icon>
      `);
      await waitUntil(() => painted(icon) !== '', `${name} was never drawn`);
      return icon;
    }

    it('draws a long name as one square, not as letters', async () => {
      const icon = await drawn('workspace_premium');
      const glyph = glyphOf(icon);
      expect(glyph.scrollWidth).to.be.at.most(Math.ceil(glyph.getBoundingClientRect().width));
    });

    it('draws a concept and its drawing alike', async () => {
      expect(painted(await drawn('household'))).to.equal(painted(await drawn('cottage')));
    });

    it('draws nothing for a name the face lacks', async () => {
      const icon = await drawn('home');
      icon.name = 'cloud_syncc';
      await elementUpdated(icon);
      expect(painted(icon)).to.equal('');
      expect(icon.getBoundingClientRect().width).to.equal(25);
    });

    it('is silent beside words, and speaks its label when it stands alone', async () => {
      const icon = await drawn('lock');
      expect(glyphOf(icon).getAttribute('aria-hidden')).to.equal('true');
      icon.label = 'Private';
      await elementUpdated(icon);
      expect(glyphOf(icon).hasAttribute('aria-hidden')).to.equal(false);
      expect(glyphOf(icon).getAttribute('role')).to.equal('img');
      expect(glyphOf(icon).getAttribute('aria-label')).to.equal('Private');
    });

    it('points the other way in right-to-left text, unless it has no direction', async () => {
      const row = await fixture<HTMLElement>(html`
        <p dir="rtl">
          <elohim-icon name="arrow_forward"></elohim-icon>
          <elohim-icon name="search"></elohim-icon>
        </p>
      `);
      const [arrow, search] = [...row.querySelectorAll<ElohimIcon>('elohim-icon')];
      await elementUpdated(arrow);
      await elementUpdated(search);
      expect(getComputedStyle(glyphOf(arrow)).transform).to.contain('-1');
      expect(getComputedStyle(glyphOf(search)).transform).to.equal('none');
    });

    it('takes the colour of the words around it, and passes axe with a label', async () => {
      const row = await fixture<HTMLElement>(html`
        <p style="color: rgb(20, 60, 90)">
          <elohim-icon name="household" label="Household"></elohim-icon>
        </p>
      `);
      const icon = row.querySelector('elohim-icon')!;
      await waitUntil(() => painted(icon) !== '');
      expect(getComputedStyle(glyphOf(icon)).color).to.equal('rgb(20, 60, 90)');
      const { violations } = await axe.run(row);
      expect(violations, JSON.stringify(violations, null, 2)).to.have.lengthOf(0);
    });
  });
});
