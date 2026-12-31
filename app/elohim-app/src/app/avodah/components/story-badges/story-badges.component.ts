import 'elohim-core/register';

import { Component, computed, CUSTOM_ELEMENTS_SCHEMA, input } from '@angular/core';

import { parseWorkStoryMeta } from '../../models/work-story.model';
import { CADENCE_WORDS, PRIORITY_WORDS, VISIBILITY_WORDS } from '../../models/work-words';

import type { ContentNode } from '@app/lamad/models/content-node.model';

/** What sets a story apart, in words. Medium priority is the usual one and is not said. */
@Component({
  selector: 'app-story-badges',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    @if (priority(); as priority) {
      <span class="badge" [attr.data-priority]="meta().priority">{{ priority }} priority</span>
    }
    @if (meta().attestationGates?.length) {
      <span class="badge" data-testid="badge-attestation">
        <elohim-icon name="recognition"></elohim-icon>
        Learning needed first
      </span>
    }
    @if (meta().visibility === 'exchange') {
      <span class="badge" data-testid="badge-exchange">
        <elohim-icon name="exchange"></elohim-icon>
        {{ anyone }}
      </span>
    }
    @if (cadence(); as cadence) {
      <span class="badge" data-testid="badge-cadence">
        <elohim-icon name="autorenew"></elohim-icon>
        {{ cadence }}
      </span>
    }
  `,
  styles: `
    :host {
      display: flex;
      flex-wrap: wrap;
      gap: var(--el-space-2xs);
    }

    .badge {
      display: inline-flex;
      align-items: center;
      gap: var(--el-space-2xs);
      padding: 0.125rem var(--el-space-xs);
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-pill);
      background: var(--el-surface-2);
      color: var(--el-text);
      font-size: 0.8125rem;

      --elohim-icon-size: 1rem;
    }

    [data-priority='urgent'] {
      border-color: var(--el-error-line);
      background: var(--el-error-soft);
      color: var(--el-error);
    }

    [data-priority='high'] {
      border-color: var(--el-caution-line);
      background: var(--el-caution-soft);
      color: var(--el-caution);
    }
  `,
})
export class StoryBadgesComponent {
  readonly story = input.required<ContentNode>();
  /** Off where the page already says how often the story repeats. */
  readonly showCadence = input(true);

  readonly anyone = VISIBILITY_WORDS.exchange;
  readonly meta = computed(() => parseWorkStoryMeta(this.story().metadata));
  readonly priority = computed(() => {
    const { priority } = this.meta();
    return priority && priority !== 'medium' ? PRIORITY_WORDS[priority] : null;
  });
  readonly cadence = computed(() => {
    const { cadence } = this.meta();
    return cadence && this.showCadence() ? CADENCE_WORDS[cadence.interval ?? 'custom'] : null;
  });
}
