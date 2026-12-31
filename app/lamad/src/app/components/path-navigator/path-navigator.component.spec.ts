import { Component, EventEmitter, Input, Output } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router, provideRouter } from '@angular/router';
import { ObservationEmitterService } from '@elohim/rea-runtime';
import { AgentProgress } from '@elohim/service/angular/models/agent.model';
import { BehaviorSubject, Subject, of, throwError } from 'rxjs';
import { vi } from 'vitest';
import { LAMAD_AGENT } from '../../interfaces/agent.interface';
import { LAMAD_EPR_NAV, LAMAD_GOVERNANCE_SIGNAL } from '../../interfaces/cross-pillar.interface';
import { ContentNode } from '../../models/content-node.model';
import { parsePathView } from '../../models/learning-path.model';
import { RendererCompletionEvent } from '../../renderers/renderer-registry.service';
import { ContentMasteryService } from '../../services/content-mastery.service';
import { DataLoaderService } from '../../services/data-loader.service';
import { MasteryStatsService } from '../../services/mastery-stats.service';
import { PathContextService } from '../../services/path-context.service';
import { PathService } from '../../services/path.service';
import { SeoService } from '../../shared/services/seo.service';
import { ExplorationSidebarComponent } from '../exploration-sidebar/exploration-sidebar.component';
import { LessonViewComponent } from '../lesson-view/lesson-view.component';
import { PathNavigatorComponent } from './path-navigator.component';

@Component({
  selector: 'app-lesson-view',
  template: '<h1>{{ content.title }}</h1>',
})
class LessonStub {
  @Input() content!: ContentNode;
  @Input() pathContext: unknown;
  @Input() refreshKey: unknown;
  @Input() tocGutter: unknown;
  @Input() layout: unknown;
  @Input() explorationMode: unknown;
  @Output() complete = new EventEmitter<RendererCompletionEvent>();
}

@Component({ selector: 'app-exploration-sidebar', template: '' })
class ExploreStub {
  @Input() contentId!: string;
  @Input() collapsible: unknown;
  @Input() sticky: unknown;
  @Input() open: unknown;
  @Input() compact: unknown;
  @Input() relatedLimit: unknown;
  @Input() graphDepth: unknown;
  @Input() graphHeight: unknown;
  @Output() openChange = new EventEmitter<boolean>();
  @Output() exploreContent = new EventEmitter<string>();
  @Output() exploreInGraph = new EventEmitter<void>();
}

const node = (fields: Partial<ContentNode>): ContentNode =>
  ({
    title: '',
    description: '',
    contentType: 'epic',
    contentFormat: 'markdown',
    content: '',
    tags: [],
    relatedNodeIds: [],
    metadata: {},
    ...fields,
  }) as ContentNode;

const path = parsePathView(
  node({
    id: 'test-path',
    title: 'Test Path',
    contentType: 'path',
    content: {
      sections: [
        {
          id: 'unit',
          title: 'Unit One',
          sections: [
            {
              id: 'lesson',
              title: 'First Lesson',
              items: [
                { ref: 'manifesto', role: 'step', title: 'Manifesto' },
                { ref: 'quiz-who', role: 'step', title: 'Who are you?' },
              ],
            },
            {
              id: 'lesson-2',
              title: 'Second Lesson',
              items: [{ ref: 'dust', role: 'step', title: 'Dust' }],
            },
          ],
        },
        {
          id: 'unit-2',
          title: 'Unit Two',
          items: [{ ref: 'last', role: 'step', title: 'The last word' }],
        },
      ],
    },
  } as unknown as Partial<ContentNode>)
);

const held = (id: string): ContentNode =>
  node({
    id,
    title: `Held at private reach: ${id}`,
    contentType: 'placeholder' as ContentNode['contentType'],
    tags: ['held', 'placeholder'],
  });

