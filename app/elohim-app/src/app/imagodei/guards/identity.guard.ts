/**
 * Identity Guards - Route protection based on authentication state.
 *
 * Guards:
 * - identityGuard: Requires network authentication
 * - sessionOrAuthGuard: Allows session OR network authentication
 *
 * Usage in routes:
 *   { path: 'profile', canActivate: [identityGuard], component: ProfileComponent }
 *   { path: 'learn', canActivate: [sessionOrAuthGuard], component: LearnComponent }
 */

import { inject } from '@angular/core';
import { Router, type CanActivateFn, type UrlTree } from '@angular/router';

// @coverage: 100.0% (2026-02-24)

import { AuthService } from '../services/auth.service';
import { IdentityService } from '../services/identity.service';
import { SessionHumanService } from '../services/session-human.service';

import { isSignedIn } from './signed-in';

/** Login route for unauthenticated users */
const LOGIN_ROUTE = '/identity/login';

/** Where someone who is signed in reads what is open to them and how to ask for more. */
const CAPABILITIES_ROUTE = '/identity/stewardship/capabilities';

/**
 * Guard that requires network authentication.
 *
 * Someone signed out goes to sign in, carrying the page they asked for.
 * Someone signed in passes at once: see {@link isSignedIn}.
 */
// eslint-disable-next-line sonarjs/function-return-type -- Angular guard specification requires boolean | UrlTree
export const identityGuard: CanActivateFn = (_route, state): boolean | UrlTree => {
  if (isSignedIn(inject(AuthService), inject(IdentityService))) {
    return true;
  }

  return inject(Router).createUrlTree([LOGIN_ROUTE], {
    queryParams: { returnUrl: state.url },
  });
};

/**
 * Guard that allows session OR network authentication.
 *
 * Use for pages that work with session but offer enhanced features
 * for authenticated users.
 */
// eslint-disable-next-line sonarjs/function-return-type -- Angular guard specification requires boolean | UrlTree
export const sessionOrAuthGuard: CanActivateFn = (_route, state): boolean | UrlTree => {
  const identityService = inject(IdentityService);
  const authService = inject(AuthService);
  const sessionHumanService = inject(SessionHumanService);
  const router = inject(Router);

  // Allow if authenticated via network (hosted or steward)
  if (isSignedIn(authService, identityService)) {
    return true;
  }

  // Allow if has session
  if (sessionHumanService.hasSession()) {
    return true;
  }

  // Neither - redirect to login
  return router.createUrlTree([LOGIN_ROUTE], {
    queryParams: { returnUrl: state.url },
  });
};

/**
 * Guard that requires a specific attestation.
 *
 * Usage:
 *   {
 *     path: 'create-content',
 *     canActivate: [attestationGuard('content-creator')],
 *     component: CreateContentComponent
 *   }
 */
export function attestationGuard(requiredAttestation: string): CanActivateFn {
  // eslint-disable-next-line sonarjs/function-return-type -- Angular guard specification requires boolean | UrlTree
  return (route, state): boolean | UrlTree => {
    const identityService = inject(IdentityService);
    const authService = inject(AuthService);
    const router = inject(Router);

    // Must be network authenticated (hosted or steward)
    if (!isSignedIn(authService, identityService)) {
      return router.createUrlTree([LOGIN_ROUTE], {
        queryParams: { returnUrl: state.url },
      });
    }

    // Check for required attestation
    const attestations = identityService.attestations();
    if (attestations?.includes(requiredAttestation)) {
      return true;
    }

    // Missing attestation - show what is open to them, never a page that is not there
    return router.createUrlTree([CAPABILITIES_ROUTE], {
      queryParams: {
        required: requiredAttestation,
        returnUrl: state.url,
      },
    });
  };
}
