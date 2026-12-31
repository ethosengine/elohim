import { HttpErrorResponse, type HttpInterceptorFn } from '@angular/common/http';
import { Injector, inject } from '@angular/core';

import { catchError, from, switchMap, throwError } from 'rxjs';

import { AuthService } from './auth.service';

const BEARER = 'Bearer ';

/**
 * Tells AuthService when a server refuses the sign-in a request was made with.
 *
 * The 401 still reaches the caller, after AuthService has settled whether the
 * sign-in is over. So a page that then says "sign in again" is right, and the
 * sign-in page does not send the person straight back.
 */
export const signInRefusedInterceptor: HttpInterceptorFn = (req, next) => {
  const authorization = req.headers.get('Authorization');
  if (!authorization?.startsWith(BEARER)) return next(req);

  // Looked up only when needed: AuthService depends on services that use HttpClient.
  const injector = inject(Injector);
  return next(req).pipe(
    catchError((error: unknown) => {
      if (!(error instanceof HttpErrorResponse) || error.status !== 401) {
        return throwError(() => error);
      }
      const settled = injector.get(AuthService).signInRefused(authorization.slice(BEARER.length));
      return from(settled).pipe(switchMap(() => throwError(() => error)));
    })
  );
};
