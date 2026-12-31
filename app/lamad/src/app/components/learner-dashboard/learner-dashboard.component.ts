import {
  ChangeDetectionStrategy,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  computed,
  inject,
  signal,
} from '@angular/core';
import { toObservable, toSignal } from '@angular/core/rxjs-interop';
import { RouterModule } from '@angular/router';

// @coverage: 94.9% (2026-02-24)

import { catchError, of, switchMap } from 'rxjs';

import { LAMAD_AGENT } from '../../interfaces/agent.interface';
import {
  getMasteryIcon,
  getMasteryLabel,
  MASTERY_ACCENT_COLORS,
  MASTERY_DESCRIPTIONS,
} from '../../models/mastery-visualization';
import { ContentNamesService } from '../../services/content-names.service';
import { MasteryStatsService } from '../../services/mastery-stats.service';
import { PathService } from '../../services/path.service';
import { PointsService } from '../../services/points.service';
import { isTestRecord } from '../../services/test-record';
import { AttentionFlowComponent } from '../attention-flow/attention-flow.component';

import { RefreshQueueComponent } from './refresh-queue/refresh-queue.component';

import type { MasteryLevel } from '../../models/content-mastery.model';

/** A path this person has started, with the step they are on. */
interface StartedPath {
  id: string;
  title: string;
  currentStep: number;
  completedSteps: number;
  /** Null when the path's own record has not arrived, so its length is not known. */
  totalSteps: number | null;
  completed: boolean;
  lastActiveAt: string;
}

const SUGGESTED_PATHS = 3;

/**
 * Your learning, at /lamad/me: what this device has kept of what a person has
 * started and learned, and where to go next.
 *
 * Until something has been recorded it shows where to start and nothing else.
 * Rows of zeros and a perfect score for no work are not a record of anyone.
 */
@Component({
  selector: 'app-learner-dashboard',
  standalone: true,
  imports: [RouterModule, AttentionFlowComponent, RefreshQueueComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './learner-dashboard.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
  styleUrls: ['./learner-dashboard.component.css'],
})
export class LearnerDashboardComponent {
  private readonly agentService = inject(LAMAD_AGENT);
  private readonly names = inject(ContentNamesService);
  private readonly pathService = inject(PathService);
  private readonly points = inject(PointsService);

  readonly profile = toSignal(inject(MasteryStatsService).learnerProfile$, {
    initialValue: null,
  });
  readonly pointsUnavailable = toSignal(this.points.unavailable$, {
    initialValue: false,
  });

  private readonly progress = toSignal(
    this.agentService.getAgentProgress().pipe(catchError(() => of([])))
  );
  private readonly pathsAsked = signal(0);
  /** Undefined until it answers, and null when it could not be read. */
  private readonly pathIndex = toSignal(
    toObservable(this.pathsAsked).pipe(
      switchMap(() => this.pathService.listPaths().pipe(catchError(() => of(null))))
    )
  );
  readonly pathsUnread = computed(() => this.pathIndex() === null);

  readonly loading = computed(
    () => this.progress() === undefined || this.pathIndex() === undefined
  );

  private readonly started = computed<StartedPath[]>(() => {
    const byId = new Map((this.pathIndex()?.paths ?? []).map(path => [path.id, path]));
    return (this.progress() ?? [])
      .filter(progress => progress.pathId !== '__global__')
      .map(progress => {
        const path = byId.get(progress.pathId);
        return {
          id: progress.pathId,
          title: path?.title ?? 'A path whose name has not arrived',
          currentStep: progress.currentStepIndex,
          completedSteps: progress.completedStepIndices.length,
          totalSteps: path?.stepCount ? path.stepCount : null,
          completed: !!progress.completedAt,
          lastActiveAt: progress.lastActivityAt,
        };
      })
      .sort((a, b) => b.lastActiveAt.localeCompare(a.lastActiveAt));
  });

  readonly inProgress = computed(() => this.started().filter(path => !path.completed));
  readonly finished = computed(() => this.started().filter(path => path.completed));

  readonly suggested = computed(() => {
    const started = new Set(this.started().map(path => path.id));
    return (this.pathIndex()?.paths ?? [])
      .filter(path => !started.has(path.id) && !isTestRecord(path))
      .slice(0, SUGGESTED_PATHS);
  });

  /** Whether this device has kept anything at all about this person's learning. */
  readonly hasRecords = computed(() => {
    const profile = this.profile();
    return (
      this.started().length > 0 ||
      (!!profile &&
        (profile.totalMasteredNodes > 0 ||
          profile.earnedPoints > 0 ||
          profile.recentLevelUps.length > 0 ||
          profile.practice.totalChallenges > 0))
    );
  });

  readonly masteryLevels: MasteryLevel[] = [
    'seen',
    'remember',
    'understand',
    'apply',
    'analyze',
    'evaluate',
    'create',
  ];

  readonly last30Days = this.buildLast30Days();

  readonly daysActive = computed(() => {
    const active = this.profile()?.streak.recentActivity ?? {};
    return this.last30Days.filter(day => active[day]).length;
  });

  private readonly levelUps = computed(() => this.profile()?.recentLevelUps ?? []);
  private readonly levelUpNames = toSignal(
    toObservable(this.levelUps).pipe(
      switchMap(events => this.names.namesOf(events.map(event => event.contentId)))
    ),
    { initialValue: new Map<string, string>() as ReadonlyMap<string, string> }
  );

  readonly recentGains = computed(() =>
    this.levelUps().map(event => ({
      id: event.id,
      title: this.levelUpNames().get(event.contentId) ?? 'A lesson whose name has not arrived',
      from: getMasteryLabel(event.fromLevel),
      to: getMasteryLabel(event.toLevel),
    }))
  );

  readonly barColors = MASTERY_ACCENT_COLORS;
  readonly levelMeaning = MASTERY_DESCRIPTIONS;
  readonly getMasteryIcon = getMasteryIcon;
  readonly getMasteryLabel = getMasteryLabel;

  constructor() {
    // Nothing else on this page asks for points, and unasked is not zero.
    this.points.refreshBalance();
  }

  readPathsAgain(): void {
    this.pathsAsked.update(times => times + 1);
  }

  /** Bar length against the fullest level, so the shape reads at any total. */
  getBarWidth(level: MasteryLevel): number {
    const counts = this.profile()?.levelDistribution;
    if (!counts) return 0;
    const max = Math.max(...this.masteryLevels.map(l => counts[l] ?? 0));
    return max > 0 ? ((counts[level] ?? 0) / max) * 100 : 0;
  }

  private buildLast30Days(): string[] {
    return Array.from({ length: 30 }, (_, i) => {
      const day = new Date();
      day.setDate(day.getDate() - (29 - i));
      return day.toISOString().slice(0, 10);
    });
  }
}