describe('PathNavigatorComponent', () => {
  let fixture: ComponentFixture<PathNavigatorComponent>;
  let params: BehaviorSubject<Record<string, string>>;
  let progress: AgentProgress;

  const paths = { getPath: vi.fn(), getContentById: vi.fn() };
  const agent = {
    getProgressForPath: vi.fn(),
    completeStep: vi.fn(),
    markContentSeen: vi.fn(),
    updateContentMastery: vi.fn(),
    getCurrentAgentId: vi.fn(),
  };
  const stats = { recordDailyEngagement: vi.fn() };
  const mastery = { recordView: vi.fn(), recordAssessment: vi.fn(), getMasteryLevelSync: vi.fn() };
  const loader = { saveAgentProgress: vi.fn() };
  const context = { enterPath: vi.fn(), exitPath: vi.fn(), startDetour: vi.fn() };
  const signals = { recordLearningSignal: vi.fn(), recordInteractiveCompletion: vi.fn() };
  const eprNav = { navigate: vi.fn() };
  const seo = { updateSeo: vi.fn() };
  const attention = { begin: vi.fn(), end: vi.fn(), noteScroll: vi.fn() };

  const page = (): HTMLElement => fixture.nativeElement;
  const control = (testId: string): HTMLButtonElement | null =>
    page().querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`);
  const click = (testId: string): void => {
    control(testId)!.click();
    fixture.detectChanges();
  };
  const open = (stepIndex: string): void => {
    params.next({ pathId: 'test-path', stepIndex });
    fixture.detectChanges();
  };
  const finishQuiz = (passed: boolean, details?: Record<string, unknown>): void => {
    fixture.debugElement
      .query(el => el.name === 'app-lesson-view')
      .componentInstance.complete.emit({ type: 'quiz', passed, score: 80, details });
    fixture.detectChanges();
  };

  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    params = new BehaviorSubject<Record<string, string>>({ pathId: 'test-path', stepIndex: '0' });
    progress = {
      agentId: 'a',
      pathId: 'test-path',
      currentStepIndex: 0,
      completedStepIndices: [],
      startedAt: '',
      lastActivityAt: '',
      stepAffinity: {},
      stepNotes: {},
      reflectionResponses: {},
      attestationsEarned: [],
    };
    paths.getPath.mockReturnValue(of(path));
    paths.getContentById.mockImplementation((id: string) =>
      of(node({ id, title: `Record of ${id}` }))
    );
    agent.getProgressForPath.mockImplementation(() => of(progress));
    agent.completeStep.mockReturnValue(of(undefined));
    agent.getCurrentAgentId.mockReturnValue('ana');
    agent.markContentSeen.mockReturnValue(of(undefined));
    agent.updateContentMastery.mockReturnValue(of(undefined));
    mastery.recordAssessment.mockReturnValue('remember');
    loader.saveAgentProgress.mockReturnValue(of(undefined));
    signals.recordLearningSignal.mockReturnValue(of(undefined));
    signals.recordInteractiveCompletion.mockReturnValue(of(undefined));

    TestBed.configureTestingModule({
      imports: [PathNavigatorComponent],
      providers: [
        provideRouter([]),
        { provide: PathService, useValue: paths },
        { provide: LAMAD_AGENT, useValue: agent },
        { provide: ContentMasteryService, useValue: mastery },
        { provide: DataLoaderService, useValue: loader },
        { provide: MasteryStatsService, useValue: stats },
        { provide: PathContextService, useValue: context },
        { provide: SeoService, useValue: seo },
        { provide: ObservationEmitterService, useValue: attention },
        { provide: LAMAD_GOVERNANCE_SIGNAL, useValue: signals },
        { provide: LAMAD_EPR_NAV, useValue: eprNav },
        { provide: ActivatedRoute, useValue: { params } },
      ],
    }).overrideComponent(PathNavigatorComponent, {
      remove: { imports: [LessonViewComponent, ExplorationSidebarComponent] },
      add: { imports: [LessonStub, ExploreStub] },
    });
    vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    fixture = TestBed.createComponent(PathNavigatorComponent);
  });

  describe('where the step sits', () => {
    it("lists the lesson's steps and says which one is open", () => {
      open('1');
      const steps = Array.from(page().querySelectorAll('.step-link'));
      expect(steps.map(s => s.getAttribute('href'))).toEqual([
        '/path/test-path/step/0',
        '/path/test-path/step/1',
      ]);
      expect(steps.map(s => s.getAttribute('aria-current'))).toEqual([null, 'step']);
      expect(page().textContent).toContain('Step 2 of 2 in First Lesson');
    });

    it('finds the lesson of a step deep in the path, and of a chapter without lessons', () => {
      open('2');
      expect(page().textContent).toContain('Step 1 of 1 in Second Lesson');
      open('3');
      expect(page().textContent).toContain('Step 1 of 1 in Unit Two');
    });

    it("titles the page with the step and its path, using the record's name for a file name", () => {
      fixture.detectChanges();
      expect(seo.updateSeo).toHaveBeenCalledWith(
        expect.objectContaining({ title: 'Record of manifesto - Test Path' })
      );
    });

    it('moves to the steps on either side, and stops at the ends', () => {
      const navigate = TestBed.inject(Router).navigate;
      fixture.detectChanges();
      expect(control('path-nav-prev')!.disabled).toBe(true);
      click('path-nav-next');
      expect(navigate).toHaveBeenLastCalledWith(['/path', 'test-path', 'step', 1]);

      open('3');
      expect(control('path-nav-next')!.disabled).toBe(true);
      click('path-nav-prev');
      expect(navigate).toHaveBeenLastCalledWith(['/path', 'test-path', 'step', 2]);
    });

    it('opens the first step for an address whose step is not a number', () => {
      open('first');
      expect(page().textContent).toContain('Step 1 of 2 in First Lesson');
    });

    it('never shows a lesson that arrives after the reader has moved on', () => {
      const slow = new Subject<ContentNode>();
      paths.getContentById.mockImplementation((id: string) =>
        id === 'manifesto' ? slow : of(node({ id, title: `Record of ${id}` }))
      );
      fixture.detectChanges();
      open('1');
      slow.next(node({ id: 'manifesto', title: 'Too late' }));
      fixture.detectChanges();
      expect(page().querySelector('h1')?.textContent).toBe('Record of quiz-who');
    });

    it('tells the pages it leads to which step to come back to', () => {
      open('2');
      expect(context.enterPath).toHaveBeenLastCalledWith({
        pathId: 'test-path',
        pathTitle: 'Test Path',
        stepIndex: 2,
        totalSteps: 4,
        chapterTitle: 'Unit One',
        returnRoute: ['/path', 'test-path', 'step', '2'],
      });
    });

    it('starts the next step at its title', () => {
      document.body.append(page());
      const scrollTo = vi.spyOn(window, 'scrollTo').mockImplementation(() => undefined);
      fixture.detectChanges();
      expect(scrollTo).not.toHaveBeenCalled();
      open('1');
      expect(scrollTo).toHaveBeenCalledWith(expect.objectContaining({ top: 0 }));
      expect(document.activeElement?.tagName).toBe('H1');
    });
  });

  describe('reading', () => {
    it('does not count opening a step as reading it', () => {
      fixture.detectChanges();
      expect(control('path-nav-mark-complete')!.textContent).toContain('Mark as read');
      expect(page().textContent).toContain('0 of 2 read');
      expect(agent.completeStep).not.toHaveBeenCalled();
      expect(agent.updateContentMastery).not.toHaveBeenCalled();
    });

    it('marks a step as read, and takes it back', () => {
      fixture.detectChanges();
      click('path-nav-mark-complete');
      expect(agent.completeStep).toHaveBeenCalledWith('test-path', 0);
      expect(page().textContent).toContain('1 of 2 read');

      progress.completedStepIndices = [0];
      click('path-nav-mark-complete');
      expect(loader.saveAgentProgress).toHaveBeenCalledWith(
        expect.objectContaining({ completedStepIndices: [] })
      );
      expect(page().textContent).toContain('0 of 2 read');
    });

    it('says so when the mark was not saved', () => {
      vi.spyOn(console, 'error').mockImplementation(() => undefined);
      agent.completeStep.mockReturnValue(throwError(() => new Error('offline')));
      fixture.detectChanges();
      click('path-nav-mark-complete');
      expect(page().textContent).toContain('That was not saved.');
      expect(page().textContent).toContain('0 of 2 read');
    });

    it('opens the lesson even when what was read could not be loaded', () => {
      vi.spyOn(console, 'error').mockImplementation(() => undefined);
      agent.getProgressForPath.mockReturnValue(throwError(() => new Error('offline')));
      fixture.detectChanges();
      expect(page().querySelector('h1')?.textContent).toBe('Record of manifesto');
      expect(page().textContent).toContain('0 of 2 read');
    });

    it('keeps the step someone is on, so that the path can carry on from it', () => {
      open('2');
      expect(localStorage.getItem('lamad-resume:ana:test-path')).toBe('2');
    });

    it('counts a day of learning when a step is marked as read, not when it is unmarked', () => {
      fixture.detectChanges();
      expect(stats.recordDailyEngagement).not.toHaveBeenCalled();
      click('path-nav-mark-complete');
      expect(stats.recordDailyEngagement).toHaveBeenCalledTimes(1);
      click('path-nav-mark-complete');
      expect(stats.recordDailyEngagement).toHaveBeenCalledTimes(1);
    });

    it("offers nobody else's place, and deletes places kept without saying whose they were", () => {
      localStorage.setItem('lamad-place:ben:test-path:0', '0.5');
      localStorage.setItem('lamad-place-test-path-0', '0.5');
      localStorage.setItem('lamad-resume-test-path', '3');
      fixture.detectChanges();
      expect(page().querySelector('.step-strip .link-button')).toBeNull();
      expect(localStorage.getItem('lamad-place-test-path-0')).toBeNull();
      expect(localStorage.getItem('lamad-resume-test-path')).toBeNull();
      expect(localStorage.getItem('lamad-place:ben:test-path:0')).toBe('0.5');
    });

    it('offers the place someone had reached in a long lesson, but not its very end', () => {
      const scrollTo = vi.spyOn(window, 'scrollTo').mockImplementation(() => undefined);
      localStorage.setItem('lamad-place:ana:test-path:0', '0.5');
      localStorage.setItem('lamad-place:ana:test-path:1', '0.99');
      const offer = (): HTMLElement | null => page().querySelector('.step-strip .link-button');
      fixture.detectChanges();
      offer()!.click();
      fixture.detectChanges();
      expect(scrollTo).toHaveBeenCalled();
      expect(offer()).toBeNull();
      open('1');
      expect(offer()).toBeNull();
    });

    it('raises mastery only from a passed quiz', () => {
      open('1');
      finishQuiz(false);
      expect(mastery.recordAssessment).not.toHaveBeenCalled();
      finishQuiz(true);
      expect(mastery.recordAssessment).toHaveBeenCalledWith('quiz-who', 'recall', 1);
      expect(agent.updateContentMastery).toHaveBeenCalledWith('quiz-who', 'remember');
      expect(agent.completeStep).toHaveBeenCalledWith('test-path', 1);
      expect(signals.recordInteractiveCompletion).toHaveBeenCalledTimes(2);
    });

    it.each(['discovery', 'reflection'])(
      'marks a %s quiz as read without raising mastery, since nothing in it can be wrong',
      assessmentMode => {
        open('1');
        finishQuiz(true, { assessmentMode });
        expect(agent.completeStep).toHaveBeenCalledWith('test-path', 1);
        expect(mastery.recordAssessment).not.toHaveBeenCalled();
        expect(agent.updateContentMastery).not.toHaveBeenCalled();
      }
    );
  });

  describe('a step that did not open', () => {
    it('says a held step is held, by the name its author gave it, and records no view', () => {
      paths.getContentById.mockImplementation((id: string) => of(held(id)));
      open('1');
      expect(page().querySelector('h1')?.textContent).toBe('Who are you?');
      expect(page().textContent).toContain('This step is not open to you yet');
      expect(page().textContent).toContain('Sign in');
      expect(page().textContent).not.toContain('Held at private reach');
      expect(control('path-nav-mark-complete')).toBeNull();
      expect(control('path-nav-explore-reopen')).toBeNull();
      expect(control('path-nav-next')).not.toBeNull();
      expect(mastery.recordView).not.toHaveBeenCalled();
      expect(agent.markContentSeen).not.toHaveBeenCalled();
      expect(attention.begin).not.toHaveBeenCalled();
    });

    it('does not count a held step against the reader', () => {
      const readable = paths.getContentById.getMockImplementation()!;
      paths.getContentById.mockImplementation((id: string) =>
        id === 'quiz-who' ? of(held(id)) : readable(id)
      );
      fixture.detectChanges();
      expect(page().textContent).toContain('0 of 1 read');
    });

    it('never shows an id as the name of a step nobody titled', () => {
      paths.getContentById.mockImplementation((id: string) => of(held(id)));
      fixture.detectChanges();
      expect(page().querySelector('h1')?.textContent).toBe('Step 1');
    });

    it('tells a step that failed to load from a held one', () => {
      paths.getContentById.mockReturnValue(of(null));
      open('1');
      expect(page().textContent).toContain("We couldn't load this step");
      expect(page().textContent).not.toContain('Sign in');
    });

    it('says the path has no such step for an address past its end', () => {
      open('99');
      expect(page().textContent).toContain('This path has no such step');
      expect(control('path-nav-error-back')?.getAttribute('href')).toBe('/path/test-path');
    });

    it('tells a held path from one that failed to load', () => {
      paths.getPath.mockReturnValue(throwError(() => new Error('Path held at private reach: x')));
      fixture.detectChanges();
      expect(page().textContent).toContain('This path is not open to you yet');

      paths.getPath.mockReturnValue(throwError(() => new Error('Network error')));
      open('1');
      expect(page().textContent).toContain("We couldn't load this path");
      expect(page().textContent).not.toContain('Network error');
    });
  });

  describe('rails and focused view', () => {
    it('takes a closed list of steps out of reach', () => {
      fixture.detectChanges();
      const rail = page().querySelector('#lesson-steps')!;
      expect(rail.hasAttribute('inert')).toBe(false);
      click('path-nav-sidebar-toggle');
      expect(rail.hasAttribute('inert')).toBe(true);
      expect(control('path-nav-sidebar-toggle')!.getAttribute('aria-expanded')).toBe('false');
    });

    it('has the lesson measure itself again once focused view has settled', () => {
      vi.useFakeTimers();
      try {
        fixture.detectChanges();
        const lesson = fixture.debugElement.query(el => el.name === 'app-lesson-view');
        const before = lesson.componentInstance.refreshKey;
        click('focused-view-toggle');
        expect(lesson.componentInstance.refreshKey).toBe(before);
        vi.advanceTimersByTime(400);
        expect(lesson.componentInstance.refreshKey).not.toBe(before);
      } finally {
        vi.useRealTimers();
      }
    });

    it('closes both rails when the window narrows, and leaves the way out of Focus', () => {
      const wide = window.innerWidth;
      const resize = (width: number) => {
        Object.defineProperty(window, 'innerWidth', { value: width, configurable: true });
        window.dispatchEvent(new Event('resize'));
        fixture.detectChanges();
      };
      try {
        resize(1280);
        fixture.detectChanges();
        click('focused-view-toggle');
        resize(600);
        expect(fixture.componentInstance.sidebarOpen).toBe(false);
        expect(fixture.componentInstance.explorationOpen).toBe(false);
        expect(control('focused-view-toggle')!.textContent).toContain('Leave focus');
        click('focused-view-toggle');
        click('path-nav-sidebar-toggle');
        resize(500);
        expect(fixture.componentInstance.sidebarOpen).toBe(true);
      } finally {
        resize(wide);
      }
    });

    it('leaves focused view on Escape, and when the page is left', () => {
      vi.useFakeTimers();
      try {
        fixture.detectChanges();
        click('focused-view-toggle');
        expect(document.body.classList).toContain('focused-view-mode');
        document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
        expect(document.body.classList).not.toContain('focused-view-mode');
        vi.advanceTimersByTime(400);
        click('focused-view-toggle');
        vi.advanceTimersByTime(400);
      } finally {
        vi.useRealTimers();
      }
      fixture.destroy();
      expect(document.body.classList).not.toContain('focused-view-mode');
      expect(context.exitPath).toHaveBeenCalled();
    });
  });

  describe('exploring', () => {
    it('opens a related concept at its universal address', () => {
      fixture.detectChanges();
      fixture.componentInstance.onExploreContent('related-concept');
      expect(eprNav.navigate).toHaveBeenCalledWith('/epr/related-concept');
    });

    it('opens the graph at this step, with the way back', () => {
      open('2');
      fixture.componentInstance.onExploreInGraph();
      expect(TestBed.inject(Router).navigate).toHaveBeenCalledWith(['/explore'], {
        queryParams: { focus: 'dust', fromPath: 'test-path', returnStep: 2 },
      });
    });
  });

  it('witnesses each lesson opened, from its opening until the person leaves it', () => {
    fixture.detectChanges();
    expect(attention.begin.mock.calls).toEqual([['manifesto']]);
    expect(attention.end).not.toHaveBeenCalled();

    open('1');
    expect(attention.end.mock.calls).toEqual([['manifesto']]);
    expect(attention.begin.mock.calls).toEqual([['manifesto'], ['quiz-who']]);

    fixture.destroy();
    expect(attention.end.mock.calls).toEqual([['manifesto'], ['quiz-who']]);
  });

  it('reports time spent on a step when leaving it, unless it was only a glance', () => {
    vi.useFakeTimers();
    try {
      fixture.detectChanges();
      vi.advanceTimersByTime(2000);
      open('1');
      const updates = (): unknown[] =>
        signals.recordLearningSignal.mock.calls.filter(
          ([signal]) => signal.signalType === 'progress_update'
        );
      expect(updates()).toHaveLength(0);
      vi.advanceTimersByTime(10_000);
      open('2');
      expect(updates()).toHaveLength(1);
      expect(updates()[0]).toEqual([expect.objectContaining({ contentId: 'quiz-who' })]);
    } finally {
      vi.useRealTimers();
    }
  });
});
