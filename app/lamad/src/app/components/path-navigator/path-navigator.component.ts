import { DOCUMENT } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  OnInit,
  OnDestroy,
  ChangeDetectorRef,
  ElementRef,
  Injector,
  afterNextRender,
  inject,
  HostListener,
  Inject,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { ActivatedRoute, Router, RouterModule } from '@angular/router';

// @coverage: 82.9% (2026-03-03)

import { switchMap, takeUntil } from 'rxjs/operators';

import { Observable, Subject, of } from 'rxjs';

import { ObservationEmitterService, scrollDepthPct } from '@elohim/rea-runtime';
import { eprToUniversalHref } from '@elohim/service';

import { LAMAD_AGENT, type ILamadAgent } from '../../interfaces/agent.interface';
import {
  LAMAD_EPR_NAV,
  LAMAD_GOVERNANCE_SIGNAL,
  type ILamadEprNav,
  type ILamadGovernanceSignal,
} from '../../interfaces/cross-pillar.interface';
import { ContentNode } from '../../models/content-node.model';
import { PathContext } from '../../models/exploration-context.model';
import { LearningPath } from '../../models/learning-path.model';
import { RendererCompletionEvent } from '../../renderers/renderer-registry.service';
import { ContentMasteryService } from '../../services/content-mastery.service';
import { DataLoaderService } from '../../services/data-loader.service';
import { MasteryStatsService } from '../../services/mastery-stats.service';
import { PathContextService } from '../../services/path-context.service';
import { PathService } from '../../services/path.service';
import { SeoService } from '../../shared/services/seo.service';
import { getContentTypeIcon } from '../../utils/content-icons';
import { ExplorationSidebarComponent } from '../exploration-sidebar/exploration-sidebar.component';
import { FocusedViewToggleComponent } from '../focused-view-toggle/focused-view-toggle.component';
import { LessonViewComponent } from '../lesson-view/lesson-view.component';

import {
  OutlineChapter,
  OutlineLesson,
  OutlineStep,
  StepStanding,
  pathOutline,
  stepName,
} from './path-outline';
import { StepRecordsService } from './step-records.service';

/** Below this width the two rails are drawers over the lesson, and start closed. */
const DRAWER_WIDTH = 1024;

/** Long lessons are read over several sittings; short ones need no bookmark. */
const LONG_LESSON_SCREENS = 3;

/** A lesson draws itself in stages; measured too early, a long one looks like a short one. */
const DRAWN_AFTER_MS = 1000;

const PROSE_FORMATS = new Set<string>([
  'markdown',
  'html',
  'text',
  'plain',
  'plaintext',
  'gherkin',
]);

/** What the page as a whole can be: the lesson, or one of the shared panel's states. */
type PageState = 'ready' | 'loading' | 'could-not-load' | 'not-permitted' | 'no-such-step';

/** The quiz renderer names the mode only when nothing was graded; a graded quiz sends none. */
function hasRightAnswers(event: RendererCompletionEvent): boolean {
  const mode = event.details?.['assessmentMode'];
  return mode !== 'discovery' && mode !== 'reflection';
}

/**
 * The learning player: one step of a path, between the lesson's other steps and what the
 * step connects to.
 *
 * Opening a step is not finishing it. A step counts as read when the person says so, or
 * when they pass its quiz; a level of mastery rises only from a passed quiz.
 *
 * Route: /lamad/path/:pathId/step/:stepIndex
 */
@Component({
  selector: 'app-path-navigator',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [
    RouterModule,
    LessonViewComponent,
    FocusedViewToggleComponent,
    ExplorationSidebarComponent,
  ],
  templateUrl: './path-navigator.component.html',
  styleUrls: ['./path-navigator.component.css'],
  // OnPush-unsafe: ngOnInit subscribe mutation + setTimeout — see backlog-onpush-eager-debt-inventory
  changeDetection: ChangeDetectionStrategy.Eager,
})
export class PathNavigatorComponent implements OnInit, OnDestroy {
  pathId = '';
  /** The step's place in the whole path, as the address gives it. */
  stepIndex = 0;

  path: LearningPath | null = null;
  chapter: OutlineChapter | null = null;
  lesson: OutlineLesson | null = null;
  step: OutlineStep | null = null;

