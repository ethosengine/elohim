import { concatMap, expand, reduce } from 'rxjs/operators';

import { EMPTY, Observable, of, throwError } from 'rxjs';

/**
 * One page of a list, whichever way the node wrote it.
 *
 * The node answers most lists as `{ items, count, limit?, offset? }` and a few
 * (allocations, presences by content) as a bare array.
 */
export interface ListPage<T> {
  items: T[];
  /** The page size the node applied, when it says so. It may be less than was asked for. */
  limit?: number;
  /** False only when the answer is a bare array, which is always the whole list. */
  paged: boolean;
}

/** The node answered a list request with something that is not a list. */
export class NotAListError extends Error {
  override readonly name = 'NotAListError';

  constructor() {
    super('The answer was not a list.');
  }
}

/** Read one list answer. Anything that is neither form is an error and never an empty list. */
export function readListPage<T>(answer: unknown): ListPage<T> {
  if (Array.isArray(answer)) return { items: answer as T[], paged: false };

  const envelope = answer as { items?: unknown; limit?: unknown } | null | undefined;
  if (typeof envelope === 'object' && Array.isArray(envelope?.items)) {
    return {
      items: envelope.items as T[],
      limit: typeof envelope.limit === 'number' ? envelope.limit : undefined,
      paged: true,
    };
  }
  throw new NotAListError();
}

/** The items of one list answer, or {@link NotAListError}. */
export function readList<T>(answer: unknown): T[] {
  return readListPage<T>(answer).items;
}

/** What the node hands back when a request names no page size. */
const NODE_DEFAULT_LIMIT = 100;

/** Page size for every page after the first. The node lowers it where it has a ceiling. */
const FOLLOWING_LIMIT = 1000;

/** Far above any list the app reads whole. Reaching it means the paging itself is broken. */
const MAX_PAGES = 200;

export interface ReadAllOptions {
  /** Where to start. */
  offset?: number;
  /**
   * The node drops what this person may not see after it has cut the page, so a
   * short page does not mean the last page: read on until a page comes back empty.
   * An empty first page may only mean its rows were held back, so one full-sized
   * page has to come back empty too.
   */
  filteredAfterPaging?: boolean;
}

/**
 * Read a whole list, page after page, and emit it once.
 *
 * `fetchPage` receives no arguments for the first page, so the first request is
 * the plain one. It fails rather than return part of a list as if it were all.
 */
export function readWholeList<T>(
  fetchPage: (page?: { limit: number; offset: number }) => Observable<unknown>,
  { offset = 0, filteredAfterPaging = false }: ReadAllOptions = {}
): Observable<T[]> {
  interface Step {
    items: T[];
    next: { limit: number; offset: number } | null;
  }

  const step = (answer: unknown, at: number, asked: number): Step => {
    const page = readListPage<T>(answer);
    const size = page.limit ?? asked;
    const ended = filteredAfterPaging
      ? page.items.length === 0 && asked >= FOLLOWING_LIMIT
      : page.items.length < size;
    const last = !page.paged || size <= 0 || ended;
    return { items: page.items, next: last ? null : { limit: FOLLOWING_LIMIT, offset: at + size } };
  };

  return fetchPage().pipe(
    concatMap(answer => of(step(answer, offset, NODE_DEFAULT_LIMIT))),
    expand((previous, index) => {
      const { next } = previous;
      if (!next) return EMPTY;
      if (index + 1 >= MAX_PAGES) {
        return throwError(() => new Error('The list did not end.'));
      }
      return fetchPage(next).pipe(concatMap(answer => of(step(answer, next.offset, next.limit))));
    }),
    reduce<Step, T[]>((all, { items }) => all.concat(items), [])
  );
}
