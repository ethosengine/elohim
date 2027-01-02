import { type HttpInterceptorFn } from '@angular/common/http';
import { inject } from '@angular/core';

import { SIGN_IN_KEEPER, signInRefusedInterceptor } from './sign-in-refused.interceptor';

const READS = new Set(['GET', 'HEAD', 'OPTIONS']);
const DATA_PATH = /^\/(?:api|db)\//;

/**
 * Sends a signed-in person's writes as theirs: a write to this page's own
 * doorway carries their sign-in, so no service has to remember to attach it.
 *
 * The sign-in goes nowhere else. A write to another origin is left alone, and
 * so is one that already says who makes it, and everything outside the data
 * routes: signing in and out carry their own. A visitor's write goes as it is.
 *
 * Put it last, after whatever decides the address: it judges the address the
 * write is really going to.
 */
export const signedWritesInterceptor: HttpInterceptorFn = (req, next) => {
  if (READS.has(req.method.toUpperCase()) || req.headers.has('Authorization')) return next(req);

  // On the server there is no location, and nobody is signed in.
  const origin = globalThis.location?.origin;
  if (!origin) return next(req);
  const address = new URL(req.url, origin);
  if (address.origin !== origin || !DATA_PATH.test(address.pathname)) return next(req);

  const token = inject(SIGN_IN_KEEPER).signInNow();
  if (!token) return next(req);
  const signed = req.clone({ setHeaders: { Authorization: `Bearer ${token}` } });
  return signInRefusedInterceptor(signed, next);
};
