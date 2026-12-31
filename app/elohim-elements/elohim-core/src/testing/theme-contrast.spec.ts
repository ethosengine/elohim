import { expect } from '@open-wc/testing';
import { emulateMedia } from '@web/test-runner-commands';
import { css, html, LitElement } from 'lit';
import { customElement } from 'lit/decorators.js';

import {
  assertThemeContrast,
  assertThemeReactivity,
  contrastRatio,
  themeFixture,
  type ThemeCell,
} from './theme-contrast.js';

/** Deliberately failing element: light-gray text hardcoded on white. */
@customElement('tc-bad-contrast')
class TcBadContrast extends LitElement {
  static override readonly styles = css`
    :host {
      display: block;
      background: #fff;
    }

    p {
      color: #ccc; /* 1.6:1 on white — must be caught */
    }
  `;

  override render() {
    return html`
      <p>barely visible text</p>
    `;
  }
}

/** Honest blank-slate element: system pair, follows color-scheme. */
@customElement('tc-good-contrast')
class TcGoodContrast extends LitElement {
  static override readonly styles = css`
    :host {
      display: block;
      background: Canvas;
      color: CanvasText;
    }
  `;

  override render() {
    return html`
      <p>readable text</p>
    `;
  }
}

/** Theme-frozen element: same colors regardless of data-theme. */
@customElement('tc-frozen')
class TcFrozen extends LitElement {
  static override readonly styles = css`
    :host {
      display: block;
      background: #1e293b;
      color: #f1f5f9;
    }
  `;

  override render() {
    return html`
      <p>always dark</p>
    `;
  }
}

/** Token-reactive element: surface bound to the lamad palette. */
@customElement('tc-reactive')
class TcReactive extends LitElement {
  static override readonly styles = css`
    :host {
      display: block;
      background: var(--lamad-bg-secondary, Canvas);
      color: var(--lamad-text-primary, CanvasText);
    }
  `;

  override render() {
    return html`
      <p>themed text</p>
    `;
  }
}

describe('theme-contrast helper', () => {
  it('computes WCAG21 ratios from CSS color strings', () => {
    expect(contrastRatio('rgb(0, 0, 0)', 'rgb(255, 255, 255)')).to.be.closeTo(21, 0.1);
    expect(contrastRatio('rgb(241, 245, 249)', 'rgb(99, 102, 241)')).to.be.closeTo(4.08, 0.05);
  });

  it('flags a failing fg/bg pair with the offending ratio', async () => {
    const { el } = await themeFixture<TcBadContrast>(
      html`
        <tc-bad-contrast></tc-bad-contrast>
      `,
      'system-light'
    );
    await el.updateComplete;
    let thrown: Error | null = null;
    try {
      assertThemeContrast(el);
    } catch (e) {
      thrown = e as Error;
    }
    expect(thrown, 'expected contrast failure').to.not.be.null;
    expect(thrown!.message).to.contain('barely visible');
    expect(thrown!.message).to.match(/1\.6\d?:1/);
  });

  it('passes an honest system-color element in BOTH schemes', async () => {
    for (const cell of ['system-light', 'system-dark'] as ThemeCell[]) {
      const { el } = await themeFixture<TcGoodContrast>(
        html`
          <tc-good-contrast></tc-good-contrast>
        `,
        cell
      );
      await el.updateComplete;
      expect(() => assertThemeContrast(el), `cell ${cell}`).to.not.throw();
    }
  });

  it('tokens cells apply the real palette via documentElement[data-theme]', async () => {
    const { el } = await themeFixture<TcReactive>(
      html`
        <tc-reactive></tc-reactive>
      `,
      'tokens-dark'
    );
    await el.updateComplete;
    const bg = getComputedStyle(el).backgroundColor;
    expect(bg).to.equal('rgb(24, 36, 28)'); // --lamad-bg-secondary is a card at night
  });

  it('assertThemeReactivity catches a frozen element', async () => {
    let thrown = false;
    try {
      await assertThemeReactivity<TcFrozen>(
        () => html`
          <tc-frozen></tc-frozen>
        `
      );
    } catch {
      thrown = true;
    }
    expect(thrown, 'frozen element must fail reactivity').to.be.true;
  });

  it('assertThemeReactivity passes a token-bound element', async () => {
    await assertThemeReactivity(
      () => html`
        <tc-reactive></tc-reactive>
      `
    );
  });
});

