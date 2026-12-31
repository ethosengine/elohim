import { type Type } from '@angular/core';
import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { TestBed } from '@angular/core/testing';
import { provideRouter, type Route } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';

import type { PlaceholderData } from './components/shared/shefa-placeholder.component';
import { SHEFA_ROUTES } from './shefa.routes';

const pages = SHEFA_ROUTES[0].children!;
const planned = pages.filter(p => p.data?.['placeholder']);
const plan = (route: Route) => route.data!['placeholder'] as PlaceholderData;

/**
 * The pages that can be opened without a path parameter. `devices` needs a service
 * from the Lamad bundle, so its own spec holds it to the same rule.
 */
const open = pages.filter(p => !p.path!.includes(':') && p.path !== 'devices');

describe("Shefa's pages", () => {
  // Compiling the pages takes most of the time, and on a busy machine more than one test may have.
  beforeAll(async () => {
    await Promise.all([...open, ...planned].map(async route => route.loadComponent!()));
  }, 60_000);

  async function render(route: Route): Promise<HTMLElement> {
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([{ ...route, path: 'here', title: undefined, canActivate: [] }]),
      ],
    });
    await (route.loadComponent!() as Promise<Type<unknown>>);
    const harness = await RouterTestingHarness.create('/here');
    harness.fixture.detectChanges();
    return harness.routeNativeElement!;
  }

  it.each(open.map(route => [`/shefa/${route.path}`, route] as const))(
    '%s has one h1 and no main landmark of its own',
    async (_path, route) => {
      const host = await render(route);
      expect(host.querySelectorAll('h1')).toHaveLength(1);
      expect(host.querySelector('main')).toBeNull();
    }
  );

  it.each(planned.map(route => [plan(route).title, route] as const))(
    'says that %s is not built, and leads to a page that is',
    async (title, route) => {
      const host = await render(route);
      expect(host.querySelector('h1')!.textContent).toContain(title);
      expect(host.querySelector('elohim-state-panel')!.getAttribute('state')).toBe('not-built');
      expect(host.textContent).toContain('This page is not built yet');

      const { route: instead } = plan(route).instead;
      if (instead.startsWith('/shefa')) {
        const there = pages.find(p => `/shefa/${p.path}`.replace(/\/$/, '') === instead);
        expect(there, instead).toBeDefined();
        expect(there!.data?.['placeholder']).toBeUndefined();
      }
    }
  );

  it('describes a plan as a plan, without the names of what might build it', () => {
    for (const { intent } of planned.map(plan)) {
      expect(intent).toMatch(/^It is meant /);
      expect(intent).not.toMatch(/plaid|hREA|valueflows/i);
    }
  });
});
