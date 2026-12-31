import type { Route } from '@angular/router';

import { ELOHIM_IDENTITY_ROUTES, ELOHIM_PLACES } from 'elohim-core';

import { LAMAD_ROUTES } from './lamad.routes';

describe('Lamad Routes', () => {
  it('should have routes defined', () => {
    expect(LAMAD_ROUTES).toBeDefined();
    expect(LAMAD_ROUTES.length).toBeGreaterThan(0);
  });

  it('should have a layout route', () => {
    const layoutRoute = LAMAD_ROUTES[0];
    expect(layoutRoute).toBeDefined();
    expect(layoutRoute.path).toBe('');
    expect(layoutRoute.loadComponent).toBeDefined();
  });

  it('should have child routes', () => {
    const layoutRoute = LAMAD_ROUTES[0];
    expect(layoutRoute.children).toBeDefined();
    expect(layoutRoute.children?.length).toBeGreaterThan(0);
  });

  it('should have home child route', () => {
    const children = LAMAD_ROUTES[0].children;
    const homeRoute = children?.find(r => r.path === '');
    expect(homeRoute).toBeDefined();
  });

  it('should have map child route', () => {
    const children = LAMAD_ROUTES[0].children;
    const mapRoute = children?.find(r => r.path === 'map');
    expect(mapRoute).toBeDefined();
  });

  it('should have resource viewer child route', () => {
    const children = LAMAD_ROUTES[0].children;
    const resourceRoute = children?.find(r => r.path === 'resource/:resourceId');
    expect(resourceRoute).toBeDefined();
    expect(resourceRoute?.redirectTo).toBeUndefined(); // self-loop killed (§12.6 Slice 2)
    expect(resourceRoute?.loadComponent).toBeDefined();
  });

  it('should have me/stream child route beside the learner dashboard', () => {
    const children = LAMAD_ROUTES[0].children ?? [];
    const meIndex = children.findIndex(r => r.path === 'me');
    const streamIndex = children.findIndex(r => r.path === 'me/stream');
    expect(streamIndex).toBeGreaterThan(-1);
    expect(streamIndex).toBe(meIndex + 1);
    expect(children[streamIndex].loadComponent).toBeDefined();
  });

  it('should have search child route', () => {
    const children = LAMAD_ROUTES[0].children;
    const searchRoute = children?.find(r => r.path === 'search');
    expect(searchRoute).toBeDefined();
  });
});

/** Every route that puts a page on the screen, with the address it answers to. */
function pages(routes: readonly Route[], base = ''): { path: string; route: Route }[] {
  return routes.flatMap(route => {
    const path = [base, route.path].filter(Boolean).join('/');
    if (route.children) return pages(route.children, path);
    return route.loadComponent ? [{ path, route }] : [];
  });
}

describe('lamad route titles', () => {
  it('gives every page a title of its own, in the shared pattern', () => {
    const titles = pages(LAMAD_ROUTES).map(({ route }) => route.title as string);
    expect(titles.length).toBeGreaterThan(8);
    for (const title of titles) expect(title).toMatch(/^Lamad(: .+)? \| Elohim Protocol$/);
    expect(new Set(titles).size).toBe(titles.length);
  });

  it('answers every address the shared header sends to this bundle', () => {
    const own = pages(LAMAD_ROUTES).map(({ path }) => path);
    const sent = [...ELOHIM_PLACES.map(p => p.route), ...Object.values(ELOHIM_IDENTITY_ROUTES)]
      .filter(route => /^\/lamad(\/|$)/.test(route)) // route-literal-ok: own-bundle prefix detection
      .map(route => route.slice('/lamad/'.length)); // route-literal-ok: base-href strip length
    expect(sent.length).toBeGreaterThan(1);
    expect(sent.filter(path => !own.includes(path))).toEqual([]);
  });
});
