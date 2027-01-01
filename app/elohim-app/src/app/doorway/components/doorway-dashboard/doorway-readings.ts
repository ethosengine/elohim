import { HttpErrorResponse } from '@angular/common/http';

import type { StabilityStatusView } from '../../../generated/stability-status-view';

/** Why a read brought nothing. `off` means the doorway has no part that could answer it. */
export type Problem = 'refused' | 'off' | 'failed';

/** The last good answer to a read, and what went wrong with the latest one, if anything did. */
export interface Reading<T> {
  value: T | null;
  readAt: Date | null;
  problem: Problem | null;
}

export const NOT_READ: Reading<never> = { value: null, readAt: null, problem: null };

export function problemOf(error: unknown): Problem {
  if (!(error instanceof HttpErrorResponse)) return 'failed';
  if (error.status === 401 || error.status === 403) return 'refused';
  // admin.rs answers this 503 for as long as no orchestrator is set up; any other 503 passes.
  const said = (error.error as { error?: unknown } | null)?.error;
  return error.status === 503 && said === 'Orchestrator not enabled' ? 'off' : 'failed';
}

/** A failed read keeps what was read before. */
export function nextReading<T>(before: Reading<T>, result: PromiseSettledResult<T>): Reading<T> {
  return result.status === 'fulfilled'
    ? { value: result.value, readAt: new Date(), problem: null }
    : { ...before, problem: problemOf(result.reason) };
}

/**
 * "6 of 7" nodes connected without trouble, or null when the doorway listens to none. A peer's
 * status is elohim-compute's `ServiceHealth`: Healthy, Degraded or Offline.
 */
export function connectedText(peers: StabilityStatusView['peers']): string | null {
  if (peers.length === 0) return null;
  return `${peers.filter(peer => peer.status === 'Healthy').length} of ${peers.length}`;
}
