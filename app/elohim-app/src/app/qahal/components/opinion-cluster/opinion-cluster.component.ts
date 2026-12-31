import { Component, computed, inject, input } from '@angular/core';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import type { SensemakingResultView } from '@elohim/storage-client/generated';

/** The drawing's own units: a phone's width, so the numbers in the dots stay readable there. */
const WIDTH = 360;
const HEIGHT = 240;
const EDGE = 40;

/** One group of people who answered alike. */
interface Group {
  id: string;
  number: number;
  people: number;
  /** A statement most of them agree with, in their own words. */
  shared: string | null;
}

interface Dot {
  humanId: string;
  x: number;
  y: number;
  /** The number of the group they are in, or null when they are in none. */
  group: number | null;
  isMe: boolean;
}

/**
 * Where people stand on one thing: a dot for each person, near the people who answered
 * alike, and the groups that form.
 *
 * The node works out the places and the groups; this draws them. Each dot carries its
 * group's number, so the groups are told apart without colour, and the list below says
 * the same in words.
 */
@Component({
  selector: 'app-opinion-cluster',
  standalone: true,
  template: `
    <svg
      [attr.viewBox]="viewBox"
      role="img"
      [attr.aria-label]="inWords()"
      data-testid="opinion-map"
    >
      @for (dot of dots(); track dot.humanId) {
        <g
          [attr.transform]="'translate(' + dot.x + ' ' + dot.y + ')'"
          [attr.data-tone]="tone(dot.group)"
          [class.me]="dot.isMe"
        >
          <circle [attr.r]="dot.isMe ? 16 : 12" />
          <text dy="0.35em">{{ dot.group ?? '' }}</text>
          @if (dot.isMe) {
            <text class="you" y="-22">You</text>
          }
        </g>
      }
    </svg>
    <p>Each dot is a person. People close together answered alike.</p>
    @if (myPlace()) {
      <p class="mine">{{ myPlace() }}</p>
    }
    <ul>
      @for (group of groups(); track group.id) {
        <li>
          <strong>Group {{ group.number }}</strong>
          ({{ peopleWords(group.people) }})
          @if (group.shared) {
            <span>agrees that “{{ group.shared }}”</span>
          }
        </li>
      }
    </ul>
  `,
  styles: `
    :host {
      display: grid;
      gap: var(--el-space-xs);
    }

    svg {
      box-sizing: border-box;
      inline-size: 100%;
      max-inline-size: 36rem;
      block-size: auto;
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
    }

    circle {
      fill: var(--el-rest);
    }

    [data-tone='1'] circle {
      fill: var(--el-action);
    }

    [data-tone='2'] circle {
      fill: var(--el-info);
    }

    [data-tone='3'] circle {
      fill: var(--el-caution);
    }

    [data-tone='4'] circle {
      fill: var(--el-warm);
    }

    .me circle {
      stroke: var(--el-text-strong);
      stroke-width: 3;
    }

    text {
      fill: var(--el-on-action);
      font-size: 0.875rem;
      font-weight: 600;
      text-anchor: middle;
    }

    .you {
      fill: var(--el-text-strong);
    }

    p,
    ul {
      margin: 0;
    }

    ul {
      display: grid;
      gap: var(--el-space-2xs);
      padding-inline-start: var(--el-space-md);
    }

    .mine {
      color: var(--el-text-strong);
      font-weight: 600;
    }
  `,
})
export class OpinionClusterComponent {
  /** What the node made of everyone's answers. */
  readonly result = input.required<SensemakingResultView>();

  private readonly me = inject(SignedInPersonService);

  readonly viewBox = `0 0 ${WIDTH} ${HEIGHT}`;

  readonly groups = computed<Group[]>(() =>
    this.result().clusters.map((cluster, index) => ({
      id: cluster.id,
      number: index + 1,
      people: cluster.memberCount,
      shared: cluster.characteristicStatements[0]?.text ?? null,
    }))
  );

  readonly dots = computed<Dot[]>(() => {
    const positions = this.result().participantPositions;
    const numberOf = new Map(this.groups().map(group => [group.id, group.number]));
    const myId = this.me.humanId();
    // The node's places have no fixed scale, so the farthest one sets it.
    const reachX = Math.max(...positions.map(({ x }) => Math.abs(x)), Number.EPSILON);
    const reachY = Math.max(...positions.map(({ y }) => Math.abs(y)), Number.EPSILON);
    return positions.map(({ humanId, x, y, clusterId }) => ({
      humanId,
      x: WIDTH / 2 + (x / reachX) * (WIDTH / 2 - EDGE),
      y: HEIGHT / 2 - (y / reachY) * (HEIGHT / 2 - EDGE),
      group: numberOf.get(clusterId) ?? null,
      isMe: humanId === myId,
    }));
  });

  readonly myPlace = computed(() => {
    const mine = this.dots().find(dot => dot.isMe);
    if (!mine) return '';
    return mine.group === null
      ? 'You are on the map, and not in a group yet.'
      : `You are in group ${mine.group}.`;
  });

  readonly inWords = computed(() => {
    const groups = this.groups().map(
      group => `group ${group.number} has ${this.peopleWords(group.people)}`
    );
    const people = `A map of ${this.peopleWords(this.dots().length)}`;
    return groups.length === 0 ? `${people}.` : `${people}: ${groups.join(', ')}.`;
  });

  peopleWords(count: number): string {
    return count === 1 ? '1 person' : `${count} people`;
  }

  /** Four tones, used again after the fourth group. The number still tells them apart. */
  tone(group: number | null): number | null {
    return group === null ? null : ((group - 1) % 4) + 1;
  }
}
