import { isSettledAnswer } from '@app/elohim/utils/request-failure';

/** The longest a failing poll waits before it asks again. */
const LONGEST_WAIT_MS = 5 * 60_000;

/**
 * Repeat `read` every `intervalMs` until the returned function is called.
 *
 * The next read is scheduled when the last one ends, so reads never pile up. The
 * wait doubles after each failure and returns to `intervalMs` after a success.
 * A settled answer (not found, not permitted) ends the polling: asking again
 * would get the same one. The failure is not lost: `read` records it in its
 * service's `failure` signal before it rejects.
 */
export function pollQuietly(read: () => Promise<unknown>, intervalMs: number): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let wait = intervalMs;
  let stopped = false;

  const schedule = (): void => {
    if (stopped) return;
    timer = setTimeout(() => {
      read().then(
        () => {
          wait = intervalMs;
          schedule();
        },
        (error: unknown) => {
          if (isSettledAnswer(error)) return;
          wait = Math.max(intervalMs, Math.min(wait * 2, LONGEST_WAIT_MS));
          schedule();
        }
      );
    }, wait);
  };
  schedule();

  return () => {
    stopped = true;
    clearTimeout(timer);
  };
}
