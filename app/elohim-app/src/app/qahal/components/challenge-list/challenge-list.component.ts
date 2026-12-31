import 'elohim-core/register';

import { DatePipe } from '@angular/common';
import { CUSTOM_ELEMENTS_SCHEMA, Component, computed, effect, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink } from '@angular/router';

import { GovernanceApiService } from '@elohim/service';

import { GovernedItemService, type GovernedItem } from '../../services/governed-item.service';
import { nameTab } from '../../utils/name-tab';
import { challengeStateLabel, groundsLabel, kindWords } from '../../utils/plain-words';

import type { ChallengeView } from '@elohim/storage-client/generated';

/**
 * The challenges to one thing (`?entityType=content&entityId=…`).
 *
 * The node keeps challenges with the thing they question and has no list of them
 * all. Without a thing to ask about, the page says where to start and asks nothing.
 */
@Component({
  selector: 'app-challenge-list',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DatePipe, RouterLink],
  template: `
    <elohim-page-header>
      <h1 slot="heading">Challenges</h1>
      <p slot="purpose">
        @if (item()?.title; as title) {
          What people have questioned about “{{ title }}”.
        } @else {
          When something here is wrong or unfair, anyone can question it and ask for an answer.
        }
      </p>
      @if (about(); as about) {
        <a slot="actions" data-primary routerLink="new" [queryParams]="about">File a challenge</a>
      }
    </elohim-page-header>

    @if (!about()) {
      <elohim-state-panel state="empty">
        <h2 slot="heading">Start from the thing you want to question</h2>
        <p>
          Each challenge is kept with what it is about, so there is no one list of them all yet.
          Open a household or group to question it. What you read in Learn lists its own challenges.
        </p>
        <a slot="action" routerLink="/community/directory" [queryParams]="{ view: 'groups' }">
          Choose a group
        </a>
      </elohim-state-panel>
    } @else if (state(); as state) {
      <elohim-state-panel [attr.state]="state" (retry)="load()">
        @switch (state) {
          @case ('loading') {
            <h2 slot="heading">Looking for challenges</h2>
          }
          @case ('empty') {
            <h2 slot="heading">Nobody has challenged this</h2>
          }
          @default {
            <h2 slot="heading">We couldn't load the challenges</h2>
            <p>There may be some. Try again in a moment.</p>
          }
        }
      </elohim-state-panel>
    } @else {
      <elohim-card-grid surface>
        @for (challenge of challenges(); track challenge.id) {
          <article>
            <h2>
              <a [routerLink]="['/community/governance/challenges', challenge.id]">
                {{ groundsLabel(challenge.groundsPrimary) }}
              </a>
            </h2>
            <p>{{ challengeStateLabel(challenge.state) }}</p>
            <p class="quiet">
              About {{ item()?.title ?? kindWords(challenge.entityType) }}, filed
              {{ challenge.filedAt || challenge.createdAt | date: 'mediumDate' }}
            </p>
          </article>
        }
      </elohim-card-grid>
    }
  `,
  styles: `
    article {
      display: grid;
      align-content: start;
      gap: var(--el-space-2xs);
      overflow-wrap: anywhere;
    }

    h2,
    p {
      margin: 0;
    }

    article h2 {
      font-size: 1.125rem;
    }

    .quiet {
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }
  `,
})
export class ChallengeListComponent {
  private readonly governanceApi = inject(GovernanceApiService);
  private readonly items = inject(GovernedItemService);
  private readonly query = toSignal(inject(ActivatedRoute).queryParamMap);

  readonly groundsLabel = groundsLabel;
  readonly challengeStateLabel = challengeStateLabel;
  readonly kindWords = kindWords;

  /** The thing the address names, or null when it names none. */
  readonly about = computed(() => {
    const entityType = this.query()?.get('entityType');
    const entityId = this.query()?.get('entityId');
    return entityType && entityId ? { entityType, entityId } : null;
  });

  readonly item = signal<GovernedItem | null>(null);
  readonly challenges = signal<ChallengeView[]>([]);
  readonly state = signal<'loading' | 'empty' | 'could-not-load' | null>('loading');

  constructor() {
    nameTab(() => {
      const title = this.item()?.title;
      return title ? `Challenges to ${title}` : null;
    });
    effect(() => {
      if (this.about()) void this.load();
    });
  }

  async load(): Promise<void> {
    const about = this.about();
    if (!about) return;
    const isCurrent = (): boolean => this.about() === about;

    this.state.set('loading');
    this.item.set(null);
    void this.items.describe(about.entityType, about.entityId).then(item => {
      if (isCurrent()) this.item.set(item);
    });
    try {
      const challenges = await this.governanceApi.getChallengesForEntity(
        about.entityType,
        about.entityId
      );
      if (!isCurrent()) return;
      this.challenges.set(challenges);
      this.state.set(challenges.length === 0 ? 'empty' : null);
    } catch {
      if (isCurrent()) this.state.set('could-not-load');
    }
  }
}
