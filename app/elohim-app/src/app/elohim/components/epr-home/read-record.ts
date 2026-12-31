import { HttpClient, HttpContext } from '@angular/common/http';

import { Observable, catchError, map, of, timeout } from 'rxjs';

import { ANONYMOUS_CONTENT_READ } from '../../interceptors/anonymous-content-read';
import { failureKind } from '../../utils';

const ANSWER_WITHIN_MS = 30_000;

/**
 * What a doorway answered when asked for a record: here it is, it is not here, it is held
 * from this reader, or the question itself did not get through.
 */
export type RecordAnswer =
  | { status: 'loaded'; raw: Record<string, unknown> }
  | { status: 'not-found' | 'held' | 'error' };

/**
 * Read one record as it is stored. It is read here because StorageClientService.getContent
 * drops the HTTP status of a refusal, and a refusal is not a failure to load.
 */
export function readRecord(
  http: HttpClient,
  baseUrl: string,
  id: string,
  anonymous: boolean
): Observable<RecordAnswer> {
  return http
    .get<Record<string, unknown>>(`${baseUrl}/db/content/${encodeURIComponent(id)}`, {
      context: new HttpContext().set(ANONYMOUS_CONTENT_READ, anonymous),
    })
    .pipe(
      timeout(ANSWER_WITHIN_MS),
      map((raw): RecordAnswer => (raw ? { status: 'loaded', raw } : { status: 'not-found' })),
      catchError((error: unknown) => of(refusal(error)))
    );
}

function refusal(error: unknown): RecordAnswer {
  switch (failureKind(error)) {
    case 'not-found':
      return { status: 'not-found' };
    case 'not-permitted':
    case 'not-signed-in':
      return { status: 'held' };
    default:
      return { status: 'error' };
  }
}
