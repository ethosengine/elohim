import { HttpErrorResponse } from '@angular/common/http';
import { describe, expect, it } from 'vitest';

import { registerProblem, signInProblem } from './portal-words';

const answer = (status: number, error: unknown = null) => new HttpErrorResponse({ status, error });

describe('what sign-in and create-account say when the doorway refuses', () => {
  it.each([
    ['a wrong password', answer(401, { error: 'Invalid credentials' }), /don’t match/],
    ['too many tries', answer(429, { error: 'Too Many Requests', retryAfter: 30 }), /30 seconds/],
    ['a long wait', answer(429, { retryAfter: 600 }), /10 minutes/],
    ['a refused visitor', answer(403, { error: 'Forbidden' }), /not open to you yet/],
    ['no network', answer(0, new ProgressEvent('error')), /nothing was checked/],
    ['a dead proxy', answer(502, '<html>Bad Gateway</html>'), /nothing was checked/],
    ['a doorway starting up', answer(503, { status: 'catching-up' }), /nothing was checked/],
    ['no database', answer(503, { error: 'Database not available' }), /nothing was checked/],
    ['a fault', answer(500, { error: 'Database error: timeout' }), /you’re not signed in/],
  ])('sign in: %s', (_what, error, words) => {
    expect(signInProblem(error).message).toMatch(words);
  });

  it.each([
    ['a taken name', answer(409, { code: 'USER_EXISTS' }), /already taken/],
    ['an identity already here', answer(403, { code: 'IDENTITY_RECOVERY_REFUSED' }), /one already/],
    ['no room now', answer(503, { code: 'IDENTITY_BUSY' }), /was not made/],
    ['a doorway starting up', answer(503, { retryAfter: 30 }), /was not made/],
    // The doorway may have made the account before the answer was lost.
    ['an answer that was lost', answer(504), /don’t know whether/],
    ['a fault after saving', answer(500, { error: 'mismatch' }), /don’t know whether/],
  ])('create account: %s', (_what, error, words) => {
    expect(registerProblem(error).message).toMatch(words);
  });
});
