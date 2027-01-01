import { effect, inject } from '@angular/core';
import { Router } from '@angular/router';

import { SeoService } from '../../services/seo.service';

/**
 * Keeps the browser tab named after what the page is showing, for a page whose
 * heading changes without a change of route: "Create an account | Elohim Protocol".
 *
 * The router writes the route's own title after every navigation, so the words go
 * back on each time one has ended. Call it from a constructor or a field.
 */
export function titleShown(words: () => string): void {
  const seo = inject(SeoService);
  const router = inject(Router);

  effect(() => {
    const title = words();
    if (router.currentNavigation() === null) seo.setTitle(title);
  });
}
