/**
 * A call needed to know who the person is, and nobody is signed in.
 *
 * Thrown before any request leaves the browser, so a caller can offer "Sign in"
 * rather than show an empty list or a failure.
 */
export class NotSignedInError extends Error {
  override readonly name = 'NotSignedInError';

  constructor(message = 'Nobody is signed in.') {
    super(message);
  }
}

/** Is this the "nobody is signed in" answer, however it was wrapped? */
export function isNotSignedIn(error: unknown): boolean {
  if (error instanceof NotSignedInError) return true;
  const { name, cause } = (error ?? {}) as { name?: unknown; cause?: unknown };
  return name === 'NotSignedInError' || (cause !== undefined && isNotSignedIn(cause));
}

/** Words that were once passed where a person's id belongs. */
const PLACEHOLDER_IDS: ReadonlySet<string> = new Set([
  '',
  'current',
  'current-user',
  'me',
  'anonymous',
  'unknown',
]);

/** Ids minted in the browser for a visitor. They name a browser tab, not a person. */
const VISITOR_ID = /^(session|anon)-/;

/**
 * Does this value name a person the network could know?
 * False for a placeholder word, for a visitor's session id and for no value.
 */
export function isPersonId(id: string | null | undefined): id is string {
  return typeof id === 'string' && !PLACEHOLDER_IDS.has(id.trim()) && !VISITOR_ID.test(id);
}

/** The id itself, or {@link NotSignedInError} when it does not name a person. */
export function requirePersonId(id: string | null | undefined): string {
  if (!isPersonId(id)) throw new NotSignedInError();
  return id;
}
