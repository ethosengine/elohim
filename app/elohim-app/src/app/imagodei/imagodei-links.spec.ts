/**
 * Every link written into the identity, account and doorway pages leads to a page.
 * A path that no route knows lands on "not found", and nothing else would notice.
 */
import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter, Route, Router, Routes } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';

import { ELOHIM_IDENTITY_ROUTES, ELOHIM_PLACES, ELOHIM_SEARCH_ROUTE } from 'elohim-core';

import { routes } from '../app.routes';

import { IMAGODEI_ROUTES } from './imagodei.routes';
import { AuthService } from './services/auth.service';
import { IdentityService } from './services/identity.service';

const PAGES = {
  ...import.meta.glob('./components/**/*.{html,ts}', {
    query: '?raw',
    import: 'default',
    eager: true,
  }),
  ...import.meta.glob('../account/**/*.{html,ts}', {
    query: '?raw',
    import: 'default',
    eager: true,
  }),
  ...import.meta.glob('../doorway/**/*.{html,ts}', {
    query: '?raw',
    import: 'default',
    eager: true,
  }),
} as Record<string, string>;

/** The app's own routes, with every lazy part fetched, so no place has to be listed here. */
async function fetched(list: Routes): Promise<Routes> {
  return Promise.all(
    list.map(async route => {
      const lazy = (await route.loadChildren?.()) as Routes | undefined;
      const children = route.children ?? lazy;
      return children
        ? { ...route, loadChildren: undefined, children: await fetched(children) }
        : route;
    })
  );
}

/** Whether the parts of a path are used up by some route that is not a wildcard. */
function leadsSomewhere(parts: string[], list: Routes): boolean {
  return list.some((route: Route) => {
    if (route.path === '**') return false;
    const own = (route.path ?? '').split('/').filter(Boolean);
    const fits = own.every((part, i) => (part.startsWith(':') ? !!parts[i] : part === parts[i]));
    if (!fits) return false;
    const rest = parts.slice(own.length);
    if (rest.length === 0 && (route.loadComponent || route.redirectTo !== undefined)) return true;
    return leadsSomewhere(rest, route.children ?? []);
  });
}

const partsOf = (link: string): string[] => link.split('/').filter(Boolean);

/** Stands in for a part of an address that is only known while the page runs. */
const FILLED_IN = 'filled-in';

/** The addresses an expression can give: one, either side of a choice, or the parts of one. */
function addressesIn(expression: string): string[] {
  const plain = expression.trim().replace(/\$\{[^}]*\}/g, FILLED_IN);
  const literal = /(['"`])((?:(?!\1).)*)\1/g;
  const found = plain.startsWith('/')
    ? [plain]
    : plain.startsWith('[')
      ? [
          plain
            .slice(1, -1)
            .split(',')
            .map(part => part.trim())
            .filter(Boolean)
            .map(part => (/^['"`]/.test(part) ? part.slice(1, -1) : FILLED_IN))
            .join('/'),
        ]
      : [...plain.matchAll(literal)].map(match => match[2]);
  return found.filter(address => address.startsWith('/')).map(address => address.split(/[?#]/)[0]);
}

/** Every link written in a page: in its template, in a call that moves the person, in a table. */
function linksIn(source: string): string[] {
  const written =
    /(?:routerLink|href)\]?="([^"]*)"|(?:navigate|navigateByUrl|createUrlTree)\(\s*(\[[^\]]*\]|[^,)]*)|\broute:\s*('[^']*')/g;
  return [...source.matchAll(written)].flatMap(([, attribute, argument, entry]) =>
    addressesIn(attribute ?? argument ?? entry)
  );
}

describe('links on the identity, account and doorway pages', () => {
  const links = Object.entries(PAGES)
    .filter(([file]) => !file.endsWith('.spec.ts'))
    .flatMap(([file, source]) => linksIn(source).map(link => ({ file, link })));
  let app: Routes;

  // Lamad is a bundle of its own, so its pages are known here only by the shared list of
  // addresses. Its own route spec proves that each of them opens a page.
  const inLamad: Routes = [
    ...ELOHIM_PLACES.map(place => place.route),
    ...Object.values(ELOHIM_IDENTITY_ROUTES),
    ELOHIM_SEARCH_ROUTE,
  ]
    .filter(address => partsOf(address)[0] === 'lamad')
    .map(address => ({ path: partsOf(address).join('/'), loadComponent: () => PageStub }));

  beforeAll(async () => {
    app = await fetched([...routes, ...inLamad]);
  }, 60_000);

  it('finds the links to check, however they are written', () => {
    expect(links.length).toBeGreaterThan(40);
    expect(
      linksIn(`
        <a routerLink="/one" [queryParams]="x">, <a [routerLink]="'/two'">, <a href="/three?q=1">
        <a [routerLink]="['/four', item.id, 'edit']"> <a [routerLink]="open ? '/five' : '/six'">
        router.navigate(['/seven'], { fragment: 'a' }); nav.navigateByUrl(\`/eight/\${id}\`);
        { label: 'Nine', route: '/nine' }
      `)
    ).toEqual([
      '/one',
      '/two',
      '/three',
      `/four/${FILLED_IN}/edit`,
      '/five',
      '/six',
      '/seven',
      `/eight/${FILLED_IN}`,
      '/nine',
    ]);
  });

  it('leads to a page every time', () => {
    expect(links.filter(({ link }) => !leadsSomewhere(partsOf(link), app))).toEqual([]);
  });

  it('never asks this app to open Lamad, which only a full page load reaches', () => {
    const lost = Object.entries(PAGES).filter(([, source]) =>
      /(?:routerLink\]?="|navigate\(|navigateByUrl\()\[?['"`]?\/lamad/.test(
        source.replaceAll('eprNav.navigate(', '')
      )
    );
    expect(lost.map(([file]) => file)).toEqual([]);
  });

  it('would notice a dead one, in any place and in a place that is not there', () => {
    const dead = [
      '/identity/recovery-help',
      '/community/no-such-page',
      '/avodah/no-such-page',
      '/no-such-place',
      '/lamad/no-such-page',
    ];
    expect(dead.filter(link => leadsSomewhere(partsOf(link), app))).toEqual([]);
    expect(leadsSomewhere(partsOf('/identity/stewardship/policy/ruth'), app)).toBe(true);
  });
});

@Component({ template: 'a page' })
class PageStub {}

/** The same tree with every page swapped for a stub, so only the matching is under test. */
function withStubs(routes: Routes): Routes {
  return routes.map(route => ({
    ...route,
    ...(route.loadComponent ? { loadComponent: undefined, component: PageStub } : {}),
    ...(route.children ? { children: withStubs(route.children) } : {}),
  }));
}

describe('opening /identity itself', () => {
  async function open(signedIn: boolean): Promise<string> {
    TestBed.configureTestingModule({
      providers: [
        provideRouter([{ path: 'identity', children: withStubs(IMAGODEI_ROUTES) }]),
        { provide: AuthService, useValue: { stillSignedIn: () => signedIn } },
        { provide: IdentityService, useValue: { isKnownWithoutSignIn: () => false } },
      ],
    });
    const harness = await RouterTestingHarness.create();
    await harness.navigateByUrl('/identity');
    return TestBed.inject(Router).url;
  }

  it('shows someone signed in their profile, not an empty frame', async () => {
    expect(await open(true)).toBe('/identity/profile');
  });

  it('shows someone signed out where to sign in', async () => {
    expect(await open(false)).toBe('/identity/login');
  });
});
