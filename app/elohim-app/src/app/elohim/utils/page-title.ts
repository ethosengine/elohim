import type { Data, Route } from '@angular/router';

const SITE = 'Elohim Protocol';

/**
 * A route's document title, in the one pattern every page uses:
 * "Shefa: Reciprocity | Elohim Protocol".
 *
 * Both writers of the title read it from here: Angular's own title strategy
 * takes `title`, and SeoService takes `data` and adds the same suffix. So a
 * page has the same title whichever of them wrote last.
 */
export function pageTitle(name: string, data: Data = {}): Required<Pick<Route, 'title' | 'data'>> {
  const seo = data['seo'] as object | undefined;
  return {
    title: `${name} | ${SITE}`,
    data: { ...data, title: name, ...(seo && { seo: { ...seo, title: name } }) },
  };
}
