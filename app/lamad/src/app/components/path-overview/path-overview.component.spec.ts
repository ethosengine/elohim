import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, provideRouter } from '@angular/router';
import { AgentProgress } from '@elohim/service/angular/models/agent.model';
import { BehaviorSubject, Subject, of, throwError } from 'rxjs';
import { vi } from 'vitest';
import { LAMAD_AGENT } from '../../interfaces/agent.interface';
import { LAMAD_EPR_NAV, LAMAD_EPR_RESOLVER } from '../../interfaces/cross-pillar.interface';
import { LearningPath, parsePathView } from '../../models';
import type { ContentNode } from '../../models/content-node.model';
import { PathAdaptationService } from '../../quiz-engine/services/path-adaptation.service';
import { PathService } from '../../services/path.service';
import { SeoService } from '../../shared/services/seo.service';
import { pathOutline } from '../path-navigator/path-outline';
import {
  PathOverviewComponent,
  chapterKicker,
  lessonColumns,
  moduleHeading,
} from './path-overview.component';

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

/** The seeded shape: titled lessons of steps inside movements, then a chapter that lists its own. */
const path = parsePathView(
  node({
    id: 'fct',
    title: 'Foundations',
    description: 'A path',
    contentType: 'path',
    contentFormat: 'epr-composite',
    content: {
      sections: [
        {
          id: 'movement-1',
          title: 'Movement I: Waking Up',
          sections: [
            {
              id: 'fct-m01',
              title: '1. The Church Dilemma',
              description: 'from assuming to lament',
              items: [
                { ref: 'church-dilemma', role: 'step', title: 'The Church Dilemma' },
                { ref: 'fct-course', role: 'step', title: 'Fct Course' },
                {
                  ref: 'church-dilemma-quiz',
                  role: 'step',
                  title: 'Check your understanding',
                  completionCriteria: { type: 'score' },
                },
              ],
            },
          ],
        },
        {
          id: 'after',
          title: 'Afterwards',
          items: [{ ref: 'last-word', role: 'step', title: 'A last word' }],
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

const progressWith = (completedStepIndices: number[]): AgentProgress => ({
  agentId: 'test-agent',
  pathId: 'fct',
  currentStepIndex: 0,
  completedStepIndices,
  startedAt: '2025-01-01T00:00:00.000Z',
  lastActivityAt: '2025-01-01T00:00:00.000Z',
  stepAffinity: {},
  stepNotes: {},
  reflectionResponses: {},
  attestationsEarned: [],
});

describe('PathOverviewComponent', () => {
  let fixture: ComponentFixture<PathOverviewComponent>;
  let params: BehaviorSubject<{ pathId: string }>;
  const paths = { getPath: vi.fn(), getContentById: vi.fn() };
  const agent = { getProgressForPath: vi.fn(), getCurrentAgentId: () => 'test-agent' };
  const adaptation = { getRecommendations$: vi.fn(), dismissRecommendation: vi.fn() };

  const page = (): HTMLElement => fixture.nativeElement;
  const texts = (selector: string): (string | undefined)[] =>
    Array.from(page().querySelectorAll(selector), el => el.textContent?.trim());
  const href = (testId: string): string | null | undefined =>
    page().querySelector(`[data-testid="${testId}"]`)?.getAttribute('href');

  beforeEach(() => {
    localStorage.clear();
    params = new BehaviorSubject({ pathId: 'fct' });
    paths.getPath.mockReset().mockReturnValue(of(path));
    paths.getContentById
      .mockReset()
      .mockImplementation((id: string) => of(node({ id, title: `Record of ${id}` })));
    agent.getProgressForPath.mockReset().mockReturnValue(of(null));
    adaptation.getRecommendations$.mockReset().mockReturnValue(of([]));
    adaptation.dismissRecommendation.mockReset();

    TestBed.configureTestingModule({
      imports: [PathOverviewComponent],
      providers: [
        provideRouter([]),
        { provide: PathService, useValue: paths },
        { provide: LAMAD_AGENT, useValue: agent },
        { provide: PathAdaptationService, useValue: adaptation },
        { provide: LAMAD_EPR_RESOLVER, useValue: { resolve: () => of(null) } },
        { provide: LAMAD_EPR_NAV, useValue: { navigate: vi.fn() } },
        { provide: SeoService, useValue: { updateForPath: vi.fn() } },
        { provide: ActivatedRoute, useValue: { params } },
      ],
    });
    fixture = TestBed.createComponent(PathOverviewComponent);
  });

  it('renders the path heading after asynchronous data in zoneless mode', async () => {
    const result = new Subject<LearningPath>();
    paths.getPath.mockReturnValue(result);
    fixture.autoDetectChanges();
    expect(page().querySelector('h1')).toBeNull();
    result.next(path);
    result.complete();
    await fixture.whenStable();
    expect(page().querySelector('h1')?.textContent).toContain('Foundations');
  });

  it('opens only the chapter a person is in, and reads no record of the others', () => {
    fixture.detectChanges();
    const toggles = Array.from(page().querySelectorAll('.chapter-toggle'));
    expect(toggles.map(t => t.getAttribute('aria-expanded'))).toEqual(['true', 'false']);
    expect(paths.getContentById).not.toHaveBeenCalledWith('last-word');

    (toggles[1] as HTMLElement).click();
    fixture.detectChanges();
    expect(page().textContent).toContain('A last word');
  });

  it("names a step from its record when the path has only the record's id", () => {
    fixture.detectChanges();
    expect(texts('.step-name')).toEqual([
      'The Church Dilemma',
      'Record of fct-course',
      'Check your understanding',
    ]);
  });

  it('says which steps are held, and leaves them out of what is open', () => {
    paths.getContentById.mockImplementation((id: string) =>
      of(id === 'church-dilemma-quiz' ? held(id) : node({ id, title: id }))
    );
    fixture.detectChanges();
    const quiz = Array.from(page().querySelectorAll('.step-link')).find(row =>
      row.textContent?.includes('Check your understanding')
    );
    expect(quiz?.textContent).toContain('Not open to you yet');
    expect(texts('.chapter-facts')[0]).toBe('3 steps · 2 open to you');
    expect(page().textContent).not.toContain('Held at private reach');
  });

  it('sets a scored step beside the lesson as its practice', () => {
    fixture.detectChanges();
    expect(texts('.module-title')).toEqual(['1. The Church Dilemma']);
    expect(texts('.column-label')).toEqual(['Learn', 'Practice']);
  });

  it('begins at the first step, and carries on after the furthest step read', () => {
    fixture.detectChanges();
    expect(href('overview-begin-journey')).toBe('/path/fct/step/0');

    agent.getProgressForPath.mockReturnValue(of(progressWith([0, 1])));
    params.next({ pathId: 'fct' });
    fixture.detectChanges();
    expect(href('overview-continue-journey')).toBe('/path/fct/step/2');
    expect(page().textContent).toContain('You have marked 2 of 4 steps as read.');
  });

  it('carries on from the step last opened, and never past the end of the path', () => {
    agent.getProgressForPath.mockReturnValue(of(progressWith([0, 1])));
    localStorage.setItem('lamad-resume:test-agent:fct', '1');
    fixture.detectChanges();
    expect(href('overview-continue-journey')).toBe('/path/fct/step/1');

    localStorage.setItem('lamad-resume:test-agent:fct', '40');
    params.next({ pathId: 'fct' });
    fixture.detectChanges();
    expect(href('overview-continue-journey')).toBe('/path/fct/step/3');
  });

  it("does not offer another person's place, nor one kept without saying whose it was", () => {
    localStorage.setItem('lamad-resume:someone-else:fct', '2');
    localStorage.setItem('lamad-resume-fct', '2');
    fixture.detectChanges();
    expect(href('overview-begin-journey')).toBe('/path/fct/step/0');
  });

  it('opens the path even when what was read could not be loaded', () => {
    agent.getProgressForPath.mockReturnValue(throwError(() => new Error('offline')));
    fixture.detectChanges();
    expect(page().querySelector('h1')?.textContent).toContain('Foundations');
    expect(href('overview-begin-journey')).toBe('/path/fct/step/0');
  });

  it('opens and closes every chapter at once', () => {
    fixture.detectChanges();
    const all = page().querySelector<HTMLElement>('.outline-header button')!;
    const open = (): (string | null)[] =>
      Array.from(page().querySelectorAll('.chapter-toggle'), t => t.getAttribute('aria-expanded'));
    all.click();
    fixture.detectChanges();
    expect(open()).toEqual(['true', 'true']);
    all.click();
    fixture.detectChanges();
    expect(open()).toEqual(['false', 'false']);
  });

  it('says a path has no steps, and offers no way to begin it', () => {
    paths.getPath.mockReturnValue(of({ ...path, sections: [], steps: [] }));
    fixture.detectChanges();
    expect(page().textContent).toContain('This path has no steps yet');
    expect(href('overview-begin-journey')).toBeUndefined();
  });

  it('offers what a quiz found worth another look, and takes it away for good when dismissed', () => {
    adaptation.getRecommendations$.mockReturnValue(
      of([{ contentId: 'lament', reason: 'struggled_with_concept' }])
    );
    fixture.detectChanges();
    expect(adaptation.getRecommendations$).toHaveBeenCalledWith('fct', 'test-agent');
    expect(page().textContent).toContain('Review this before retrying');
    page().querySelector<HTMLElement>('[data-testid="recommendation-dismiss-0"]')!.click();
    expect(adaptation.dismissRecommendation).toHaveBeenCalledWith('fct', 'test-agent', 'lament');
  });

  it('counts a path as read when every step open to the person is', () => {
    paths.getContentById.mockImplementation((id: string) =>
      of(id === 'church-dilemma-quiz' ? held(id) : node({ id, title: id }))
    );
    agent.getProgressForPath.mockReturnValue(of(progressWith([0, 1, 3])));
    localStorage.setItem('lamad-resume:test-agent:fct', '0');
    fixture.detectChanges();
    expect(page().textContent).toContain('You have read every step open to you.');
  });

  it('tells a held path from one that failed to load, without the reason text', () => {
    paths.getPath.mockReturnValue(throwError(() => new Error('Path held at private reach: fct')));
    fixture.detectChanges();
    expect(page().textContent).toContain('This path is not open to you yet');
    expect(page().textContent).toContain('Sign in');

    paths.getPath.mockReturnValue(throwError(() => new Error('Path load failed: fct')));
    params.next({ pathId: 'fct' });
    fixture.detectChanges();
    expect(page().textContent).toContain("We couldn't load this path");
    expect(page().textContent).not.toContain('load failed');
  });

  it('loads the next path when the address changes', () => {
    fixture.detectChanges();
    params.next({ pathId: 'another-path' });
    expect(paths.getPath).toHaveBeenLastCalledWith('another-path');
  });

  describe('labels', () => {
    it('keeps "Chapter N" for an untitled division and drops it for a named unit', () => {
      expect(chapterKicker('Getting Started', 0)).toBe('Chapter 1');
      expect(chapterKicker('Movement I: Waking Up — Lament & Sight', 0)).toBe('');
      expect(chapterKicker('Unit 3: Early Agrarian Societies', 2)).toBe('');
    });

    it('keeps an authored ordinal and numbers an unnumbered title', () => {
      expect(moduleHeading('5. Our Attention is Sacred', 0)).toBe('5. Our Attention is Sacred');
      expect(moduleHeading('Systems Thinking', 1)).toBe('2. Systems Thinking');
    });

    it('splits only a titled lesson with practice', () => {
      const [first, second] = pathOutline(path);
      const ids = (steps: { id: string }[]): string[] => steps.map(s => s.id);
      expect(lessonColumns(first.lessons[0]).map(c => [c.label, ids(c.steps)])).toEqual([
        ['Learn', ['church-dilemma', 'fct-course']],
        ['Practice', ['church-dilemma-quiz']],
      ]);
      expect(lessonColumns(second.lessons[0]).map(c => c.label)).toEqual(['']);
    });
  });
});
