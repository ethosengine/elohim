import 'elohim-core/register';

import { DatePipe } from '@angular/common';
import { CUSTOM_ELEMENTS_SCHEMA, Component, computed, effect, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink } from '@angular/router';

import { GovernanceApiService } from '@elohim/service';

import { GovernedItemService, type GovernedItem } from '../../services/governed-item.service';
import { nameTab } from '../../utils/name-tab';
import {
  challengeStateLabel,
  groundsLabel,
  kindWords,
  outcomeLabel,
  plainWords,
  standingLabel,
} from '../../utils/plain-words';

import type { ChallengeView } from '@elohim/storage-client/generated';

/** One challenge: what is questioned, why, and what came of it. */
@Component({
  selector: 'app-challenge-detail',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DatePipe, RouterLink],
  template: `
    <elohim-page-header>
      <a
        slot="back"
        routerLink="/community/governance/challenges"
        [queryParams]="{ entityType: challenge()?.entityType, entityId: challenge()?.entityId }"
      >
        Challenges
      </a>
      <h1 slot="heading">
        {{ challenge() ? groundsLabel(challenge()!.groundsPrimary) : 'Challenge' }}
      </h1>
      <p slot="purpose">
        @if (challenge(); as challenge) {
          {{ challengeStateLabel(challenge.state) }}.
        } @else {
          Something here that a person has questioned, and what came of it.
        }
      </p>
    </elohim-page-header>

    @if (challenge(); as challenge) {
      <dl>
        <dt>What it is about</dt>
        <dd>
          @if (item()?.link; as link) {
            <a [routerLink]="link">
              {{ item()?.title ?? 'Open ' + kindWords(challenge.entityType) }}
            </a>
          } @else {
            {{ plainWords(kindWords(challenge.entityType)) }}
          }
        </dd>

        <dt>What the person wrote</dt>
        <dd class="written">{{ evidence() }}</dd>

        <dt>How they are connected to it</dt>
        <dd>{{ standingLabel(challenge.standingBasis) }}</dd>

        @if (challenge.requestedOutcome) {
          <dt>What they ask for</dt>
          <dd>{{ outcomeLabel(challenge.requestedOutcome) }}</dd>
        }

        <dt>Filed</dt>
        <dd>{{ challenge.filedAt || challenge.createdAt | date: 'longDate' }}</dd>

        @if (challenge.responseReasoning) {
          <dt>The answer</dt>
          <dd class="written">{{ challenge.responseReasoning }}</dd>
        }
      </dl>
    } @else {
      <elohim-state-panel [attr.state]="state()" (retry)="load()">
        @switch (state()) {
          @case ('loading') {
            <h2 slot="heading">Finding this challenge</h2>
          }
          @case ('empty') {
            <h2 slot="heading">We couldn't find this challenge</h2>
            <p>The link may be wrong, or it is kept somewhere we cannot reach.</p>
            <a slot="action" routerLink="/community">Go to Community</a>
          }
          @default {
            <h2 slot="heading">We couldn't load this challenge</h2>
          }
        }
      </elohim-state-panel>
    }
  `,
  styles: `
    dl {
      display: grid;
      grid-template-columns: minmax(8rem, 14rem) 1fr;
      gap: var(--el-space-sm) var(--el-space-md);
      margin: 0;
      overflow-wrap: anywhere;
    }

    dt {
      color: var(--el-text-muted);
    }

    dd {
      max-inline-size: 65ch;
      margin: 0;
      color: var(--el-text-strong);
    }

    .written {
      white-space: pre-wrap;
    }

    @media (max-width: 40rem) {
      dl {
        grid-template-columns: 1fr;
        gap: var(--el-space-2xs);
      }

      dd {
        margin-block-end: var(--el-space-sm);
      }
    }
  `,
})
export class ChallengeDetailComponent {
  private readonly governanceApi = inject(GovernanceApiService);
  private readonly items = inject(GovernedItemService);
  private readonly params = toSignal(inject(ActivatedRoute).paramMap);
  private readonly id = computed(() => this.params()?.get('id') ?? '');

  readonly groundsLabel = groundsLabel;
  readonly standingLabel = standingLabel;
  readonly outcomeLabel = outcomeLabel;
  readonly challengeStateLabel = challengeStateLabel;
  readonly kindWords = kindWords;
  readonly plainWords = plainWords;

  readonly challenge = signal<ChallengeView | null>(null);
  readonly item = signal<GovernedItem | null>(null);
  readonly state = signal<'loading' | 'empty' | 'could-not-load'>('loading');

  /** What the person wrote, as words. The node may keep it as text or as a list of texts. */
  readonly evidence = computed(() => {
    const written: unknown = this.challenge()?.evidence;
    const texts = (Array.isArray(written) ? written : [written]).filter(
      (text): text is string => typeof text === 'string' && text.trim() !== ''
    );
    return texts.join('\n\n') || 'Nothing that can be shown here as words.';
  });

  constructor() {
    nameTab(() => {
      const challenge = this.challenge();
      if (!challenge) return null;
      const about = this.item()?.title ?? kindWords(challenge.entityType);
      return `${groundsLabel(challenge.groundsPrimary)}, about ${about}`;
    });
    effect(() => {
      if (this.id()) void this.load();
    });
  }

  async load(): Promise<void> {
    const id = this.id();
    this.challenge.set(null);
    this.item.set(null);
    this.state.set('loading');
    try {
      const challenge = await this.governanceApi.getChallenge(id);
      if (this.id() !== id) return;
      this.challenge.set(challenge);
      if (!challenge) {
        this.state.set('empty');
        return;
      }
      const item = await this.items.describe(challenge.entityType, challenge.entityId);
      if (this.id() === id) this.item.set(item);
    } catch {
      if (this.id() === id) this.state.set('could-not-load');
    }
  }
}
