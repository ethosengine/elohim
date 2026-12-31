import type { Data, Route } from '@angular/router';

const SITE = 'Elohim Protocol';

/**
 * A route's document title, in the pattern every bundle uses:
 * "Lamad: Search | Elohim Protocol". Angular's title strategy reads `title`
 * and SeoService reads `data` and adds the same suffix, so both agree. A path
 * or a lesson replaces it with its own name once that has loaded.
 *
 * Twin of elohim-app's `elohim/utils/page-title.ts`: the two bundles do not
 * import each other's code.
 */
export function pageTitle(name: string, data: Data = {}): Required<Pick<Route, 'title' | 'data'>> {
  const seo = data['seo'] as object | undefined;
  return {
    title: `${name} | ${SITE}`,
    data: {
      ...data,
      title: name,
      ...(seo && { seo: { ...seo, title: name } }),
    },
  };
}
