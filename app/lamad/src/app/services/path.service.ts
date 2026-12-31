import { Injectable, inject } from '@angular/core';

// @coverage: 20.0% (2026-02-24)

import { catchError, map, switchMap } from 'rxjs/operators';

import { Observable, forkJoin, of } from 'rxjs';

import {
  AgentProgress,
  MasteryLevel,
  MasteryTier,
  getMasteryTier,
} from '@elohim/service/angular/models/agent.model';
import { LAMAD_AGENT, type ILamadAgent } from '../interfaces/agent.interface';
import { DataLoaderService } from './data-loader.service';
import { type LamadCrossPathMatch as CrossPathMatch } from '../interfaces/cross-pillar.interface';

import {
  LearningPath,
  PathStep,
  PathStepView,
  PathIndex,
  PathChapter,
  ContentNode,
} from '../models';

import { ContentMasteryService } from './content-mastery.service';
import { LearnerContextService } from './learner-context.service';

/**
 * How a step was unlocked — for UI visual differentiation.
 * - sequential: normal fog-of-war progression (completed + 1)
 * - mastery-unlocked: prior mastery on the step's content (Bloom >= understand)
 * - skip-ahead: section skipped via pre-assessment
 */
export type AccessType = 'sequential' | 'mastery-unlocked' | 'skip-ahead';

/**
 * Access check result for fog-of-war system.
 */
export interface AccessCheckResult {
  accessible: boolean;
  reason?: string;
  /** How the step was unlocked (present only when accessible is true). */
  accessType?: AccessType;
}

/** Metrics for a single chapter, used by getPathOverview. */
interface ChapterMetricsResult {
  chapter: PathChapter;
  completedSteps: number;
  totalSteps: number;
  stepCompletionPercentage: number;
  totalUniqueContent: number;
  completedUniqueContent: number;
  contentCompletionPercentage: number;
  sharedContentCompleted: number;
  isComplete: boolean;
}

/**
 * PathService - Manages learning path navigation and implements fog-of-war access control.
 *
 * Key responsibilities:
 * - Load path metadata (without step content - lazy loading)
 * - Load specific steps with resolved content
 * - Enforce fog-of-war access rules
 * - Compose PathStepView with navigation context
 */
@Injectable({ providedIn: 'root' })
export class PathService {
  private readonly contentMastery = inject(ContentMasteryService);
  private readonly learnerContext = inject(LearnerContextService);

  private readonly dataLoader = inject(DataLoaderService);
  private readonly agentService = inject(LAMAD_AGENT);

  /**
   * Get path metadata (does NOT load step content).
   * Use this for path overview pages.
   */
  getPath(pathId: string): Observable<LearningPath> {
    return this.dataLoader.getPath(pathId);
  }

  /**
   * Get specific step WITH resolved content (lazy loading).
   * This is the primary navigation method.
   */
  getPathStep(pathId: string, stepIndex: number): Observable<PathStepView> {
    return this.dataLoader.getPath(pathId).pipe(
      switchMap(path => {
        // Validate step index
        if (stepIndex < 0 || stepIndex >= path.steps.length) {
          throw new Error(`Step index ${stepIndex} out of range for path ${pathId}`);
        }

        const step = path.steps[stepIndex];

        // Load content for THIS step only (lazy loading)
        return forkJoin({
          content: this.dataLoader.getContent(step.resourceId),
          progress: this.agentService.getProgressForPath(pathId),
        }).pipe(
          map(({ content, progress }) =>
            this.composeStepView(path, step, stepIndex, content, progress)
          )
        );
      })
    );
  }

  /**
   * Get path catalog for discovery.
   */
  listPaths(): Observable<PathIndex> {
    return this.dataLoader.getPathIndex();
  }

  /**
   * Get content by ID (for hierarchical paths that use conceptIds).
   * This loads a single content node by its ID.
   */
  getContentById(contentId: string): Observable<ContentNode | null> {
    return this.dataLoader.getContent(contentId);
  }

