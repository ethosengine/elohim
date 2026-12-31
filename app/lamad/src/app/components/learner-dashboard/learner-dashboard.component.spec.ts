import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { BehaviorSubject, NEVER, of, throwError } from 'rxjs';
import { vi, type Mock } from 'vitest';

import { LAMAD_AGENT } from '../../interfaces/agent.interface';
import { LAMAD_STORAGE_CLIENT } from '../../interfaces/storage.interface';
import { getLearnerLevel } from '../../models/learner-mastery-profile.model';
import { ContentMasteryService } from '../../services/content-mastery.service';
import { ContentNamesService } from '../../services/content-names.service';
import { MasteryStatsService } from '../../services/mastery-stats.service';
import { PathService } from '../../services/path.service';
import { PointsService } from '../../services/points.service';

import { LearnerDashboardComponent } from './learner-dashboard.component';

import type { LearnerMasteryProfile } from '../../models/learner-mastery-profile.model';

const today = new Date().toISOString().slice(0, 10);

const buildProfile = (over: Partial<LearnerMasteryProfile> = {}): LearnerMasteryProfile => ({
  learnerLevel: getLearnerLevel(0),
  levelProgress: 0,
  totalXP: 0,
  earnedPoints: 0,
  masteryXP: 0,
  levelDistribution: {
    not_started: 0,
    seen: 0,
    remember: 0,
    understand: 0,
    apply: 0,
    analyze: 0,
    evaluate: 0,
    create: 0,
  },
  totalMasteredNodes: 0,
  nodesAboveGate: 0,
  streak: {
    currentStreak: 0,
    bestStreak: 0,
    todayActive: false,
    lastActiveDate: '',
    streakStartDate: '',
    recentActivity: {},
  },
  recentLevelUps: [],
  practice: {
    totalChallenges: 0,
    totalLevelUps: 0,
    totalLevelDowns: 0,
    totalDiscoveries: 0,
    activePoolSize: 0,
    refreshQueueSize: 0,
  },
  paths: { inProgress: [], completed: [] },
  computedAt: today,
  ...over,
});

/** Someone who has seen five things and can apply four of nine. */
const learned = (over: Partial<LearnerMasteryProfile> = {}): LearnerMasteryProfile => {
  const profile = buildProfile({
    totalXP: 700,
    learnerLevel: getLearnerLevel(700),
    totalMasteredNodes: 9,
    nodesAboveGate: 4,
    ...over,
  });
  profile.levelDistribution = {
    ...profile.levelDistribution,
    seen: 5,
    apply: 4,
  };
  return profile;
};

const started = (pathId: string, over = {}) => ({
  agentId: 'uhCAkSusan',
  pathId,
  currentStepIndex: 6,
  completedStepIndices: [0, 1, 2, 3, 4, 5],
  startedAt: today,
  lastActivityAt: today,
  ...over,
});

const path = (id: string, title: string, over = {}) => ({
  id,
  title,
  description: '',
  stepCount: 10,
  tags: [],
  ...over,
});

