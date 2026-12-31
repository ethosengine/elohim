import { elementUpdated, expect, fixture, html, oneEvent } from '@open-wc/testing';

import './register.js';
import type { ElohimStatePanel, StatePanelState } from './elohim-state-panel.js';
import {
  assertThemeContrast,
  axeScanStrict,
  themeFixture,
  type ThemeCell,
} from './testing/theme-contrast.js';

const STATES: StatePanelState[] = [
  'loading',
  'empty',
  'could-not-load',
  'not-permitted',
  'not-built',
];

const panelIn = (state: string) => html`
  <elohim-state-panel state=${state}></elohim-state-panel>
`;

/** What a person reads: the slotted words plus whatever default words show. */
function readsAs(el: ElohimStatePanel): string {
  const message = el.shadowRoot!.querySelector('[part="message"]')!;
  return `${el.textContent} ${message.textContent}`.replaceAll(/\s+/g, ' ').trim();
}

function retryButton(el: ElohimStatePanel): HTMLButtonElement | null {
  return el.shadowRoot!.querySelector('[part="retry"]');
}

describe('<elohim-state-panel>', () => {
  it('says something different for every state, without the page supplying words', async () => {
    const said = new Set<string>();
    for (const state of STATES) {
      const words = readsAs(await fixture<ElohimStatePanel>(panelIn(state)));
      expect(words, state).to.not.equal('');
      said.add(words);
    }
    expect(said.size).to.equal(STATES.length);
  });

  it('never presents a state it does not know as "nothing here"', async () => {
    const unknown = await fixture<ElohimStatePanel>(panelIn('eror'));
    const failed = await fixture<ElohimStatePanel>(panelIn('could-not-load'));
    expect(readsAs(unknown)).to.equal(readsAs(failed));
  });

  it('uses the page’s own words in place of the defaults, and ignores whitespace between tags', async () => {
    const el = await fixture<ElohimStatePanel>(html`
      <elohim-state-panel state="could-not-load">
        <h2 slot="heading">The directory could not be loaded</h2>
      </elohim-state-panel>
    `);
    expect(readsAs(el)).to.contain('The directory could not be loaded');
    expect(readsAs(el)).to.not.contain('This could not be loaded');
    expect(readsAs(el), 'the default next step still shows').to.contain('Try again in a moment');

    const body = document.createElement('p');
    body.textContent = 'The community server is not answering.';
    el.append(body);
    await elementUpdated(el);
    await elementUpdated(el);
    expect(readsAs(el)).to.not.contain('Try again in a moment');
  });

  it('interrupts for a failed load, waits its turn otherwise, and keeps one region across a change', async () => {
    const el = await fixture<ElohimStatePanel>(panelIn('loading'));
    const region = el.shadowRoot!.querySelector('[role="status"]');
    // Compared as booleans: chai walks the whole element tree to describe a mismatch.
    const heardAs = (role: string) =>
      region !== null && el.shadowRoot!.querySelector(`[role="${role}"]`) === region;

    el.state = 'empty';
    await elementUpdated(el);
    expect(heardAs('status')).to.equal(true);

    el.state = 'could-not-load';
    await elementUpdated(el);
    expect(heardAs('alert')).to.equal(true);
  });

  it('offers "Try again" only when a load failed, and tells the host when it is pressed', async () => {
    for (const state of STATES) {
      const el = await fixture<ElohimStatePanel>(panelIn(state));
      expect(Boolean(retryButton(el)), state).to.equal(state === 'could-not-load');
    }
    const el = await fixture<ElohimStatePanel>(panelIn('could-not-load'));
    setTimeout(() => retryButton(el)!.click());
    await oneEvent(el, 'retry');

    el.noRetry = true;
    await elementUpdated(el);
    expect(retryButton(el) === null).to.equal(true);
  });

  it('keeps keyboard focus in the panel when the pressed button goes away', async () => {
    const el = await fixture<ElohimStatePanel>(panelIn('could-not-load'));
    el.addEventListener('retry', () => {
      el.state = 'loading';
    });
    retryButton(el)!.focus();
    retryButton(el)!.click();
    await elementUpdated(el);
    expect(document.activeElement === el).to.equal(true);
  });

  it('does not take focus when the state changes on its own', async () => {
    const el = await fixture<ElohimStatePanel>(panelIn('could-not-load'));
    el.state = 'loading';
    await elementUpdated(el);
    expect(document.activeElement === el).to.equal(false);
  });

  const CELLS: ThemeCell[] = ['system-light', 'system-dark', 'tokens-light', 'tokens-dark'];
  for (const cell of CELLS) {
    it(`is readable and passes axe in every state in ${cell}`, async () => {
      for (const state of STATES) {
        const { el } = await themeFixture<ElohimStatePanel>(
          html`
            <elohim-state-panel state=${state}>
              <h2 slot="heading">Shared tools</h2>
              <p>Your household has not listed a tool to lend.</p>
              <a slot="action" href="#add">List a tool</a>
            </elohim-state-panel>
          `,
          cell
        );
        await el.updateComplete;
        expect(assertThemeContrast(el).length, state).to.be.greaterThan(2);
        await axeScanStrict(el);
      }
    });
  }
});
