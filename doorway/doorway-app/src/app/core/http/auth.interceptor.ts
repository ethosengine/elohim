/**
 * Auth HTTP Interceptor
 *
 * Attaches the stored JWT token to all outgoing HTTP requests
 * so doorway-app can authenticate with the doorway backend.
 */

import { HttpInterceptorFn } from '@angular/common/http';

import { readStoredToken } from '../../services/doorway-session-token.store';

/**
 * Functional HTTP interceptor that attaches Bearer token from localStorage.
 *
 * A request that already says whose it is keeps that: the sign-in page makes one for the person
 * who has just given their password, before their sign-in is stored.
 */
export const authInterceptor: HttpInterceptorFn = (req, next) => {
  const token = readStoredToken();

  if (token && !req.headers.has('Authorization')) {
    const authReq = req.clone({
      setHeaders: { Authorization: `Bearer ${token}` },
    });
    return next(authReq);
  }

  return next(req);
};
