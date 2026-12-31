import { isNotSignedIn } from './person-id';

/**
 * A request to the node that did not work. It keeps the HTTP status, so a caller
 * can tell "you may not see this" from "we could not reach it".
 */
export class RequestFailure extends Error {
  override readonly name = 'RequestFailure';

  constructor(
    message: string,
    /** The HTTP status, or null when no answer came back. */
    readonly status: number | null,
    cause?: unknown
  ) {
    super(message, { cause });
  }
}

/** The HTTP status an error carries, or null when no answer came back. */
export function failureStatus(error: unknown): number | null {
  const status = (error as { status?: unknown } | null | undefined)?.status;
  return typeof status === 'number' && status > 0 ? status : null;
}

/**
 * Did the node give its final answer? Asking again cannot change a "not found"
 * (404, 410) or a "you may not" (403), so it is neither retried nor an error.
 */
export function isSettledAnswer(error: unknown): boolean {
  const status = failureStatus(error);
  return status === 403 || status === 404 || status === 410;
}

/** The failures a page has different words and a different next step for. */
export type FailureKind = 'not-signed-in' | 'not-permitted' | 'not-found' | 'could-not-load';

/** Sort a failure into the state a page shows for it. */
export function failureKind(error: unknown): FailureKind {
  if (isNotSignedIn(error)) return 'not-signed-in';
  switch (failureStatus(error)) {
    case 401:
      return 'not-signed-in';
    case 403:
      return 'not-permitted';
    case 404:
    case 410:
      return 'not-found';
    default:
      return 'could-not-load';
  }
}
