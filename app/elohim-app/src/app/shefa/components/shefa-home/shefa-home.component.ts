import { DatePipe } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';

import { catchError } from 'rxjs/operators';

import { forkJoin, of, firstValueFrom } from 'rxjs';

import 'elohim-core/register';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { StorageApiService } from '@app/elohim/services/storage-api.service';
import { failureKind, isPersonId, type FailureKind } from '@app/elohim/utils';

import { SHEFA_PAGE_STYLES } from '../../utils/page-styles';
import { ago } from '../../utils/plain-words';
import { ShefaAnswerComponent, type ShefaAnswer } from '../shared/shefa-answer.component';

import type { EconomicEventView } from '@elohim/storage-client/generated';

/** How many of the newest records are read, and how many of them are listed. */
const READ = 100;
const LISTED = 10;

/** What somebody did, in the past tense, for each kind of record the node keeps. */
const DID: Record<string, string> = {
  use: 'used',
  produce: 'made',
  consume: 'used up',
  transfer: 'passed on',
  raise: 'added to',
  lower: 'took from',
  cite: 'cited',
  work: 'worked on',
  'deliver-service': 'helped with',
  appreciate: 'appreciated',
  accept: 'accepted',
};

const ICON: Record<string, string> = {
  use: 'visibility',
  produce: 'provision',
  consume: 'local_fire_department',
  transfer: 'exchange',
  raise: 'arrow_upward',
  lower: 'arrow_downward',
  cite: 'edit_note',
  work: 'work',
  'deliver-service': 'commitment',
  appreciate: 'care',
};

/**
 * The content a record is about, or null. Finishing something writes the content
 * as the receiver and leaves `contentId` empty.
 */
function contentOf(event: EconomicEventView): string | null {
  if (event.contentId) return event.contentId;
  const { receiver } = event;
  const isSomeone = receiver.startsWith('uhC') || isPersonId(receiver);
  return event.action === 'appreciate' || isSomeone ? null : event.receiver;
}

/** One record, as a sentence. */
interface Moment {
  id: string;
  icon: string;
  words: string;
  note: string | null;
  amount: string | null;
  when: string;
}

/**
 * Shefa's front page: what the signed-in person gave and received, from the
 * records the node keeps. It shows records or says why there are none.
 */
