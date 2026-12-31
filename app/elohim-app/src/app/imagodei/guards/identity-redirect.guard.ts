/**
 * Identity Default Redirect Guard
 *
 * Auth-aware redirect for the /identity root path.
 * - Signed in -> /identity/profile
 * - Signed out -> /identity/login (federated identifier input)
 *
 * This guard always returns a UrlTree (never activates the route).
 */

import { inject } from '@angular/core';
import { Router, type CanActivateFn, type UrlTree } from '@angular/router';

// @coverage: 100.0% (2026-02-24)

import { AuthService } from '../services/auth.service';
import { IdentityService } from '../services/identity.service';

import { isSignedIn } from './signed-in';

/**
 * Guard that redirects /identity to the appropriate page based on auth state.
 */
export const identityDefaultRedirectGuard: CanActivateFn = (): UrlTree => {
  const router = inject(Router);

  if (isSignedIn(inject(AuthService), inject(IdentityService))) {
    return router.createUrlTree(['/identity/profile']);
  }

  return router.createUrlTree(['/identity/login']);
};
