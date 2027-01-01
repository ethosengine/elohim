/**
 * What the address and password steps say when something did not work. The
 * words are chosen from the answer's kind; a host's own error text is written
 * for its operators and is never shown.
 */

import type { LoginOutcome, ResolveOutcome } from '../services/standalone-resolver';

/** Why a typed address led to no doorway. */
export function addressProblem(outcome: ResolveOutcome, typed: string): string {
  if (outcome.reason === 'format') {
    return 'Type your name and your doorway, like name@alpha.elohim.host.';
  }
  const host = typed.slice(typed.indexOf('@') + 1);
  return `We could not find a doorway at ${host}. Check the part after the @, or try again in a moment.`;
}

export const UNREACHED = 'We couldn’t reach this page’s host, so nothing was checked. Try again.';

/** No answer from the host itself: a proxy or a starting host spoke. */
const NOT_THE_HOST = new Set([502, 503, 504]);

/** Why an address and password did not sign the person in. */
export function passwordProblem({ status = 0, retryAfter }: LoginOutcome): string {
  if (status === 401) {
    return 'That address and password don’t match. Check both and try again.';
  }
  if (status === 429) {
    return retryAfter
      ? `Too many tries for now. This is a wait: try again in ${retryAfter} seconds.`
      : 'Too many tries for now. This is a wait: try again in a little while.';
  }
  if (status === 403) return 'This is not open to you yet.';
  if (NOT_THE_HOST.has(status)) return UNREACHED;
  return 'Something went wrong, so you’re not signed in. Try again.';
}
