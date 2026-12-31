import {
  afterNextRender,
  Component,
  computed,
  DOCUMENT,
  inject,
  Injector,
  signal,
} from '@angular/core';

import { ContentNode } from '@app/lamad/models/content-node.model';

import { parseWorkStoryMeta } from '../../models/work-story.model';
import { statusWords } from '../../models/work-words';
import { ProjectWorkStore } from '../../services/project-work.store';
import { AddStoryComponent } from '../add-story/add-story.component';
import { ProjectFrameComponent } from '../project-frame/project-frame.component';
import { StoryCardComponent } from '../story-card/story-card.component';

import type { BoardColumn } from '../../models/work-project.model';

interface Lane {
  column: BoardColumn;
  stories: ContentNode[];
  /** False for the lane of stories whose status is not a column of this board. */
  onBoard: boolean;
}

/** A project's stories, side by side in the columns they stand in. */
@Component({
  selector: 'app-project-board',
  standalone: true,
  imports: [AddStoryComponent, ProjectFrameComponent, StoryCardComponent],
  providers: [ProjectWorkStore],
  template: `
    <app-project-frame
      purpose="Each column is a stage of the work. Move a story along as the work goes on."
    >
      <div class="lanes" tabindex="0" role="region" aria-label="Board">
        @for (lane of lanes(); track lane.column.id) {
          <section
            [attr.aria-labelledby]="'lane-' + lane.column.id"
            [class.over]="over() === lane.column.id"
            (dragover)="onDragOver($event, lane)"
            (dragleave)="over.set(null)"
            (drop)="onDrop($event, lane)"
          >
            <h2 [id]="'lane-' + lane.column.id">
              {{ lane.column.name }}
              <span class="quiet">{{ lane.stories.length }}</span>
            </h2>
            @for (story of lane.stories; track story.id) {
              <app-story-card
                [story]="story"
                [columns]="store.columns()"
                draggable="true"
                (dragstart)="onDragStart($event, story)"
                (moved)="move(story, $event)"
              />
            }
            @if (lane.onBoard) {
              <app-add-story [column]="lane.column.id" [columnName]="lane.column.name" />
            }
          </section>
        }
      </div>
    </app-project-frame>
  `,
  host: { class: 'page el-page' },
  styleUrl: '../../avodah.css',
  styles: `
    .lanes {
      display: grid;
      gap: var(--el-space-sm);
    }

    section {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      align-content: start;
      gap: var(--el-space-xs);
      min-inline-size: 0;
      padding: var(--el-space-sm);
      border: 1px solid transparent;
      border-radius: var(--el-radius-md);
      background: var(--el-surface-2);
    }

    section.over {
      border-color: var(--el-action);
      background: var(--el-action-soft);
    }

    h2 {
      display: flex;
      justify-content: space-between;
      margin: 0;
      font-size: 1.125rem;
    }

    app-story-card {
      cursor: grab;
    }

    /* Stages stand side by side where there is room, and one under another on a phone. */
    @media (width >= 48rem) {
      .lanes {
        grid-auto-columns: minmax(13rem, 1fr);
        grid-auto-flow: column;
        overflow-x: auto;
      }
    }
  `,
})
export class ProjectBoardComponent {
  readonly store = inject(ProjectWorkStore);
  private readonly injector = inject(Injector);
  private readonly page = inject(DOCUMENT);
  private dragged: ContentNode | null = null;

  /** The column under what is being dragged. */
  readonly over = signal<string | null>(null);

  readonly lanes = computed<Lane[]>(() => {
    const lanes: Lane[] = this.store
      .columns()
      .map(column => ({ column, stories: [], onBoard: true }));
    const elsewhere: Lane = {
      column: { id: 'elsewhere', name: statusWords([], undefined) },
      stories: [],
      onBoard: false,
    };
    for (const story of this.store.stories()) {
      const { status } = parseWorkStoryMeta(story.metadata);
      (lanes.find(l => l.column.id === status) ?? elsewhere).stories.push(story);
    }
    return elsewhere.stories.length > 0 ? [...lanes, elsewhere] : lanes;
  });

  move(story: ContentNode, columnId: string): void {
    void this.store.move(story, columnId);
    // The card is drawn anew in its other column: a person using the keyboard goes with it.
    afterNextRender(() => this.page.getElementById(`move-${story.id}`)?.focus(), {
      injector: this.injector,
    });
  }

  onDragStart(event: DragEvent, story: ContentNode): void {
    this.dragged = story;
    event.dataTransfer?.setData('text/plain', story.title);
    if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move';
  }

  onDragOver(event: DragEvent, lane: Lane): void {
    if (!this.dragged || !lane.onBoard) return;
    event.preventDefault();
    this.over.set(lane.column.id);
  }

  onDrop(event: DragEvent, lane: Lane): void {
    event.preventDefault();
    this.over.set(null);
    const story = this.dragged;
    this.dragged = null;
    if (story && lane.onBoard) void this.store.move(story, lane.column.id);
  }
}
