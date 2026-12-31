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
import { ActivatedRoute, RouterModule } from '@angular/router';

// @coverage: 45.1% (2026-03-03)

import { catchError, takeUntil } from 'rxjs/operators';

import { Subject, forkJoin, of } from 'rxjs';

import { eprToUniversalHref } from '@elohim/service';
import { AgentProgress } from '@elohim/service/angular/models/agent.model';
import { LAMAD_AGENT, type ILamadAgent } from '../../interfaces/agent.interface';

import { SeoService } from '../../shared/services/seo.service';
import { LearningPath } from '../../models';
import { RecommendationListComponent } from '../../quiz-engine/components/recommendation-list/recommendation-list.component';
import {
  PathAdaptationService,
  type ContentRecommendation,
} from '../../quiz-engine/services/path-adaptation.service';
import { PathService } from '../../services/path.service';
import { getContentTypeIcon } from '../../utils/content-icons';
import { PathCoverComponent } from '../path-cover/path-cover.component';
import {
  OutlineChapter,
  OutlineLesson,
  OutlineStep,
  StepStanding,
  pathOutline,
  stepName,
} from '../path-navigator/path-outline';
import { StepRecordsService } from '../path-navigator/step-records.service';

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
 * The small kicker above a chapter title: "Chapter N" for an untitled division,
 * nothing when the title already says which movement or unit it is.
 */
export function chapterKicker(title: string, index: number): string {
  return NAMED_UNIT.test(title) ? '' : `Chapter ${index + 1}`;
}

/** One column of a lesson's step list. */
export interface LessonColumn {
  /** "Learn" / "Practice", or empty for a single undivided list */
  label: string;
  steps: OutlineStep[];
}

/** Steps the author asks to be passed or done, not only read. */
function isPractice(step: OutlineStep): boolean {
  return step.criteria === 'score' || step.criteria === 'interaction';
}

/**
 * A lesson's steps in two columns — what is read and gathered around on the left,
 * its practice (checks, reflections, labs) on the right — when the lesson has
 * both; one undivided list otherwise. A chapter that lists its steps directly is
 * never split, so generic lists keep their order.
 */
export function lessonColumns(lesson: OutlineLesson): LessonColumn[] {
  const practice = lesson.steps.filter(isPractice);
  if (lesson.isChapter || practice.length === 0 || practice.length === lesson.steps.length) {
    return [{ label: '', steps: lesson.steps }];
  }
  return [
    { label: 'Learn', steps: lesson.steps.filter(step => !isPractice(step)) },
    { label: 'Practice', steps: practice },
  ];
}

/**
 * A path's front page: what it is about, where to begin or carry on, and its outline.
 *
 * A chapter's steps are named and marked open or held from their own records, which are read
 * when the chapter is opened. Only steps the person marked as read count as read.
 *
 * Route: /lamad/path/:pathId
 */
@Component({
  selector: 'app-path-overview',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterModule, PathCoverComponent, RecommendationListComponent],
  templateUrl: './path-overview.component.html',
  styleUrls: ['./path-overview.component.css'],
  // OnPush-unsafe: ngOnInit subscribe mutation — see backlog-onpush-eager-debt-inventory
  changeDetection: ChangeDetectionStrategy.Eager,
})
export class PathOverviewComponent implements OnInit, OnDestroy {
  pathId = '';
  path: LearningPath | null = null;
  progress: AgentProgress | null = null;
  chapters: OutlineChapter[] = [];

  state: 'ready' | 'loading' | 'not-permitted' | 'could-not-load' = 'loading';

  /** Active recommendations from PathAdaptationService. */
  recommendations = signal<ContentRecommendation[]>([]);

  private readonly opened = new Set<string>();

  private readonly destroy$ = new Subject<void>();

  private readonly route = inject(ActivatedRoute);
  private readonly pathService = inject(PathService);
  private readonly seoService = inject(SeoService);
  private readonly changeDetector = inject(ChangeDetectorRef);
  private readonly adaptationService = inject(PathAdaptationService);
  private readonly agentService: ILamadAgent = inject(LAMAD_AGENT);
  private readonly records = inject(StepRecordsService);

  /** Where path-navigator keeps the step this person was last on. */
  private readonly RESUME_KEY_PREFIX = 'lamad-resume:';

  readonly chapterKicker = chapterKicker;
  readonly moduleHeading = moduleHeading;
  readonly lessonColumns = lessonColumns;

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
    this.state = 'loading';

