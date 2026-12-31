import { Injectable, inject } from '@angular/core';

import { catchError, map } from 'rxjs/operators';

import { Observable, of } from 'rxjs';

import { DataLoaderService } from './data-loader.service';

/**
 * The names of the records behind a list of ids, for pages whose own records
 * keep only the id. An id missing from the answer has no name this device can
 * show; say so in plain words and never print the id in its place.
 */
@Injectable({ providedIn: 'root' })
export class ContentNamesService {
  private readonly loader = inject(DataLoaderService);

  namesOf(ids: readonly (string | null | undefined)[]): Observable<ReadonlyMap<string, string>> {
    const wanted = [...new Set(ids.filter((id): id is string => !!id))];
    if (wanted.length === 0) return of(new Map<string, string>());
    return this.loader.batchGetContent(wanted).pipe(
      map(
        found =>
          new Map(
            [...found]
              .filter(([id, node]) => node.contentType !== 'placeholder' && node.title !== id)
              .map(([id, node]) => [id, node.title])
          )
      ),
      catchError(() => of(new Map<string, string>()))
    );
  }
}
