/**
 * What became of a change.
 *
 * `done` is claimed only from the doorway's own success shape, never from a 200 alone.
 */

import { HttpErrorResponse } from '@angular/common/http';

import { answeredStatus, refusalStatus, type Refused } from './read';

export type WriteResult =
  | { kind: 'done'; message: string | null }
  | Refused
  /** `message` is the doorway's own sentence, when it gave one. */
  | { kind: 'failed'; status: number | null; message: string | null };

export type WriteProblem = Exclude<WriteResult, { kind: 'done' }>;

/** Run a change and say how it ended. Never rejects. (`.then`: see `settle` in read.ts.) */
export function settleWrite<T>(
  ask: () => Promise<T>,
  succeeded: (answer: T) => boolean
): Promise<WriteResult> {
  return ask().then(
    (answer): WriteResult => {
      const message = sentence(answer, 'message');
      return succeeded(answer)
        ? { kind: 'done', message }
        : { kind: 'failed', status: 200, message: message ?? sentence(answer, 'error') };
    },
    (error: unknown): WriteResult => {
      const refusal = refusalStatus(error);
      if (refusal) return { kind: 'refused', status: refusal };
      const body: unknown = error instanceof HttpErrorResponse ? error.error : null;
      return { kind: 'failed', status: answeredStatus(error), message: sentence(body, 'error') };
    }
  );
}

/** Statuses after which nobody knows whether the change was made. */
const NO_ANSWER = new Set<number | null>([null, 502, 504]);

/**
 * What to tell a person about a change that was not made. `act` finishes "We couldn't …",
 * for example "remove elohim.host".
 */
export function writeProblem(result: WriteProblem, act: string): string {
  if (result.kind === 'refused') {
    return result.status === 401
      ? `We couldn't ${act}. Your sign-in has ended. Sign in again to continue.`
      : `We couldn't ${act}. Only this doorway's administrators can.`;
  }
  if (NO_ANSWER.has(result.status)) {
    return `We asked to ${act}, but no answer came back. Refresh to see whether it was done.`;
  }
  // A 5xx sentence is about the doorway's insides; a 4xx one is about what was asked.
  const why = (result.status ?? 500) < 500 ? result.message : null;
  return why ? `We couldn't ${act}. The doorway says: ${why}` : `We couldn't ${act}. Try again.`;
}

function sentence(body: unknown, field: string): string | null {
  if (typeof body !== 'object' || body === null) return null;
  const value = (body as Record<string, unknown>)[field];
  return typeof value === 'string' && value ? value : null;
}
