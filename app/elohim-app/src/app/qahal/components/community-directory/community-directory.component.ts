import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component, OnInit, computed, inject } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router } from '@angular/router';

import {
  CommunityRecordsService,
  type CollectiveEntry,
  type HumanEntry,
} from '../../services/community-records.service';
import { namedFirst, shownName } from '../../utils/shown-name';
import { CollectiveCardComponent } from '../collective-card/collective-card.component';
import { FaceCardComponent } from '../face-card/face-card.component';

export type {
  CollectiveEntry,
  HumanEntry,
  ParticipantEntry,
} from '../../services/community-records.service';

export type DirectoryView = 'all' | 'households' | 'groups';

/**
 * Everyone here, and the households and groups they belong to. Each household and
 * group leads to its own page. The chosen view is in the address (`?view=`), so
 * coming back from a group returns to it.
 */
@Component({
  selector: 'app-community-directory',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CollectiveCardComponent, FaceCardComponent],
  providers: [CommunityRecordsService],
  template: `
    <elohim-page-header>
      <h1 slot="heading">Community directory</h1>
      <p slot="purpose">The people here, and the households and groups they belong to.</p>
    </elohim-page-header>

    <elohim-subnav label="Show" tabs>
      @for (tab of tabs; track tab.value) {
        <button
          type="button"
          role="tab"
          [id]="'directory-tab-' + tab.value"
          aria-controls="directory-panel"
          [attr.aria-selected]="activeView() === tab.value"
          [attr.data-testid]="'tab-' + tab.value"
          (click)="show(tab.value)"
        >
          {{ tab.label }}
        </button>
      }
    </elohim-subnav>

    <div
      id="directory-panel"
      class="panel"
      role="tabpanel"
      [attr.aria-labelledby]="'directory-tab-' + activeView()"
    >
      @if (state(); as state) {
        <elohim-state-panel
          [attr.state]="state"
          [attr.data-testid]="state === 'loading' ? 'loading-indicator' : null"
          (retry)="records.load()"
        >
          @switch (state) {
            @case ('loading') {
              <h2 slot="heading">Gathering the directory</h2>
            }
            @case ('empty') {
              <h2 slot="heading">{{ emptyWords() }}</h2>
              <p>People and groups show here once they share themselves with this community.</p>
            }
            @default {
              <h2 slot="heading">We couldn't load the directory</h2>
              <p>This does not mean nobody is here. Try again in a moment.</p>
            }
          }
        </elohim-state-panel>
      } @else {
        @switch (activeView()) {
          @case ('all') {
            <elohim-card-grid surface data-testid="all-view">
              @for (human of people(); track human.id) {
                <app-face-card
                  [humanId]="human.id"
                  [displayName]="human.displayName"
                  [profilePhotoUrl]="human.profilePhotoUrl ?? null"
                  [subtitle]="humanHousehold().get(human.id) ?? null"
                  [bio]="human.bio ?? null"
                  [interests]="human.affinities ?? []"
                />
              }
            </elohim-card-grid>
          }
          @case ('households') {
            <div class="stack" data-testid="households-view">
              <elohim-card-grid surface>
                @for (household of peopledFirst(households()); track household.id) {
                  <app-collective-card [collective]="household" />
                }
              </elohim-card-grid>
              @if (individualsNotInHousehold().length > 0) {
                <section>
                  <elohim-page-header variant="section">
                    <h2 slot="heading">Not in a household here</h2>
                  </elohim-page-header>
                  <elohim-card-grid surface>
                    @for (human of individualsNotInHousehold(); track human.id) {
                      <app-face-card
                        [humanId]="human.id"
                        [displayName]="human.displayName"
                        [profilePhotoUrl]="human.profilePhotoUrl ?? null"
                        [bio]="human.bio ?? null"
                      />
                    }
                  </elohim-card-grid>
                </section>
              }
            </div>
          }
          @case ('groups') {
            <elohim-card-grid surface data-testid="groups-view">
              @for (group of peopledFirst(groups()); track group.id) {
                <app-collective-card [collective]="group" />
              }
            </elohim-card-grid>
          }
        }
      }
    </div>
  `,
  styles: `
    .panel {
      padding-block-start: var(--el-space-md);
    }

    .stack {
      display: grid;
      gap: var(--el-space-xl);
    }
  `,
})
export class CommunityDirectoryComponent implements OnInit {
  protected readonly records = inject(CommunityRecordsService);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  private readonly query = toSignal(this.route.queryParamMap);

  readonly tabs: readonly { label: string; value: DirectoryView }[] = [
    { label: 'People', value: 'all' },
    { label: 'Households', value: 'households' },
    { label: 'Groups', value: 'groups' },
  ];

  readonly activeView = computed<DirectoryView>(() => {
    const asked = this.query()?.get('view');
    return this.tabs.find(tab => tab.value === asked)?.value ?? 'all';
  });

  readonly humans = this.records.humans;
  readonly households = this.records.households;
  readonly groups = this.records.groups;
  readonly participantsByCollective = this.records.participantsByCollective;
  readonly loading = this.records.loading;

  readonly people = computed(() => namedFirst(this.humans(), nameOf));
  readonly humanHousehold = computed(
    () => new Map([...this.records.householdOf()].map(([id, household]) => [id, household.name]))
  );
  readonly individualsNotInHousehold = computed(() => {
    // Until every household has answered, nobody can be said to be outside them all.
    if (this.records.participantsLoading()) return [];
    return this.people().filter(human => !this.records.householdOf().has(human.id));
  });

  readonly state = computed<'loading' | 'could-not-load' | 'empty' | null>(() => {
    if (this.loading()) return 'loading';
    if (this.records.failure()) return 'could-not-load';
    const shown = { all: this.humans(), households: this.households(), groups: this.groups() };
    return shown[this.activeView()].length === 0 ? 'empty' : null;
  });

  readonly emptyWords = computed(
    () =>
      ({
        all: 'Nobody is listed here yet',
        households: 'No households are listed yet',
        groups: 'No groups are listed yet',
      })[this.activeView()]
  );

  ngOnInit(): void {
    this.records.load();
  }

  show(view: DirectoryView): void {
    void this.router.navigate([], {
      relativeTo: this.route,
      queryParams: { view: view === 'all' ? null : view },
      queryParamsHandling: 'merge',
      replaceUrl: true,
    });
  }

  /** Groups with people in them first, so the page does not open on a run of empty ones. */
  protected peopledFirst(collectives: CollectiveEntry[]): CollectiveEntry[] {
    // Only once every list is in, so cards do not trade places as answers arrive.
    if (this.records.participantsLoading()) return collectives;
    const isEmpty = (collective: CollectiveEntry): boolean =>
      this.records.membersOf(collective).length === 0;
    return [...collectives].sort((a, b) => Number(isEmpty(a)) - Number(isEmpty(b)));
  }
}

function nameOf(human: HumanEntry): string | null {
  return shownName(human.displayName, human.id);
}
