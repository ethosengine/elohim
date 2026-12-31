import 'elohim-core/register';

import { Component, computed, CUSTOM_ELEMENTS_SCHEMA, inject } from '@angular/core';
import { RouterLink } from '@angular/router';

import { ContentNode } from '@app/lamad/models/content-node.model';

import { parseWorkStoryMeta, type CadenceInterval } from '../../models/work-story.model';
import { CADENCE_WORDS, dayWords, statusWords } from '../../models/work-words';
import { ProjectWorkStore } from '../../services/project-work.store';
import { ProjectFrameComponent } from '../project-frame/project-frame.component';
import { StoryBadgesComponent } from '../story-badges/story-badges.component';

const INTERVALS: CadenceInterval[] = ['daily', 'weekly', 'monthly', 'custom'];

/** The stories of a project that come round again, by how often. */
@Component({
  selector: 'app-task-list',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, ProjectFrameComponent, StoryBadgesComponent],
  providers: [ProjectWorkStore],
  template: `
    <app-project-frame purpose="Work that comes round again: every day, week or month.">
      @for (group of groups(); track group.interval) {
        <section>
          <h2>{{ group.name }}</h2>
          <ul>
            @for (task of group.tasks; track task.story.id) {
              <li data-testid="task-row">
                <div class="what">
                  <a [routerLink]="['../stories', task.story.id]">{{ task.story.title }}</a>
                  <span class="quiet">{{ task.facts }}</span>
                </div>
                <app-story-badges [story]="task.story" [showCadence]="false" />
                @if (store.doneColumn(); as done) {
                  @if (!task.done) {
                    <button
                      type="button"
                      class="button"
                      [attr.aria-label]="'Mark done: ' + task.story.title"
                      data-testid="task-check"
                      (click)="store.move(task.story, done.id)"
                    >
                      <elohim-icon name="check"></elohim-icon>
                      Mark done
                    </button>
                  }
                }
              </li>
            }
          </ul>
        </section>
      } @empty {
        <elohim-state-panel state="empty">
          <h2 slot="heading">Nothing in this project repeats</h2>
          <p>Choosing how often a story comes round is not built yet.</p>
        </elohim-state-panel>
      }
    </app-project-frame>
  `,
  host: { class: 'page el-page' },
  styleUrl: '../../avodah.css',
  styles: `
    h2 {
      margin-block: var(--el-space-md) var(--el-space-xs);
      font-size: 1.375rem;
    }

    ul {
      margin: 0;
      padding: 0;
      list-style: none;
    }

    li {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--el-space-xs) var(--el-space-sm);
      padding-block: var(--el-space-sm);
      border-block-end: 1px solid var(--el-border);
    }

    .what {
      display: grid;
      flex: 1 1 14rem;
      gap: var(--el-space-2xs);
    }

    a {
      color: var(--el-link);
      font-weight: 500;
      overflow-wrap: anywhere;
    }
  `,
})
export class TaskListComponent {
  readonly store = inject(ProjectWorkStore);

  readonly groups = computed(() =>
    INTERVALS.map(interval => ({
      interval,
      name: CADENCE_WORDS[interval],
      tasks: this.store
        .stories()
        .filter(s => {
          const { cadence } = parseWorkStoryMeta(s.metadata);
          return cadence && (cadence.interval ?? 'custom') === interval;
        })
        .map(story => this.task(story)),
    })).filter(group => group.tasks.length > 0)
  );

  private task(story: ContentNode): { story: ContentNode; done: boolean; facts: string } {
    const { status, cadence } = parseWorkStoryMeta(story.metadata);
    const next = dayWords(cadence?.nextOccurrence);
    const stage = statusWords(this.store.columns(), status);
    return {
      story,
      done: status === this.store.doneColumn()?.id,
      facts: next ? `${stage} · Next on ${next}` : stage,
    };
  }
}
