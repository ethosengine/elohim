import 'elohim-core/register';

import {
  CUSTOM_ELEMENTS_SCHEMA,
  Component,
  computed,
  effect,
  inject,
  untracked,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { CommunityRecordsService } from '../../services/community-records.service';
import { CollectiveCardComponent } from '../collective-card/collective-card.component';

/**
 * Community's front page: your own groups when you are signed in, then the places
 * to go. A card stands here only for a page that works.
 */
@Component({
  selector: 'app-community-home',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, CollectiveCardComponent],
  providers: [CommunityRecordsService],
  template: `
    <elohim-page-header>
      <h1 slot="heading">Community</h1>
      <p slot="purpose">
        The people, households and groups around you, and how you decide things together.
      </p>
    </elohim-page-header>

    @if (me.isSignedIn()) {
      <section>
        <elohim-page-header variant="section">
          <h2 slot="heading">Where you belong</h2>
        </elohim-page-header>
        @if (myGroups().length > 0) {
          <elohim-card-grid surface>
            @for (group of myGroups(); track group.id) {
              <app-collective-card [collective]="group" />
            }
          </elohim-card-grid>
        } @else {
          <elohim-state-panel compact [attr.state]="myGroupsState()" (retry)="load()">
            @switch (myGroupsState()) {
              @case ('loading') {
                <h3 slot="heading">Looking for your groups</h3>
              }
              @case ('empty') {
                <h3 slot="heading">You are not listed in a household or group yet</h3>
                <p>When one adds you, it shows here.</p>
              }
              @default {
                <h3 slot="heading">We couldn't load your groups</h3>
              }
            }
          </elohim-state-panel>
        }
      </section>
    }

    <section>
      <elohim-page-header variant="section">
        <h2 slot="heading">Look around</h2>
      </elohim-page-header>
      <elohim-card-grid surface>
        <a routerLink="/community/directory" data-testid="directory-link">
          <elohim-icon name="person"></elohim-icon>
          <strong>People</strong>
          <span>{{ counted(records.humans().length, 'person', 'people') }}</span>
        </a>
        <a routerLink="/community/directory" [queryParams]="{ view: 'households' }">
          <elohim-icon name="household"></elohim-icon>
          <strong>Households</strong>
          <span>{{ counted(records.households().length, 'household', 'households') }}</span>
        </a>
        <a routerLink="/community/directory" [queryParams]="{ view: 'groups' }">
          <elohim-icon name="community"></elohim-icon>
          <strong>Groups</strong>
          <span>{{ counted(records.groups().length, 'group', 'groups') }}</span>
        </a>
        <a routerLink="/community/governance/challenges">
          <elohim-icon name="governance"></elohim-icon>
          <strong>Challenges</strong>
          <span>What to do when you think something here is wrong</span>
        </a>
      </elohim-card-grid>
    </section>
  `,
  styles: `
    :host {
      display: grid;
      gap: var(--el-space-lg);
    }

    section {
      min-inline-size: 0;
    }

    elohim-card-grid a {
      display: grid;
      align-content: start;
      justify-items: start;
      gap: var(--el-space-2xs);
    }

    elohim-card-grid elohim-icon {
      color: var(--el-accent);
      font-size: 2rem;
    }

    strong {
      color: var(--el-text-strong);
      font-size: 1.125rem;
    }
  `,
})
export class CommunityHomeComponent {
  protected readonly me = inject(SignedInPersonService);
  protected readonly records = inject(CommunityRecordsService);

  readonly myGroups = computed(() => {
    const humanId = this.me.humanId();
    return humanId ? this.records.groupsOf(humanId) : [];
  });

  readonly myGroupsState = computed(() => {
    if (this.records.failure()) return 'could-not-load';
    if (this.records.loading() || this.records.participantsLoading()) return 'loading';
    // One list that did not arrive could be the one that names them.
    const heardFromAll =
      this.records.participantsByCollective().size === this.records.collectives().length;
    return heardFromAll ? 'empty' : 'could-not-load';
  });

  constructor() {
    effect(() => {
      this.me.isSignedIn();
      untracked(() => this.load());
    });
  }

  load(): void {
    this.records.load({ memberships: this.me.isSignedIn() });
  }

  /** A count, once the node has given one. Until then, and when it could not, no number. */
  counted(count: number, one: string, many: string): string {
    if (this.records.loading() || this.records.failure()) return `See the ${many} here`;
    if (count === 0) return `No ${many} listed yet`;
    return count === 1 ? `1 ${one} listed` : `${count} ${many} listed`;
  }
}
