import { HttpClient } from '@angular/common/http';
import { Injectable, OnDestroy, computed, inject, signal } from '@angular/core';

import { catchError, map, mergeMap } from 'rxjs/operators';

import { Subscription, forkJoin, from, of } from 'rxjs';

import { failureKind, readList, readWholeList, type FailureKind } from '@app/elohim/utils';

import { shownName } from '../utils/shown-name';

import type {
  CollectiveParticipationView,
  CollectiveView,
  HumanView,
} from '@elohim/storage-client/generated';

export type HumanEntry = Pick<HumanView, 'id' | 'displayName'> & Partial<HumanView>;
export type CollectiveEntry = Pick<CollectiveView, 'id' | 'name' | 'governanceLayer'> &
  Partial<CollectiveView>;
export type ParticipantEntry = Pick<CollectiveParticipationView, 'id' | 'humanId'> &
  Partial<CollectiveParticipationView>;

/** Enough for the page to fill quickly, few enough not to crowd out its other requests. */
const REQUESTS_AT_ONCE = 6;

/** Is this group a home? The node marks some homes by layer and some by domain. */
export function isHousehold(collective: CollectiveEntry): boolean {
  const domain = (collective.metadata as { domain?: unknown } | null | undefined)?.domain;
  return collective.governanceLayer === 'family' || domain === 'household';
}

/** Someone who has left stays on the group's record, and is no longer a member. */
export function currentMembers(participants: ParticipantEntry[]): ParticipantEntry[] {
  return participants.filter(participant => !participant.departedAt);
}

/**
 * The people and groups of this community, as the node lists them.
 *
 * People and groups arrive first and are enough to draw a page. Who belongs to
 * which group takes a request for each group, so it fills in after, and a group
 * whose list did not arrive is unknown rather than empty.
 *
 * Provided by the page that uses it, so it lives as long as the page.
 */
@Injectable()
export class CommunityRecordsService implements OnDestroy {
  private readonly http = inject(HttpClient);
  private request?: Subscription;

  readonly humans = signal<HumanEntry[]>([]);
  readonly collectives = signal<CollectiveEntry[]>([]);
  /** The answers so far. A group that is not in the map has not answered. */
  readonly participantsByCollective = signal<ReadonlyMap<string, ParticipantEntry[]>>(new Map());
  readonly loading = signal(true);
  /** True until every group has said who belongs to it, or failed to. */
  readonly participantsLoading = signal(true);
  readonly failure = signal<FailureKind | null>(null);

  readonly households = computed(() => this.collectives().filter(isHousehold));
  readonly groups = computed(() => this.collectives().filter(c => !isHousehold(c)));

  readonly humanById = computed(() => new Map(this.humans().map(human => [human.id, human])));

  /** The household each person belongs to: the one they name, else one that lists them. */
  readonly householdOf = computed(() => {
    const byAnyId = new Map<string, CollectiveEntry>();
    for (const household of this.households()) {
      byAnyId.set(household.id, household);
      if (household.collectiveCid) byAnyId.set(household.collectiveCid, household);
    }

    const found = new Map<string, CollectiveEntry>();
    for (const human of this.humans()) {
      const household = human.householdId ? byAnyId.get(human.householdId) : undefined;
      if (household) found.set(human.id, household);
    }
    for (const household of this.households()) {
      for (const { humanId } of this.participantsByCollective().get(household.id) ?? []) {
        if (!found.has(humanId)) found.set(humanId, household);
      }
    }
    return found;
  });

  /** `memberships: false` leaves out the request for each group, for a page that names nobody. */
  load({ memberships = true }: { memberships?: boolean } = {}): void {
    this.request?.unsubscribe();
    this.loading.set(true);
    this.participantsLoading.set(memberships);
    this.failure.set(null);

    this.request = forkJoin({
      humans: this.http.get('/db/humans'),
      collectives: readWholeList<CollectiveEntry>(page =>
        this.http.get('/api/v1/collectives', { params: { ...page } })
      ),
    })
      .pipe(
        map(answer => ({
          humans: readList<HumanEntry>(answer.humans),
          collectives: answer.collectives,
        }))
      )
      .subscribe({
        next: ({ humans, collectives }) => {
          this.humans.set(humans);
          this.collectives.set(collectives);
          this.loading.set(false);
          if (memberships) this.loadParticipants(collectives);
        },
        error: (error: unknown) => {
          this.failure.set(failureKind(error));
          this.loading.set(false);
          this.participantsLoading.set(false);
        },
      });
  }

  /** Everyone known to belong: those the group lists, and those who name it as their home. */
  membersOf(collective: CollectiveEntry): ParticipantEntry[] {
    const listed = this.participantsByCollective().get(collective.id) ?? [];
    const ids = new Set(listed.map(member => member.humanId));
    const sayTheyLiveHere = this.humans()
      .filter(human => !ids.has(human.id) && this.householdOf().get(human.id) === collective)
      .map(human => ({ id: human.id, humanId: human.id }));
    return [...listed, ...sayTheyLiveHere];
  }

  /** The households and groups someone belongs to, as far as the answers so far say. */
  groupsOf(humanId: string): CollectiveEntry[] {
    return this.collectives().filter(collective =>
      this.membersOf(collective).some(member => member.humanId === humanId)
    );
  }

  /** The name to show for someone, or null when no record here holds one. */
  nameOf(humanId: string): string | null {
    return shownName(this.humanById().get(humanId)?.displayName, humanId);
  }

  ngOnDestroy(): void {
    this.request?.unsubscribe();
  }

  private loadParticipants(collectives: CollectiveEntry[]): void {
    this.participantsByCollective.set(new Map());
    this.request = from(collectives)
      .pipe(
        mergeMap(
          ({ id }) =>
            this.http.get(`/api/v1/collectives/${encodeURIComponent(id)}/participants`).pipe(
              map(answer => ({
                id,
                participants: currentMembers(readList<ParticipantEntry>(answer)),
              })),
              catchError(() => of(null))
            ),
          REQUESTS_AT_ONCE
        )
      )
      .subscribe({
        next: answer => {
          if (!answer) return;
          this.participantsByCollective.update(known =>
            new Map(known).set(answer.id, answer.participants)
          );
        },
        complete: () => this.participantsLoading.set(false),
      });
  }
}