  /**
   * Check if a step is accessible (adaptive fog-of-war rules).
   *
   * Rules (in priority order):
   * 1. Validate step index
   * 2. Check attestation requirements (HARD WALL — never bypassed)
   * 3. Check mastery unlock (Bloom >= 'understand' on step content)
   * 4. Check skip-ahead (section skipped via pre-assessment)
   * 5. Check sequential progression (completed + current + 1 ahead)
   */
  isStepAccessible(
    path: LearningPath,
    stepIndex: number,
    progress: AgentProgress | null,
    attestations: string[]
  ): AccessCheckResult {
    // 1. Validate step index
    if (stepIndex < 0 || stepIndex >= path.steps.length) {
      return {
        accessible: false,
        reason: 'Invalid step index',
      };
    }

    const step = path.steps[stepIndex];

    // 2. Check attestation requirement (HARD WALL — mastery cannot bypass this)
    if (step.attestationRequired && !attestations.includes(step.attestationRequired)) {
      return {
        accessible: false,
        reason: `Requires attestation: ${step.attestationRequired}`,
      };
    }

    // 3. Check mastery unlock — prior mastery on the step's content opens the door
    if (this.learnerContext.isMasteryUnlocked(step.resourceId)) {
      return {
        accessible: true,
        reason: 'Prior mastery',
        accessType: 'mastery-unlocked',
      };
    }

    // 4. Check skip-ahead — section skipped via pre-assessment
    if (
      step.sectionId &&
      progress?.agentId &&
      this.learnerContext.isInSkippedSection(path.id, step.sectionId, progress.agentId)
    ) {
      return {
        accessible: true,
        reason: 'Skipped via pre-assessment',
        accessType: 'skip-ahead',
      };
    }

    // 5. Sequential progression (unchanged fallback)
    // Can access: any completed step, current step, or ONE step ahead
    if (progress) {
      const maxCompleted =
        progress.completedStepIndices.length > 0 ? Math.max(...progress.completedStepIndices) : -1;
      const maxAccessible = maxCompleted + 2; // Completed + current + 1 ahead

      if (stepIndex > maxAccessible) {
        return {
          accessible: false,
          reason: 'Complete previous steps first',
        };
      }
    } else if (stepIndex > 0) {
      // No progress: can only access step 0
      return {
        accessible: false,
        reason: 'Start from the beginning',
      };
    }

    return { accessible: true, accessType: 'sequential' };
  }

