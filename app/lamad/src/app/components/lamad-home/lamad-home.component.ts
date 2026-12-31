import {
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  Component,
  OnInit,
  OnDestroy,
  Inject,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { RouterModule } from '@angular/router';

// @coverage: 86.3% (2026-02-24)

import { takeUntil, catchError } from 'rxjs/operators';

import { Subject, forkJoin, of } from 'rxjs';

import { LAMAD_AGENT, type ILamadAgent } from '../../interfaces/agent.interface';
import {
  LAMAD_PROFILE,
  LAMAD_IDENTITY,
  type ILamadProfile,
  type ILamadIdentity,
} from '../../interfaces/cross-pillar.interface';
import { isNetworkMode } from '../../utils/identity.utils';

import { PathIndex, PathIndexEntry } from '../../models/learning-path.model';
import { CurrentFocus } from '../../models/profile.model';
import { PathFilterService } from '../../services/path-filter.service';
import { PathService } from '../../services/path.service';
import { PathCoverComponent } from '../path-cover/path-cover.component';

/**
 * Lamad's front page: the path a person is on, or a good one to start with, and the rest.
 *
 * Route: /lamad
 */
@Component({
  selector: 'app-lamad-home',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterModule, PathCoverComponent],
  templateUrl: './lamad-home.component.html',
  styleUrls: ['./lamad-home.component.css'],
  // OnPush-unsafe: ngOnInit subscribe mutation (path index load) — see backlog-onpush-eager-debt-inventory
  changeDetection: ChangeDetectionStrategy.Eager,
})
export class LamadHomeComponent implements OnInit, OnDestroy {
  /** The paths in the grid. The one shown above it is left out. */
  paths: PathIndexEntry[] = [];

  /** Full path list (loaded on demand) */
  private allPaths: PathIndexEntry[] = [];

  /** Whether to show all paths or just featured */
  showAllPaths = false;

  /** Number of featured paths to display initially */
  private readonly FEATURED_PATH_LIMIT = 6;

  featuredPath: PathIndexEntry | null = null;
  activeFocus: CurrentFocus | null = null;

  /** Map of pathId to progress percentage (0-100) */
  pathProgressMap = new Map<string, number>();

  isLoading = true;
  error: string | null = null;

  private readonly destroy$ = new Subject<void>();

  constructor(
    private readonly changeDetector: ChangeDetectorRef,
    private readonly pathService: PathService,
    private readonly pathFilterService: PathFilterService,
    @Inject(LAMAD_PROFILE) private readonly profileService: ILamadProfile,
    @Inject(LAMAD_AGENT) private readonly agentService: ILamadAgent,
    @Inject(LAMAD_IDENTITY) private readonly identityService: ILamadIdentity
  ) {}

  ngOnInit(): void {
    this.loadPaths();
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  private loadPaths(): void {
    this.isLoading = true;
    this.error = null;

    // Use IdentityService for auth check - properly reflects doorway login state
    const isAuth = isNetworkMode(this.identityService.mode());

    const tasks = isAuth
      ? [
          this.pathService.listPaths(),
          this.profileService.getCurrentFocus().pipe(catchError(() => of([]))),
          this.agentService.getAgentProgress().pipe(catchError(() => of([]))),
        ]
      : [this.pathService.listPaths()];

    forkJoin(tasks)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: results => {
          const index = results[0] as PathIndex;
          // Store full path list for "View All" expansion
          this.allPaths = index.paths || [];

          if (
            isAuth &&
            results.length > 1 &&
            results[1] &&
            Array.isArray(results[1]) &&
            results[1].length > 0
          ) {
            // Sort by most recent activity
            const focus = (results[1] as CurrentFocus[]).sort(
              (a, b) => new Date(b.lastActiveAt).getTime() - new Date(a.lastActiveAt).getTime()
            );
            this.activeFocus = focus[0];
          }

          // Build progress map from agent progress records
          if (isAuth && results.length > 2 && results[2]) {
            const progressRecords = results[2] as {
              pathId: string;
              completedStepIndices: number[];
              completedAt?: string;
            }[];
            this.pathProgressMap.clear();

            // Calculate progress for each path (use allPaths for lookup)
            progressRecords
              .filter(p => p.pathId !== '__global__') // Skip global progress record
              .forEach(progress => {
                // Find the path to get total step count
                const path = this.allPaths.find(p => p.id === progress.pathId);
                if (path && path.stepCount > 0) {
                  const percent = progress.completedAt
                    ? 100
                    : Math.round((progress.completedStepIndices.length / path.stepCount) * 100);
                  this.pathProgressMap.set(progress.pathId, percent);
                }
              });
          }

          // Feature the Elohim Protocol path
          this.featuredPath =
            this.allPaths.find(p => p.id === 'elohim-protocol') ?? this.allPaths[0] ?? null;
          this.chooseGrid();

          this.isLoading = false;
          this.changeDetector.markForCheck();
        },
        error: () => {
          this.error = 'Unable to load learning paths';
          this.isLoading = false;
          this.changeDetector.markForCheck();
        },
      });
  }

  toggleShowAllPaths(): void {
    this.showAllPaths = !this.showAllPaths;
    this.chooseGrid();
  }

  /** Every path except the one already shown above the grid. */
  get otherPaths(): PathIndexEntry[] {
    const shown = this.activeFocus?.pathId ?? this.featuredPath?.id;
    return this.allPaths.filter(p => p.id !== shown);
  }

  private chooseGrid(): void {
    this.paths = this.showAllPaths
      ? this.otherPaths
      : this.pathFilterService.getFeaturedPaths(this.otherPaths, this.FEATURED_PATH_LIMIT);
  }

  /**
   * Get the total number of paths available
   */
  get totalPathCount(): number {
    return this.allPaths.length;
  }

  /**
   * Check if there are more paths to show
   */
  get hasMorePaths(): boolean {
    return this.otherPaths.length > this.FEATURED_PATH_LIMIT;
  }

  /** "57 steps · 8 hours · 40% read": only what the path's record says. */
  facts(path: PathIndexEntry): string {
    const read = this.getPathProgress(path.id);
    return [
      path.stepCount === 1 ? '1 step' : path.stepCount > 1 ? `${path.stepCount} steps` : '',
      path.estimatedDuration,
      read ? `${read}% read` : '',
    ]
      .filter(Boolean)
      .join(' · ');
  }

  tryAgain(): void {
    this.loadPaths();
  }

  /**
   * Get progress percentage for a path (0-100, or null if no progress)
   */
  getPathProgress(pathId: string): number | null {
    return this.pathProgressMap.has(pathId) ? this.pathProgressMap.get(pathId)! : null;
  }
}
