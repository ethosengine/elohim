import { isPlatformBrowser } from '@angular/common';
import { Injectable, PLATFORM_ID, inject, signal } from '@angular/core';

import { catchError, from, map, mergeMap, of } from 'rxjs';

import { OBSERVATION_BEARER } from '@elohim/rea-runtime';

import { ContentNode } from '../../models/content-node.model';
import { PathService } from '../../services/path.service';

import { StepRecord, readRecord } from './path-outline';

/** Reads run a few at a time: a chapter can hold a dozen steps and each is its own request. */
const AT_ONCE = 4;

/**
 * What this browser has learned about a path's steps: the name on each record, and whether
 * the person may open it. A step is read when its lesson is on screen, not before, because
 * the node has no way to ask about many at once.
 */
@Injectable({ providedIn: 'root' })
export class StepRecordsService {
  private readonly paths = inject(PathService);
  private readonly bearer = inject(OBSERVATION_BEARER, { optional: true });
  private readonly inBrowser = isPlatformBrowser(inject(PLATFORM_ID));

  private readonly known = signal<ReadonlyMap<string, StepRecord>>(new Map());
  private readonly asked = new Set<string>();
  private readAs: string | null = null;

  /** Undefined until the record has been read. */
  get(id: string): StepRecord | undefined {
    return this.known().get(id);
  }

  /** Is anybody signed in? Decides whether signing in is worth offering. */
  isSignedIn(): boolean {
    return !!this.bearer?.();
  }

  remember(id: string, node: ContentNode | null | undefined): StepRecord {
    const record = readRecord(node);
    this.asked.add(id);
    this.known.update(known => new Map(known).set(id, record));
    return record;
  }

  /** Read the records of these steps that have not been read yet. */
  read(ids: string[]): void {
    if (!this.inBrowser) return;
    this.forgetIfSomeoneElse();
    const wanted = ids.filter(id => !this.asked.has(id));
    for (const id of wanted) this.asked.add(id);

    from(wanted)
      .pipe(
        mergeMap(
          id =>
            this.paths.getContentById(id).pipe(
              catchError(() => of(null)),
              map(node => ({ id, node }))
            ),
          AT_ONCE
        )
      )
      .subscribe(({ id, node }) => this.remember(id, node));
  }

  /** What is held from one person may be open to the next. */
  private forgetIfSomeoneElse(): void {
    const reader = this.bearer?.() ?? null;
    if (reader === this.readAs) return;
    this.readAs = reader;
    this.asked.clear();
    this.known.set(new Map());
  }
}
