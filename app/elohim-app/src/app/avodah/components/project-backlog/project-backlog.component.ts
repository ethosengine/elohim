import { Component, computed, CUSTOM_ELEMENTS_SCHEMA, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';

import { parseWorkStoryMeta } from '../../models/work-story.model';
import {
  CADENCE_WORDS,
  pointsWords,
  PRIORITY_WORDS,
  statusWords,
  VISIBILITY_WORDS,
} from '../../models/work-words';
import { ProjectWorkStore } from '../../services/project-work.store';
import { AddStoryComponent } from '../add-story/add-story.component';
import { ProjectFrameComponent } from '../project-frame/project-frame.component';
import { StoryBadgesComponent } from '../story-badges/story-badges.component';

/** Every story of a project in one list, with ways to narrow it. */
@Component({
  selector: 'app-project-backlog',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, AddStoryComponent, ProjectFrameComponent, StoryBadgesComponent],
  providers: [ProjectWorkStore],
  template: `
    <app-project-frame purpose="Every story in this project, whatever stage it is at.">
      @if (rows().length === 0) {
        <elohim-state-panel state="empty">
          <h2 slot="heading">No stories yet</h2>
          <p>A story is one piece of work, small enough for someone to take on.</p>
        </elohim-state-panel>
        <app-add-story
          class="alone"
          [column]="first().id"
          [columnName]="first().name"
          buttonTestid="btn-new-story"
          boxTestid="new-story-input"
        />
      } @else {
        <div class="bar">
          <label>
            Stage
            <select (change)="status.set(chosen($event))" data-testid="filter-status">
              <option value="" [selected]="!status()">All stages</option>
              @for (column of store.columns(); track column.id) {
                <option [value]="column.id">{{ column.name }}</option>
              }
            </select>
          </label>
          <label>
            Priority
            <select (change)="priority.set(chosen($event))" data-testid="filter-priority">
              <option value="" [selected]="!priority()">All priorities</option>
              @for (entry of priorities; track entry[0]) {
                <option [value]="entry[0]">{{ entry[1] }}</option>
              }
            </select>
          </label>
          <app-add-story
            [column]="first().id"
            [columnName]="first().name"
            buttonTestid="btn-new-story"
            boxTestid="new-story-input"
          />
        </div>
        <p class="quiet" role="status">{{ showing() }}</p>
        @if (shown().length > 0) {
          <table>
            <thead>
              <tr>
                <th scope="col">Story</th>
                <th scope="col">Stage</th>
                <th scope="col" class="wide">Priority</th>
                <th scope="col" class="wide">Points</th>
                <th scope="col" class="wide">Repeats</th>
                <th scope="col" class="wide">Meant for</th>
              </tr>
            </thead>
            <tbody>
              @for (row of shown(); track row.story.id) {
                <tr data-testid="backlog-row">
                  <td>
                    <a [routerLink]="['../stories', row.story.id]">{{ row.story.title }}</a>
                    <app-story-badges class="narrow" [story]="row.story" />
                  </td>
                  <td>{{ row.status }}</td>
                  <td class="wide">{{ row.priority }}</td>
                  <td class="wide">{{ row.points }}</td>
                  <td class="wide">{{ row.repeats }}</td>
                  <td class="wide">{{ row.audience }}</td>
                </tr>
              }
            </tbody>
          </table>
        } @else {
          <button type="button" class="button" (click)="showAll()">Show all stories</button>
        }
      }
    </app-project-frame>
  `,
  host: { class: 'page el-page' },
  styleUrl: '../../avodah.css',
  styles: `
    .alone {
      display: grid;
      justify-content: center;
      margin-block-start: var(--el-space-md);
    }

    .bar {
      display: flex;
      flex-wrap: wrap;
      align-items: end;
      gap: var(--el-space-sm);
      margin-block-end: var(--el-space-sm);
    }

    .bar label {
      display: grid;
      gap: var(--el-space-2xs);
      font-size: 0.9375rem;
    }

    .bar app-add-story {
      margin-inline-start: auto;
    }

    table {
      inline-size: 100%;
      border-collapse: collapse;
      background: var(--el-surface);
    }

    th,
    td {
      padding: var(--el-space-sm);
      border-block-end: 1px solid var(--el-border);
      text-align: start;
      vertical-align: top;
    }

    th {
      color: var(--el-text-muted);
      font-size: 0.875rem;
      font-weight: 500;
    }

    td a {
      color: var(--el-link);
      font-weight: 500;
      overflow-wrap: anywhere;
    }

    .narrow {
      display: none;
      margin-block-start: var(--el-space-xs);
    }

    /* On a phone the story's own marks say what the wider columns say. */
    @media (width < 48rem) {
      .wide {
        display: none;
      }

      .narrow {
        display: flex;
      }
    }
  `,
})
export class ProjectBacklogComponent {
  readonly store = inject(ProjectWorkStore);
  readonly priorities = Object.entries(PRIORITY_WORDS);

  readonly status = signal('');
  readonly priority = signal('');

  /** Where a new story starts. */
  readonly first = computed(() => this.store.columns()[0]);

  readonly rows = computed(() =>
    this.store.stories().map(story => {
      const meta = parseWorkStoryMeta(story.metadata);
      return {
        story,
        meta,
        status: statusWords(this.store.columns(), meta.status),
        priority: PRIORITY_WORDS[meta.priority ?? 'medium'],
        points: meta.storyPoints === undefined ? 'Not set' : pointsWords(meta.storyPoints),
        repeats: meta.cadence ? CADENCE_WORDS[meta.cadence.interval ?? 'custom'] : 'No',
        audience: VISIBILITY_WORDS[meta.visibility ?? 'private'],
      };
    })
  );

  readonly shown = computed(() =>
    this.rows().filter(
      ({ meta }) =>
        (!this.status() || meta.status === this.status()) &&
        (!this.priority() || meta.priority === this.priority())
    )
  );

  readonly showing = computed(() => {
    const shown = this.shown().length;
    const all = this.rows().length;
    if (shown === 0) return 'No stories match these choices.';
    if (shown < all) return `Showing ${shown} of ${all} stories`;
    return all === 1 ? '1 story' : `${all} stories`;
  });

  chosen(event: Event): string {
    return (event.target as HTMLSelectElement).value;
  }

  showAll(): void {
    this.status.set('');
    this.priority.set('');
  }
}