  /** The lesson itself. Null when it is held or did not arrive: `standing` says which. */
  content: ContentNode | null = null;
  standing: StepStanding = 'open';
  loadingStep = false;

  state: PageState = 'loading';

  /** Places in this path the person has marked as read. */
  private readSteps = new Set<number>();
  savingRead = false;
  readNotSaved = false;

  /** How far through a long lesson they were last time, 0 to 1, or null. */
  leftOffAt: number | null = null;

  sidebarOpen = !this.isNarrow();
  explorationOpen = !this.isNarrow();
  private wasNarrow = this.isNarrow();

  isFocusedView = false;
  /** Changing this makes the lesson measure itself again. */
  contentRefreshKey = 0;
  private readonly TRANSITION_DURATION = 300; // Match CSS transition duration

  private readonly FOCUSED_VIEW_MODE_CLASS = 'focused-view-mode';
  private readonly PATH_ROUTE = '/path';
  /** Kept per person; path-overview reads the same resume key. */
  private readonly RESUME_KEY_PREFIX = 'lamad-resume:';
  private readonly PLACE_KEY_PREFIX = 'lamad-place:';
  /** Earlier keys did not say whose place they held, so they are deleted, never read. */
  private readonly UNOWNED_KEY_PREFIXES = ['lamad-resume-', 'lamad-place-'];

