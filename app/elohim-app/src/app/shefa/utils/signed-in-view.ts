import { effect, inject, untracked } from '@angular/core';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { failureKind } from '@app/elohim/utils';

import type { ShefaAnswer } from '../components/shared/shefa-answer.component';

/** The part of a Shefa service that says how its last read went. */
interface Reading {
  failure(): unknown;
}

/** Read again. A failure is not lost here: the service keeps it in its `failure` signal. */
export function readAgain(read: () => Promise<unknown>): void {
  read().catch(() => undefined);
}

/**
 * Read now for the person who is signed in, and again whenever that changes. What
 * the last person saw is cleared first, and nothing is asked for a visitor.
 */
export function readForPerson(read: () => Promise<unknown>, clear: () => void): void {
  const me = inject(SignedInPersonService);
  effect(() => {
    const someone = me.humanId();
    untracked(() => {
      clear();
      if (someone) readAgain(read);
    });
  });
}

/** Why a page has nothing to show, or null when there is something. */
export function answerFor(
  me: SignedInPersonService,
  reading: Reading,
  view: unknown
): ShefaAnswer | null {
  if (!me.isSignedIn()) return 'not-signed-in';
  if (view) return null;
  const failure = reading.failure();
  return failure ? failureKind(failure) : 'loading';
}
