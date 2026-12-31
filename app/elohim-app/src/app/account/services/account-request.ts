import { HttpErrorResponse, HttpHeaders } from '@angular/common/http';

import type { AuthService } from '@app/imagodei';

/** Why the account could not be shown. Each one asks something different of the person. */
export type AccountFailure = 'signed-out' | 'not-permitted' | 'could-not-load';

const WORDS: Record<AccountFailure, string> = {
  'signed-out': 'Your sign-in has ended. Sign in again to see your account.',
  'not-permitted': 'This is not open to you yet.',
  'could-not-load': 'We could not reach your account just now. Try again in a moment.',
};

const NOT_BUILT = 'This is not built yet, so nothing was changed.';
const NOT_CHANGED = 'That did not go through, so nothing was changed. Try again in a moment.';

/**
 * Says who is asking. The doorway answers account requests for the person named
 * in this header and refuses one without it. Only for this origin's own
 * `/api/...` paths: the sign-in must never travel to another host.
 */
export function asSignedIn(auth: AuthService): { headers: HttpHeaders } {
  const token = auth.token();
  return {
    headers: token ? new HttpHeaders({ Authorization: `Bearer ${token}` }) : new HttpHeaders(),
  };
}

/**
 * Whether a 401 means the sign-in has ended is AuthService's to say: it has asked
 * the doorway by the time the error arrives here. Telling a person who is still
 * signed in to sign in again would only lead them back to the same page.
 */
export function failureOf(error: unknown, auth: AuthService): AccountFailure {
  if (error instanceof HttpErrorResponse) {
    if (error.status === 401 && !auth.isAuthenticated()) return 'signed-out';
    if (error.status === 403) return 'not-permitted';
  }
  return 'could-not-load';
}

/** Words for something that could not be read. */
export function readFailureWords(error: unknown, auth: AuthService): string {
  return WORDS[failureOf(error, auth)];
}

/** Words for a change that was not made. The server answers 503 where it has none to make yet. */
export function changeFailureWords(error: unknown, auth: AuthService): string {
  if (error instanceof HttpErrorResponse && error.status === 503) return NOT_BUILT;
  const failure = failureOf(error, auth);
  return failure === 'could-not-load' ? NOT_CHANGED : WORDS[failure];
}
