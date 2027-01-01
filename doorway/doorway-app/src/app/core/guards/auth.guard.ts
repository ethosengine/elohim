/**
 * Auth Guard
 *
 * Sends a signed-out person to /login for protected routes, carrying the page
 * they asked for as `returnUrl` so the login page can bring them back to it.
 * This is the app's one in-app return mechanism; OAuth returns to another app
 * ride the OAuth parameters instead (see threshold-login).
 */

import { inject } from '@angular/core';
import {
  CanActivateFn,
  DefaultUrlSerializer,
  PRIMARY_OUTLET,
  Router,
  UrlTree,
} from '@angular/router';

import { AuthStateService } from '../../services/auth-state.service';

/** The pages for getting in. */
export const WAYS_IN: ReadonlySet<string> = new Set(['/login', '/register']);

/** Query parameter the login page reads to return a person to where they were. */
export const RETURN_URL_PARAM = 'returnUrl';

/**
 * A return target the login page may navigate to: an absolute path inside this
 * app. Anything that could leave the app (a scheme, `//host`, `/\host`) is
 * refused, so a crafted login link cannot bounce a person elsewhere. So are the two
 * pages for getting in: someone who has just got in is not taken back to them.
 */
export function safeReturnUrl(value: unknown): string | null {
  if (typeof value !== 'string' || !value.startsWith('/')) return null;
  if (value.startsWith('//') || value.startsWith('/\\')) return null;
  const page = pageOf(value);
  return page === null || WAYS_IN.has(page) ? null : value;
}

/** The page the router opens for an address, however it is written; null when it can read none. */
function pageOf(address: string): string | null {
  try {
    const { children } = new DefaultUrlSerializer().parse(address).root;
    return `/${(children[PRIMARY_OUTLET]?.segments ?? []).map(({ path }) => path).join('/')}`;
  } catch {
    return null;
  }
}

/** The login page, remembering where to come back to. */
export function loginRedirect(router: Router, returnUrl: string): UrlTree {
  const safe = safeReturnUrl(returnUrl);
  return router.createUrlTree(['/login'], {
    queryParams: safe ? { [RETURN_URL_PARAM]: safe } : {},
  });
}

export const authGuard: CanActivateFn = async (_route, state) => {
  const authState = inject(AuthStateService);
  const router = inject(Router);

  // Wait for init to complete if still loading
  if (authState.isLoading()) {
    await authState.init();
  }

  if (authState.isAuthenticated()) {
    return true;
  }

  return loginRedirect(router, state.url);
};
