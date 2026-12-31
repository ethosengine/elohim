import { CommonModule } from '@angular/common';
import {
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  Component,
  OnInit,
  OnDestroy,
  inject,
  signal,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { ActivatedRoute, Router } from '@angular/router';

// @coverage: 45.1% (2026-03-03)

import { takeUntil } from 'rxjs/operators';

import { Subject, forkJoin } from 'rxjs';

import { eprToUniversalHref } from '@elohim/service';
import {
  AgentProgress,
  MasteryLevel,
  MasteryTier,
} from '@elohim/service/angular/models/agent.model';
import { LAMAD_AGENT, type ILamadAgent } from '../../interfaces/agent.interface';
import { LAMAD_EPR_NAV, type ILamadEprNav } from '../../interfaces/cross-pillar.interface';

import { SeoService } from '../../shared/services/seo.service';
import {
  LearningPath,
  PathStep,
  PathChapter,
  PathModule,
  PathSection,
  findItemCriteria,
  findItemTitle,
} from '../../models';
import { RecommendationListComponent } from '../../quiz-engine/components/recommendation-list/recommendation-list.component';
import {
  PathAdaptationService,
  type ContentRecommendation,
} from '../../quiz-engine/services/path-adaptation.service';
import { ContentMasteryService } from '../../services/content-mastery.service';
import { PathService, type AccessType } from '../../services/path.service';
import {
  getStepTypeIcon,
  getIconForContent,
  inferContentTypeFromId,
} from '../../utils/content-icons';

/**
 * Lightweight step display data - uses step metadata, NOT content.
 * This avoids loading all content just to display the overview.
 */
interface StepDisplay {
  step: PathStep;
  stepIndex: number;
  isCompleted: boolean;
  isGlobalCompletion: boolean;
  icon: string;
  isLocked: boolean;
  masteryLevel: MasteryLevel;
  masteryTier: MasteryTier;
  /** How this step was unlocked (for visual differentiation) */
  accessType?: AccessType;
}

/** An authored title that already carries its own ordinal ("5. Our Attention…"). */
const LEADING_ORDINAL = /^\s*\d+[.):]\s/;

/**
 * Module heading, numbered once: an authored ordinal is kept as written;
 * an unnumbered title gets its position within the chapter.
 */
export function moduleHeading(title: string, index: number): string {
  return LEADING_ORDINAL.test(title) ? title : `${index + 1}. ${title}`;
}

/** A chapter title that already names its own unit ("Movement I: …", "Unit 3 …"). */
const NAMED_UNIT = /^\s*(Movement|Unit|Part|Week|Chapter|Section)\s+([IVXLC]+|\d+)\b/i;

/**
 * The word a path uses for its top-level divisions: taken from the chapter's
 * own title when it names one, "Chapter" otherwise.
 */
export function unitWord(title: string): string {
  const m = NAMED_UNIT.exec(title);
  return m ? m[1].charAt(0).toUpperCase() + m[1].slice(1).toLowerCase() : 'Chapter';
}

/**
 * The small kicker above a chapter title: "Chapter N" for an untitled division,
 * nothing when the title already says which movement or unit it is.
 */
export function chapterKicker(title: string, index: number): string {
  return NAMED_UNIT.test(title) ? '' : `Chapter ${index + 1}`;
}

/** The label over a chapter's description: "About this movement". */
export function aboutLabel(title: string): string {
  return `About this ${unitWord(title).toLowerCase()}`;
}

/** One column of a lesson's step list. */
export interface LessonColumn {
  /** "Learn" / "Practice", or empty for a single undivided list */
  label: string;
  concepts: ConceptDisplay[];
}

/**
 * A lesson's steps in two columns — what is read and gathered around on the left,
 * its practice (checks, reflections, labs) on the right — when the lesson has
 * both; one undivided list otherwise. Only a module that is its own lesson is
 * split, so generic section lists keep their order.
 */
export function lessonColumns(concepts: ConceptDisplay[], ownLesson: boolean): LessonColumn[] {
  const practice = concepts.filter(c => c.track === 'practice');
  if (!ownLesson || practice.length === 0 || practice.length === concepts.length) {
    return [{ label: '', concepts }];
  }
  return [
    { label: 'Learn', concepts: concepts.filter(c => c.track === 'learn') },
    { label: 'Practice', concepts: practice },
  ];
}

