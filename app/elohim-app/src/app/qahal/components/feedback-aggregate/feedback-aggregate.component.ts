import { Component, computed, effect, inject, input, signal } from '@angular/core';

import { GovernanceApiService } from '@elohim/service';

import { plainWords } from '../../utils/plain-words';

import type { SignalAggregateView } from '@elohim/storage-client/generated';

/**
 * What people have said about one thing, once somebody has.
 *
 * How alike they feel is said only when there are at least two people to compare. When
 * the numbers do not arrive it draws nothing: not knowing is not the same as nobody.
 */
@Component({
  selector: 'app-feedback-aggregate',
  standalone: true,
  template: `
    @if (aggregate()) {
      @if (people() === 0) {
        <p>No one has responded yet.</p>
      } @else {
        <p>
          {{ people() === 1 ? '1 person has' : people() + ' people have' }} responded.
          {{ agreement() }}
        </p>
        <ul>
          @for (entry of values(); track entry.label) {
            <li>
              <span>{{ entry.label }}</span>
              <progress
                [value]="entry.count"
                [max]="largest()"
                [attr.aria-label]="entry.label"
              ></progress>
              <span>{{ entry.count }}</span>
            </li>
          }
        </ul>
      }
    }
  `,
  styles: `
    :host {
      display: block;
    }

    p,
    ul {
      margin: 0;
      padding: 0;
    }

    ul {
      display: grid;
      gap: var(--el-space-2xs);
      max-inline-size: 28rem;
      padding-block-start: var(--el-space-xs);
      list-style: none;
    }

    li {
      display: grid;
      grid-template-columns: 9rem 1fr 2rem;
      align-items: center;
      gap: var(--el-space-xs);
      font-size: 0.875rem;
    }

    progress {
      inline-size: 100%;
      accent-color: var(--el-action);
    }
  `,
})
export class FeedbackAggregateComponent {
  readonly entityType = input.required<string>();
  readonly entityId = input.required<string>();
  /** Raise it to read the numbers again. */
  readonly refresh = input(0);

  private readonly governanceApi = inject(GovernanceApiService);

  readonly aggregate = signal<SignalAggregateView | null>(null);

  // The node writes these as plain JSON numbers whatever the type says.
  readonly people = computed(() => Number(this.aggregate()?.uniqueParticipants ?? 0));

  readonly agreement = computed(() => {
    const aggregate = this.aggregate();
    if (!aggregate || this.people() < 2) return '';
    if (aggregate.consensusStrength < 0.3) return 'They see it differently.';
    return aggregate.consensusStrength <= 0.7 ? 'Some of them agree.' : 'Most of them agree.';
  });

  readonly values = computed(() =>
    Object.entries(this.aggregate()?.byValue ?? {})
      .map(([value, count]) => ({
        // A graduated answer carries its question before a colon.
        label: plainWords(value.slice(value.indexOf(':') + 1)),
        count: Number(count ?? 0),
      }))
      .filter(({ count }) => count > 0)
      .sort((a, b) => b.count - a.count)
  );

  readonly largest = computed(() => this.values()[0]?.count ?? 1);

  constructor() {
    effect(() => {
      this.refresh();
      void this.load(this.entityType(), this.entityId());
    });
  }

  private async load(entityType: string, entityId: string): Promise<void> {
    const aggregate = await this.governanceApi
      .getSignalAggregate(entityType, entityId)
      .catch(() => null);
    if (this.entityId() === entityId) this.aggregate.set(aggregate);
  }
}
