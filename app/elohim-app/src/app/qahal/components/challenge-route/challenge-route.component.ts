import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component, computed, effect, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { GovernedItemService, type GovernedItem } from '../../services/governed-item.service';
import { kindWords } from '../../utils/plain-words';
import { FileChallengeComponent } from '../file-challenge/file-challenge.component';

import type { ChallengeView } from '@elohim/storage-client/generated';

/**
 * The page for filing a challenge, about the thing its address names:
 * /community/governance/challenges/new?entityType=content&entityId=abc
 */
@Component({
  selector: 'app-challenge-route',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, FileChallengeComponent],
  template: `
    <elohim-page-header>
      @if (item()?.link; as link) {
        <a slot="back" [routerLink]="link">{{ item()?.title ?? 'Back to it' }}</a>
      }
      <h1 slot="heading">File a challenge</h1>
      <p slot="purpose">
        @if (item(); as item) {
          Say what is wrong with
          {{ item.title ? '“' + item.title + '”' : kindWords(entityType()) }}, and why.
        } @else {
          Question something here that is wrong or unfair, and ask for an answer.
        }
      </p>
    </elohim-page-header>

    @if (entityType() && entityId()) {
      <app-file-challenge
        [entityType]="entityType()"
        [entityId]="entityId()"
        (challengeFiled)="onChallengeFiled($event)"
      />
    } @else {
      <elohim-state-panel state="empty">
        <h2 slot="heading">Start from the thing you want to question</h2>
        <p>A challenge is always about one thing. Open a household or group to question it.</p>
        <a slot="action" routerLink="/community/directory" [queryParams]="{ view: 'groups' }">
          Choose a group
        </a>
      </elohim-state-panel>
    }
  `,
  styles: `
    app-file-challenge {
      max-inline-size: 40rem;
    }
  `,
})
export class ChallengeRouteComponent {
  private readonly items = inject(GovernedItemService);
  private readonly router = inject(Router);
  private readonly queryParams = toSignal(inject(ActivatedRoute).queryParamMap);

  readonly kindWords = kindWords;

  readonly entityType = computed(() => this.queryParams()?.get('entityType') ?? '');
  readonly entityId = computed(() => this.queryParams()?.get('entityId') ?? '');
  readonly item = signal<GovernedItem | null>(null);

  constructor() {
    effect(() => {
      const [type, id] = [this.entityType(), this.entityId()];
      this.item.set(null);
      if (!type || !id) return;
      void this.items.describe(type, id).then(item => {
        if (id === this.entityId()) this.item.set(item);
      });
    });
  }

  onChallengeFiled(challenge: ChallengeView): void {
    void this.router.navigate(['/community', 'governance', 'challenges', challenge.id]);
  }
}
