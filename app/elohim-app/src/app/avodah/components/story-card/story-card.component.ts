import { Component, computed, inject, input, output } from '@angular/core';
import { RouterLink } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { ContentNode } from '@app/lamad/models/content-node.model';

import {
  isAssignedTo,
  parseWorkStoryMeta,
  type WorkStoryMeta,
} from '../../models/work-story.model';
import { pointsWords } from '../../models/work-words';
import { StoryBadgesComponent } from '../story-badges/story-badges.component';

import type { BoardColumn } from '../../models/work-project.model';

/**
 * StoryCardComponent: one story on the board.
 *
 * The title opens the story. Given the board's columns, it also offers to move
 * the story, for everyone who does not drag: by keyboard, by touch, by voice.
 *
 * Part of the Avodah (עבודה) pillar: work as service, not commodity.
 */
@Component({
  selector: 'app-story-card',
  standalone: true,
  imports: [RouterLink, StoryBadgesComponent],
  template: `
    <article data-testid="story-card">
      <h3>
        <a
          [routerLink]="['/avodah/projects', meta().projectId, 'stories', story().id]"
          draggable="false"
        >
          {{ story().title }}
        </a>
      </h3>
      <app-story-badges [story]="story()" />
      <p class="quiet">{{ facts() }}</p>
      @if (columns().length > 0) {
        <label>
          <span>Move to</span>
          <select
            [id]="'move-' + story().id"
            [attr.aria-label]="'Move ' + story().title + ' to'"
            (change)="choose($event)"
          >
            @if (!inAColumn()) {
              <option value="" selected disabled>Choose a column</option>
            }
            @for (column of columns(); track column.id) {
              <option [value]="column.id" [selected]="column.id === meta().status">
                {{ column.name }}
              </option>
            }
          </select>
        </label>
      }
    </article>
  `,
  styleUrl: '../../avodah.css',
  styles: `
    article {
      display: grid;
      gap: var(--el-space-xs);
      padding: var(--el-space-sm);
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
    }

    h3 {
      margin: 0;
      font-size: 1.125rem;
      line-height: 1.4;
      overflow-wrap: anywhere;
    }

    a {
      color: var(--el-link);
    }

    .quiet {
      margin: 0;
      font-size: 0.875rem;
    }

    label {
      display: grid;
      gap: var(--el-space-2xs);
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }

    select {
      inline-size: 100%;
    }
  `,
})
export class StoryCardComponent {
  readonly story = input.required<ContentNode>();
  /** Where the story can be moved to. Leave it out where the card only shows it. */
  readonly columns = input<readonly BoardColumn[]>([]);
  /** The id of the column the person chose. */
  readonly moved = output<string>();

  private readonly me = inject(SignedInPersonService);

  readonly meta = computed<WorkStoryMeta>(() => parseWorkStoryMeta(this.story().metadata));
  readonly inAColumn = computed(() => this.columns().some(c => c.id === this.meta().status));

  readonly facts = computed(() => {
    const { assigneeId, storyPoints } = this.meta();
    const taker = isAssignedTo(this.meta(), this.me.person()) ? 'you' : 'someone else';
    return [
      `Given to ${assigneeId ? taker : 'no one yet'}`,
      ...(storyPoints === undefined ? [] : [pointsWords(storyPoints)]),
      ...this.story().tags.map(tag => `#${tag}`),
    ].join(' · ');
  });

  choose(event: Event): void {
    this.moved.emit((event.target as HTMLSelectElement).value);
  }
}
