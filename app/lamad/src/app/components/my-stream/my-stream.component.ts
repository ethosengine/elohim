import { DatePipe } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  DestroyRef,
  OnInit,
  inject,
  signal,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { RouterModule } from '@angular/router';

import { BehaviorSubject, catchError, map, of, switchMap } from 'rxjs';

import { eprToUniversalHref } from '@elohim/service';

import { LAMAD_STORAGE_CLIENT } from '../../interfaces/storage.interface';

import type {
  ObservationStreamEntryView,
  ObservationStreamView,
} from '@elohim/storage-client/generated';

/**
 * The lens table of the observation-lifestream recipe
 * (elohim/elohim-storage/.epr-meta/elohim/algorithms/observation-lifestream-recipe.json).
 * The node applies the lens; this list only says each one in plain words.
 */
export const STREAM_LENSES = [
  { id: 'all', label: 'Everything' },
  { id: 'content', label: 'Lessons and other content' },
  { id: 'long-dwell', label: 'What held you for a minute or more' },
] as const;

type StreamState =
  | { status: 'loading' }
  | { status: 'ready'; view: ObservationStreamView }
  // Ruling R-A13: nobody is signed in, so the client asked the node nothing.
  // A stream that belongs to no one is not a node that failed, and the page
  // must not dress it as one.
  | { status: 'signed-out' }
  | { status: 'error' };

/**
 * MyStreamComponent — the person's own lifestream at /lamad/me/stream.
 *
 * Ruling R-A4: what they have looked at, witnessed as agent-private
 * observations on their own node, arranged by a governed recipe whose name
 * and content address are one press away under "How this list was made". The page renders the recipe's order
 * (newest first, then longest dwell) and never re-ranks it; what the view
 * cannot show or vouch for prints as named omission lines. An empty stream
 * still prints the recipe it was read through.
 *
 * A signed-out reader sees the honest signed-out line, never the error card
 * (R-A13): the lifestream is shown only to the person it belongs to, so with
 * nobody signed in there is no stream to read rather than a node to blame.
 */
@Component({
  selector: 'app-my-stream',
  standalone: true,
  imports: [DatePipe, RouterModule],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './my-stream.component.html',
  styleUrls: ['./my-stream.component.css'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class MyStreamComponent implements OnInit {
  private readonly storageClient = inject(LAMAD_STORAGE_CLIENT);
  private readonly destroyRef = inject(DestroyRef);
  private readonly lens$ = new BehaviorSubject<string>('all');

  readonly lenses = STREAM_LENSES;
  readonly lens = signal<string>('all');
  readonly state = signal<StreamState>({ status: 'loading' });
  readonly signInHref = '/identity/login?returnUrl=%2Flamad%2Fme%2Fstream'; // route-literal-ok: the shell owns sign-in, reached by a full load

  readonly view = computed(() => {
    const state = this.state();
    return state.status === 'ready' ? state.view : null;
  });

  /** The span the node looked over, in words: "7d" is "7 days". */
  readonly windowWords = computed(() => {
    const span = this.view()?.window ?? '';
    const parts = /^(\d+)([dh])$/.exec(span);
    if (!parts) return span;
    const unit = parts[2] === 'd' ? 'day' : 'hour';
    return parts[1] === '1' ? unit : `${parts[1]} ${unit}s`;
  });

  /** The one panel shown in place of a list, for whichever reason there is none. */
  readonly panel = computed(() => {
    switch (this.state().status) {
      case 'loading':
        return { state: 'loading', testid: null, heading: 'Reading your stream', words: '' };
      case 'signed-out':
        return {
          state: 'not-permitted',
          testid: 'stream-signed-out',
          heading: 'Sign in to see your stream',
          words:
            'What you look at is recorded only while you are signed in, and shown only to you.',
        };
      case 'error':
        return {
          state: 'could-not-load',
          testid: 'stream-error',
          heading: "We couldn't load your stream",
          words: 'Your node did not answer just now.',
        };
      default:
        return {
          state: 'empty',
          testid: 'stream-empty',
          heading: this.lens() === 'all' ? 'Nothing to show yet' : 'Nothing here with this choice',
          words: `Your node has no record like this from the last ${this.windowWords()}. Lessons you open while signed in will appear here.`,
        };
    }
  });

  ngOnInit(): void {
    this.lens$
      .pipe(
        switchMap(lens =>
          this.storageClient.getObservationStream({ lens }).pipe(
            map(
              (view): StreamState => (view ? { status: 'ready', view } : { status: 'signed-out' })
            ),
            catchError(() => of<StreamState>({ status: 'error' }))
          )
        ),
        takeUntilDestroyed(this.destroyRef)
      )
      .subscribe(state => this.state.set(state));
  }

  onLensChange(event: Event): void {
    const lens = (event.target as HTMLSelectElement).value;
    if (lens === this.lens()) return;
    this.lens.set(lens);
    this.reload();
  }

  reload(): void {
    this.state.set({ status: 'loading' });
    this.lens$.next(this.lens());
  }

  /** Mint the universal EPR address for an entry's subject (never a literal). */
  eprHref(subjectCid: string | null): string | null {
    return subjectCid ? eprToUniversalHref({ id: subjectCid, tier: 'head' }) : null;
  }

  /** What the entry is about, in words: its title, or that it has none here. */
  label(entry: ObservationStreamEntryView): string {
    if (entry.title) return entry.title;
    return entry.subjectCid ? 'Something whose name has not arrived' : 'Something not named';
  }

  /** Epoch seconds as an ISO instant for <time datetime>. */
  isoOf(epochSeconds: number): string {
    return new Date(epochSeconds * 1000).toISOString();
  }

  /** Dwell in words a person reads: "3.4 s", "42 s", "1 min 5 s". */
  formatDwell(ms: number): string {
    if (ms < 60_000) {
      const seconds = ms / 1000;
      return seconds < 10 ? `${seconds.toFixed(1)} s` : `${Math.round(seconds)} s`;
    }
    const minutes = Math.floor(ms / 60_000);
    const seconds = Math.round((ms % 60_000) / 1000);
    return seconds === 0 ? `${minutes} min` : `${minutes} min ${seconds} s`;
  }
}
