import { elementUpdated, expect, fixture, html } from '@open-wc/testing';
import axe from 'axe-core';

import './register.js';
import {
  ELOHIM_IDENTITY_ROUTES,
  ELOHIM_PLACES,
  personName,
  type ElohimContextAppConfig,
} from './elohim-navigator-places.js';
import type { ElohimNavigator } from './elohim-navigator.js';
import { ElohimNavigator as NavigatorClass } from './elohim-navigator.js';
import { requiresLogicalProperties } from './testing/i18n.js';
import {
  assertThemeContrast,
  assertThemeReactivity,
  axeScanStrict,
  themeFixture,
  type ThemeCell,
} from './testing/theme-contrast.js';
import {
  assertInlineWithinViewport,
  resetViewport,
  setViewportArchetype,
} from './testing/viewport.js';

const FIXTURE_APPS = ELOHIM_PLACES as ElohimContextAppConfig[];
const FIXTURE_IDENTITY = ELOHIM_IDENTITY_ROUTES;

const byTestId = (el: ElohimNavigator, id: string): HTMLElement | null =>
  el.shadowRoot!.querySelector<HTMLElement>(`[data-testid="${id}"]`);

/** Click a destination and answer for the host: report the route, stay on the test page. */
function follow(el: ElohimNavigator, id: string): string | null {
  let route: string | null = null;
  el.addEventListener(
    'navigate',
    e => {
      e.preventDefault();
      route = (e as CustomEvent<{ route: string }>).detail.route;
    },
    { once: true }
  );
  byTestId(el, id)!.click();
  return route;
}

