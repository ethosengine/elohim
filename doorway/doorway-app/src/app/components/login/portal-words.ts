/**
 * What the sign-in and create-account pages say when the doorway refuses or does not
 * answer. The words are chosen from the status and code; the doorway's own `error`
 * text is written for its operators and is never shown.
 */

import { HttpErrorResponse } from '@angular/common/http';

/** The field a person should look at again, when the refusal is about one. */
export interface PortalProblem<Field extends string> {
  message: string;
  field?: Field;
}

export const SESSION_ENDED = 'Your sign-in has ended. Sign in again to continue.';
export const ACCOUNT_GONE =
  'This doorway no longer has the account you were signed in to. You can sign in with another account, or create one.';
export const SIGNED_IN_CHANGED =
  'Someone signed in here in another tab. Check the name before you continue.';
export const UNKNOWN_APP =
  'We don’t recognise the app that sent you here, so we won’t sign you in to it.';
export const NO_WAY_BACK =
  'The app that sent you here didn’t give a web page to take you back to, so we won’t sign you in to it.';
/** The doorway's own refusal: it knows neither the app nor, perhaps, its return address. */
export const APP_REFUSED =
  'This doorway doesn’t know the app that sent you, so it won’t sign you in to it.';
export const CONTINUE_UNREACHABLE = 'We couldn’t reach your doorway. Try again.';

export const SIGNED_OUT_ELSEWHERE = 'You were signed out here in another tab. Sign in again.';
/** The password was right, and this browser lets no site store anything. */
export const NOT_KEPT =
  'Your password is right, but this browser doesn’t let this page keep you signed in. Allow this site to store data, then sign in again.';
export const CANNOT_GO_ON =
  'Your password is right, but this page couldn’t take you further. Try again.';
/** The same two after making an account, which is made either way. */
export const MADE_NOT_KEPT =
  'Your account is made, but this browser doesn’t let this page keep you signed in. Allow this site to store data, then sign in.';
export const MADE_CANNOT_GO_ON =
  'Your account is made, but this page couldn’t take you further. Sign in to go on.';

const NOT_OPEN = 'This is not open to you yet.';
/** No answer from the doorway itself: nothing came back, or a proxy or a starting doorway spoke. */
const UNREACHABLE = new Set([0, 502, 503, 504]);

export function signInProblem(error: unknown): PortalProblem<'password'> {
  const { status, code } = refusal(error);
  if (status === 401) {
    return {
      message: 'That name and password don’t match. Check both and try again.',
      field: 'password',
    };
  }
  if (status === 429) return { message: tooManyTries(error) };
  if (status === 403) {
    return {
      message:
        code === 'ACCOUNT_KEY_HOSTED_HERE'
          ? 'This account belongs to a device, so a person can’t sign in to it here.'
          : NOT_OPEN,
    };
  }
  if (UNREACHABLE.has(status)) {
    return { message: 'We couldn’t reach your doorway, so nothing was checked. Try again.' };
  }
  return { message: 'Something went wrong at your doorway, so you’re not signed in. Try again.' };
}

export function registerProblem(error: unknown): PortalProblem<'email' | 'password'> {
  const { status, code } = refusal(error);
  if (status === 409) {
    return {
      message: 'That username is already taken here. Try another, or sign in.',
      field: 'email',
    };
  }
  if (code === 'WEAK_PASSWORD') {
    return { message: 'That password is too short. Use at least 8 characters.', field: 'password' };
  }
  if (status === 429) return { message: tooManyTries(error) };
  if (status === 403) {
    return {
      message:
        code === 'IDENTITY_RECOVERY_REFUSED'
          ? 'This doorway can’t make a new account here, because one already exists. Sign in, or ask the doorway’s operator.'
          : NOT_OPEN,
    };
  }
  // Every 503 of the doorway's own comes before it saves anything: with a code when it cannot
  // take the registration, with `retryAfter` while it is starting up.
  if (status === 503 && (code || wait(error))) {
    return {
      message:
        'This doorway can’t make a new account right now, so yours was not made. Wait a minute and try again.',
    };
  }
  if (status >= 400 && status < 500) {
    return { message: 'This doorway didn’t accept that, so your account was not made.' };
  }
  // No answer, or a fault part-way: the account may exist.
  return {
    message:
      'We don’t know whether your account was made, because your doorway didn’t say. Try to sign in with this username. If you can’t, create the account again.',
  };
}

/** The status (0 when no answer came back) and the doorway's code, if it gave one. */
function refusal(error: unknown): { status: number; code: string | null } {
  if (!(error instanceof HttpErrorResponse)) return { status: 0, code: null };
  const code = (error.error as { code?: unknown } | null)?.code;
  return { status: error.status, code: typeof code === 'string' ? code : null };
}

/** The seconds the doorway asks a person to wait, or null when it did not say. */
function wait(error: unknown): number | null {
  if (!(error instanceof HttpErrorResponse)) return null;
  const inBody = (error.error as { retryAfter?: unknown } | null)?.retryAfter;
  const seconds = Math.ceil(Number(inBody ?? error.headers.get('Retry-After') ?? 0));
  return seconds > 0 ? seconds : null;
}

function tooManyTries(error: unknown): string {
  const seconds = wait(error);
  if (seconds === null) return 'Too many tries. Wait a minute and try again.';
  if (seconds === 1) return 'Too many tries. Wait 1 second and try again.';
  if (seconds < 120) return `Too many tries. Wait ${seconds} seconds and try again.`;
  return `Too many tries. Wait ${Math.ceil(seconds / 60)} minutes and try again.`;
}
