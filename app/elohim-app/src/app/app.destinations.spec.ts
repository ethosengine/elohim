import type { Route } from '@angular/router';

import { ELOHIM_IDENTITY_ROUTES, placesFrom } from 'elohim-core';

import { ACCOUNT_SECTIONS } from './account/components/account-shell/account-shell.component';
import { routes } from './app.routes';
import { AVODAH_SECTIONS } from './avodah/components/avodah-layout/avodah-layout.component';
import { DOORWAY_SECTIONS } from './doorway/components/doorway-layout/doorway-layout.component';
import { COMMUNITY_SECTIONS } from './qahal/components/community-layout/community-sections';
import { SHEFA_SECTIONS } from './shefa/components/shefa-layout/shefa-sections';

interface Page {
  /** The address, e.g. `/shefa/resources/:lensType`. */
  path: string;
  route: Route;
}

/** Every address this bundle answers, following the lazy route files. */
async function pagesOf(list: readonly Route[], base = ''): Promise<Page[]> {
  const found: Page[] = [];
  for (const route of list) {
    const path = route.path ? `${base}/${route.path}` : base;
    const children =
      route.children ??
      ((await (route.loadChildren as (() => Promise<Route[]>) | undefined)?.()) as Route[]);
    if (children?.length) found.push(...(await pagesOf(children, path)));
    else found.push({ path: path || '/', route });
  }
  return found;
}

const matches = (pattern: string, address: string): boolean => {
  const want = pattern.split('/');
  const have = address.split('/');
  return (
    want.length === have.length && want.every((part, i) => part.startsWith(':') || part === have[i])
  );
};

describe('where the header and the section navigation lead', () => {
  let pages: Page[];
  const pageAt = (address: string) => pages.find(p => matches(p.path, address));

  beforeAll(async () => {
    pages = await pagesOf(routes);
  }, 60_000);

  // /lamad is its own bundle; its route spec holds the destinations under it.
  const places = placesFrom('', ['doorway', 'account', 'you', 'debug']).filter(
    p => p.id !== 'lamad'
  );
  const bar = [...places.map(p => p.route), ...Object.values(ELOHIM_IDENTITY_ROUTES)].filter(
    address => !address.startsWith('/lamad')
  );

  const sections = [
    ...SHEFA_SECTIONS,
    ...COMMUNITY_SECTIONS,
    ...AVODAH_SECTIONS,
    ...DOORWAY_SECTIONS,
    ...ACCOUNT_SECTIONS,
  ];

  it('leads only to pages that exist', () => {
    const nowhere = [...bar, ...sections.map(s => s.route)].filter(address => !pageAt(address));
    expect(nowhere).toEqual([]);
  });

  it('never leads to a page that is only a plan without saying so', () => {
    const unmarked = sections.filter(
      s => pageAt(s.route)?.route.data?.['placeholder'] && !s.planned
    );
    expect(unmarked.map(s => s.route)).toEqual([]);
  });

  it('calls a place by one name, in the bar and in the title of every page there', () => {
    const otherName = places
      .filter(p => p.id !== 'you' && p.id !== 'account') // named for what each page does
      .flatMap(place =>
        pages
          .filter(p => p.route.title && `${p.path}/`.startsWith(`${place.route}/`))
          .filter(p => !new RegExp(`^${place.name}(: | \\|)`).test(p.route.title as string))
          .map(p => `${place.name}: ${p.path} is titled "${p.route.title as string}"`)
      );
    expect(otherName).toEqual([]);
  });

  it('gives every page a title of its own, in one pattern', () => {
    const titled = pages.filter(({ path, route }) => route.loadComponent && path !== '/');
    const missed = sections.filter(s => !titled.some(({ path }) => matches(path, s.route)));
    expect(missed.map(s => s.route)).toEqual([]);
    const offPattern = titled.filter(
      ({ route }) => !/^[^|]+ \| Elohim Protocol$/.test(String(route.title))
    );
    expect(offPattern.map(p => p.path)).toEqual([]);
    const titles = titled.map(p => p.route.title);
    expect(titles.filter((title, i) => titles.indexOf(title) !== i)).toEqual([]);
    // SeoService writes `data.title` plus the same suffix; the two must not disagree.
    const disagree = titled.filter(
      ({ route }) => `${route.data?.['title'] as string} | Elohim Protocol` !== route.title
    );
    expect(disagree.map(p => p.path)).toEqual([]);
  });
});
