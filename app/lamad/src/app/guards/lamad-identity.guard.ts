/**
 * Lamad-local identity guard.
 *
 * P+inversion disposition (Slice 2.3 residual): The concrete identityGuard in
 * @app/imagodei/guards/identity.guard depends on AuthService and IdentityService
 * directly (both out-of-scope imagodei services). This lamad-local guard delegates
 * to the LAMAD_IDENTITY token so lamad.routes.ts has no imagodei cross-pillar import.
 *
 * Registered at composition root (app.config.ts):
 *   { provide: LAMAD_IDENTITY, useExisting: IdentityService }
 *
 * The session shared with the shell answers first. The identity mode needs a
 * conductor, which this bundle often has none of, so on its own it sends someone
 * who is signed in back to the sign-in page.
 */

import { inject } from '@angular/core';
import { type CanActivateFn } from '@angular/router';

import { OBSERVATION_BEARER } from '@elohim/rea-runtime';

import { LAMAD_EPR_NAV, LAMAD_IDENTITY } from '../interfaces/cross-pillar.interface';
import { isNetworkMode } from '../utils/identity.utils';

/** Login route for unauthenticated users (shell mount — cross-bundle from lamad). */
const LOGIN_ROUTE = '/identity/login';

/**
 * Lamad route guard: somebody has to be signed in (a shared session, or hosted or steward mode).
 */
export const lamadIdentityGuard: CanActivateFn = (_route, state): boolean => {
  const identityService = inject(LAMAD_IDENTITY);
  const eprNav = inject(LAMAD_EPR_NAV);

  const sessionToken = inject(OBSERVATION_BEARER);

  const known = isNetworkMode(identityService.mode()) && identityService.isAuthenticated();
  if (sessionToken() || known) {
    return true;
  }

  // /identity lives in the shell: full-load handoff with the PUBLIC return URL
  // (state.url is base-stripped — re-prefix the /lamad mount).
  const returnUrl = encodeURIComponent(`/lamad${state.url}`); // route-literal-ok: re-prefixes the bundle's own base-href mount onto a base-stripped router URL for an auth returnUrl handoff, not a minted content link
  eprNav.navigate(`${LOGIN_ROUTE}?returnUrl=${returnUrl}`);
  return false;
};