@Component({
  selector: 'app-shefa-home',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DatePipe, ShefaAnswerComponent],
  template: `
    <div class="page" data-testid="shefa-home">
      <elohim-page-header>
        <h1 slot="heading">Overview</h1>
        <p slot="purpose">What you have given and received, as the network recorded it.</p>
        @if (me.isSignedIn()) {
          <button slot="actions" type="button" [disabled]="loading()" (click)="load()">
            <elohim-icon name="refresh"></elohim-icon>
            {{ loading() ? 'Refreshing' : 'Refresh' }}
          </button>
        }
      </elohim-page-header>

      @if (answer(); as why) {
        <app-shefa-answer
          data-testid="shefa-home-answer"
          subject="what you gave and received"
          signedOutWords="Shefa keeps account of what people make, use and appreciate. Once you sign in, your part of it is here."
          [answer]="why"
          (retry)="load()"
        ></app-shefa-answer>
      } @else if (events().length === 0) {
        <elohim-state-panel state="empty" data-testid="shefa-home-empty">
          <h2 slot="heading">Nothing is recorded for you yet</h2>
          <p>
            When you finish something you are learning, or someone appreciates your work, it appears
            here.
          </p>
          <a slot="action" [attr.href]="lamadHref">Find something to learn</a>
        </elohim-state-panel>
      } @else {
        <elohim-card-grid surface role="list" style="--elohim-card-grid-min: 11rem">
          @for (stat of stats(); track stat.label) {
            <div role="listitem" class="stat">
              <span class="stat-value">{{ stat.value }}</span>
              <span class="stat-label">{{ stat.label }}</span>
            </div>
          }
        </elohim-card-grid>

        <section class="recent" aria-labelledby="shefa-recent">
          <elohim-page-header variant="section">
            <h2 slot="heading" id="shefa-recent">Most recent</h2>
          </elohim-page-header>
          <ul class="moments">
            @for (moment of moments(); track moment.id) {
              <li class="moment" data-testid="shefa-home-moment">
                <elohim-icon [attr.name]="moment.icon"></elohim-icon>
                <div>
                  <p class="moment-words">{{ moment.words }}</p>
                  @if (moment.note) {
                    <p class="moment-note">{{ moment.note }}</p>
                  }
                  <p class="moment-when">
                    @if (moment.amount) {
                      {{ moment.amount }} ·
                    }
                    {{ moment.when }}
                  </p>
                </div>
              </li>
            }
          </ul>
        </section>
      }

      @if (updatedAt(); as at) {
        <p class="updated" role="status">
          @if (failure() && events().length > 0) {
            We couldn't refresh this. It was last read at {{ at | date: 'shortTime' }}.
          } @else {
            Updated at {{ at | date: 'shortTime' }}.
          }
        </p>
      }
    </div>
  `,
  styles: [
    SHEFA_PAGE_STYLES,
    `
      .page {
        display: block;
      }

      .stat {
        display: flex;
        flex-direction: column;
        gap: var(--el-space-2xs);
      }

      .stat-value {
        color: var(--el-text-strong);
        font-size: 1.75rem;
        font-weight: 600;
        line-height: 1.2;
      }

      .stat-label,
      .moment-when,
      .updated {
        color: var(--el-text-muted);
        font-size: 0.875rem;
      }

      .recent {
        margin-block-start: var(--el-space-lg);
      }

      .moments {
        margin: 0;
        padding: 0;
        border: 1px solid var(--el-border);
        border-radius: var(--el-radius-md);
        background: var(--el-surface);
        list-style: none;
      }

      .moment {
        display: flex;
        gap: var(--el-space-sm);
        padding: var(--el-space-sm) var(--el-space-md);
        color: var(--el-text);
      }

      .moment + .moment {
        border-block-start: 1px solid var(--el-border);
      }

      .moment > div {
        min-inline-size: 0;
      }

      .moment p {
        margin: 0;
        overflow-wrap: anywhere;
      }

      .moment-words {
        color: var(--el-text-strong);
      }

      .updated {
        margin: var(--el-space-md) 0 0;
      }
    `,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ShefaHomeComponent {
  readonly lamadHref = '/lamad'; // route-literal-ok: sanctioned cross-bundle mount link (elohim-app gospel), not a minted content link

  protected readonly me = inject(SignedInPersonService);
  private readonly storage = inject(StorageApiService);

  readonly loading = signal(false);
  readonly failure = signal<FailureKind | null>(null);
  readonly updatedAt = signal<Date | null>(null);
  /** The newest records this person is part of. */
  readonly events = signal<EconomicEventView[]>([]);
  /** Titles of the content the listed records are about. */
  private readonly titles = signal<ReadonlyMap<string, string>>(new Map());

  /** Why there is nothing to show, or null when there is an answer to show. */
  protected readonly answer = computed<ShefaAnswer | null>(() => {
    if (!this.me.isSignedIn()) return 'not-signed-in';
    if (this.updatedAt()) return null;
    return this.failure() ?? 'loading';
  });

  readonly stats = computed(() => {
    const me = this.me.humanId();
    const events = this.events();
    const thanks = events.filter(e => e.action === 'appreciate');
    const others = new Set(events.flatMap(e => [e.provider, e.receiver]).filter(id => id !== me));
    // Only the newest are read, so a full page of them is "at least this many".
    const some = (n: number) => (events.length < READ ? `${n}` : `${n} or more`);
    return [
      { label: 'Records with you in them', value: some(events.length) },
      {
        label: 'Times your work was appreciated',
        value: some(thanks.filter(e => e.receiver === me).length),
      },
      {
        label: 'Times you appreciated others',
        value: some(thanks.filter(e => e.provider === me).length),
      },
      { label: 'People and things in them', value: some(others.size) },
    ];
  });

  readonly moments = computed(() =>
    this.events()
      .slice(0, LISTED)
      .map(event => this.asMoment(event))
  );

  constructor() {
    // Who is signed in can arrive seconds after the page does, and can change.
    effect(() => {
      this.me.humanId();
      untracked(() => {
        this.events.set([]);
        this.updatedAt.set(null);
        this.failure.set(null);
        void this.load();
      });
    });
  }

  async load(): Promise<void> {
    const agentId = this.me.humanId();
    if (!agentId) return;

    this.loading.set(true);
    try {
      const events = await firstValueFrom(this.storage.getEconomicEvents({ agentId, limit: READ }));
      if (this.me.humanId() !== agentId) return; // somebody else signed in meanwhile
      this.events.set(events);
      this.failure.set(null);
      this.updatedAt.set(new Date());
      this.readTitles(events.slice(0, LISTED));
    } catch (error: unknown) {
      if (this.me.humanId() === agentId) this.failure.set(failureKind(error));
    } finally {
      this.loading.set(false);
    }
  }

  /** The records hold content ids. A title that cannot be read leaves plain words. */
  private readTitles(events: EconomicEventView[]): void {
    const ids = [...new Set(events.map(contentOf).filter(id => id !== null))];
    if (ids.length === 0) return;
    forkJoin(ids.map(id => this.storage.getContent(id).pipe(catchError(() => of(null))))).subscribe(
      found =>
        this.titles.set(new Map(found.flatMap((c, i) => (c?.title ? [[ids[i], c.title]] : []))))
    );
  }

  private asMoment(event: EconomicEventView): Moment {
    const me = this.me.humanId();
    const byMe = event.provider === me;
    const title = this.titles().get(contentOf(event) ?? '');
    const unnamed = byMe ? 'something' : 'something of yours';
    const thing = title ? `“${title}”` : unnamed;
    const said = event.action === 'appreciate' ? event.note?.trim() : null;
    const value = event.resourceQuantityValue;
    const unit = event.resourceQuantityUnit?.replaceAll('-', ' ');
    const then = Date.parse(event.hasPointInTime);
    return {
      id: event.id,
      icon: ICON[event.action] ?? 'circle',
      words: `${byMe ? 'You' : 'Someone'} ${DID[event.action] ?? 'recorded'} ${thing}`,
      // Only an appreciation's note is somebody's own words; the others are written by the app.
      note: said ?? null,
      amount: value === null || !unit ? null : `${value} ${unit}`,
      when: Number.isNaN(then) ? 'time not recorded' : ago(Date.now() - then),
    };
  }
}