/**
 * The palette's promise, measured on the shipped file: whatever a page writes on whatever
 * the palette offers to write on, a person can read it, by day and by night.
 *
 * A pair that is allowed belongs in one of these rows. A new token joins a row or it has no
 * business in the palette.
 */
describe('graphos palette', () => {
  const GROUNDS = ['ground', 'surface', 'surface-2', 'surface-3', 'surface-hover'];
  const STANDINGS = ['success', 'caution', 'error', 'info', 'rest'];
  const TEXT = 4.5; // WCAG 1.4.3
  const SHAPE = 3; // WCAG 1.4.11

  const PAIRS: { on: string[]; ink: string[]; atLeast: number }[] = [
    {
      on: GROUNDS,
      ink: ['text-strong', 'text', 'text-muted', 'action', 'action-hover', 'link', 'link-hover'],
      atLeast: TEXT,
    },
    { on: GROUNDS, ink: ['accent-text', 'warm', ...STANDINGS], atLeast: TEXT },
    { on: ['action', 'action-hover', 'warm', ...STANDINGS], ink: ['on-action'], atLeast: TEXT },
    { on: ['accent'], ink: ['on-accent'], atLeast: TEXT },
    { on: ['green-deep'], ink: ['cream'], atLeast: TEXT },
    { on: ['action-soft'], ink: ['action', 'text', 'text-strong'], atLeast: TEXT },
    { on: ['accent-soft'], ink: ['accent-text', 'text', 'text-strong'], atLeast: TEXT },
    ...STANDINGS.map(s => ({ on: [`${s}-soft`], ink: [s, 'text', 'text-strong'], atLeast: TEXT })),
    { on: ['sky-high', 'sky-low'], ink: ['text-strong'], atLeast: TEXT },
    { on: ['ground', 'surface'], ink: ['border-control', 'focus-ring'], atLeast: SHAPE },
  ];

  for (const cell of ['tokens-light', 'tokens-dark'] as ThemeCell[]) {
    it(`reads at WCAG AA in ${cell}`, async () => {
      const { el } = await themeFixture<HTMLElement>(
        html`
          <div><span>words</span></div>
        `,
        cell
      );
      const ink = el.firstElementChild as HTMLElement;
      const unreadable: string[] = [];
      for (const { on, ink: inks, atLeast } of PAIRS) {
        for (const ground of on) {
          for (const name of inks) {
            el.style.background = `var(--el-${ground})`;
            ink.style.color = `var(--el-${name})`;
            // An undeclared name would silently inherit a readable color and pass.
            for (const token of [ground, name]) {
              const declared = getComputedStyle(el).getPropertyValue(`--el-${token}`);
              expect(declared, `--el-${token} is declared`).to.not.equal('');
            }
            const [{ ratio }] = assertThemeContrast(el, { ignore: () => true });
            if (ratio < atLeast) unreadable.push(`${name} on ${ground}: ${ratio} < ${atLeast}`);
          }
        }
      }
      expect(unreadable).to.deep.equal([]);
    });
  }

  it('wears the same light whether the device asked for it or the person chose it', async () => {
    const { el } = await themeFixture<HTMLElement>(
      html`
        <div>words</div>
      `,
      'tokens-light'
    );
    const root = document.documentElement;
    const seen = () => {
      const { color, backgroundColor } = getComputedStyle(document.body);
      return { color, backgroundColor, scheme: getComputedStyle(root).colorScheme };
    };
    expect(el.isConnected).to.equal(true);
    document.body.style.cssText = 'color: var(--lamad-text-primary); background: var(--primary)';
    const chosen = seen();
    await emulateMedia({ colorScheme: 'light' });
    root.setAttribute('data-theme', 'device');
    document.body.setAttribute('data-theme', 'device');
    const asked = seen();
    document.body.style.cssText = '';
    expect(asked).to.deep.equal(chosen);
  });
});
