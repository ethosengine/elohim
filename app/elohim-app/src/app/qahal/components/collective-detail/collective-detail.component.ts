import 'elohim-core/register';

import { DatePipe } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import {
  CUSTOM_ELEMENTS_SCHEMA,
  Component,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { map } from 'rxjs/operators';

import { Subscription, forkJoin } from 'rxjs';

import { failureKind, readList, type FailureKind } from '@app/elohim/utils';

import { GovernanceApiService } from '@elohim/service';

import {
  currentMembers,
  isHousehold,
  type CollectiveEntry,
  type HumanEntry,
  type ParticipantEntry,
} from '../../services/community-records.service';
import { nameTab } from '../../utils/name-tab';
import {
  layerLabel,
  proposalKindLabel,
  proposalStateLabel,
  reachLabel,
  shownDescription,
} from '../../utils/plain-words';
import { UNNAMED_MEMBER, UNNAMED_PERSON, namedFirst, shownName } from '../../utils/shown-name';
import { FaceCardComponent } from '../face-card/face-card.component';
import { FeedbackMechanismGatewayComponent } from '../feedback-mechanism-gateway/feedback-mechanism-gateway.component';

import type { DiscussionView, ProposalView } from '@elohim/storage-client/generated';

export type DetailTab = 'members' | 'proposals' | 'discussions';

const COULD_NOT_LOAD = 'could-not-load';

/** A list that is on its way (null), has arrived, or did not arrive. */
type Arriving<T> = T[] | typeof COULD_NOT_LOAD | null;

interface Member {
  humanId: string;
  human: HumanEntry | undefined;
  role: string | null;
}

const EXCERPT_LENGTH = 80;

/** One household or group: who is in it, and what it is deciding and talking about. */
@Component({
  selector: 'app-collective-detail',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DatePipe, RouterLink, FaceCardComponent, FeedbackMechanismGatewayComponent],
  template: `
    <elohim-page-header>
      <a
        slot="back"
        routerLink="/community/directory"
        [queryParams]="{ view: isHousehold() ? 'households' : 'groups' }"
        data-testid="back-to-directory"
      >
        Directory
      </a>
      <h1 slot="heading">{{ collective()?.name ?? 'Household or group' }}</h1>
      <p slot="purpose">
        @if (collective()) {
          {{ purpose() }}
        } @else {
          The people in it, and what they are deciding together.
        }
      </p>
      @if (collective(); as group) {
        <a
          slot="actions"
          routerLink="/community/governance/sensemaking"
          [queryParams]="{ entityType: 'collective', entityId: group.id }"
          data-testid="sensemaking-link"
        >
          Where people agree
        </a>
      }
    </elohim-page-header>

    @if (!collective()) {
      <elohim-state-panel [attr.state]="pageState()" (retry)="load()">
        @switch (failure()) {
          @case ('not-found') {
            <h2 slot="heading">We couldn't find this group</h2>
            <p>It may have closed, or the link may be wrong.</p>
            <a slot="action" routerLink="/community/directory">See everyone in the directory</a>
          }
          @case ('not-permitted') {
            <h2 slot="heading">This group is not shared with you</h2>
            <p>Someone who belongs to it can invite you.</p>
          }
          @case ('could-not-load') {
            <h2 slot="heading">We couldn't load this group</h2>
          }
          @default {
            <h2 slot="heading">Finding this group</h2>
          }
        }
      </elohim-state-panel>
    } @else {
      <elohim-subnav label="Show" tabs>
        @for (tab of tabOptions; track tab.value) {
          <button
            type="button"
            role="tab"
            [id]="'collective-tab-' + tab.value"
            aria-controls="collective-panel"
            [attr.aria-selected]="activeTab() === tab.value"
            [attr.data-testid]="'tab-' + tab.value"
            (click)="setTab(tab.value)"
          >
            {{ tab.label }}
          </button>
        }
      </elohim-subnav>

      <div
        id="collective-panel"
        class="panel"
        role="tabpanel"
        [attr.aria-labelledby]="'collective-tab-' + activeTab()"
      >
        <div [attr.data-testid]="activeTab() + '-view'">
          @if (tabState(); as state) {
            <elohim-state-panel [attr.state]="state" (retry)="load()">
              @if (state === 'empty') {
                <h2 slot="heading">{{ emptyWords() }}</h2>
              }
            </elohim-state-panel>
          } @else {
            @switch (activeTab()) {
              @case ('members') {
                <elohim-card-grid surface>
                  @for (member of memberList(); track member.humanId) {
                    <app-face-card
                      [humanId]="member.humanId"
                      [displayName]="member.human?.displayName ?? null"
                      [profilePhotoUrl]="member.human?.profilePhotoUrl ?? null"
                      [bio]="member.human?.bio ?? null"
                      [roleTag]="member.role"
                      [unnamed]="unnamedMember"
                    />
                  }
                </elohim-card-grid>
              }
              @case ('proposals') {
                <elohim-card-grid surface>
                  @for (proposal of proposalList(); track proposal.id) {
                    <article>
                      <h2>{{ proposal.title }}</h2>
                      <p>{{ proposalStateLabel(proposal.status) }}</p>
                      <p class="quiet">
                        {{ proposalKindLabel(proposal.proposalType) }}.
                        {{ proposal.createdAt | date: 'mediumDate' }}
                      </p>
                    </article>
                  }
                </elohim-card-grid>
              }
              @case ('discussions') {
                <elohim-card-grid surface>
                  @for (discussion of discussionList(); track discussion.id) {
                    <article>
                      <h2>{{ discussion.title || excerpt(discussion.body) }}</h2>
                      <p class="quiet">
                        {{ authorOf(discussion) }}, {{ discussion.createdAt | date: 'mediumDate' }}
                      </p>
                    </article>
                  }
                </elohim-card-grid>
              }
            }
          }
        </div>
      </div>

      <app-feedback-mechanism-gateway [entityType]="'collective'" [entityId]="collective()!.id" />
    }
  `,
  styles: `
    .panel {
      padding-block: var(--el-space-md) var(--el-space-xl);
    }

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
export class CollectiveDetailComponent {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly http = inject(HttpClient);
  private readonly governanceApi = inject(GovernanceApiService);

  private readonly params = toSignal(this.route.paramMap);
  private readonly query = toSignal(this.route.queryParamMap);
  private readonly id = computed(() => this.params()?.get('id') ?? '');

  readonly tabOptions: readonly { label: string; value: DetailTab }[] = [
    { label: 'Members', value: 'members' },
    { label: 'Proposals', value: 'proposals' },
    { label: 'Discussions', value: 'discussions' },
  ];

  readonly unnamedMember = UNNAMED_MEMBER;
  readonly proposalStateLabel = proposalStateLabel;
  readonly proposalKindLabel = proposalKindLabel;

  readonly collective = signal<CollectiveEntry | null>(null);
  readonly failure = signal<FailureKind | null>(null);
  readonly members = signal<Arriving<Member>>(null);
  readonly proposals = signal<Arriving<ProposalView>>(null);
  readonly discussions = signal<Arriving<DiscussionView>>(null);
  private readonly humans = signal<HumanEntry[]>([]);
  private requests = new Subscription();

  readonly activeTab = computed<DetailTab>(() => {
    const asked = this.query()?.get('view');
    return this.tabOptions.find(tab => tab.value === asked)?.value ?? 'members';
  });

  readonly isHousehold = computed(() => {
    const collective = this.collective();
    return !!collective && isHousehold(collective);
  });

  readonly pageState = computed(() => {
    const failure = this.failure();
    return failure === 'not-found' ? 'empty' : (failure ?? 'loading');
  });

  /** What it is, who can see it, and what it says about itself. */
  readonly purpose = computed(() => {
    const collective = this.collective();
    if (!collective) return '';
    const about = shownDescription(collective.description);
    const facts = [layerLabel(collective.governanceLayer)];
    if (collective.reach) facts.push(reachLabel(collective.reach));
    return [about, facts.join('. ')]
      .filter(words => !!words)
      .map(words => `${words?.replace(/\.$/, '')}.`)
      .join(' ');
  });

  readonly memberList = computed(() => arrived(this.members()));
  readonly proposalList = computed(() => arrived(this.proposals()));
  readonly discussionList = computed(() => arrived(this.discussions()));

  readonly tabState = computed<'loading' | 'could-not-load' | 'empty' | null>(() => {
    const list = this[this.activeTab()]();
    if (list === null) return 'loading';
    if (list === COULD_NOT_LOAD) return list;
    return list.length === 0 ? 'empty' : null;
  });

  readonly emptyWords = computed(
    () =>
      ({
        members: 'No members are listed yet',
        proposals: 'Nothing is being proposed yet',
        discussions: 'Nobody has started a discussion yet',
      })[this.activeTab()]
  );

  constructor() {
    nameTab(() => this.collective()?.name);
    effect(onCleanup => {
      if (!this.id()) return;
      untracked(() => this.load());
      onCleanup(() => this.requests.unsubscribe());
    });
  }

  setTab(tab: DetailTab): void {
    void this.router.navigate([], {
      relativeTo: this.route,
      queryParams: { view: tab === 'members' ? null : tab },
      queryParamsHandling: 'merge',
      replaceUrl: true,
    });
  }

  excerpt(body: string): string {
    return body.length > EXCERPT_LENGTH ? `${body.slice(0, EXCERPT_LENGTH)}…` : body;
  }

  authorOf(discussion: DiscussionView): string {
    const author = this.humans().find(human => human.id === discussion.authorPresenceId);
    return shownName(author?.displayName, author?.id) ?? UNNAMED_PERSON;
  }

  load(): void {
    const id = this.id();
    // The last group's words never stand under another group's address.
    this.collective.set(null);
    this.failure.set(null);
    this.members.set(null);
    this.proposals.set(null);
    this.discussions.set(null);

    const address = `/api/v1/collectives/${encodeURIComponent(id)}`;
    this.requests.unsubscribe();
    this.requests = new Subscription();
    this.requests.add(
      this.http.get<CollectiveEntry>(address).subscribe({
        next: collective => {
          this.collective.set(collective);
          this.requests.add(this.loadMembers(address, collective));
          void this.loadGovernance(id);
        },
        error: (error: unknown) => {
          const kind = failureKind(error);
          this.failure.set(kind === 'not-signed-in' ? 'not-permitted' : kind);
        },
      })
    );
  }

  private loadMembers(address: string, collective: CollectiveEntry): Subscription {
    return forkJoin({
      participants: this.http.get(`${address}/participants`),
      humans: this.http.get('/db/humans'),
    })
      .pipe(
        map(answer => {
          const humans = readList<HumanEntry>(answer.humans);
          const participants = currentMembers(readList<ParticipantEntry>(answer.participants));
          return { humans, members: membersOf(collective, participants, humans) };
        })
      )
      .subscribe({
        next: ({ humans, members }) => {
          this.humans.set(humans);
          this.members.set(members);
        },
        error: () => this.members.set(COULD_NOT_LOAD),
      });
  }

  private async loadGovernance(id: string): Promise<void> {
    const [proposals, discussions] = await Promise.allSettled([
      this.governanceApi.queryProposals(id),
      this.governanceApi.queryDiscussions(id),
    ]);
    if (this.id() !== id) return;
    this.proposals.set(proposals.status === 'fulfilled' ? proposals.value : COULD_NOT_LOAD);
    this.discussions.set(discussions.status === 'fulfilled' ? discussions.value : COULD_NOT_LOAD);
  }
}

function arrived<T>(list: Arriving<T>): T[] {
  return Array.isArray(list) ? list : [];
}

/** Everyone it lists, and everyone who names it as their home, each of them once. */
function membersOf(
  collective: CollectiveEntry,
  participants: ParticipantEntry[],
  humans: HumanEntry[]
): Member[] {
  const byId = new Map(humans.map(human => [human.id, human]));
  const members = new Map<string, Member>(
    participants.map(({ humanId, roleContext }) => [
      humanId,
      { humanId, human: byId.get(humanId), role: roleContext ?? null },
    ])
  );
  for (const human of humans) {
    const livesHere =
      !!human.householdId && [collective.id, collective.collectiveCid].includes(human.householdId);
    if (livesHere && !members.has(human.id)) {
      members.set(human.id, { humanId: human.id, human, role: null });
    }
  }
  return namedFirst([...members.values()], ({ human }) => shownName(human?.displayName, human?.id));
}