/**
 * Concept display for hierarchical paths using conceptIds
 */
interface ConceptDisplay {
  conceptId: string;
  title: string;
  description?: string;
  isCompleted: boolean;
  isGlobalCompletion: boolean;
  icon: string;
  contentType?: string;
  /** What the author asks of the learner here: read/gather, or practice */
  track: 'learn' | 'practice';
}

/**
 * Section display - leaf level containing concepts
 */
interface SectionDisplay {
  section: PathSection;
  concepts: ConceptDisplay[];
  /** The concepts as the template lists them: one list, or Learn beside Practice */
  columns: LessonColumn[];
  /** Completion percentage for progress indicator */
  completionPercentage: number;
  /** Total concepts in this section */
  totalConcepts: number;
  /** Completed concepts in this section */
  completedConcepts: number;
  /** Whether section is expanded in UI */
  isExpanded: boolean;
}

/**
 * Module display - contains sections
 */
interface ModuleDisplay {
  module: PathModule;
  /** Module heading as shown: the authored title, numbered once */
  heading: string;
  /**
   * True when the module IS its own lesson (its only section is itself, the
   * chapters → titled-lesson shape). The template then lists the steps
   * directly under the module instead of repeating the module as a section.
   */
  isOwnLesson: boolean;
  sections: SectionDisplay[];
  totalConcepts: number;
  completedConcepts: number;
  /** Completion percentage for progress indicator */
  completionPercentage: number;
  /** Whether module is expanded in UI */
  isExpanded: boolean;
}

/**
 * Chapter display - hierarchical structure (Chapter → Module → Section → Concepts)
 */
interface ChapterDisplay {
  chapter: PathChapter;
  metrics: {
    totalUniqueContent: number;
    completedUniqueContent: number;
    contentCompletionPercentage: number;
    sharedContentCompleted: number;
    completedSteps: number;
    totalSteps: number;
  };
  /** Modules in this chapter */
  modules: ModuleDisplay[];
  /** Total concepts across all modules/sections */
  totalConcepts: number;
  /** Completed concepts across all modules/sections */
  completedConcepts: number;
  /** Completion percentage for progress indicator */
  completionPercentage: number;
  /** Whether chapter is expanded in UI */
  isExpanded: boolean;
}

/**
 * PathOverviewComponent - Landing page for a learning path.
 *
 * Displays:
 * - Path metadata (title, description, purpose)
 * - Chapter/Step outline with "Territory Mastery" visualization
 * - Continue/Begin Journey buttons
 * - Estimated duration and difficulty
 *
 * Route: /lamad/path/:pathId
 *
 * Implements Section 1.1 of LAMAD_API_SPECIFICATION_v1.0.md
 * Updated to support Khan Academy-style "Territory Mastery" views.
 */
@Component({
  selector: 'app-path-overview',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule, RecommendationListComponent],
  templateUrl: './path-overview.component.html',
  styleUrls: ['./path-overview.component.css'],
  // OnPush-unsafe: ngOnInit subscribe mutation — see backlog-onpush-eager-debt-inventory
  changeDetection: ChangeDetectionStrategy.Eager,
})
export class PathOverviewComponent implements OnInit, OnDestroy {
  pathId = '';
  path: LearningPath | null = null;
  progress: AgentProgress | null = null;
  accessibleSteps: number[] = [];

  // Chapter Data
  chapters: ChapterDisplay[] = [];
  pathCompletion: {
    contentCompletionPercentage: number;
    stepCompletionPercentage: number;
    sharedContentCompleted: number;
  } | null = null; // Territory-based completion metrics

  // Concept Progress Data
  conceptProgress: {
    conceptId: string;
    title: string;
    totalSteps: number;
    completedSteps: number;
    completionPercentage: number;
  }[] = [];

  // Flat steps for paths without chapters
  flatSteps: StepDisplay[] = [];

  isLoading = true;
  error: string | null = null;

