import { HttpErrorResponse, type HttpInterceptorFn } from '@angular/common/http';
import { InjectionToken, Injector, inject } from '@angular/core';

import { catchError, from, switchMap, throwError } from 'rxjs';

const BEARER = 'Bearer ';

/** Whoever keeps the person's sign-in, and can say whether it is over. */
export interface SignInKeeper {
  /** The token of whoever is signed in at this moment, or null. */
  signInNow(): string | null;
  /** A server answered 401 to `token`. Resolves once that is settled; never rejects. */
  signInRefused(token: string): Promise<void>;
}

/** Every bundle that uses these interceptors provides this. */
export const SIGN_IN_KEEPER = new InjectionToken<SignInKeeper>('SignInKeeper');

/**
 * Tells the sign-in's keeper when a server refuses the sign-in a request was
 * made with.
 *
 * The 401 still reaches the caller, after the keeper has settled whether the
 * sign-in is over. So a page that then says "sign in again" is right, and the
 * sign-in page does not send the person straight back.
 */
export const signInRefusedInterceptor: HttpInterceptorFn = (req, next) => {
  const authorization = req.headers.get('Authorization');
  if (!authorization?.startsWith(BEARER)) return next(req);

  // Looked up only when needed: the keeper depends on services that use HttpClient.
  const injector = inject(Injector);
  return next(req).pipe(
    catchError((error: unknown) => {
      if (!(error instanceof HttpErrorResponse) || error.status !== 401) {
        return throwError(() => error);
      }
      const settled = injector
        .get(SIGN_IN_KEEPER)
        .signInRefused(authorization.slice(BEARER.length));
      return from(settled).pipe(switchMap(() => throwError(() => error)));
    })
  );
};