  private readonly destroy$ = new Subject<void>();
  private readonly seoService = inject(SeoService);
  private readonly contentMasteryService = inject(ContentMasteryService);
  /** Injected here so that it is listening when a lesson raises a level. */
  private readonly masteryStats = inject(MasteryStatsService);
  private readonly dataLoader = inject(DataLoaderService);
  private readonly records = inject(StepRecordsService);
  private readonly cdr = inject(ChangeDetectorRef);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);
  private readonly eprNav: ILamadEprNav = inject(LAMAD_EPR_NAV);
  /** Tells the person's own node what they opened. It sends nothing for a visitor. */
  private readonly attention = inject(ObservationEmitterService);

  private contentViewStartTime: number | null = null;
  private arrivedByMoving = false;
  private depthTimer: ReturnType<typeof setTimeout> | null = null;
  private readonly keepPlace = (): void => this.savePlace();
  private readonly noteDepth = (): void => this.reportDepth();

  constructor(
    private readonly route: ActivatedRoute,
    private readonly router: Router,
    private readonly pathService: PathService,
    @Inject(LAMAD_AGENT) private readonly agentService: ILamadAgent,
    @Inject(LAMAD_GOVERNANCE_SIGNAL)
    private readonly governanceSignalService: ILamadGovernanceSignal,
    private readonly pathContextService: PathContextService,
    @Inject(DOCUMENT) private readonly document: Document
  ) {}

  ngOnInit(): void {
    this.dropUnownedPlaces();
    this.document.defaultView?.addEventListener('scrollend', this.keepPlace, { passive: true });
    this.document.defaultView?.addEventListener('scroll', this.noteDepth, { passive: true });

    this.route.params.pipe(takeUntil(this.destroy$)).subscribe(params => {
      this.leaveStep();
      this.arrivedByMoving = this.path !== null;
      if (this.isNarrow()) this.sidebarOpen = this.explorationOpen = false;
      this.pathId = params['pathId'] as string;
      const parsed = Number.parseInt(params['stepIndex'] as string, 10);
      this.stepIndex = Number.isNaN(parsed) ? 0 : parsed;
      this.loadContext();
    });
  }

  ngOnDestroy(): void {
    this.leaveStep();
    this.document.defaultView?.removeEventListener('scrollend', this.keepPlace);
    this.document.defaultView?.removeEventListener('scroll', this.noteDepth);

    this.destroy$.next();
    this.destroy$.complete();
    this.pathContextService.exitPath();
    this.document.body.classList.remove(this.FOCUSED_VIEW_MODE_CLASS);
  }

  // =========================================================================
  // Loading
  // =========================================================================

  private loadContext(): void {
    // Moving within a path keeps the page and changes only the lesson.
    if (this.path?.id !== this.pathId) this.state = 'loading';
    this.loadingStep = true;
    this.content = null;
    this.standing = 'open';
    this.readNotSaved = false;
    this.leftOffAt = null;

    this.pathService
      .getPath(this.pathId)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: path => {
          this.path = path;
          if (!this.findStep(path)) {
            this.state = 'no-such-step';
            this.setTitle('Step not found');
            this.settle();
            return;
          }
          this.state = 'ready';
          this.saveResumePosition();
          this.records.read(this.lesson!.steps.map(s => s.id).filter(id => id !== this.step!.id));
          this.loadProgress();
          this.loadStep(this.step!);
        },
        error: (err: unknown) => {
          // The loader reports a held path in the error's text; it has no other mark yet.
          const held = err instanceof Error && err.message.startsWith('Path held at');
          this.state = held ? 'not-permitted' : 'could-not-load';
          this.settle();
        },
      });
  }

  /** Find the step the address names. False when the path has no such step. */
  private findStep(path: LearningPath): boolean {
    this.chapter = null;
    this.lesson = null;
    this.step = null;
    for (const chapter of pathOutline(path)) {
      for (const lesson of chapter.lessons) {
        const step = lesson.steps.find(s => s.index === this.stepIndex);
        if (step) {
          this.chapter = chapter;
          this.lesson = lesson;
          this.step = step;
          return true;
        }
      }
    }
    return false;
  }

  private loadProgress(): void {
    this.readSteps = new Set();
    this.agentService
      .getProgressForPath(this.pathId)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: progress => {
          this.readSteps = new Set(progress?.completedStepIndices);
          this.cdr.markForCheck();
        },
        error: (err: unknown) => {
          console.error('Failed to read progress:', err);
        },
      });
  }

  private loadStep(step: OutlineStep): void {
    this.pathService
      .getContentById(step.id)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: node => this.showStep(step, node),
        error: () => this.showStep(step, null),
      });
  }

  private showStep(step: OutlineStep, node: ContentNode | null): void {
    if (step !== this.step) return; // moved on before it arrived
    this.standing = this.records.remember(step.id, node).standing;
    this.content = this.standing === 'open' ? node : null;
    this.loadingStep = false;
    this.setTitle(this.nameOf(step));

    // Nothing was seen when nothing opened.
    if (this.content) {
      this.recordOpened(this.content);
      this.leftOffAt = this.savedPlace();
    }
    this.pathContextService.enterPath(this.buildPathContext());
    this.settle();
  }

  /** Text is set to a reading measure; an embedded activity takes the room it is given. */
  isProse(): boolean {
    return PROSE_FORMATS.has(this.content?.contentFormat ?? '');
  }

  /** Draw what was just loaded, then start the reader at the top of it. */
  private settle(): void {
    this.cdr.detectChanges();
    if (this.arrivedByMoving) this.startAtTheTop();
  }

  /** A step moved to from the one before starts at its title, not part-way down. */
  private startAtTheTop(): void {
    this.arrivedByMoving = false;
    this.document.defaultView?.scrollTo?.({ top: 0, behavior: 'instant' });
    const title = this.host.nativeElement.querySelector<HTMLElement>('h1');
    title?.setAttribute('tabindex', '-1');
    title?.focus({ preventScroll: true });
  }

  private setTitle(name: string): void {
    this.seoService.updateSeo({
      title: this.path ? `${name} - ${this.path.title}` : name,
      description: this.content?.description ?? this.path?.description ?? '',
      openGraph: {
        ogType: 'article',
        ogImage: this.path?.thumbnailUrl,
        articleSection: 'Learning',
      },
    });
  }

  /** Opening a lesson records that it was seen, which is not that it was read. */
  private recordOpened(content: ContentNode): void {
    this.contentMasteryService.recordView(content.id);
    this.agentService
      .markContentSeen(content.id)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        error: (err: unknown) => {
          console.error('Failed to mark content as seen:', err);
        },
      });

    this.attention.begin(content.id);
    // A lesson shorter than the window is never scrolled, so it is measured once drawn.
    afterNextRender(
      () => {
        if (this.content !== content) return;
        this.depthTimer = setTimeout(this.noteDepth, DRAWN_AFTER_MS);
      },
      { injector: this.injector }
    );

    this.contentViewStartTime = Date.now();
    this.governanceSignalService
      .recordLearningSignal({
        contentId: content.id,
        signalType: 'content_viewed',
        payload: {
          pathId: this.pathId,
          stepIndex: this.stepIndex,
          contentType: content.contentType,
          chapter: this.chapter?.title,
          section: this.lesson?.title,
        },
      })
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        error: (err: unknown) => {
          console.error('Failed to record learning signal:', err);
        },
      });
  }

  // =========================================================================
  // What the page says about a step
  // =========================================================================

  nameOf(step: OutlineStep): string {
    return stepName(step, this.records.get(step.id), this.placeInLesson(step));
  }

  standingOf(step: OutlineStep): StepStanding | undefined {
    return this.records.get(step.id)?.standing;
  }

  /** The kind of thing it is, once its record says so. Never guessed from its id. */
  iconOf(step: OutlineStep): string {
    if (this.standingOf(step) === 'held') return 'lock';
    return getContentTypeIcon(this.records.get(step.id)?.contentType);
  }

  placeInLesson(step: OutlineStep): number {
    return (this.lesson?.steps.indexOf(step) ?? 0) + 1;
  }

  /** The lesson's title, unless it is the chapter's own. */
  lessonTitle(): string {
    return this.lesson && !this.lesson.isChapter ? this.lesson.title : (this.chapter?.title ?? '');
  }

  get isSignedIn(): boolean {
    return this.records.isSignedIn();
  }

  /** The sign-in page belongs to the shell, so this is a plain address with the way back. */
  get signInHref(): string {
    const here = this.document.defaultView?.location;
    return `/identity/login?returnUrl=${encodeURIComponent(here ? here.pathname : '/lamad')}`; // route-literal-ok: the shell's sign-in page, outside this bundle's router
  }

  /** Mint the universal EPR address for a content id (never a literal). */
  eprHref(id: string): string {
    return eprToUniversalHref({ id, tier: 'head' });
  }

  getTotalSteps(): number {
    return this.path?.steps.length ?? 0;
  }

  /** Asking again is a reload, so the path, its records and what was read all start afresh. */
  tryAgain(): void {
    this.document.defaultView?.location.reload();
  }

  // =========================================================================
  // Read and unread
  // =========================================================================

  isRead(step: OutlineStep | null = this.step): boolean {
    return !!step && this.readSteps.has(step.index);
  }

  readInLesson(): number {
    return this.lesson?.steps.filter(s => this.isRead(s)).length ?? 0;
  }

  /** A held step cannot be read, so it is not counted against the reader. */
  openInLesson(): number {
    return this.lesson?.steps.filter(s => this.standingOf(s) !== 'held').length ?? 0;
  }

  toggleRead(): void {
    this.setRead(!this.isRead());
  }

  private setRead(read: boolean): void {
    if (this.savingRead || !this.content) return;
    const index = this.stepIndex;
    this.savingRead = true;
    this.readNotSaved = false;

    const saved$ = read
      ? this.agentService.completeStep(this.pathId, index)
      : this.withdrawStep(this.pathId, index);
    saved$.pipe(takeUntil(this.destroy$)).subscribe({
      next: () => {
        this.savingRead = false;
        if (read) {
          this.readSteps.add(index);
          this.masteryStats.recordDailyEngagement('step_read');
        } else {
          this.readSteps.delete(index);
        }
        this.cdr.markForCheck();
      },
      error: (err: unknown) => {
        console.error('Failed to save progress:', err);
        this.savingRead = false;
        this.readNotSaved = true;
        this.cdr.markForCheck();
      },
    });
  }

  private withdrawStep(pathId: string, index: number): Observable<void> {
    return this.agentService.getProgressForPath(pathId).pipe(
      switchMap(progress => {
        if (!progress) return of(undefined);
        progress.completedStepIndices = progress.completedStepIndices.filter(i => i !== index);
        delete progress.completedAt;
        return this.dataLoader.saveAgentProgress(progress);
      })
    );
  }

  /**
   * A quiz or an exercise finished. Passing one that has right answers is what raises a
   * level of mastery. A discovery or reflection quiz always arrives as passed, because
   * nothing in it can be wrong; finishing it only makes the step read.
   */
  onLessonComplete(event: RendererCompletionEvent): void {
    const contentId = this.content?.id;
    if (!contentId) return;

    this.governanceSignalService
      .recordInteractiveCompletion({
        contentId,
        interactionType: event.type ?? 'interactive',
        passed: event.passed,
        score: event.score,
        details: {
          ...event.details,
          pathId: this.pathId,
          stepIndex: this.stepIndex,
          timeSpentSeconds: this.secondsHere(),
          chapter: this.chapter?.title,
        },
      })
      .pipe(takeUntil(this.destroy$))
      .subscribe();

    if (!event.passed) return;

    if (hasRightAnswers(event)) this.raiseMastery(contentId);
    if (!this.isRead()) this.setRead(true);
  }

  private raiseMastery(contentId: string): void {
    // The quiz has already judged the score, so a pass is recorded as a full one.
    const level = this.contentMasteryService.recordAssessment(contentId, 'recall', 1);
    this.agentService
      .updateContentMastery(contentId, level)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        error: (err: unknown) => {
          console.error('Failed to update content mastery:', err);
        },
      });
  }

  // =========================================================================
  // Moving about
  // =========================================================================

  get hasPrevious(): boolean {
    return this.stepIndex > 0;
  }

  get hasNext(): boolean {
    return this.stepIndex < this.getTotalSteps() - 1;
  }

  goToStep(index: number): void {
    this.router.navigate([this.PATH_ROUTE, this.pathId, 'step', index]).catch((err: unknown) => {
      console.error('Navigation failed:', err);
    });
  }

  goToPrevious(): void {
    if (this.hasPrevious) this.goToStep(this.stepIndex - 1);
  }

  goToNext(): void {
    if (this.hasNext) this.goToStep(this.stepIndex + 1);
  }

  buildPathContext(): PathContext {
    return {
      pathId: this.pathId,
      pathTitle: this.path?.title ?? '',
      stepIndex: this.stepIndex,
      totalSteps: this.getTotalSteps(),
      chapterTitle: this.chapter?.title,
      returnRoute: [this.PATH_ROUTE, this.pathId, 'step', String(this.stepIndex)],
    };
  }

  onExploreContent(contentId: string): void {
    // This in-memory detour does not survive the full load below; the way back is the
    // handoff EprNavService records.
    this.pathContextService.startDetour({
      fromContentId: this.content?.id ?? '',
      toContentId: contentId,
      detourType: 'related',
      timestamp: new Date().toISOString(),
    });
    this.eprNav.navigate(`/epr/${encodeURIComponent(contentId)}`); // route-literal-ok: sanctioned EprNavService universal /epr/{id} nav (cross-bundle resource viewer), not a raw literal mint
  }

  onExploreInGraph(): void {
    const contentId = this.content?.id;
    if (!contentId) return;

    this.pathContextService.startDetour({
      fromContentId: contentId,
      toContentId: contentId,
      detourType: 'graph-explore',
      timestamp: new Date().toISOString(),
    });
    this.router
      .navigate(['/explore'], {
        queryParams: { focus: contentId, fromPath: this.pathId, returnStep: this.stepIndex },
      })
      .catch((err: unknown) => {
        console.error('Navigation failed:', err);
      });
  }

  // =========================================================================
  // Rails and focused view
  // =========================================================================

  private isNarrow(): boolean {
    return typeof window !== 'undefined' && window.innerWidth < DRAWER_WIDTH;
  }

  toggleSidebar(): void {
    this.sidebarOpen = !this.sidebarOpen;
    if (this.sidebarOpen && this.isNarrow()) this.explorationOpen = false;
    this.moveFocus(this.sidebarOpen ? 'path-nav-sidebar-collapse' : 'path-nav-sidebar-toggle');
  }

  toggleExploration(): void {
    this.setExploration(!this.explorationOpen);
  }

  setExploration(open: boolean): void {
    this.explorationOpen = open;
    if (open && this.isNarrow()) this.sidebarOpen = false;
    this.moveFocus(open ? 'exploration-panel-close' : 'path-nav-explore-reopen');
  }

  /** The control that was used is about to go away, so focus follows to its counterpart. */
  private moveFocus(testId: string): void {
    this.cdr.detectChanges();
    this.host.nativeElement.querySelector<HTMLElement>(`[data-testid="${testId}"]`)?.focus();
  }

  /** The rails turn into drawers as the window narrows; left open, both would cover the lesson. */
  @HostListener('window:resize')
  onResize(): void {
    const narrow = this.isNarrow();
    if (narrow && !this.wasNarrow) this.sidebarOpen = this.explorationOpen = false;
    this.wasNarrow = narrow;
  }

  @HostListener('document:keydown.escape')
  onEscapeKey(): void {
    if (this.isNarrow() && this.sidebarOpen) this.toggleSidebar();
    else if (this.isNarrow() && this.explorationOpen) this.setExploration(false);
    else if (this.isFocusedView) this.onFocusedViewToggle(false);
  }

  /** Waits for the CSS transition, so an embedded frame measures the size it ends up at. */
  onFocusedViewToggle(active: boolean): void {
    this.isFocusedView = active;
    this.document.body.classList.toggle(this.FOCUSED_VIEW_MODE_CLASS, active);

    setTimeout(() => {
      this.contentRefreshKey = Date.now();
      this.cdr.detectChanges();
    }, this.TRANSITION_DURATION);
  }

  // =========================================================================
  // Keeping the reader's place
  // =========================================================================

  /** Where this person's place in this step is kept in this browser. */
  private get placeKey(): string {
    return `${this.PLACE_KEY_PREFIX}${this.agentService.getCurrentAgentId()}:${this.pathId}:${this.stepIndex}`;
  }

  private dropUnownedPlaces(): void {
    try {
      Object.keys(localStorage)
        .filter(key => this.UNOWNED_KEY_PREFIXES.some(prefix => key.startsWith(prefix)))
        .forEach(key => localStorage.removeItem(key));
    } catch {
      // Without storage there is nothing to delete.
    }
  }

  goToWhereILeftOff(): void {
    const view = this.document.defaultView;
    if (!view || this.leftOffAt === null) return;
    const distance = this.document.documentElement.scrollHeight - view.innerHeight;
    view.scrollTo({ top: distance * this.leftOffAt, behavior: 'instant' });
    this.leftOffAt = null;
  }

  private savePlace(): void {
    const view = this.document.defaultView;
    if (!view || !this.content || this.isFocusedView) return;
    const distance = this.document.documentElement.scrollHeight - view.innerHeight;
    if (distance < view.innerHeight * LONG_LESSON_SCREENS || view.scrollY === 0) return;
    try {
      localStorage.setItem(this.placeKey, (view.scrollY / distance).toFixed(4));
    } catch {
      // Without storage there is only no bookmark.
    }
  }

  /** The start and the end are not places worth going back to. */
  private savedPlace(): number | null {
    try {
      const place = Number.parseFloat(localStorage.getItem(this.placeKey) ?? '');
      return place > 0.02 && place < 0.97 ? place : null;
    } catch {
      return null;
    }
  }

  private saveResumePosition(): void {
    try {
      const key = `${this.RESUME_KEY_PREFIX}${this.agentService.getCurrentAgentId()}:${this.pathId}`;
      localStorage.setItem(key, String(this.stepIndex));
    } catch {
      // Without storage the path starts from its first unread step.
    }
  }

  private secondsHere(): number {
    return this.contentViewStartTime
      ? Math.round((Date.now() - this.contentViewStartTime) / 1000)
      : 0;
  }

  /** The person has moved to another step, or off the page. */
  private leaveStep(): void {
    if (this.depthTimer) clearTimeout(this.depthTimer);
    this.depthTimer = null;
    if (this.content) this.attention.end(this.content.id);
    this.emitProgressSignal();
  }

  /** How far down the page they have got. An activity pinned to the window has no depth. */
  private reportDepth(): void {
    const view = this.document.defaultView;
    if (!view || !this.content || (this.isFocusedView && !this.isProse())) return;
    this.attention.noteScroll(
      scrollDepthPct(view.scrollY, view.innerHeight, this.document.documentElement.scrollHeight)
    );
  }

  /** Report time spent when leaving a step, if it was long enough to mean anything. */
  private emitProgressSignal(): void {
    const contentId = this.content?.id;
    const timeSpentSeconds = this.secondsHere();
    this.contentViewStartTime = null;
    if (!contentId || timeSpentSeconds <= 5) return;

    // Not tied to destroy$: this is sent as the page goes away.
    this.governanceSignalService
      .recordLearningSignal({
        contentId,
        signalType: 'progress_update',
        payload: {
          pathId: this.pathId,
          stepIndex: this.stepIndex,
          timeSpentSeconds,
          masteryLevel: this.contentMasteryService.getMasteryLevelSync(contentId),
        },
      })
      .subscribe();
  }
}