  /** Active recommendations from PathAdaptationService. */
  recommendations = signal<ContentRecommendation[]>([]);

  private readonly destroy$ = new Subject<void>();

  private readonly seoService = inject(SeoService);
  private readonly changeDetector = inject(ChangeDetectorRef);
  private readonly contentMasteryService = inject(ContentMasteryService);
  private readonly adaptationService = inject(PathAdaptationService);
  private readonly agentService: ILamadAgent = inject(LAMAD_AGENT);
  private readonly eprNav: ILamadEprNav = inject(LAMAD_EPR_NAV);

  /** Base route for path navigation */
  private readonly PATH_ROUTE = '/path';

  /** localStorage key for resume position */
  private readonly RESUME_KEY_PREFIX = 'lamad-resume-';

  readonly chapterKicker = chapterKicker;
  readonly aboutLabel = aboutLabel;
  readonly unitWord = unitWord;

  constructor(
    private readonly route: ActivatedRoute,
    private readonly router: Router,
    private readonly pathService: PathService
  ) {}

  ngOnInit(): void {
    this.route.params.pipe(takeUntil(this.destroy$)).subscribe(params => {
      this.pathId = params['pathId'] as string;
      this.loadPath();
    });
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  private loadPath(): void {
    this.isLoading = true;
    this.error = null;

    // Use lightweight metadata loading - NO content loading for overview
    forkJoin({
      path: this.pathService.getPath(this.pathId),
      progress: this.agentService.getProgressForPath(this.pathId),
      accessible: this.pathService.getAccessibleSteps(this.pathId),
      accessChecks: this.pathService.getAccessCheckResults(this.pathId),
      completion: this.pathService.getPathCompletionByContent(this.pathId),
      chapterSummaries: this.pathService.getChapterSummariesWithContent(this.pathId),
      stepsMetadata: this.pathService.getAllStepsMetadata(this.pathId), // Lightweight!
      concepts: this.pathService.getConceptProgressForPath(this.pathId),
    })
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: ({
          path,
          progress,
          accessible,
          accessChecks,
          completion,
          chapterSummaries,
          stepsMetadata,
          concepts,
        }) => {
          this.path = path;
          this.progress = progress;
          this.accessibleSteps = accessible;
          this.pathCompletion = completion;
          this.conceptProgress = concepts;

          // Update SEO metadata for this path
          this.seoService.updateForPath({
            id: path.id,
            title: path.title,
            description: path.description,
            thumbnailUrl: path.thumbnailUrl,
            difficulty: path.difficulty,
            estimatedDuration: path.estimatedDuration,
          });

          // Map steps to display format using METADATA only (no content loading)
          const displaySteps: StepDisplay[] = stepsMetadata.map(s => ({
            step: s.step,
            stepIndex: s.stepIndex,
            isCompleted: s.isCompleted,
            isGlobalCompletion: s.completedInOtherPath,
            icon: getStepTypeIcon(s.step.stepType ?? 'content'), // Use stepType from utility
            isLocked: !accessible.includes(s.stepIndex),
            masteryLevel: s.masteryLevel,
            masteryTier: s.masteryTier,
            accessType: accessChecks.get(s.stepIndex)?.accessType,
          }));

          if (chapterSummaries.length > 0) {
            // Map chapter summaries to display format with modules
            this.chapters = chapterSummaries.map(summary => {
              // Handle both 4-level (modules) and 2-level (steps) formats
              const moduleDisplays = this.buildModuleDisplaysFromChapter(summary.chapter);
              const totalConcepts = moduleDisplays.reduce((sum, m) => sum + m.totalConcepts, 0);
              const completedConcepts = moduleDisplays.reduce(
                (sum, m) => sum + m.completedConcepts,
                0
              );
              const completionPercentage =
                totalConcepts > 0 ? Math.round((completedConcepts / totalConcepts) * 100) : 0;

              const display: ChapterDisplay = {
                chapter: summary.chapter,
                metrics: {
                  totalUniqueContent: summary.totalUniqueContent,
                  completedUniqueContent: summary.completedUniqueContent,
                  contentCompletionPercentage: summary.contentCompletionPercentage,
                  sharedContentCompleted: summary.sharedContentCompleted,
                  completedSteps: summary.completedSteps,
                  totalSteps: summary.totalSteps,
                },
                modules: moduleDisplays,
                totalConcepts,
                completedConcepts,
                completionPercentage,
                isExpanded: true, // Default expanded
              };
              return display;
            });
          } else {
            this.flatSteps = displaySteps;
          }

          this.isLoading = false;
          this.changeDetector.markForCheck();

          // Load active recommendations for this path/agent
          const humanId = this.agentService.getCurrentAgentId();
          this.adaptationService
            .getRecommendations$(this.pathId, humanId)
            .pipe(takeUntil(this.destroy$))
            .subscribe(recs => {
              this.recommendations.set(recs);
            });
        },
        error: (err: unknown) => {
          const errorMsg = err instanceof Error ? err.message : 'Failed to load path';
          this.error = errorMsg;
          this.isLoading = false;
          this.changeDetector.markForCheck();
        },
      });
  }

  /**
   * Dismiss a recommendation and remove it from the active list.
   */
  onDismissRecommendation(contentId: string): void {
    const humanId = this.agentService.getCurrentAgentId();
    this.adaptationService.dismissRecommendation(this.pathId, humanId, contentId);
  }

  /**
   * Get the current step index for the user
   */
  getCurrentStepIndex(): number {
    if (!this.progress || this.progress.completedStepIndices.length === 0) {
      return 0;
    }
    const maxCompleted = Math.max(...this.progress.completedStepIndices);
    return Math.min(maxCompleted + 1, (this.path?.steps.length ?? 1) - 1);
  }

  /**
   * Check if user has started this path.
   * Checks both AgentProgress (step completion) and localStorage (resume position).
   */
  hasStarted(): boolean {
    if (this.progress !== null && this.progress.completedStepIndices.length > 0) {
      return true;
    }
    return this.getResumePosition() !== null;
  }

  /**
   * Check if user has completed this path.
   * Uses territory completion (100% content mastered) when available,
   * otherwise falls back to step completion logic.
   */
  isCompleted(): boolean {
    if (this.pathCompletion?.contentCompletionPercentage === 100) {
      return true;
    }
    if (!this.path || !this.progress) return false;
    const requiredSteps = this.path.steps.filter(s => !s.optional);
    return (
      requiredSteps.length > 0 &&
      requiredSteps.every(step => this.progress!.completedStepIndices.includes(step.order))
    );
  }

  /**
   * Get completion percentage (Territory Mastery preferred)
   */
  getCompletionPercentage(): number {
    if (this.pathCompletion) {
      return this.pathCompletion.contentCompletionPercentage;
    }
    return 0;
  }

  /**
   * Navigate to begin the journey
   */
  beginJourney(): void {
    void this.router.navigate([this.PATH_ROUTE, this.pathId, 'step', 0]);
  }

  /**
   * Continue from current position.
   * Prefers localStorage resume position over AgentProgress step index.
   */
  continueJourney(): void {
    const resumeStep = this.getResumePosition() ?? this.getCurrentStepIndex();
    void this.router.navigate([this.PATH_ROUTE, this.pathId, 'step', resumeStep]);
  }

  /**
   * Start specific chapter
   */
  startChapter(chapterId: string): void {
    this.pathService.getChapterFirstStep(this.pathId, chapterId).subscribe({
      next: step => {
        if (step) {
          void this.router.navigate([this.PATH_ROUTE, this.pathId, 'step', step.step.order]);
        } else {
          console.warn('[PathOverview] No first step found for chapter', chapterId);
        }
      },
      error: err => {
        console.error('[PathOverview] Error loading chapter first step', chapterId, err);
      },
    });
  }

  /**
   * Navigate to a specific step
   */
  goToStep(stepIndex: number): void {
    if (this.accessibleSteps.includes(stepIndex)) {
      void this.router.navigate([this.PATH_ROUTE, this.pathId, 'step', stepIndex]);
    }
  }

  /**
   * Go back to home
   */
  goHome(): void {
    void this.router.navigate(['/']);
  }

  /**
   * Mint the "View as Content" address — the raw-node inspector (the `raw`
   * subview), never a literal. A bare universal address would 302 back to this
   * very path mount (the claim owns `contentType: 'path'`, §12.1 round-trip);
   * the `raw` subview shows the EPR as an atom instead. (EPR Slice 0.)
   */
  eprHref(id: string): string {
    return eprToUniversalHref({ id, tier: 'head', subview: 'raw' });
  }

  /**
   * Get difficulty display
   */
  getDifficultyDisplay(): string {
    const displays: Record<string, string> = {
      beginner: 'Beginner',
      intermediate: 'Intermediate',
      advanced: 'Advanced',
    };
    return displays[this.path?.difficulty ?? ''] ?? this.path?.difficulty ?? '';
  }

  /**
   * Handle image load error by hiding the element
   */
  onImageError(event: Event): void {
    const img = event.target as HTMLImageElement;
    img.style.display = 'none';
  }

  /**
   * Get display text for mastery tier.
   */
  getMasteryTierLabel(tier: MasteryTier): string {
    const labels: Record<MasteryTier, string> = {
      unseen: 'Not started',
      seen: 'Seen',
      practiced: 'Practiced',
      applied: 'Applied',
      mastered: 'Mastered',
    };
    return labels[tier] ?? '';
  }

  /**
   * Get CSS class for mastery tier visual indicator.
   */
  getMasteryTierClass(tier: MasteryTier): string {
    return `mastery-tier-${tier}`;
  }

  /**
   * Get CSS classes for step item.
   */
  getStepClasses(s: StepDisplay): Record<string, boolean> {
    return {
      completed: s.isCompleted,
      'global-complete': s.isGlobalCompletion,
      locked: s.isLocked,
      accessible: !s.isLocked,
      'mastery-unlocked': s.accessType === 'mastery-unlocked',
      'skip-ahead': s.accessType === 'skip-ahead',
      [this.getMasteryTierClass(s.masteryTier)]: true,
    };
  }

  /**
   * Get icon for mastery tier.
   */
  getMasteryTierIcon(tier: MasteryTier): string {
    const icons: Record<MasteryTier, string> = {
      unseen: '',
      seen: 'visibility',
      practiced: 'edit',
      applied: 'task_alt',
      mastered: 'star',
    };
    return icons[tier] ?? '';
  }

  // =========================================================================
  // Expand/Collapse Handlers
  // =========================================================================

  /**
   * Toggle chapter expansion state.
   */
  toggleChapter(chapterId: string): void {
    const chapter = this.chapters.find(c => c.chapter.id === chapterId);
    if (chapter) {
      chapter.isExpanded = !chapter.isExpanded;
    }
  }

  /**
   * Toggle module expansion state.
   */
  toggleModule(chapterId: string, moduleId: string): void {
    const chapter = this.chapters.find(c => c.chapter.id === chapterId);
    if (chapter) {
      const mod = chapter.modules.find(m => m.module.id === moduleId);
      if (mod) {
        mod.isExpanded = !mod.isExpanded;
      }
    }
  }

  /**
   * Toggle section expansion state.
   */
  toggleSection(chapterId: string, moduleId: string, sectionId: string): void {
    const chapter = this.chapters.find(c => c.chapter.id === chapterId);
    if (chapter) {
      const mod = chapter.modules.find(m => m.module.id === moduleId);
      if (mod) {
        const sec = mod.sections.find(s => s.section.id === sectionId);
        if (sec) {
          sec.isExpanded = !sec.isExpanded;
        }
      }
    }
  }

  /**
   * Expand all chapters, modules, and sections.
   */
  expandAll(): void {
    for (const chapter of this.chapters) {
      chapter.isExpanded = true;
      for (const mod of chapter.modules) {
        mod.isExpanded = true;
        for (const sec of mod.sections) {
          sec.isExpanded = true;
        }
      }
    }
  }

  /**
   * Collapse all chapters, modules, and sections.
   */
  collapseAll(): void {
    for (const chapter of this.chapters) {
      chapter.isExpanded = false;
      for (const mod of chapter.modules) {
        mod.isExpanded = false;
        for (const sec of mod.sections) {
          sec.isExpanded = false;
        }
      }
    }
  }

  // =========================================================================
  // Hierarchical Structure Helpers
  // =========================================================================

  /**
   * Build module displays from a chapter, handling both formats:
   * - 4-level: chapters → modules → sections → conceptIds
   * - 2-level: chapters → steps (creates synthetic module/sections)
   */
  private buildModuleDisplaysFromChapter(chapter: PathChapter): ModuleDisplay[] {
    // Check if chapter has direct steps (2-level format)
    if (chapter.steps && chapter.steps.length > 0) {
      return this.buildModuleDisplaysFromSteps(chapter);
    }
    // Use 4-level format (modules → sections)
    return this.buildModuleDisplays(chapter.modules ?? []);
  }

  /**
   * Build synthetic module displays from chapter steps (2-level format).
   * Creates a single module with a single section containing all steps as concepts.
   */
  private buildModuleDisplaysFromSteps(chapter: PathChapter): ModuleDisplay[] {
    const steps = chapter.steps ?? [];
    const conceptIds = steps.map(s => s.resourceId);

    // Create a synthetic section
    const syntheticSection: PathSection = {
      id: `${chapter.id}-section`,
      title: chapter.title,
      order: 0,
      conceptIds,
    };

    // Create a synthetic module
    const syntheticModule: PathModule = {
      id: `${chapter.id}-module`,
      title: chapter.title,
      order: 0,
      sections: [syntheticSection],
    };

    const sectionDisplay: SectionDisplay = {
      section: syntheticSection,
      concepts: steps.map(step => {
        const inferredType = inferContentTypeFromId(step.resourceId);
        const conceptData = this.conceptProgress.find(c => c.conceptId === step.resourceId);
        return {
          conceptId: step.resourceId,
          title: step.stepTitle,
          isCompleted: conceptData ? conceptData.completionPercentage === 100 : false,
          isGlobalCompletion: false,
          icon: getIconForContent(step.resourceId, inferredType),
          contentType: inferredType,
          track: 'learn' as const,
        };
      }),
      columns: [],
      totalConcepts: steps.length,
      completedConcepts: steps.filter(step => {
        const conceptData = this.conceptProgress.find(c => c.conceptId === step.resourceId);
        return conceptData?.completionPercentage === 100;
      }).length,
      completionPercentage: 0,
      isExpanded: true,
    };
    sectionDisplay.columns = lessonColumns(sectionDisplay.concepts, false);

    return [
      {
        module: syntheticModule,
        heading: syntheticModule.title,
        isOwnLesson: true,
        sections: [sectionDisplay],
        totalConcepts: steps.length,
        completedConcepts: 0,
        completionPercentage: 0,
        isExpanded: true,
      },
    ];
  }

  /**
   * Build module display objects from chapter modules.
   */
  private buildModuleDisplays(modules: PathModule[]): ModuleDisplay[] {
    return modules.map((module, index) => {
      const sections = this.buildSectionDisplays(module.sections ?? []);
      const isOwnLesson = module.sections?.length === 1 && module.sections[0].id === module.id;
      for (const sec of sections) {
        sec.columns = lessonColumns(sec.concepts, isOwnLesson);
      }
      const totalConcepts = sections.reduce((sum, s) => sum + s.totalConcepts, 0);
      const completedConcepts = sections.reduce((sum, s) => sum + s.completedConcepts, 0);
      const completionPercentage =
        totalConcepts > 0 ? Math.round((completedConcepts / totalConcepts) * 100) : 0;

      return {
        module,
        heading: moduleHeading(module.title, index),
        isOwnLesson,
        sections,
        totalConcepts,
        completedConcepts,
        completionPercentage,
        isExpanded: true, // Default expanded for detailed view
      };
    });
  }

  /**
   * Build section display objects from module sections.
   */
  private buildSectionDisplays(sections: PathSection[]): SectionDisplay[] {
    return sections.map(section => {
      const concepts = this.buildConceptDisplays(section);
      const totalConcepts = concepts.length;
      const completedConcepts = concepts.filter(c => c.isCompleted || c.isGlobalCompletion).length;
      const completionPercentage =
        totalConcepts > 0 ? Math.round((completedConcepts / totalConcepts) * 100) : 0;

      return {
        section,
        concepts,
        columns: [{ label: '', concepts }],
        totalConcepts,
        completedConcepts,
        completionPercentage,
        isExpanded: true,
      };
    });
  }

  /**
   * Build concept display objects from concept IDs.
   * Uses conceptProgress data for completion status, utility functions for icons.
   */
  private buildConceptDisplays(section: PathSection): ConceptDisplay[] {
    return section.conceptIds.map(conceptId => {
      const conceptData = this.conceptProgress.find(c => c.conceptId === conceptId);
      const inferredType = inferContentTypeFromId(conceptId);
      // The author's completion criterion names the practice of a lesson: a check
      // or reflection is scored, a lab is interacted with; the rest is read or gathered.
      const criteria = findItemCriteria(section, conceptId);
      const track: ConceptDisplay['track'] =
        criteria === 'score' || criteria === 'interaction' ? 'practice' : 'learn';
      // An id the inference does not recognise still tells the learner what it asks
      // of them: a scored step is an assessment, an interactive one a simulation.
      const contentType =
        inferredType !== 'concept'
          ? inferredType
          : criteria === 'score'
            ? 'assessment'
            : criteria === 'interaction'
              ? 'simulation'
              : inferredType;
      const icon = getIconForContent(conceptId, contentType);

      return {
        conceptId,
        // The path author's step title wins; id formatting is the last resort.
        title:
          findItemTitle(section, conceptId) ??
          conceptData?.title ??
          this.formatConceptTitle(conceptId),
        isCompleted: this.isConceptCompleted(conceptId),
        isGlobalCompletion: this.isConceptGloballyComplete(conceptId),
        icon,
        contentType,
        track,
      };
    });
  }

  /**
   * Check if a concept was completed in a different path.
   */
  private isConceptGloballyComplete(conceptId: string): boolean {
    const conceptData = this.conceptProgress.find(c => c.conceptId === conceptId);
    if (!conceptData) return false;
    return conceptData.completionPercentage === 100 && !this.isConceptCompleted(conceptId);
  }

  /**
   * Format a concept ID into a human-readable title.
   * Converts kebab-case to Title Case as a fallback.
   */
  private formatConceptTitle(conceptId: string): string {
    return conceptId
      .split('-')
      .map(word => word.charAt(0).toUpperCase() + word.slice(1))
      .join(' ');
  }

  /**
   * Check if a concept has been completed by the user.
   * Checks both conceptProgress data and ContentMasteryService.
   */
  private isConceptCompleted(conceptId: string): boolean {
    const conceptData = this.conceptProgress.find(c => c.conceptId === conceptId);
    if (conceptData?.completionPercentage === 100) {
      return true;
    }
    return this.contentMasteryService.getMasteryLevelSync(conceptId) !== 'not_started';
  }

  /**
   * Navigate to a specific concept within the path context.
   * Finds the step that references this concept and navigates to the step view.
   */
  goToConcept(conceptId: string): void {
    // Find the step that references this concept
    const step = this.path?.steps.find(s => s.resourceId === conceptId);
    if (step) {
      void this.router.navigate([this.PATH_ROUTE, this.pathId, 'step', step.order]);
    } else {
      // Fallback to the universal resource view if no matching step found
      this.eprNav.navigate(`/epr/${encodeURIComponent(conceptId)}`); // route-literal-ok: sanctioned EprNavService universal /epr/{id} nav (cross-bundle resource viewer), not a raw literal mint
    }
  }

  /**
   * Navigate to a section by going to its first concept.
   */
  goToSection(conceptId: string | undefined): void {
    if (conceptId) {
      this.goToConcept(conceptId);
    }
  }

  /**
   * Get the resume position from localStorage.
   * Returns the last-viewed step index for this path, or null if none saved.
   */
  private getResumePosition(): number | null {
    try {
      const stored = localStorage.getItem(this.RESUME_KEY_PREFIX + this.pathId);
      if (stored === null) return null;
      const parsed = Number.parseInt(stored, 10);
      return Number.isNaN(parsed) ? null : parsed;
    } catch {
      return null;
    }
  }
}
