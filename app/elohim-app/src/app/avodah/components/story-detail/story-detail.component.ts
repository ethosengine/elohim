import 'elohim-core/register';

import {
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  inject,
  resource,
  signal,
} from '@angular/core';
import { takeUntilDestroyed, toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { eprToUniversalHref } from '@elohim/service';

import { assigneeWords, parseWorkStoryMeta } from '../../models/work-story.model';
import {
  CADENCE_WORDS,
  dayWords,
  pointsWords,
  PRIORITY_WORDS,
  VISIBILITY_WORDS,
} from '../../models/work-words';
import { AvodahApiService } from '../../services/avodah-api.service';
import { ProjectWorkStore } from '../../services/project-work.store';
import { StoryAttachmentsComponent } from '../story-attachments/story-attachments.component';

/** One story: what the work is, where it stands, and what goes with it. */
@Component({
  selector: 'app-story-detail',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, StoryAttachmentsComponent],
  providers: [ProjectWorkStore],
  template: `
    <elohim-page-header>
      <a
        slot="back"
        [routerLink]="['/avodah/projects', projectId(), 'board']"
        data-testid="back-to-board"
      >
        {{ store.project()?.title ?? 'Back to the board' }}
      </a>
      <h1 slot="heading" data-testid="story-title">{{ story()?.title ?? 'Story' }}</h1>
      @if (story(); as story) {
        <p slot="purpose" data-testid="story-desc">
          {{ story.description || 'Nobody has described this story yet.' }}
        </p>
        @if (!editing()) {
          <button slot="actions" type="button" (click)="editing.set(true)">Edit</button>
        }
      }
    </elohim-page-header>

    @if (story(); as story) {
      <p class="notice" role="status" data-testid="work-notice">{{ store.notice() }}</p>

      @if (editing()) {
        <form class="edit" (submit)="saveWords($event)" (keydown.escape)="editing.set(false)">
          <label for="story-name">Name</label>
          <input
            id="story-name"
            name="title"
            type="text"
            required
            [value]="story.title"
            data-testid="title-input"
          />
          <label for="story-about">What needs doing</label>
          <textarea
            id="story-about"
            name="description"
            rows="4"
            [value]="story.description"
            data-testid="desc-input"
          ></textarea>
          <div class="actions">
            <button type="submit" class="button primary">Save</button>
            <button type="button" class="button" (click)="editing.set(false)">Cancel</button>
          </div>
        </form>
      }

      <div class="choices">
        <label>
          Stage
          <select (change)="store.move(story, chosen($event))" data-testid="status-select">
            @for (column of store.columns(); track column.id) {
              <option [value]="column.id" [selected]="column.id === meta().status">
                {{ column.name }}
              </option>
            }
          </select>
        </label>
        <label>
          Priority
          <select (change)="save('priority', $event)" data-testid="priority-select">
            @for (entry of priorities; track entry[0]) {
              <option [value]="entry[0]" [selected]="entry[0] === meta().priority">
                {{ entry[1] }}
              </option>
            }
          </select>
        </label>
        <label>
          Meant for
          <select (change)="save('visibility', $event)" data-testid="visibility-select">
            @for (entry of audiences; track entry[0]) {
              <option [value]="entry[0]" [selected]="entry[0] === meta().visibility">
                {{ entry[1] }}
              </option>
            }
          </select>
        </label>
      </div>

      <dl>
        @for (fact of facts(); track fact.name) {
          <div>
            <dt>{{ fact.name }}</dt>
            <dd>{{ fact.value }}</dd>
          </div>
        }
      </dl>

      @if (gateIds().length > 0) {
        <section>
          <h2>What to learn first</h2>
          @if (gates.error()) {
            <elohim-state-panel state="could-not-load" compact (retry)="gates.reload()">
              <h3 slot="heading">We couldn't load this list</h3>
            </elohim-state-panel>
          } @else {
            <ul>
              @for (gate of gates.value() ?? []; track $index) {
                <li>
                  @if (gate) {
                    <a [routerLink]="hrefOf(gate.id)">{{ gate.title || 'Untitled' }}</a>
                  } @else {
                    Something that is no longer here, or is not shared with you
                  }
                </li>
              }
            </ul>
          }
        </section>
      }

      <section>
        <h2>Attached</h2>
        <app-story-attachments [storyId]="story.id" />
      </section>
    } @else {
      <elohim-state-panel [attr.state]="panel()" (retry)="store.reload()">
        @switch (panel()) {
          @case ('loading') {
            <h2 slot="heading">Opening the story</h2>
          }
          @case ('could-not-load') {
            <h2 slot="heading">We couldn't load the story</h2>
            <p>We could not reach it just now. Try again in a moment.</p>
          }
          @default {
            <h2 slot="heading">There is no story here for you to open</h2>
            <p>It may have been removed, or it may not be shared with you.</p>
            <a slot="action" routerLink="/avodah/projects">See all projects</a>
          }
        }
      </elohim-state-panel>
    }
  `,
  host: { class: 'page el-page' },
  styleUrl: '../../avodah.css',
  styles: `
    .notice {
      margin-block-end: var(--el-space-sm);
    }

    .edit {
      display: grid;
      gap: var(--el-space-xs);
      max-inline-size: 40rem;
      margin-block-end: var(--el-space-lg);
    }

    .choices,
    dl {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(13rem, 100%), 1fr));
      gap: var(--el-space-sm);
      margin-block: 0 var(--el-space-md);
    }

    .choices label {
      display: grid;
      gap: var(--el-space-2xs);
      font-size: 0.9375rem;
    }

    dt {
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }

    dd {
      margin: 0;
      color: var(--el-text-strong);
    }

    h2 {
      margin-block: var(--el-space-lg) var(--el-space-xs);
      font-size: 1.375rem;
    }

    ul {
      margin: 0;
      padding-inline-start: var(--el-space-md);
    }

    li a {
      color: var(--el-link);
    }
  `,
})
export class StoryDetailComponent {
  readonly store = inject(ProjectWorkStore);
  private readonly api = inject(AvodahApiService);
  private readonly me = inject(SignedInPersonService);
  private readonly route = inject(ActivatedRoute);
  private readonly address = toSignal(this.route.paramMap, {
    initialValue: this.route.snapshot.paramMap,
  });