describe('<elohim-navigator>', () => {
  it('is a navigation landmark with a name', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator></elohim-navigator>
    `);
    expect(el.shadowRoot!.querySelector('nav')?.getAttribute('aria-label')).to.be.ok;
  });

  it('renders no context switcher without host-supplied apps (blank-slate)', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator></elohim-navigator>
    `);
    expect(el.shadowRoot!.querySelectorAll('[part="context-switcher-btn"]')).to.have.lengthOf(0);
  });

  it('renders no identity tray items without host-supplied routes (blank-slate)', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator></elohim-navigator>
    `);
    const bubble = el.shadowRoot?.querySelector<HTMLButtonElement>(
      '[data-testid="profile-bubble"]'
    );
    bubble?.click();
    await elementUpdated(el);
    expect(el.shadowRoot!.querySelectorAll('[data-testid="nav-login-button"]')).to.have.lengthOf(0);
    // the tray itself may render (sign-out absent too for anonymous) — the point is no ROUTE items
    expect(el.shadowRoot!.querySelectorAll('[data-testid="nav-signup-button"]')).to.have.lengthOf(
      0
    );
  });

  it('shows the active context app name in the switcher', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator context="shefa" .contextApps=${FIXTURE_APPS}></elohim-navigator>
    `);
    const switcher = el.shadowRoot?.querySelector('[part="context-switcher-btn"]');
    expect(switcher?.textContent).to.contain('Shefa');
  });

  it('dispatches navigate event when a context app is selected', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator .contextApps=${FIXTURE_APPS}></elohim-navigator>
    `);

    el.shadowRoot!.querySelector<HTMLButtonElement>('[part="context-switcher-btn"]')!.click();
    await elementUpdated(el);

    expect(follow(el, 'context-app-shefa')).to.equal('/shefa');
  });

  it('calls onNavigate callback instead of dispatching event when set', async () => {
    let callbackRoute: string | null = null;
    const onNavigate = (route: string) => {
      callbackRoute = route;
    };

    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator .contextApps=${FIXTURE_APPS} .onNavigate=${onNavigate}></elohim-navigator>
    `);

    const switcherBtn = el.shadowRoot?.querySelector<HTMLButtonElement>(
      '[part="context-switcher-btn"]'
    );
    switcherBtn?.click();
    await elementUpdated(el);

    const shefaApp = el.shadowRoot?.querySelector<HTMLButtonElement>(
      '[data-testid="context-app-shefa"]'
    );
    shefaApp?.click();

    expect(callbackRoute).to.equal('/shefa');
  });

  it('renders search input when showSearch=true', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator show-search></elohim-navigator>
    `);
    const searchInput = el.shadowRoot?.querySelector('[part="search-input"]');
    expect(searchInput).to.exist;
  });

  it('shows no search in a place that did not ask for one', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator></elohim-navigator>
    `);
    expect(el.shadowRoot!.querySelectorAll('[part="search-input"]').length).to.equal(0);
  });

  it('offers a signed-out person exactly one way to sign in, menu open or closed', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator .identityRoutes=${FIXTURE_IDENTITY}></elohim-navigator>
    `);
    const signIns = () =>
      Array.from(el.shadowRoot!.querySelectorAll('a, button')).filter(c =>
        /sign in|log in/i.test(`${c.textContent} ${c.getAttribute('aria-label')}`)
      );
    expect(signIns()).to.have.lengthOf(1);
    byTestId(el, 'profile-bubble')!.click();
    await elementUpdated(el);
    expect(signIns()).to.have.lengthOf(1);
    expect(byTestId(el, 'nav-signup-button')).to.exist;
  });

  it('sends a person who signs in back to the page they were on', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator .identityRoutes=${FIXTURE_IDENTITY}></elohim-navigator>
    `);
    const before = location.href;
    try {
      // The page changes under the bar without the bar rendering again.
      history.pushState(null, '', '/lamad/path/x?chapter=1');
      const route = new URL(follow(el, 'nav-login-button')!, location.origin);
      expect(route.pathname).to.equal('/identity/login');
      expect(route.searchParams.get('returnUrl')).to.equal('/lamad/path/x?chapter=1');
    } finally {
      history.replaceState(null, '', before);
    }
  });

  it('shows a signed-in person their name and nothing about signing in', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator
        .isAuthenticated=${true}
        .identityRoutes=${FIXTURE_IDENTITY}
        display-name="Traveler"
        identifier="adam@alpha.elohim.host"
      ></elohim-navigator>
    `);
    byTestId(el, 'profile-bubble')!.click();
    await elementUpdated(el);
    const text = el.shadowRoot!.querySelector('header')!.textContent!;
    expect(byTestId(el, 'profile-bubble')!.textContent!.trim()).to.equal('A');
    expect(byTestId(el, 'profile-tray')!.textContent).to.contain('Adam');
    expect(text).to.not.match(/sign in|traveler/i);
    expect(byTestId(el, 'logout-button')).to.exist;
  });

  it('dispatches logout event when logout is triggered', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator
        .isAuthenticated=${true}
        .identityRoutes=${FIXTURE_IDENTITY}
      ></elohim-navigator>
    `);

    let loggedOut = false;
    el.addEventListener('logout', () => {
      loggedOut = true;
    });

    const bubble = el.shadowRoot?.querySelector<HTMLButtonElement>(
      '[data-testid="profile-bubble"]'
    );
    bubble?.click();
    await elementUpdated(el);

    const logoutBtn = el.shadowRoot?.querySelector<HTMLButtonElement>(
      '[data-testid="logout-button"]'
    );
    logoutBtn?.click();

    expect(loggedOut).to.be.true;
  });

  it('renders banner notices', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator
        .banners=${[{ id: 'b1', message: 'System notice', severity: 'info' }]}
      ></elohim-navigator>
    `);
    const banner = el.shadowRoot?.querySelector('[data-testid="banner-b1"]');
    expect(banner?.textContent).to.contain('System notice');
  });

  it('dispatches banner-dismiss event on dismiss click', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator
        .banners=${[{ id: 'b1', message: 'Notice', severity: 'info' }]}
      ></elohim-navigator>
    `);

    let dismissedId: string | null = null;
    el.addEventListener('banner-dismiss', (e: Event) => {
      dismissedId = (e as CustomEvent<{ id: string }>).detail.id;
    });

    const dismissBtn = el.shadowRoot?.querySelector<HTMLButtonElement>(
      '[data-testid="banner-b1"] button'
    );
    dismissBtn?.click();

    expect(dismissedId).to.equal('b1');
  });

  it('passes axe-core a11y scan', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator></elohim-navigator>
    `);
    const results = await axe.run(el);
    expect(results.violations, JSON.stringify(results.violations, null, 2)).to.have.lengthOf(0);
  });
});

describe('<elohim-navigator> menus', () => {
  const MENUS = [
    { name: 'places', trigger: 'nav-context-toggle', part: 'context-tray' },
    { name: 'identity', trigger: 'profile-bubble', part: 'profile-tray' },
  ];

  async function open(trigger: string): Promise<ElohimNavigator> {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator
        context="shefa"
        .isAuthenticated=${true}
        display-name="Adam"
        .contextApps=${FIXTURE_APPS}
        .identityRoutes=${FIXTURE_IDENTITY}
      ></elohim-navigator>
    `);
    byTestId(el, trigger)!.focus();
    byTestId(el, trigger)!.click();
    await elementUpdated(el);
    return el;
  }

  const press = async (el: ElohimNavigator, key: string) => {
    el.shadowRoot!.activeElement!.dispatchEvent(
      new KeyboardEvent('keydown', { key, bubbles: true, composed: true, cancelable: true })
    );
    await elementUpdated(el);
  };

  for (const { name, trigger, part } of MENUS) {
    it(`the ${name} menu takes the keyboard, moves with the arrows, and gives it back on Escape`, async () => {
      const el = await open(trigger);
      const items = Array.from(el.shadowRoot!.querySelectorAll('[role="menuitem"]'));
      const first = el.shadowRoot!.activeElement!;
      expect(items).to.include(first);

      await press(el, 'End');
      expect(el.shadowRoot!.activeElement).to.equal(items.at(-1));
      await press(el, 'ArrowDown');
      expect(el.shadowRoot!.activeElement).to.equal(items[0]);

      await press(el, 'Escape');
      expect(el.shadowRoot!.querySelectorAll(`[part="${part}"]`)).to.have.lengthOf(0);
      expect(el.shadowRoot!.activeElement).to.equal(byTestId(el, trigger));
    });

    it(`the ${name} menu closes when the person presses elsewhere`, async () => {
      const el = await open(trigger);
      document.body.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
      await elementUpdated(el);
      expect(el.shadowRoot!.querySelectorAll(`[part="${part}"]`)).to.have.lengthOf(0);
    });
  }

  it('marks the place the person is in, and only that one', async () => {
    const el = await open('nav-context-toggle');
    const current = el.shadowRoot!.querySelectorAll('[aria-current="page"]');
    expect(Array.from(current).map(c => (c as HTMLElement).dataset['testid'])).to.deep.equal([
      'context-app-shefa',
    ]);
  });

  it('names a page that is in none of the places by its own label', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator
        context="account"
        context-label="Account"
        .contextApps=${FIXTURE_APPS}
      ></elohim-navigator>
    `);
    expect(byTestId(el, 'nav-context-toggle')!.textContent!.trim()).to.equal('Account');
  });
});

describe('<elohim-navigator> bar', () => {
  afterEach(async () => {
    await resetViewport();
    document.getElementById('elohim-omni')?.remove();
  });

  /** Stand-in for the chip the runtime injects, drawn as it draws itself. */
  function injectChip(): HTMLElement {
    const host = document.createElement('div');
    host.id = 'elohim-omni';
    host.style.cssText = 'position: fixed; inset: 0 0 auto 0; pointer-events: none;';
    host.innerHTML = `
      <style>#elohim-omni .omni-chip { position: absolute; top: 0.45rem; left: 50%;
        transform: translateX(-50%); display: inline-flex; gap: 6px; padding: 4px 11px;
        pointer-events: auto; }</style>
      <button class="omni-chip"><span class="omni-glyph" style="width:14px;height:14px"></span>
      <span class="omni-label">elohim-protocol</span></button>`;
    document.body.append(host);
    return host.querySelector<HTMLElement>('.omni-chip')!;
  }

  // The tightest bar with search and the longest name without: only Lamad has search.
  const fullest = [
    { context: 'lamad', search: true },
    { context: 'community', search: false },
  ];
  for (const size of ['phone-small', 'phone', 'tablet', 'desktop'] as const) {
    for (const [signedIn, { context, search }] of [false, true].flatMap(s =>
      fullest.map(bar => [s, bar] as const)
    )) {
      it(`keeps one row, and the page-info chip on nothing, in ${context} at ${size} ${signedIn ? 'signed in' : 'signed out'}`, async () => {
        await setViewportArchetype(size);
        const chip = injectChip();
        const el = await fixture<ElohimNavigator>(html`
          <elohim-navigator
            ?show-search=${search}
            context=${context}
            .isAuthenticated=${signedIn}
            display-name="Adam"
            .contextApps=${FIXTURE_APPS}
            .identityRoutes=${FIXTURE_IDENTITY}
          ></elohim-navigator>
        `);
        // The bar sits at the top of the window in an app; the fixture box does not.
        await elementUpdated(el);
        const row = el.shadowRoot!.querySelector('.row')!;
        expect(row.scrollWidth, 'row overflows').to.be.at.most(row.clientWidth);
        const home = byTestId(el, 'nav-protocol-link')!.getBoundingClientRect();
        expect(home.width, 'the way home').to.be.at.least(24);
        const place = byTestId(el, 'nav-app-logo')!;
        expect(place.scrollWidth, 'the place name is cut').to.be.at.most(place.clientWidth + 6);
        const at = chip.getBoundingClientRect();
        const covered = Array.from(
          el.shadowRoot!.querySelectorAll('.row a, .row button, .row input')
        )
          .map(c => ({ c, r: c.getBoundingClientRect() }))
          .filter(
            ({ r }) =>
              r.width > 0 &&
              r.left < at.right - 0.5 &&
              r.right > at.left + 0.5 &&
              r.top < at.bottom &&
              r.bottom > at.top
          );
        expect(
          covered.map(({ c }) => c.outerHTML.slice(0, 80)),
          'controls under the chip'
        ).to.deep.equal([]);
        expect(at.width).to.be.greaterThan(20);
      });
    }
  }

  it('lets an open drawer cover the page-info chip along with the bar', async () => {
    await setViewportArchetype('phone');
    const chip = injectChip();
    const page = await fixture<HTMLElement>(html`
      <div>
        <elohim-navigator .contextApps=${FIXTURE_APPS}></elohim-navigator>
        <div class="drawer" style="position: fixed; inset: 0; z-index: 1000"></div>
      </div>
    `);
    await elementUpdated(page.querySelector('elohim-navigator')!);
    const at = chip.getBoundingClientRect();
    const [x, y] = [at.left + at.width / 2, at.top + at.height / 2];
    const drawer = page.querySelector('.drawer')!;
    expect(document.elementFromPoint(x, y)).to.equal(drawer);
    drawer.remove();
    expect(chip.contains(document.elementFromPoint(x, y)), 'chip above the bar').to.be.true;
  });

  it('keeps both menus on the screen of a small phone', async () => {
    await setViewportArchetype('phone-small');
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator .contextApps=${FIXTURE_APPS}></elohim-navigator>
    `);
    for (const [trigger, part] of [
      ['nav-context-toggle', 'context-tray'],
      ['profile-bubble', 'profile-tray'],
    ]) {
      byTestId(el, trigger!)!.click();
      await elementUpdated(el);
      assertInlineWithinViewport(el.shadowRoot!.querySelector(`[part="${part}"]`)!);
    }
  });

  it('leaves a page exactly the room it says it does, so a full-height page never scrolls', async () => {
    await setViewportArchetype('desktop');
    const page = await fixture<HTMLElement>(html`
      <div>
        <elohim-navigator></elohim-navigator>
        <div style="block-size: calc(100dvh - var(--elohim-nav-block-size, 3.5rem))"></div>
      </div>
    `);
    expect(page.getBoundingClientRect().height).to.equal(window.innerHeight);
  });

  it('skips to the main region without leaving the page', async () => {
    const page = await fixture<HTMLElement>(html`
      <div>
        <elohim-navigator skip-to="nav-spec-main"></elohim-navigator>
        <main id="nav-spec-main">Content</main>
      </div>
    `);
    const before = location.href;
    const el = page.querySelector<ElohimNavigator>('elohim-navigator')!;
    el.shadowRoot!.querySelector<HTMLElement>('.skip-link')!.click();
    expect(document.activeElement!.id).to.equal('nav-spec-main');
    expect(location.href).to.equal(before);
  });

  it('stays on the page when there is no main region to skip to', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator skip-to="nav-spec-nowhere"></elohim-navigator>
    `);
    const before = location.href;
    el.shadowRoot!.querySelector<HTMLElement>('.skip-link')!.click();
    expect(location.href).to.equal(before);
  });
});

describe('personName', () => {
  it('never offers a placeholder or an internal id as a name', () => {
    expect(personName('Adam Smith', 'adam@x.org')).to.equal('Adam Smith');
    for (const notAName of [
      'Traveler',
      'User',
      '',
      null,
      'session-1a2b',
      'uhCAkabc',
      'did:key:z6',
      'agent:uhCAkabc',
      'human-adam',
    ]) {
      expect(personName(notAName, 'adam@x.org')).to.equal('Adam');
      expect(personName(notAName, null)).to.equal('');
    }
    expect(personName(null, 'human-adam')).to.equal('');
    expect(personName('Human-scale Studio', null)).to.equal('Human-scale Studio');
    expect(personName('jo@x.org', null)).to.equal('Jo');
    expect(personName('jo@x.org', '')).to.equal('Jo');
  });
});

describe('<elohim-navigator> — i18n gate', () => {
  it('uses only logical CSS properties', () => {
    const cssText = (NavigatorClass as { styles: { cssText: string } }).styles.cssText;
    const findings = requiresLogicalProperties(cssText);
    expect(findings, JSON.stringify(findings, null, 2)).to.have.lengthOf(0);
  });
});

describe('<elohim-navigator> — ua-prefs gate', () => {
  it('forced-colors overrides present', () => {
    const cssText = (NavigatorClass as { styles: { cssText: string } }).styles.cssText;
    expect(cssText).to.contain('forced-colors: active');
  });

  it('touch targets meet 44px minimum for interactive elements', () => {
    const cssText = (NavigatorClass as { styles: { cssText: string } }).styles.cssText;
    expect(cssText).to.contain('44px');
  });
});

describe('<elohim-navigator> preferences (theme/lang restore)', () => {
  afterEach(async () => {
    const { resetThemeStoreInstance } = await import('./theme/theme-store.js');
    resetThemeStoreInstance();
  });

  it('renders theme + language rows in the profile tray', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator></elohim-navigator>
    `);
    el.shadowRoot!.querySelector<HTMLButtonElement>('[data-testid="profile-bubble"]')!.click();
    await elementUpdated(el);
    expect(el.shadowRoot!.querySelector('[data-testid="nav-theme-toggle"]')).to.exist;
    expect(el.shadowRoot!.querySelector('[data-testid="nav-language"]')).to.exist;
  });

  it('show-preferences=false suppresses the tray rows', async () => {
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator .showPreferences=${false}></elohim-navigator>
    `);
    el.shadowRoot!.querySelector<HTMLButtonElement>('[data-testid="profile-bubble"]')!.click();
    await elementUpdated(el);
    expect(el.shadowRoot!.querySelector('[data-testid="nav-theme-toggle"]')).to.not.exist;
  });

  it('tray theme row cycles the shared store and keeps the tray open', async () => {
    const { getThemeStore } = await import('./theme/theme-store.js');
    getThemeStore().set('device');
    const el = await fixture<ElohimNavigator>(html`
      <elohim-navigator></elohim-navigator>
    `);
    el.shadowRoot!.querySelector<HTMLButtonElement>('[data-testid="profile-bubble"]')!.click();
    await elementUpdated(el);
    el.shadowRoot!.querySelector<HTMLButtonElement>('[data-testid="nav-theme-toggle"]')!.click();
    await elementUpdated(el);
    expect(getThemeStore().theme).to.equal('light');
    expect(el.shadowRoot!.querySelector('[part="profile-tray"]')).to.exist;
  });
});

describe('<elohim-navigator> — theme-contrast gate', () => {
  const CELLS: ThemeCell[] = ['system-light', 'system-dark', 'tokens-light', 'tokens-dark'];

  for (const cell of CELLS) {
    it(`visitor chrome passes contrast in ${cell}`, async () => {
      const { el } = await themeFixture<ElohimNavigator>(
        html`
          <elohim-navigator
            .banners=${[{ id: 'b1', message: 'Maintenance notice', severity: 'info' as const }]}
          ></elohim-navigator>
        `,
        cell
      );
      await el.updateComplete;
      assertThemeContrast(el);
      await axeScanStrict(el);
    });

    it(`authenticated profile tray passes contrast in ${cell}`, async () => {
      const { el } = await themeFixture<ElohimNavigator>(
        html`
          <elohim-navigator
            .isAuthenticated=${true}
            .displayName=${'Matthew'}
            .identifier=${'matthew@elohim.host'}
          ></elohim-navigator>
        `,
        cell
      );
      await el.updateComplete;
      el.shadowRoot!.querySelector<HTMLButtonElement>('.profile-bubble')!.click();
      await el.updateComplete;
      assertThemeContrast(el);
      await axeScanStrict(el);
    });

    it(`context tray passes contrast in ${cell}`, async () => {
      const { el } = await themeFixture<ElohimNavigator>(
        html`
          <elohim-navigator .contextApps=${FIXTURE_APPS}></elohim-navigator>
        `,
        cell
      );
      await el.updateComplete;
      el.shadowRoot!.querySelector<HTMLButtonElement>('.context-switcher-btn')!.click();
      await el.updateComplete;
      assertThemeContrast(el);
      await axeScanStrict(el);
    });
  }

  it('chrome reacts to the theme (frozen-chain canary)', async () => {
    await assertThemeReactivity<ElohimNavigator>(
      () => html`
        <elohim-navigator></elohim-navigator>
      `,
      el => el.shadowRoot!.querySelector('.nav')
    );
  });
});
