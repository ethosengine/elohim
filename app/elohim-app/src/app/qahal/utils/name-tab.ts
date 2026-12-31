import { effect, inject } from '@angular/core';
import { Router, TitleStrategy } from '@angular/router';

import { SeoService } from '../../services/seo.service';

/**
 * Names the browser tab after what the page is showing, once that has arrived:
 * "Community: Eden Valley Garden Club | Elohim Protocol".
 *
 * While `name` gives null the route's own title stands, so the last thing's name is
 * never left on a page that did not load. The router writes the route's title after
 * every navigation, a change of view included, so the name goes back on each time
 * one has ended. Call it from a constructor.
 */
export function nameTab(name: () => string | null | undefined): void {
  const seo = inject(SeoService);
  const router = inject(Router);
  const routeTitles = inject(TitleStrategy);

  effect(() => {
    const words = name();
    if (router.currentNavigation() !== null) return;
    if (words) seo.setTitle(`Community: ${words}`);
    else routeTitles.updateTitle(router.routerState.snapshot);
  });
}