  readonly priorities = Object.entries(PRIORITY_WORDS);
  readonly audiences = Object.entries(VISIBILITY_WORDS);
  readonly editing = signal(false);

  readonly projectId = computed(() => this.address().get('id') ?? '');
  readonly story = computed(() => {
    if (this.store.state() !== 'ready') return undefined;
    return this.store.stories().find(s => s.id === this.address().get('storyId'));
  });
  readonly meta = computed(() => parseWorkStoryMeta(this.story()?.metadata ?? {}));
  readonly panel = computed(() => {
    const state = this.store.state();
    return state === 'loading' || state === 'could-not-load' ? state : 'empty';
  });

  readonly facts = computed(() => {
    const { cadence, storyPoints } = this.meta();
    const tags = this.story()?.tags ?? [];
    const next = dayWords(cadence?.nextOccurrence);
    const often = cadence ? CADENCE_WORDS[cadence.interval ?? 'custom'] : 'No, it is done once';
    return [
      { name: 'Given to', value: assigneeWords(this.meta(), this.me.person()) },
      { name: 'Size', value: storyPoints === undefined ? 'Not set' : pointsWords(storyPoints) },
      { name: 'Repeats', value: next ? `${often}, next on ${next}` : often },
      { name: 'Tags', value: tags.length > 0 ? tags.map(t => `#${t}`).join(' ') : 'None' },
    ];
  });

  /** The ids as one string, so a change to anything else in the story does not read them again. */
  private readonly gateKey = computed(() => JSON.stringify(this.meta().attestationGates ?? []));
  readonly gateIds = computed(() => JSON.parse(this.gateKey()) as string[]);
  readonly gates = resource({
    params: () => this.gateIds(),
    loader: async ({ params }) => this.api.getContentByIds(params),
  });

  constructor() {
    this.route.paramMap
      .pipe(takeUntilDestroyed())
      .subscribe(params => void this.store.open(params.get('id') ?? ''));
  }

  hrefOf(id: string): string {
    return eprToUniversalHref({ id, tier: 'head' });
  }

  chosen(event: Event): string {
    return (event.target as HTMLSelectElement).value;
  }

  save(field: 'priority' | 'visibility', event: Event): void {
    const story = this.story();
    if (story) void this.store.save(story, { metadata: { [field]: this.chosen(event) } });
  }

  async saveWords(event: Event): Promise<void> {
    event.preventDefault();
    const story = this.story();
    const words = new FormData(event.target as HTMLFormElement);
    const title = (words.get('title') as string).trim();
    const description = (words.get('description') as string).trim();
    if (!story || !title) return;
    const same = title === story.title && description === story.description;
    // When it is not saved the form stays open with the words still in it.
    if (same || (await this.store.save(story, { title, description }))) this.editing.set(false);
  }
}