describe('LearnerDashboardComponent', () => {
  let fixture: ComponentFixture<LearnerDashboardComponent>;
  let profile$: BehaviorSubject<LearnerMasteryProfile | null>;
  let unavailable$: BehaviorSubject<boolean>;
  let recordDailyEngagement: Mock;
  let progress: unknown[];
  let paths: unknown[];
  let listPaths: Mock;
  let due: unknown[];
  let names: Map<string, string>;

  const page = (): HTMLElement => fixture.nativeElement as HTMLElement;
  const text = (): string => (page().textContent ?? '').replace(/\s+/g, ' ');
  const one = (testid: string): HTMLElement | null =>
    page().querySelector<HTMLElement>(`[data-testid="${testid}"]`);

  beforeEach(() => {
    profile$ = new BehaviorSubject<LearnerMasteryProfile | null>(buildProfile());
    unavailable$ = new BehaviorSubject(false);
    recordDailyEngagement = vi.fn();
    progress = [];
    paths = [path('path-1', 'Trust'), path('path-2', 'Care')];
    listPaths = vi.fn(() => of({ paths }));
    due = [];
    names = new Map();
    TestBed.configureTestingModule({
      imports: [LearnerDashboardComponent],
      providers: [
        provideRouter([]),
        {
          provide: MasteryStatsService,
          useValue: { learnerProfile$: profile$, recordDailyEngagement },
        },
        {
          provide: PointsService,
          useValue: { unavailable$, refreshBalance: vi.fn() },
        },
        {
          provide: ContentMasteryService,
          useValue: { getContentNeedingRefresh: () => of(due) },
        },
        {
          provide: ContentNamesService,
          useValue: { namesOf: () => of(names) },
        },
        { provide: PathService, useValue: { listPaths } },
        {
          provide: LAMAD_AGENT,
          useValue: {
            getCurrentAgentId: () => 'uhCAkSusan',
            getAgentProgress: () => of(progress),
          },
        },
        {
          provide: LAMAD_STORAGE_CLIENT,
          useValue: { getObservationStream: () => NEVER },
        },
      ],
    });
  });

  function open(): void {
    fixture = TestBed.createComponent(LearnerDashboardComponent);
    fixture.detectChanges();
  }

  it('shows someone with no record where to start, and no scores at all', () => {
    open();
    expect(one('dashboard-empty')?.getAttribute('state')).toBe('empty');
    expect(one('dashboard-empty-explore')).not.toBeNull();
    expect(text()).toContain('Paths you could start');
    expect(text()).not.toMatch(/\d+\s*%|Level \d|great work/i);
  });

  it('does not count opening this page as a day of learning', () => {
    open();
    expect(recordDailyEngagement).not.toHaveBeenCalled();
  });

  it('says when the paths failed to load, keeps the rest, and reads them again when asked', () => {
    listPaths.mockReturnValueOnce(throwError(() => new Error('offline')));
    open();
    expect(one('dashboard-paths-unread')?.getAttribute('state')).toBe('could-not-load');
    expect(one('dashboard-empty')).not.toBeNull();

    one('dashboard-paths-unread')!.dispatchEvent(new Event('retry'));
    fixture.detectChanges();
    expect(one('dashboard-paths-unread')).toBeNull();
    expect(page().querySelectorAll('[data-testid="profile-path-start"]')).toHaveLength(2);
  });

  it('leads back to the step someone was on', () => {
    progress = [
      started('path-1'),
      started('path-9', { lastActivityAt: '2020-01-01' }),
      started('path-2', { completedAt: today }),
      started('__global__'),
    ];
    open();
    const links = Array.from(
      page().querySelectorAll<HTMLElement>('[data-testid="profile-path-continue"]')
    );
    expect(links.map(link => link.getAttribute('href'))).toEqual([
      '/path/path-1/step/6',
      '/path/path-9/step/6',
    ]);
    expect(text()).toContain('6 of 10 steps done');
    // A path whose record is not here is said so in words, never by its id.
    expect(text()).toContain('A path whose name has not arrived');
    expect(text()).not.toContain('path-9');
    expect(text()).toMatch(/Finished\s*Care/);
  });

  it('keeps apart what was seen and what can be applied', () => {
    profile$.next(learned());
    open();
    expect(one('dashboard-seen')?.textContent).toBe('9');
    expect(one('dashboard-can-apply')?.textContent).toBe('4');
    expect(fixture.componentInstance.getBarWidth('seen')).toBe(100);
    expect(fixture.componentInstance.getBarWidth('apply')).toBe(80);
    expect(fixture.componentInstance.getBarWidth('create')).toBe(0);
  });

  it('says so when points failed to load', () => {
    profile$.next(learned());
    open();
    expect(one('dashboard-level')?.textContent).toContain('700 points');
    expect(one('dashboard-level')?.textContent).not.toContain("We couldn't load points");
    unavailable$.next(true);
    fixture.detectChanges();
    expect(one('dashboard-level')?.textContent).toContain("We couldn't load points");
  });

  it('names what is due and what was lately learned, never by id', () => {
    profile$.next(
      learned({
        recentLevelUps: [
          {
            id: 'lu-1',
            contentId: 'concept-trust',
            fromLevel: 'seen',
            toLevel: 'apply',
            timestamp: today,
            pointsEarned: 20,
            isGateLevel: true,
          },
        ],
      })
    );
    due = [
      { contentId: 'concept-care', freshness: 0.5, refreshType: 'review' },
      { contentId: 'concept-trust', freshness: 0.1, refreshType: 'relearn' },
    ];
    names = new Map([['concept-trust', 'What trust is']]);
    open();
    expect(one('dashboard-gain')?.textContent).toContain('What trust is');
    expect(one('dashboard-gain')?.textContent).toContain('from Seen to Apply');
    const links = Array.from(page().querySelectorAll('[data-testid="practice-link"]'));
    expect(links.map(link => link.getAttribute('aria-label'))).toEqual([
      'Practice What trust is',
      'Practice A lesson whose name has not arrived',
    ]);
    expect(text()).not.toContain('concept-');
  });

  it('says it is reading, not that nothing is recorded, until the record answers', () => {
    TestBed.inject(LAMAD_AGENT).getAgentProgress = () => NEVER;
    open();
    expect(page().querySelector('elohim-state-panel')?.getAttribute('state')).toBe('loading');
    expect(one('dashboard-empty')).toBeNull();
  });

  it('counts the days of learning in the last 30, and how many came in a row', () => {
    profile$.next(
      learned({
        streak: {
          currentStreak: 3,
          bestStreak: 9,
          todayActive: true,
          lastActiveDate: today,
          streakStartDate: today,
          recentActivity: { [today]: true, '2020-01-01': true } as never,
        },
      })
    );
    open();
    expect(text()).toContain('1 of the last 30 days. 3 in a row now, 9 at your best.');
    expect(page().querySelectorAll('.activity-dot')).toHaveLength(30);
    expect(page().querySelectorAll('.activity-dot.active')).toHaveLength(1);
  });

  it('leaves out the parts that have nothing in them', () => {
    progress = [started('path-1')];
    open();
    expect(one('profile-path-continue')).not.toBeNull();
    expect(text()).not.toMatch(/What you know|Lately learned|Days you learned|Finished/);
  });

  it('leads to the private stream, with a record or without', () => {
    open();
    expect(one('dashboard-my-stream')?.getAttribute('href')).toBe('/me/stream');
    profile$.next(learned());
    fixture.detectChanges();
    expect(one('dashboard-my-stream')?.getAttribute('href')).toBe('/me/stream');
  });
});