  /**
   * Check accessibility for a step using current agent state.
   */
  checkStepAccess(pathId: string, stepIndex: number): Observable<AccessCheckResult> {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
    }).pipe(
      map(({ path, progress }) => {
        const attestations = this.agentService.getAttestations();
        return this.isStepAccessible(path, stepIndex, progress, attestations);
      })
    );
  }

  /**
   * Get all accessible step indices for a path.
   * Useful for path overview showing fog-of-war state.
   */
  getAccessibleSteps(pathId: string): Observable<number[]> {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
    }).pipe(
      map(({ path, progress }) => {
        const attestations = this.agentService.getAttestations();
        const accessible: number[] = [];

        for (let i = 0; i < path.steps.length; i++) {
          const check = this.isStepAccessible(path, i, progress, attestations);
          if (check.accessible) {
            accessible.push(i);
          }
        }

        return accessible;
      })
    );
  }

  /**
   * Get access check results for every step in a path.
   * Returns a Map<stepIndex, AccessCheckResult> for UI consumption.
   */
  getAccessCheckResults(pathId: string): Observable<Map<number, AccessCheckResult>> {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
    }).pipe(
      map(({ path, progress }) => {
        const attestations = this.agentService.getAttestations();
        const results = new Map<number, AccessCheckResult>();

        for (let i = 0; i < path.steps.length; i++) {
          results.set(i, this.isStepAccessible(path, i, progress, attestations));
        }

        return results;
      })
    );
  }

  /**
   * Compose a PathStepView from its constituent parts.
   * Adds navigation context and progress information.
   */
  private composeStepView(
    path: LearningPath,
    step: PathStep,
    stepIndex: number,
    content: ContentNode,
    progress: AgentProgress | null
  ): PathStepView {
    return {
      step,
      content,

      // Navigation context
      hasPrevious: stepIndex > 0,
      hasNext: stepIndex < path.steps.length - 1,
      previousStepIndex: stepIndex > 0 ? stepIndex - 1 : undefined,
      nextStepIndex: stepIndex < path.steps.length - 1 ? stepIndex + 1 : undefined,

      // Progress for authenticated user
      isCompleted: progress?.completedStepIndices.includes(stepIndex) ?? false,
      affinity: progress?.stepAffinity[stepIndex],
      notes: progress?.stepNotes[stepIndex],
    };
  }

  /**
   * Get the total number of steps in a path.
   */
  getStepCount(pathId: string): Observable<number> {
    return this.getPath(pathId).pipe(map(path => path.steps.length));
  }

  /**
   * Calculate completion percentage for a path.
   */
  getCompletionPercentage(pathId: string): Observable<number> {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
    }).pipe(
      map(({ path, progress }) => {
        if (!progress || path.steps.length === 0) {
          return 0;
        }

        // Only count non-optional steps for completion percentage
        const requiredSteps = path.steps.filter(s => !s.optional);
        const completedRequired = requiredSteps.filter(s =>
          progress.completedStepIndices.includes(path.steps.indexOf(s))
        );

        if (requiredSteps.length === 0) {
          return 100;
        }

        return Math.round((completedRequired.length / requiredSteps.length) * 100);
      })
    );
  }

  /**
   * Check if a path is fully completed.
   */
  isPathCompleted(pathId: string): Observable<boolean> {
    return this.getCompletionPercentage(pathId).pipe(map(percentage => percentage === 100));
  }

  // =========================================================================
  // CROSS-PATH COMPLETION TRACKING (Khan Academy-style)
  // =========================================================================

  /**
   * Get path completion based on unique content, not just steps.
   *
   * This enables Khan Academy-style shared completion:
   * - If "1st Grade Math" is 100% complete (80 unique content nodes)
   * - And "Early Math Review" has 40 unique content nodes (20 shared)
   * - Then "Early Math Review" shows ~50% completion (20 shared / 40 total)
   *
   * Returns both traditional step-based and content-based completion metrics.
   */
  getPathCompletionByContent(
    pathId: string,
    agentId?: string
  ): Observable<{
    totalSteps: number;
    completedSteps: number;
    totalUniqueContent: number;
    completedUniqueContent: number;
    contentCompletionPercentage: number;
    stepCompletionPercentage: number;
    sharedContentCompleted: number; // Completed via other paths
  }> {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
      completedContentIds: this.agentService.getCompletedContentIds(agentId),
    }).pipe(
      map(({ path, progress, completedContentIds }) => {
        const totalSteps = path.steps.length;
        const completedSteps = progress?.completedStepIndices.length ?? 0;

        // Extract unique content IDs from this path
        const pathContentIds = new Set(path.steps.map(step => step.resourceId));
        const totalUniqueContent = pathContentIds.size;

        // Calculate how many unique content nodes are completed
        // Checks both AgentProgress (step completion) and ContentMasteryService
        let completedUniqueContent = 0;
        let sharedContentCompleted = 0;

        for (const contentId of pathContentIds) {
          const inProgressSet = completedContentIds.has(contentId);
          const hasMastery = this.contentMastery.getMasteryLevelSync(contentId) !== 'not_started';

          if (inProgressSet || hasMastery) {
            completedUniqueContent++;

            // Check if completed in THIS path vs other paths
            const completedInThisPath = progress?.completedStepIndices.some(
              stepIndex => path.steps[stepIndex]?.resourceId === contentId
            );
            if (!completedInThisPath) {
              sharedContentCompleted++;
            }
          }
        }

        const contentCompletionPercentage =
          totalUniqueContent > 0
            ? Math.round((completedUniqueContent / totalUniqueContent) * 100)
            : 0;

        const stepCompletionPercentage =
          totalSteps > 0 ? Math.round((completedSteps / totalSteps) * 100) : 0;

        return {
          totalSteps,
          completedSteps,
          totalUniqueContent,
          completedUniqueContent,
          contentCompletionPercentage,
          stepCompletionPercentage,
          sharedContentCompleted,
        };
      })
    );
  }

  /**
   * Get a step with global completion status.
   *
   * Unlike composeStepView (which only checks THIS path's progress),
   * this checks if the content has been completed in ANY path.
   *
   * Useful for showing "Already mastered in X" badges in UI.
   */
  getStepWithCompletionStatus(
    pathId: string,
    stepIndex: number,
    agentId?: string
  ): Observable<
    PathStepView & {
      isCompletedGlobally: boolean;
      completedInOtherPath: boolean;
    }
  > {
    return this.getPath(pathId).pipe(
      switchMap(path => {
        const resourceId = path.steps[stepIndex].resourceId;

        return forkJoin({
          stepView: this.getPathStep(pathId, stepIndex),
          isCompletedGlobally: this.agentService.isContentCompleted(resourceId, agentId),
        }).pipe(
          map(({ stepView, isCompletedGlobally }) => {
            const completedInThisPath = stepView.isCompleted;
            const completedInOtherPath = isCompletedGlobally && !completedInThisPath;

            return {
              ...stepView,
              isCompletedGlobally,
              completedInOtherPath,
            };
          })
        );
      })
    );
  }

  /**
   * Get all steps for a path with global completion status.
   *
   * Batch version for performance - loads all steps at once.
   * Use this for path overview pages that show all steps.
   */
  getAllStepsWithCompletionStatus(
    pathId: string,
    agentId?: string
  ): Observable<
    (PathStepView & {
      isCompletedGlobally: boolean;
      completedInOtherPath: boolean;
    })[]
  > {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
      completedContentIds: this.agentService.getCompletedContentIds(agentId),
    }).pipe(
      switchMap(({ path, progress, completedContentIds }) => {
        // Handle empty steps - forkJoin([]) never emits, so return early
        if (path.steps.length === 0) {
          return of([]);
        }

        // Load all content nodes for this path
        const contentLoads = path.steps.map(step => this.dataLoader.getContent(step.resourceId));

        return forkJoin(contentLoads).pipe(
          map(contentNodes => {
            return path.steps.map((step, index) => {
              const content = contentNodes[index];
              const isCompletedInThisPath = progress?.completedStepIndices.includes(index) ?? false;
              const isCompletedGlobally = completedContentIds.has(step.resourceId);
              const completedInOtherPath = isCompletedGlobally && !isCompletedInThisPath;

              const baseView = this.composeStepView(path, step, index, content, progress);

              return {
                ...baseView,
                isCompletedGlobally,
                completedInOtherPath,
              };
            });
          })
        );
      })
    );
  }

  /**
   * Get step metadata for overview display WITHOUT loading content.
   *
   * This is a lightweight alternative to getAllStepsWithCompletionStatus
   * for the path overview page. It uses step metadata from the path definition
   * instead of loading each content node.
   *
   * Use this for:
   * - Path overview pages
   * - Step lists/navigation
   * - Any UI that shows step titles/types without content
   */
  getAllStepsMetadata(
    pathId: string,
    agentId?: string
  ): Observable<
    {
      step: PathStep;
      stepIndex: number;
      isCompleted: boolean;
      isCompletedGlobally: boolean;
      completedInOtherPath: boolean;
      masteryLevel: MasteryLevel;
      masteryTier: MasteryTier;
    }[]
  > {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
      completedContentIds: this.agentService.getCompletedContentIds(agentId),
      masteryMap: this.agentService.getAllContentMastery(agentId),
    }).pipe(
      map(({ path, progress, completedContentIds, masteryMap }) => {
        return path.steps.map((step, index) => {
          const isCompletedInThisPath = progress?.completedStepIndices.includes(index) ?? false;
          const isCompletedGlobally = completedContentIds.has(step.resourceId);
          const completedInOtherPath = isCompletedGlobally && !isCompletedInThisPath;
          const masteryLevel = masteryMap.get(step.resourceId) ?? 'not_started';
          const masteryTier = getMasteryTier(masteryLevel);

          return {
            step,
            stepIndex: index,
            isCompleted: isCompletedInThisPath,
            isCompletedGlobally,
            completedInOtherPath,
            masteryLevel,
            masteryTier,
          };
        });
      })
    );
  }

  /**
   * Get concept mastery progress for a path.
   *
   * Aggregates progress by unique concepts found in the path steps.
   * Concepts are identified by the `sharedConcepts` field on steps.
   */
  getConceptProgressForPath(pathId: string): Observable<
    {
      conceptId: string;
      title: string;
      totalSteps: number;
      completedSteps: number;
      completionPercentage: number;
    }[]
  > {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
    }).pipe(
      switchMap(({ path, progress }) => {
        const conceptMap = this.buildConceptStepMap(path.steps);
        const uniqueConceptIds = Array.from(conceptMap.keys());

        if (uniqueConceptIds.length === 0) {
          return of([]);
        }

        return this.loadConceptTitles(uniqueConceptIds).pipe(
          map(conceptNodes => this.calculateConceptProgress(conceptNodes, conceptMap, progress))
        );
      })
    );
  }

  private buildConceptStepMap(
    steps: (PathStep & { sharedConcepts?: string[] })[]
  ): Map<string, number[]> {
    const conceptMap = new Map<string, number[]>();
    steps.forEach((step, stepIndex) => {
      if (step.sharedConcepts && Array.isArray(step.sharedConcepts)) {
        step.sharedConcepts.forEach((conceptId: string) => {
          if (!conceptMap.has(conceptId)) {
            conceptMap.set(conceptId, []);
          }
          conceptMap.get(conceptId)?.push(stepIndex);
        });
      }
    });
    return conceptMap;
  }

  /**
   * Get display titles for concepts.
   * Uses the concept ID formatted as a title to avoid loading full content.
   * This is a performance optimization - loading content just for titles was causing timeouts.
   */
  private loadConceptTitles(conceptIds: string[]): Observable<{ id: string; title: string }[]> {
    // Format concept IDs as titles (e.g., "governance-epic" → "Governance Epic")
    // This avoids N parallel content loads just to get titles
    const titles = conceptIds.map(id => ({
      id,
      title: this.formatConceptIdAsTitle(id),
    }));
    return of(titles);
  }

  /**
   * Convert a concept ID to a human-readable title.
   * Example: "governance-epic" → "Governance Epic"
   */
  private formatConceptIdAsTitle(conceptId: string): string {
    return conceptId
      .split('-')
      .map(word => word.charAt(0).toUpperCase() + word.slice(1))
      .join(' ');
  }

  private calculateConceptProgress(
    conceptNodes: { id: string; title: string }[],
    conceptMap: Map<string, number[]>,
    progress: AgentProgress | null
  ): {
    conceptId: string;
    title: string;
    totalSteps: number;
    completedSteps: number;
    completionPercentage: number;
  }[] {
    return conceptNodes
      .map(node => {
        const stepIndices = conceptMap.get(node.id) ?? [];
        const totalSteps = stepIndices.length;
        const completedSteps = progress
          ? stepIndices.filter(idx => progress.completedStepIndices.includes(idx)).length
          : 0;
        const completionPercentage =
          totalSteps > 0 ? Math.round((completedSteps / totalSteps) * 100) : 0;

        return {
          conceptId: node.id,
          title: node.title,
          totalSteps,
          completedSteps,
          completionPercentage,
        };
      })
      .sort((a, b) => b.totalSteps - a.totalSteps);
  }

  // =========================================================================
  // BULK LOADING & CHAPTER NAVIGATION
  // =========================================================================

  /**
   * Get multiple steps at once (bulk loading).
   *
   * Use for:
   * - Prefetching next N steps while user reads current step
   * - Loading entire chapter for offline reading
   * - Populating step list UI efficiently
   *
   * @param pathId The learning path ID
   * @param startIndex Start index (inclusive)
   * @param count Number of steps to load
   */
  getBulkSteps(pathId: string, startIndex: number, count: number): Observable<PathStepView[]> {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
    }).pipe(
      switchMap(({ path, progress }) => {
        // Validate range
        const endIndex = Math.min(startIndex + count, path.steps.length);
        if (startIndex < 0 || startIndex >= path.steps.length) {
          return of([]);
        }

        // Extract steps in range
        const stepsToLoad = path.steps.slice(startIndex, endIndex);

        // Load content for all steps in parallel
        const contentLoads = stepsToLoad.map(step => this.dataLoader.getContent(step.resourceId));

        return forkJoin(contentLoads).pipe(
          map(contentNodes => {
            return stepsToLoad.map((step, offsetIndex) => {
              const actualIndex = startIndex + offsetIndex;
              const content = contentNodes[offsetIndex];
              return this.composeStepView(path, step, actualIndex, content, progress);
            });
          })
        );
      })
    );
  }

  /**
   * Get the next N steps from current position.
   *
   * Useful for:
   * - Prefetching while user reads current step
   * - "What's coming next?" preview sections
   * - Preloading for smoother navigation
   *
   * @param pathId The learning path ID
   * @param currentIndex Current step index
   * @param n Number of steps to fetch (default: 3)
   */
  getNextNSteps(pathId: string, currentIndex: number, n = 3): Observable<PathStepView[]> {
    return this.getBulkSteps(pathId, currentIndex + 1, n);
  }

  /**
   * Get all steps in a specific chapter.
   *
   * Only works for paths that use chapter structure.
   * Returns empty array if path has no chapters or chapter not found.
   *
   * @param pathId The learning path ID
   * @param chapterId The chapter ID
   */
  getChapterSteps(pathId: string, chapterId: string): Observable<PathStepView[]> {
    return this.getPath(pathId).pipe(
      switchMap(path => {
        // Check if path uses chapters
        if (!path.chapters || path.chapters.length === 0) {
          return of([]);
        }

        // Find the chapter
        const chapter = path.chapters.find(ch => ch.id === chapterId);
        if (!chapter) {
          return of([]);
        }

        // Calculate absolute step indices for this chapter
        let absoluteStartIndex = 0;
        for (const ch of path.chapters) {
          if (ch.id === chapterId) {
            break;
          }
          absoluteStartIndex += this.getChapterConceptCount(ch);
        }

        // Load all concepts in this chapter
        const conceptCount = this.getChapterConceptCount(chapter);
        return this.getBulkSteps(pathId, absoluteStartIndex, conceptCount);
      })
    );
  }

  /**
   * Get the next chapter in a path.
   *
   * Returns null if:
   * - Path has no chapters
   * - Current chapter is the last one
   * - Current chapter not found
   *
   * @param pathId The learning path ID
   * @param currentChapterId The current chapter ID
   */
  getNextChapter(pathId: string, currentChapterId: string): Observable<PathStepView[] | null> {
    return this.getPath(pathId).pipe(
      switchMap(path => {
        // Check if path uses chapters
        if (!path.chapters || path.chapters.length === 0) {
          return of(null);
        }

        // Find current chapter index
        const currentChapterIndex = path.chapters.findIndex(ch => ch.id === currentChapterId);

        if (currentChapterIndex === -1) {
          return of(null);
        }

        // Check if there's a next chapter
        if (currentChapterIndex >= path.chapters.length - 1) {
          return of(null);
        }

        // Get next chapter
        const nextChapter = path.chapters[currentChapterIndex + 1];
        return this.getChapterSteps(pathId, nextChapter.id);
      })
    );
  }

  /**
   * Get the first step of a chapter.
   *
   * Useful for "Start Chapter" buttons in UI.
   *
   * @param pathId The learning path ID
   * @param chapterId The chapter ID
   */
  getChapterFirstStep(pathId: string, chapterId: string): Observable<PathStepView | null> {
    return this.getChapterSteps(pathId, chapterId).pipe(
      map(steps => (steps.length > 0 ? steps[0] : null))
    );
  }

  /**
   * Get chapter summaries for path overview.
   *
   * Includes progress information if user has started the path.
   * Returns STEP-based completion (legacy behavior).
   *
   * @param pathId The learning path ID
   */
  getChapterSummaries(pathId: string): Observable<
    {
      chapter: PathChapter;
      completedSteps: number;
      totalSteps: number;
      isComplete: boolean;
      completionPercentage: number;
    }[]
  > {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
    }).pipe(
      map(({ path, progress }) => {
        // Path must use chapters
        if (!path.chapters || path.chapters.length === 0) {
          return [];
        }

        let absoluteStepIndex = 0;
        return path.chapters.map(chapter => {
          const totalSteps = this.getChapterConceptCount(chapter);

          // Calculate completed steps in this chapter
          let completedSteps = 0;
          if (progress) {
            for (let i = 0; i < totalSteps; i++) {
              const stepIndex = absoluteStepIndex + i;
              if (progress.completedStepIndices.includes(stepIndex)) {
                completedSteps++;
              }
            }
          }

          absoluteStepIndex += totalSteps;

          const isComplete = completedSteps === totalSteps;
          const completionPercentage =
            totalSteps > 0 ? Math.round((completedSteps / totalSteps) * 100) : 0;

          return {
            chapter,
            completedSteps,
            totalSteps,
            isComplete,
            completionPercentage,
          };
        });
      })
    );
  }

  /**
   * Get chapter summaries with CONTENT-based completion (Khan Academy-style).
   *
   * Shows unique content mastery at the chapter level, including shared content
   * completed in other paths. This enables "at-a-glance" visibility of which
   * scaffolding concepts are already mastered.
   *
   * Use this for chapter overview pages to show shared content completion.
   *
   * @param pathId The learning path ID
   * @param agentId Optional agent ID (defaults to current agent)
   */
  getChapterSummariesWithContent(
    pathId: string,
    agentId?: string
  ): Observable<
    {
      chapter: PathChapter;
      completedSteps: number;
      totalSteps: number;
      stepCompletionPercentage: number;
      totalUniqueContent: number;
      completedUniqueContent: number;
      contentCompletionPercentage: number;
      sharedContentCompleted: number;
      isComplete: boolean;
    }[]
  > {
    return forkJoin({
      path: this.getPath(pathId),
      progress: this.agentService.getProgressForPath(pathId),
      completedContentIds: this.agentService.getCompletedContentIds(agentId),
    }).pipe(
      map(({ path, progress, completedContentIds }) => {
        if (!path.chapters || path.chapters.length === 0) {
          return [];
        }
        return this.calculateChapterMetrics(path.chapters, progress, completedContentIds);
      })
    );
  }

  // =========================================================================
  // Helper methods for hierarchical paths (Chapter → Module → Section → conceptIds)
  // =========================================================================

  /**
   * Get total concept count for a chapter (flattening the hierarchy).
   * Handles both 4-level (modules→sections→conceptIds) and 2-level (steps) formats.
   */
  private getChapterConceptCount(chapter: PathChapter): number {
    // 2-level format: chapters with direct steps
    if (chapter.steps && chapter.steps.length > 0) {
      return chapter.steps.length;
    }
    // 4-level format: modules→sections→conceptIds
    let count = 0;
    for (const module of chapter.modules ?? []) {
      for (const section of module.sections ?? []) {
        count += section.conceptIds?.length ?? 0;
      }
    }
    return count;
  }

  /**
   * Get all concept IDs from a chapter (flattening the hierarchy).
   * Handles both 4-level (modules→sections→conceptIds) and 2-level (steps) formats.
   */
  private getChapterConceptIds(chapter: PathChapter): string[] {
    // 2-level format: chapters with direct steps
    if (chapter.steps && chapter.steps.length > 0) {
      return chapter.steps.map(step => step.resourceId);
    }
    // 4-level format: modules→sections→conceptIds
    const conceptIds: string[] = [];
    for (const module of chapter.modules ?? []) {
      for (const section of module.sections ?? []) {
        conceptIds.push(...(section.conceptIds ?? []));
      }
    }
    return conceptIds;
  }

  private calculateChapterMetrics(
    chapters: PathChapter[],
    progress: AgentProgress | null,
    completedContentIds: Set<string>
  ): ChapterMetricsResult[] {
    let absoluteStepIndex = 0;
    return chapters.map(chapter => {
      const metrics = this.calculateSingleChapterMetrics(
        chapter,
        absoluteStepIndex,
        progress,
        completedContentIds
      );
      absoluteStepIndex += this.getChapterConceptCount(chapter);
      return { chapter, ...metrics };
    });
  }

  private calculateSingleChapterMetrics(
    chapter: PathChapter,
    startIndex: number,
    progress: AgentProgress | null,
    completedContentIds: Set<string>
  ): {
    completedSteps: number;
    totalSteps: number;
    stepCompletionPercentage: number;
    totalUniqueContent: number;
    completedUniqueContent: number;
    contentCompletionPercentage: number;
    sharedContentCompleted: number;
    isComplete: boolean;
  } {
    const conceptIds = this.getChapterConceptIds(chapter);
    const totalSteps = conceptIds.length;
    const chapterContentIds = new Set(conceptIds);
    const totalUniqueContent = chapterContentIds.size;

    const completedSteps = this.countCompletedSteps(totalSteps, startIndex, progress);
    const { completedUniqueContent, sharedContentCompleted } =
      this.countCompletedContentForConcepts(chapterContentIds, completedContentIds);

    const stepCompletionPercentage =
      totalSteps > 0 ? Math.round((completedSteps / totalSteps) * 100) : 0;
    const contentCompletionPercentage =
      totalUniqueContent > 0 ? Math.round((completedUniqueContent / totalUniqueContent) * 100) : 0;
    const isComplete = completedUniqueContent === totalUniqueContent;

    return {
      completedSteps,
      totalSteps,
      stepCompletionPercentage,
      totalUniqueContent,
      completedUniqueContent,
      contentCompletionPercentage,
      sharedContentCompleted,
      isComplete,
    };
  }

  private countCompletedSteps(
    totalSteps: number,
    startIndex: number,
    progress: AgentProgress | null
  ): number {
    if (!progress) return 0;
    let count = 0;
    for (let i = 0; i < totalSteps; i++) {
      if (progress.completedStepIndices.includes(startIndex + i)) {
        count++;
      }
    }
    return count;
  }

  /**
   * Count completed content for hierarchical paths using concept IDs.
   */
  private countCompletedContentForConcepts(
    chapterContentIds: Set<string>,
    completedContentIds: Set<string>
  ): { completedUniqueContent: number; sharedContentCompleted: number } {
    let completedUniqueContent = 0;
    let sharedContentCompleted = 0;

    for (const contentId of chapterContentIds) {
      const inSet = completedContentIds.has(contentId);
      const hasMastery = this.contentMastery.getMasteryLevelSync(contentId) !== 'not_started';
      if (inSet || hasMastery) {
        completedUniqueContent++;
        // For hierarchical paths, all completions count as shared (cross-path mastery)
        sharedContentCompleted++;
      }
    }

    return { completedUniqueContent, sharedContentCompleted };
  }

  // Legacy method for flat step-based paths (kept for backwards compatibility)
  private countCompletedContent(
    chapterContentIds: Set<string>,
    steps: PathStep[],
    startIndex: number,
    progress: AgentProgress | null,
    completedContentIds: Set<string>
  ): { completedUniqueContent: number; sharedContentCompleted: number } {
    let completedUniqueContent = 0;
    let sharedContentCompleted = 0;

    for (const contentId of chapterContentIds) {
      if (completedContentIds.has(contentId)) {
        completedUniqueContent++;
        if (!this.isCompletedInChapter(contentId, steps, startIndex, progress)) {
          sharedContentCompleted++;
        }
      }
    }
    return { completedUniqueContent, sharedContentCompleted };
  }

  private isCompletedInChapter(
    contentId: string,
    steps: PathStep[],
    startIndex: number,
    progress: AgentProgress | null
  ): boolean {
    if (!progress) return false;
    for (let i = 0; i < steps.length; i++) {
      if (
        progress.completedStepIndices.includes(startIndex + i) &&
        steps[i]?.resourceId === contentId
      ) {
        return true;
      }
    }
    return false;
  }

  // =========================================================================
  // CROSS-PATH CONTENT LOOKUP (for context-aware EPR resolution)
  // =========================================================================

  /**
   * Find which paths contain a given content ID.
   *
   * Used by the EPR context-aware resolver to provide cross-path links:
   * when the user clicks an epr: link and the target content isn't in
   * the current path, this finds OTHER paths that contain it. When the paths cannot
   * be read the answer is none, so the link still leads to the content's own page.
   *
   * @param contentId - The content node ID to search for
   * @param excludePathId - Path to exclude (typically the current path)
   * @returns Array of CrossPathMatch sorted by step index (earliest first)
   */
  findContentInPaths(contentId: string, excludePathId?: string): Observable<CrossPathMatch[]> {
    return this.listPaths().pipe(
      switchMap(index => {
        const pathIds = index.paths.map(p => p.id).filter(id => id !== excludePathId);

        if (pathIds.length === 0) return of([]);

        // Load each path and search its steps. A single stale/missing path
        // reference must NOT sink the whole lookup — otherwise an unresolvable
        // path in the index aborts forkJoin, rejects the resolver, and strands
        // the learner on their current path (the cross-path link goes nowhere).
        // Degrade per-path: skip any that fail to load.
        const pathLoads = pathIds.map(id => this.getPath(id).pipe(catchError(() => of(null))));
        return forkJoin(pathLoads).pipe(
          map(paths => {
            const matches: CrossPathMatch[] = [];
            for (const path of paths) {
              if (!path) continue;
              const stepIndex = path.steps.findIndex(s => s.resourceId === contentId);
              if (stepIndex >= 0) {
                matches.push({ pathId: path.id, stepIndex });
              }
            }
            return matches;
          })
        );
      }),
      catchError(() => of([]))
    );
  }
}