    forkJoin({
      path: this.pathService.getPath(this.pathId),
      progress: this.agentService.getProgressForPath(this.pathId).pipe(catchError(() => of(null))),
    })
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: ({ path, progress }) => {
          this.path = path;
          this.progress = progress;
          this.chapters = pathOutline(path);
          this.state = 'ready';

          this.seoService.updateForPath({
            id: path.id,
            title: path.title,
            description: path.description,
            thumbnailUrl: path.thumbnailUrl,
            difficulty: path.difficulty,
            estimatedDuration: path.estimatedDuration,
          });

          this.opened.clear();
          const current = this.getCurrentStepIndex();
          const here = this.chapters.find(c => stepsOf(c).some(s => s.index === current));
          if (here) this.toggleChapter(here);

          this.loadRecommendations();
          this.changeDetector.markForCheck();
        },
        error: (err: unknown) => {
          // The loader reports a held path in the error's text; it has no other mark yet.
          const held = err instanceof Error && err.message.startsWith('Path held at');
          this.state = held ? 'not-permitted' : 'could-not-load';
          this.changeDetector.markForCheck();
        },
      });
  }

  private loadRecommendations(): void {
    this.adaptationService
      .getRecommendations$(this.pathId, this.agentService.getCurrentAgentId())
      .pipe(takeUntil(this.destroy$))
      .subscribe(recs => this.recommendations.set(recs));
  }

  onDismissRecommendation(contentId: string): void {
    const humanId = this.agentService.getCurrentAgentId();
    this.adaptationService.dismissRecommendation(this.pathId, humanId, contentId);
  }

  /** Asking again is a reload, so the path, its records and what was read all start afresh. */
  tryAgain(): void {
    globalThis.location.reload();
  }

  get isSignedIn(): boolean {
    return this.records.isSignedIn();
  }

  /** The sign-in page belongs to the shell, so this is a plain address with the way back. */
  get signInHref(): string {
    return `/identity/login?returnUrl=${encodeURIComponent('/lamad/path/' + this.pathId)}`; // route-literal-ok: the shell's sign-in page, outside this bundle's router
  }

  // =========================================================================
  // Chapters
  // =========================================================================

  isOpen(chapter: OutlineChapter): boolean {
    return this.opened.has(chapter.id);
  }

  toggleChapter(chapter: OutlineChapter): void {
    if (this.opened.delete(chapter.id)) return;
    this.opened.add(chapter.id);
    this.records.read(stepsOf(chapter).map(step => step.id));
  }

  get allOpen(): boolean {
    return this.chapters.every(chapter => this.isOpen(chapter));
  }

  toggleAll(): void {
    const open = !this.allOpen;
    for (const chapter of this.chapters) {
      if (this.isOpen(chapter) !== open) this.toggleChapter(chapter);
    }
  }

  /** "12 steps · 4 read", with "3 open to you" once the chapter's records have been read. */
  chapterFacts(chapter: OutlineChapter): string {
    const steps = stepsOf(chapter);
    const standings = steps.map(step => this.standingOf(step));
    const facts = [countOf(steps.length)];
    if (standings.includes('held') && !standings.includes(undefined)) {
      facts.push(`${standings.filter(s => s === 'open').length} open to you`);
    }
    const read = steps.filter(step => this.isRead(step)).length;
    if (read > 0) facts.push(`${read} read`);
    if (chapter.optional) facts.push('optional');
    if (chapter.estimatedDuration) facts.push(chapter.estimatedDuration);
    return facts.join(' · ');
  }

  // =========================================================================
  // Steps
  // =========================================================================

  nameOf(step: OutlineStep, lesson: OutlineLesson): string {
    return stepName(step, this.records.get(step.id), lesson.steps.indexOf(step) + 1);
  }

  standingOf(step: OutlineStep): StepStanding | undefined {
    return this.records.get(step.id)?.standing;
  }

  /** The kind of thing it is, once its record says so. Never guessed from its id. */
  iconOf(step: OutlineStep): string {
    if (this.standingOf(step) === 'held') return 'lock';
    return getContentTypeIcon(this.records.get(step.id)?.contentType);
  }

  isRead(step: OutlineStep): boolean {
    return this.progress?.completedStepIndices.includes(step.index) ?? false;
  }

  // =========================================================================
  // Beginning and carrying on
  // =========================================================================

  /** "57 steps · 8 hours · Beginner": only what the path's record says. */
  pathFacts(): string {
    const difficulty = this.path?.difficulty ?? '';
    return [
      countOf(this.path?.steps.length ?? 0),
      this.path?.estimatedDuration,
      difficulty.charAt(0).toUpperCase() + difficulty.slice(1),
    ]
      .filter(Boolean)
      .join(' · ');
  }

  readCount(): number {
    return this.progress?.completedStepIndices.length ?? 0;
  }

  /** Every step that must be read has been. Steps known to be held are not asked of anyone. */
  isCompleted(): boolean {
    const asked = (this.path?.steps ?? []).filter(
      step => !step.optional && this.records.get(step.resourceId)?.standing !== 'held'
    );
    return (
      asked.length > 0 &&
      asked.every(step => this.progress?.completedStepIndices.includes(step.order))
    );
  }

  hasStarted(): boolean {
    return this.readCount() > 0 || this.getResumePosition() !== null;
  }

  /** Where they last were, else the step after the furthest one they have read. */
  getCurrentStepIndex(): number {
    const last = Math.max(0, (this.path?.steps.length ?? 0) - 1);
    const resume = this.getResumePosition();
    if (resume !== null) return Math.min(resume, last);
    if (this.readCount() === 0) return 0;
    return Math.min(Math.max(...this.progress!.completedStepIndices) + 1, last);
  }

  private getResumePosition(): number | null {
    try {
      const key = `${this.RESUME_KEY_PREFIX}${this.agentService.getCurrentAgentId()}:${this.pathId}`;
      const stored = Number.parseInt(localStorage.getItem(key) ?? '', 10);
      return stored >= 0 ? stored : null;
    } catch {
      return null;
    }
  }

  /** The path's own record, as the resource viewer shows it. */
  eprHref(id: string): string {
    return eprToUniversalHref({ id, tier: 'head', subview: 'raw' });
  }
}

function stepsOf(chapter: OutlineChapter): OutlineStep[] {
  return chapter.lessons.flatMap(lesson => lesson.steps);
}

function countOf(steps: number): string {
  return steps === 1 ? '1 step' : `${steps} steps`;
}
