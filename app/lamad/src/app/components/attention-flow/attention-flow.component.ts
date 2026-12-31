import { DatePipe } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  computed,
  inject,
  signal,
} from '@angular/core';
import { toObservable, toSignal } from '@angular/core/rxjs-interop';
import { RouterLink } from '@angular/router';

import { eprToUniversalHref } from '@elohim/service';
import { catchError, map, of, startWith, switchMap, type Observable } from 'rxjs';

import { LAMAD_STORAGE_CLIENT } from '../../interfaces/storage.interface';

import type { ObservationStreamEntryView } from '@elohim/storage-client/generated';

type History =
  | { status: 'loading' | 'signed-out' | 'could-not-load' }
  | { status: 'ready'; entries: ObservationStreamEntryView[] };

const MOST_SHOWN = 10;

/**
 * What a signed-in person has opened lately: each thing once, latest first, from
 * the same private stream /me/stream shows in full. Part of the learning page,
 * which gives it a heading.
 */
@Component({
  selector: 'app-attention-flow',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DatePipe, RouterLink],
  template: `
    <div data-testid="attention-flow">
      @if (rows().length > 0) {
        <ul>
          @for (row of rows(); track row.id) {
            <li data-testid="attention-event">
              <a [attr.href]="row.href">{{ row.name }}</a>
              <time [attr.datetime]="row.at.toISOString()">{{ row.at | date: 'mediumDate' }}</time>
            </li>
          }
        </ul>
        <p class="more">
          <a routerLink="/me/stream">See all of your stream</a>
        </p>
      } @else {
        <elohim-state-panel compact [attr.state]="panel().state" (retry)="reload()">
          <h3 slot="heading">{{ panel().heading }}</h3>
          @if (panel().words) {
            <p>{{ panel().words }}</p>
          }
          @if (history().status === 'signed-out') {
            <a slot="action" [attr.href]="signInHref">Sign in</a>
          }
        </elohim-state-panel>
      }
    </div>
  `,
  styleUrls: ['./attention-flow.component.css'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AttentionFlowComponent {
  private readonly storage = inject(LAMAD_STORAGE_CLIENT);
  private readonly attempt = signal(0);

  readonly signInHref = '/identity/login?returnUrl=%2Flamad%2Fme'; // route-literal-ok: the shell owns sign-in, reached by a full load

  readonly history = toSignal(toObservable(this.attempt).pipe(switchMap(() => this.read())), {
    initialValue: { status: 'loading' } as History,
  });

  /** The node sends the newest first, so the first mention of a thing is the latest one. */
  readonly rows = computed(() => {
    const history = this.history();
    const latest = new Map<string, ObservationStreamEntryView>();
    for (const entry of history.status === 'ready' ? history.entries : []) {
      if (entry.subjectCid && !latest.has(entry.subjectCid)) latest.set(entry.subjectCid, entry);
    }
    return [...latest].slice(0, MOST_SHOWN).map(([id, entry]) => ({
      id,
      at: new Date(entry.observedAt * 1000),
      href: eprToUniversalHref({ id, tier: 'head' }),
      name: entry.title ?? 'Something whose name has not arrived',
    }));
  });

  readonly panel = computed(() => {
    switch (this.history().status) {
      case 'loading':
        return {
          state: 'loading',
          heading: 'Reading what you have opened',
          words: '',
        };
      case 'signed-out':
        return {
          state: 'not-permitted',
          heading: 'Sign in to see what you have opened',
          words: 'It is recorded only in the name of someone who is signed in.',
        };
      case 'could-not-load':
        return {
          state: 'could-not-load',
          heading: "We couldn't load what you have opened",
          words: '',
        };
      default:
        return {
          state: 'empty',
          heading: 'Nothing recorded lately',
          words: 'A lesson you open while signed in is listed here once you leave it.',
        };
    }
  });

  reload(): void {
    this.attempt.update(n => n + 1);
  }

  private read(): Observable<History> {
    return this.storage.getObservationStream({ lens: 'content' }).pipe(
      // No stream at all means nobody is signed in: the client asked nothing.
      map(
        (view): History =>
          view ? { status: 'ready', entries: view.entries } : { status: 'signed-out' }
      ),
      catchError(() => of<History>({ status: 'could-not-load' })),
      startWith<History>({ status: 'loading' })
    );
  }
}
