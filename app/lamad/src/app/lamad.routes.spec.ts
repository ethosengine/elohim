import type { Route } from "@angular/router";

import {
  ELOHIM_IDENTITY_ROUTES,
  ELOHIM_PLACES,
  ELOHIM_SEARCH_ROUTE,
} from "elohim-core";

import { LAMAD_ROUTES } from "./lamad.routes";

describe("Lamad Routes", () => {
  it("should have routes defined", () => {
    expect(LAMAD_ROUTES).toBeDefined();
    expect(LAMAD_ROUTES.length).toBeGreaterThan(0);
  });

  it("should have a layout route", () => {
    const layoutRoute = LAMAD_ROUTES[0];
    expect(layoutRoute).toBeDefined();
    expect(layoutRoute.path).toBe("");
    expect(layoutRoute.loadComponent).toBeDefined();
  });

  it("should have child routes", () => {
    const layoutRoute = LAMAD_ROUTES[0];
    expect(layoutRoute.children).toBeDefined();
    expect(layoutRoute.children?.length).toBeGreaterThan(0);
  });

  it("should have home child route", () => {
    const children = LAMAD_ROUTES[0].children;
    const homeRoute = children?.find((r) => r.path === "");
    expect(homeRoute).toBeDefined();
  });

  it("leads the retired addresses to the page that does their job", () => {
    const children = LAMAD_ROUTES[0].children ?? [];
    for (const [path, target] of [
      ["map", "explore"],
      ["human", "me"],
    ]) {
      expect(children.find((r) => r.path === path)?.redirectTo).toBe(target);
      expect(
        children.find((r) => r.path === target)?.loadComponent,
      ).toBeDefined();
    }
  });

  it("should have resource viewer child route", () => {
    const children = LAMAD_ROUTES[0].children;
    const resourceRoute = children?.find(
      (r) => r.path === "resource/:resourceId",
    );
    expect(resourceRoute).toBeDefined();
    expect(resourceRoute?.redirectTo).toBeUndefined(); // self-loop killed (§12.6 Slice 2)
    expect(resourceRoute?.loadComponent).toBeDefined();
  });

  it("should have me/stream child route beside the learner dashboard", () => {
    const children = LAMAD_ROUTES[0].children ?? [];
    const meIndex = children.findIndex((r) => r.path === "me");
    const streamIndex = children.findIndex((r) => r.path === "me/stream");
    expect(streamIndex).toBeGreaterThan(-1);
    expect(streamIndex).toBe(meIndex + 1);
    expect(children[streamIndex].loadComponent).toBeDefined();
  });

  it("should have search child route", () => {
    const children = LAMAD_ROUTES[0].children;
    const searchRoute = children?.find((r) => r.path === "search");
    expect(searchRoute).toBeDefined();
  });
});

interface Answer {
  path: string;
  route: Route;
}

/** Every address the routes answer, a page's or a redirect's. */
function answers(routes: readonly Route[], base = ""): Answer[] {
  return routes.flatMap((route) => {
    const path = [base, route.path].filter(Boolean).join("/");
    return route.children ? answers(route.children, path) : [{ path, route }];
  });
}

/** Every route that puts a page on the screen, with the address it answers to. */
const pages = (routes: readonly Route[]): Answer[] =>
  answers(routes).filter(({ route }) => route.loadComponent);

describe("lamad route titles", () => {
  it("gives every page a title of its own, in the shared pattern", () => {
    const titles = pages(LAMAD_ROUTES).map(
      ({ route }) => route.title as string,
    );
    expect(titles).toContain("Lamad | Elohim Protocol");
    for (const title of titles)
      expect(title).toMatch(/^Lamad(: .+)? \| Elohim Protocol$/);
    expect(new Set(titles).size).toBe(titles.length);
  });

  it("answers every address the pages of other bundles send people to", () => {
    const shown = pages(LAMAD_ROUTES).map(({ path }) => path);
    const own = answers(LAMAD_ROUTES)
      .filter(
        ({ route }) =>
          route.loadComponent ?? shown.includes(String(route.redirectTo)),
      )
      .map(({ path }) => path);
    const sent = [
      ...ELOHIM_PLACES.map((p) => p.route),
      ...Object.values(ELOHIM_IDENTITY_ROUTES),
      ELOHIM_SEARCH_ROUTE,
    ]
      .filter((route) => /^\/lamad(\/|$)/.test(route)) // route-literal-ok: own-bundle prefix detection
      .map((route) => route.slice("/lamad/".length)); // route-literal-ok: base-href strip length
    expect(sent.length).toBeGreaterThan(1);
    expect(sent.filter((path) => !own.includes(path))).toEqual([]);
  });
});
