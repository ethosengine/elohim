import { ComponentFixture, TestBed, fakeAsync, tick } from '@angular/core/testing';
import { provideHttpClient } from '@angular/common/http';
import { LessonViewComponent } from './lesson-view.component';
import { RendererRegistryService } from '../../renderers/renderer-registry.service';
import { ContentNode } from '../../models/content-node.model';
import { PathContext } from '../../models/exploration-context.model';
import { Component, EventEmitter, Input, Output } from '@angular/core';
import { ExplorationSidebarComponent } from '../exploration-sidebar/exploration-sidebar.component';
import { LAMAD_EPR_RESOLVER, LAMAD_EPR_NAV } from '../../interfaces/cross-pillar.interface';
import { Subject, of } from 'rxjs';
import { GovernanceApiService } from '@elohim/service';
import { vi, Mock } from 'vitest';

// Mock the shared exploration sidebar. Lesson-view delegates the entire
// exploration surface (mini-graph + related concepts + explore button) to this
// component now, so the lesson-view spec only verifies it is rendered, wired,
// and that its outputs re-emit through lesson-view's own outputs. The sidebar's
// internal composition is covered by exploration-sidebar.component.spec.ts.
@Component({ selector: 'app-exploration-sidebar', standalone: true, template: '' })
class MockExplorationSidebarComponent {
  @Input() contentId!: string;
  @Input() collapsible = true;
  @Input() open = false;
  @Output() openChange = new EventEmitter<boolean>();
  @Input() compact = true;
  @Input() relatedLimit = 4;
  @Input() graphDepth = 1;
  @Input() graphHeight = 180;
  @Output() exploreContent = new EventEmitter<string>();
  @Output() exploreInGraph = new EventEmitter<void>();
}

// <elohim-epr-relationships-panel> and <elohim-feedback-mechanism-gateway> are Lit
// elements. CUSTOM_ELEMENTS_SCHEMA on the component handles the unknown tags during tests.

// Mock renderer component
@Component({
  selector: 'app-mock-renderer',
  standalone: true,
  template: '<div>Mock Renderer</div>',
})
class MockRendererComponent {
  @Input() node!: ContentNode;
  @Input() embedded = false;
  @Output() complete = new EventEmitter<any>();
}

describe('LessonViewComponent', () => {
  let component: LessonViewComponent;
  let fixture: ComponentFixture<LessonViewComponent>;
  let rendererRegistrySpy: any;
  let governanceApiSpy: {
    getMechanismSelection: Mock;
    getAccumulationStatus: Mock;
  };
  let eprNavSpy: { navigate: Mock; ownsPath: Mock; recordHandoff: Mock };

  const mockContent: ContentNode = {
    id: 'test-concept',
    title: 'Test Concept',
    description: 'A test concept for learning',
    contentType: 'concept',
    contentFormat: 'markdown',
    content: '# Test Concept\n\nThis is test content.',
    tags: ['test', 'learning', 'sample'],
    relatedNodeIds: [],
    metadata: {},
  } as ContentNode;

  const mockPathContext: PathContext = {
    pathId: 'test-path',
    pathTitle: 'Test Path',
    stepIndex: 2,
    totalSteps: 10,
    chapterTitle: 'Introduction',
    returnRoute: ['/path', 'test-path', 'step', '2'],
    detourStack: [],
  };

  beforeEach(async () => {
    rendererRegistrySpy = {
      getRenderer: vi.fn(),
    };
    rendererRegistrySpy.getRenderer.mockReturnValue(null);
    eprNavSpy = {
      navigate: vi.fn(),
      ownsPath: vi.fn(() => true),
      recordHandoff: vi.fn(),
    };
    governanceApiSpy = {
      getMechanismSelection: vi.fn().mockResolvedValue({ level: 1, renderTarget: 'angular' }),
      getAccumulationStatus: vi.fn().mockResolvedValue({
        readyForSensemaking: false,
        controversyDetected: false,
        settled: true,
      }),
    };

    await TestBed.configureTestingModule({
      imports: [LessonViewComponent],
      providers: [
        provideHttpClient(),
        { provide: RendererRegistryService, useValue: rendererRegistrySpy },
        { provide: GovernanceApiService, useValue: governanceApiSpy },
        {
          provide: LAMAD_EPR_RESOLVER,
          useValue: {
            resolve: vi.fn().mockReturnValue(of(null)),
            resolveUrl: vi.fn().mockReturnValue({ ref: {}, url: '', route: null }),
            resolveEprHead: vi.fn().mockReturnValue(
              of({
                version: 1,
                id: 'test-concept',
                content: 'bafk-test',
                lamad: { title: 'Test', contentType: 'concept' },
                shefa: {},
                qahal: {},
                relationships: [{ type: 'TEACHES', target: 'bar' }],
              })
            ),
            resolveInContext: vi
              .fn()
              .mockReturnValue({ route: null, href: '/epr/bar', resolution: 'standalone' }),
            resolveBlobUrl: vi.fn().mockReturnValue(''),
          },
        },
        {
          provide: LAMAD_EPR_NAV,
          useValue: eprNavSpy,
        },
      ],
    })
      // Override component imports to use mocks for shallow testing
      // This prevents deep dependency injection chains that require complex setup.
      // The shared exploration sidebar pulls in RelatedConceptsService ->
      // DataLoaderService -> ElohimClient when rendered for real, so it is swapped
      // for a mock here. Lit elements (elohim-epr-relationships-panel etc.) are
      // handled by CUSTOM_ELEMENTS_SCHEMA on LessonViewComponent — no mock needed.
      .overrideComponent(LessonViewComponent, {
        remove: {
          imports: [ExplorationSidebarComponent],
        },
        add: {
          imports: [MockExplorationSidebarComponent],
        },
      })
      .compileComponents();

    fixture = TestBed.createComponent(LessonViewComponent);
    component = fixture.componentInstance;
  });

  describe('governance gateway', () => {
    // The Lit gateway shows "Loading governance..." until handed a selection;
    // the lesson must hand it the substrate's views or it never resolves.
    it('binds the substrate mechanism selection and accumulation status', async () => {
      fixture.componentRef.setInput('content', mockContent);
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      expect(governanceApiSpy.getMechanismSelection).toHaveBeenCalledWith(
        'content',
        'test-concept'
      );
      const gateway = (fixture.nativeElement as HTMLElement).querySelector(
        'elohim-feedback-mechanism-gateway'
      ) as
        | (HTMLElement & {
            selection: unknown;
            accumulationStatus: unknown;
            loading: boolean;
          })
        | null;
      expect(gateway).toBeTruthy();
      expect(gateway!.selection).toEqual({ level: 1, renderTarget: 'angular' });
      expect(gateway!.accumulationStatus).toEqual({
        readyForSensemaking: false,
        controversyDetected: false,
        settled: true,
      });
      expect(gateway!.loading).toBe(false);
    });

    it('sends a concern, and a look at where people differ, to the pages that do them', async () => {
      fixture.componentRef.setInput('content', mockContent);
      await Promise.resolve();
      await Promise.resolve();
      fixture.detectChanges();
      const page = fixture.nativeElement as HTMLElement;

      const concern = page.querySelector('[data-testid="lesson-feedback-trigger"]');
      expect(concern?.textContent?.trim()).toBe('Raise a concern');
      expect(concern?.getAttribute('href')).toBe('/epr/test-concept#governed');

      page
        .querySelector('elohim-feedback-mechanism-gateway')!
        .dispatchEvent(new CustomEvent('sensemaking-navigate'));
      expect(eprNavSpy.navigate).toHaveBeenCalledWith(
        '/community/governance/sensemaking?entityType=content&entityId=test-concept'
      );
    });

    it('omits the gateway when no governance view resolves', async () => {
      governanceApiSpy.getMechanismSelection.mockRejectedValue(new Error('down'));
      fixture.componentRef.setInput('content', mockContent);
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      expect(
        (fixture.nativeElement as HTMLElement).querySelector('elohim-feedback-mechanism-gateway')
      ).toBeNull();
    });
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  describe('initialization', () => {
    it('should initialize with default values', () => {
      expect(component.explorationMode).toBe('path');
      expect(component.showInlineQuiz).toBe(false);
      // Desktop-open contract: at ≥1024px (jsdom default innerWidth = 1024) the
      // exploration panel starts OPEN — at that width it renders as an in-flow
      // rail whose mobile toggle is display:none, so a closed default would
      // leave the learner no affordance to ever open it.
      expect(component.explorationPanelOpen).toBe(true);
      expect(component.hasRegisteredRenderer).toBe(false);
    });

    it('should accept required content input', () => {
      component.content = mockContent;
      fixture.detectChanges();
      expect(component.content).toEqual(mockContent);
    });

    it('should accept optional inputs', () => {
      component.content = mockContent;
      component.pathContext = mockPathContext;
      component.explorationMode = 'standalone';
      component.humanId = 'test-human';
      component.showInlineQuiz = true;
      fixture.detectChanges();

      expect(component.pathContext).toEqual(mockPathContext);
      expect(component.explorationMode).toBe('standalone');
      expect(component.humanId).toBe('test-human');
      expect(component.showInlineQuiz).toBe(true);
    });
  });

  describe('content rendering', () => {
    beforeEach(() => {
      // Set content BEFORE first detectChanges (required input)
      component.content = mockContent;
    });

    it('should display content title', () => {
      fixture.detectChanges();
      const compiled = fixture.nativeElement as HTMLElement;
      const title = compiled.querySelector('.lesson-title');
      expect(title?.textContent).toContain('Test Concept');
    });

    it('should display content description', () => {
      fixture.detectChanges();
      const compiled = fixture.nativeElement as HTMLElement;
      const description = compiled.querySelector('.lesson-description');
      expect(description?.textContent).toContain('A test concept for learning');
    });

    it('should display content type badge', () => {
      fixture.detectChanges();
      const compiled = fixture.nativeElement as HTMLElement;
      const badge = compiled.querySelector('.content-type-badge');
      expect(badge?.textContent).toContain('Concept');
    });

    it('should use fallback for content without description', () => {
      component.content = { ...mockContent, description: '' } as ContentNode;
      fixture.detectChanges();
      const compiled = fixture.nativeElement as HTMLElement;
      const description = compiled.querySelector('.lesson-description');
      expect(description).toBeNull();
    });

    it('should render markdown fallback when no renderer registered', fakeAsync(() => {
      fixture.detectChanges();
      tick(); // Wait for setTimeout(0) in ngOnChanges
      expect(component.hasRegisteredRenderer).toBe(false);
      const compiled = fixture.nativeElement as HTMLElement;
      const fallback = compiled.querySelector('.content-fallback');
      expect(fallback).toBeTruthy();
    }));

    it('should load registered renderer when available', fakeAsync(() => {
      rendererRegistrySpy.getRenderer.mockReturnValue(MockRendererComponent);

      // Manually trigger ngOnChanges
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick(); // Execute setTimeout(0) in loadRenderer
      fixture.detectChanges(); // Apply renderer creation changes

      expect(component.hasRegisteredRenderer).toBe(true);
      expect(rendererRegistrySpy.getRenderer).toHaveBeenCalledWith(mockContent);
    }));

    it('should handle content format changes', fakeAsync(() => {
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();

      const newContent = { ...mockContent, contentFormat: 'html' as ContentNode['contentFormat'] };
      component.content = newContent;
      component.ngOnChanges({
        content: {
          currentValue: newContent,
          previousValue: mockContent,
          firstChange: false,
          isFirstChange: () => false,
        },
      });
      fixture.detectChanges();
      tick();

      expect(rendererRegistrySpy.getRenderer).toHaveBeenCalled();
    }));
  });

  describe('getContentTypeLabel', () => {
    it('should return correct label for known types', () => {
      component.content = { ...mockContent, contentType: 'epic' };
      expect(component.getContentTypeLabel()).toBe('Epic');

      component.content = { ...mockContent, contentType: 'feature' };
      expect(component.getContentTypeLabel()).toBe('Feature');

      component.content = { ...mockContent, contentType: 'scenario' };
      expect(component.getContentTypeLabel()).toBe('Scenario');

      component.content = { ...mockContent, contentType: 'simulation' };
      expect(component.getContentTypeLabel()).toBe('Simulation');
    });

    it('puts an unknown type in words', () => {
      component.content = { ...mockContent, contentType: 'custom-type' as any };
      expect(component.getContentTypeLabel()).toBe('Custom type');
    });

    it('should handle discovery-assessment type', () => {
      component.content = { ...mockContent, contentType: 'discovery-assessment' };
      expect(component.getContentTypeLabel()).toBe('Self-Discovery');
    });
  });

  describe('getContentString', () => {
    it('should return content as string', () => {
      component.content = mockContent;
      const contentStr = component.getContentString();
      expect(contentStr).toBe('# Test Concept\n\nThis is test content.');
    });

    it('should handle empty content', () => {
      component.content = { ...mockContent, content: '' };
      expect(component.getContentString()).toBe('');
    });

    it('should stringify object content', () => {
      component.content = {
        ...mockContent,
        content: { key: 'value', nested: { prop: 42 } },
      };
      const result = component.getContentString();
      expect(result).toContain('"key"');
      expect(result).toContain('"value"');
    });

    it('should handle null content', () => {
      component.content = { ...mockContent, content: null as any };
      expect(component.getContentString()).toBe('');
    });
  });

  describe('isMarkdown', () => {
    it('should return true for markdown format', () => {
      component.content = { ...mockContent, contentFormat: 'markdown' };
      expect(component.isMarkdown()).toBe(true);
    });

    it('should return false for non-markdown formats', () => {
      component.content = { ...mockContent, contentFormat: 'html' };
      expect(component.isMarkdown()).toBe(false);

      component.content = { ...mockContent, contentFormat: 'sophia-quiz-json' };
      expect(component.isMarkdown()).toBe(false);
    });
  });

  describe('exploration sidebar', () => {
    beforeEach(() => {
      // Set content BEFORE first detectChanges (required input)
      component.content = mockContent;
      fixture.detectChanges();
    });

    it('should render the shared exploration sidebar in path mode', () => {
      const compiled = fixture.nativeElement as HTMLElement;
      const sidebar = compiled.querySelector('app-exploration-sidebar');
      expect(sidebar).toBeTruthy();
    });

    it('should pass the content id to the sidebar', () => {
      const sidebar = fixture.debugElement.children[0].query(
        el => el.name === 'app-exploration-sidebar'
      );
      expect(sidebar).toBeTruthy();
      const sidebarInstance = sidebar.componentInstance as MockExplorationSidebarComponent;
      expect(sidebarInstance.contentId).toBe(mockContent.id);
      expect(sidebarInstance.collapsible).toBe(true);
      expect(sidebarInstance.compact).toBe(true);
      expect(sidebarInstance.relatedLimit).toBe(4);
      expect(sidebarInstance.graphDepth).toBe(1);
      expect(sidebarInstance.graphHeight).toBe(180);
    });

    it('should two-way bind the open state through the sidebar', () => {
      const sidebar = fixture.debugElement.children[0].query(
        el => el.name === 'app-exploration-sidebar'
      );
      const sidebarInstance = sidebar.componentInstance as MockExplorationSidebarComponent;

      sidebarInstance.openChange.emit(true);
      expect(component.explorationPanelOpen).toBe(true);

      sidebarInstance.openChange.emit(false);
      expect(component.explorationPanelOpen).toBe(false);
    });

    it('should re-emit exploreContent from the sidebar', () =>
      new Promise<void>(done => {
        const sidebar = fixture.debugElement.children[0].query(
          el => el.name === 'app-exploration-sidebar'
        );
        const sidebarInstance = sidebar.componentInstance as MockExplorationSidebarComponent;

        component.exploreContent.subscribe(id => {
          expect(id).toBe('neighbor-1');
          done();
        });

        sidebarInstance.exploreContent.emit('neighbor-1');
      }));

    it('should re-emit exploreInGraph from the sidebar', () =>
      new Promise<void>(done => {
        const sidebar = fixture.debugElement.children[0].query(
          el => el.name === 'app-exploration-sidebar'
        );
        const sidebarInstance = sidebar.componentInstance as MockExplorationSidebarComponent;

        component.exploreInGraph.subscribe(() => {
          expect(true).toBe(true);
          done();
        });

        sidebarInstance.exploreInGraph.emit();
      }));

    it('should suppress the sidebar in standalone mode', () => {
      component.explorationMode = 'standalone';
      // OnPush change detection requires explicit marking after a direct set.
      (component as any).cdr.markForCheck();
      fixture.detectChanges();
      const compiled = fixture.nativeElement as HTMLElement;
      const sidebar = compiled.querySelector('app-exploration-sidebar');
      expect(sidebar).toBeNull();
    });
  });

  describe('event emissions', () => {
    beforeEach(() => {
      // Set content BEFORE first detectChanges (required input)
      component.content = mockContent;
      fixture.detectChanges();
    });

    it('should emit exploreContent when related concept clicked', () =>
      new Promise<void>(done => {
        component.exploreContent.subscribe(conceptId => {
          expect(conceptId).toBe('related-1');
          done();
        });

        component.onRelatedConceptClick('related-1');
      }));

    it('should emit exploreInGraph when explore button clicked', () =>
      new Promise<void>(done => {
        component.exploreInGraph.subscribe(() => {
          expect(true).toBe(true);
          done();
        });

        component.onExploreInGraphClick();
      }));

    it('should emit quizCompleted when inline quiz completes', () =>
      new Promise<void>(done => {
        const quizEvent = { streak: 3, totalCorrect: 5 };
        component.quizCompleted.subscribe(event => {
          expect(event).toEqual(quizEvent);
          done();
        });

        component.onInlineQuizCompleted(quizEvent);
      }));

    it('should emit practicedEarned when attestation earned', () =>
      new Promise<void>(done => {
        component.practicedEarned.subscribe(() => {
          expect(true).toBe(true);
          done();
        });

        component.onPracticedAttestation();
      }));
  });

  describe('renderer lifecycle', () => {
    it('should create renderer on content change', fakeAsync(() => {
      rendererRegistrySpy.getRenderer.mockReturnValue(MockRendererComponent);

      // Set content and initialize component
      component.content = mockContent;
      // Manually trigger ngOnChanges since Angular may not detect the initial set
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges(); // Initialize ViewChild
      tick(); // Wait for setTimeout(0) in loadRenderer
      fixture.detectChanges(); // Apply renderer creation changes

      expect(component.hasRegisteredRenderer).toBe(true);
    }));

    it('should destroy previous renderer on content change', fakeAsync(() => {
      rendererRegistrySpy.getRenderer.mockReturnValue(MockRendererComponent);

      component.content = mockContent;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();

      const oldRendererExists = (component as any).rendererRef !== null;
      expect(oldRendererExists).toBe(true);

      const newContent = { ...mockContent, id: 'new-content' };
      component.content = newContent;
      component.ngOnChanges({
        content: {
          currentValue: newContent,
          previousValue: mockContent,
          firstChange: false,
          isFirstChange: () => false,
        },
      });
      fixture.detectChanges();
      tick();

      // Verify a new renderer was created (getRenderer called twice)
      expect(rendererRegistrySpy.getRenderer).toHaveBeenCalledTimes(2);
    }));

    it('should clean up renderer on destroy', fakeAsync(() => {
      rendererRegistrySpy.getRenderer.mockReturnValue(MockRendererComponent);

      component.content = mockContent;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();

      const rendererExists = (component as any).rendererRef !== null;
      expect(rendererExists).toBe(true);

      component.ngOnDestroy();

      // Verify renderer was cleaned up
      expect((component as any).rendererRef).toBeNull();
    }));

    it('should subscribe to renderer completion events', fakeAsync(() => {
      rendererRegistrySpy.getRenderer.mockReturnValue(MockRendererComponent);

      let emittedEvent: any;
      component.complete.subscribe(event => {
        emittedEvent = event;
      });

      component.content = mockContent;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();
      fixture.detectChanges();

      const renderer = (component as any).rendererRef?.instance;
      if (renderer?.complete) {
        renderer.complete.emit({ completed: true });
        expect(emittedEvent).toBeDefined();
      }
    }));

    it('should set embedded mode on renderer', fakeAsync(() => {
      rendererRegistrySpy.getRenderer.mockReturnValue(MockRendererComponent);

      component.content = mockContent;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();
      fixture.detectChanges();

      const renderer = (component as any).rendererRef?.instance;
      expect(renderer).toBeDefined();
      expect(renderer.embedded).toBe(true);
    }));
  });

  describe('refreshKey input', () => {
    it('should reload renderer when refreshKey changes', fakeAsync(() => {
      rendererRegistrySpy.getRenderer.mockReturnValue(MockRendererComponent);

      component.content = mockContent;
      component.refreshKey = 1;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
        refreshKey: {
          currentValue: 1,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();
      fixture.detectChanges();

      expect(component.hasRegisteredRenderer).toBe(true);

      component.refreshKey = 2;
      component.ngOnChanges({
        refreshKey: {
          currentValue: 2,
          previousValue: 1,
          firstChange: false,
          isFirstChange: () => false,
        },
      });
      fixture.detectChanges();
      tick();

      // Verify getRenderer was called twice (once for content, once for refreshKey)
      expect(rendererRegistrySpy.getRenderer).toHaveBeenCalledTimes(2);
    }));

    it('should not reload on first refreshKey set', fakeAsync(() => {
      component.content = mockContent;
      component.refreshKey = 1;
      fixture.detectChanges();
      tick();

      // Should only call getRenderer once (from content change, not refreshKey)
      expect(rendererRegistrySpy.getRenderer.mock.calls.length).toBeLessThanOrEqual(1);
    }));
  });

  describe('exploration modes', () => {
    beforeEach(() => {
      // Set content BEFORE first detectChanges (required input)
      component.content = mockContent;
    });

    it('should apply path mode classes', () => {
      component.explorationMode = 'path';
      fixture.detectChanges();
      const compiled = fixture.nativeElement as HTMLElement;
      const container = compiled.querySelector('.lesson-view');
      expect(container?.classList.contains('standalone')).toBe(false);
    });

    it('should apply standalone mode classes', () => {
      component.explorationMode = 'standalone';
      fixture.detectChanges();
      const compiled = fixture.nativeElement as HTMLElement;
      const container = compiled.querySelector('.lesson-view');
      expect(container?.classList.contains('standalone')).toBe(true);
    });

    it('should show path context indicator when context provided', () => {
      component.pathContext = mockPathContext;
      fixture.detectChanges();
      const compiled = fixture.nativeElement as HTMLElement;
      const container = compiled.querySelector('.lesson-view');
      expect(container?.classList.contains('has-path-context')).toBe(true);
    });
  });

  describe('edge cases', () => {
    it('does not print the tags a record is filed under', () => {
      component.content = {
        ...mockContent,
        tags: ['policy_maker', 'generated'],
      };
      fixture.detectChanges();
      expect(fixture.nativeElement.textContent).not.toContain('policy_maker');
    });

    it('says who can see it only when the record does', () => {
      component.content = mockContent;
      fixture.detectChanges();
      const reach = fixture.nativeElement.querySelector('[data-testid="lesson-reach-badge"]');
      expect(reach.textContent).toContain('Who can see this is not recorded');
    });

    it('never shows an id as the title', () => {
      component.content = { ...mockContent, title: undefined as any };
      fixture.detectChanges();
      const compiled = fixture.nativeElement as HTMLElement;
      const title = compiled.querySelector('.lesson-title');
      expect(title?.textContent).toContain('A lesson with no name yet');
    });

    it('should handle renderer that does not support embedded mode', fakeAsync(() => {
      @Component({ selector: 'app-simple-renderer', standalone: true, template: '' })
      class SimpleRendererComponent {
        @Input() node!: ContentNode;
        // No embedded input
      }

      rendererRegistrySpy.getRenderer.mockReturnValue(SimpleRendererComponent);

      component.content = mockContent;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();
      fixture.detectChanges();

      expect(component.hasRegisteredRenderer).toBe(true);
      // Should not throw when setting embedded
    }));

    it('should handle renderer without complete event', fakeAsync(() => {
      @Component({ selector: 'app-static-renderer', standalone: true, template: '' })
      class StaticRendererComponent {
        @Input() node!: ContentNode;
        @Input() embedded = false;
        // No complete output
      }

      rendererRegistrySpy.getRenderer.mockReturnValue(StaticRendererComponent);

      component.content = mockContent;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();
      fixture.detectChanges();

      expect(component.hasRegisteredRenderer).toBe(true);
      expect((component as any).rendererSubscription).toBeNull();
    }));

    it('should handle rapid content changes', fakeAsync(() => {
      rendererRegistrySpy.getRenderer.mockReturnValue(MockRendererComponent);

      component.content = mockContent;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();

      const content2 = { ...mockContent, id: 'content-2' };
      component.content = content2;
      component.ngOnChanges({
        content: {
          currentValue: content2,
          previousValue: mockContent,
          firstChange: false,
          isFirstChange: () => false,
        },
      });
      fixture.detectChanges();
      tick();

      const content3 = { ...mockContent, id: 'content-3' };
      component.content = content3;
      component.ngOnChanges({
        content: {
          currentValue: content3,
          previousValue: content2,
          firstChange: false,
          isFirstChange: () => false,
        },
      });
      fixture.detectChanges();
      tick();

      expect(component.hasRegisteredRenderer).toBe(true);
    }));

    it('should handle ViewChild not ready', () => {
      component.content = mockContent;
      // Simulate ViewChild not initialized
      (component as any).rendererHost = null;

      expect(() => {
        (component as any).loadRenderer();
      }).not.toThrow();

      expect(component.hasRegisteredRenderer).toBe(false);
    });
  });

  describe('accessibility', () => {
    beforeEach(() => {
      // Set content BEFORE first detectChanges (required input)
      component.content = mockContent;
      fixture.detectChanges();
    });

    // The exploration panel's toggle/aria-expanded affordances moved into the
    // shared <app-exploration-sidebar> (covered by its own spec). Lesson-view's
    // own a11y surface is the content heading hierarchy.

    it('should have proper heading hierarchy', () => {
      const compiled = fixture.nativeElement as HTMLElement;
      const h1 = compiled.querySelector('h1');
      expect(h1).toBeTruthy();
      expect(h1?.classList.contains('lesson-title')).toBe(true);
    });
  });

  describe('EPR relationships panel', () => {
    it('renders the relationships panel for the current step', fakeAsync(() => {
      component.content = mockContent;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();
      fixture.detectChanges();

      const panel = fixture.nativeElement.querySelector(
        '[data-testid="lesson-relationships-panel"]'
      );
      expect(panel).toBeTruthy();
    }));

    it("ignores the last lesson's relationships when they arrive after the reader moved on", () => {
      const slow = new Subject<unknown>();
      const resolver = TestBed.inject(LAMAD_EPR_RESOLVER);
      (resolver.resolveEprHead as Mock).mockReturnValueOnce(slow).mockReturnValue(of(null));

      fixture.componentRef.setInput('content', mockContent);
      fixture.detectChanges();
      fixture.componentRef.setInput('content', { ...mockContent, id: 'next-lesson' });
      fixture.detectChanges();
      slow.next({ relationships: [{ type: 'TEACHES', target: 'bar' }] });
      fixture.detectChanges();

      expect(
        fixture.nativeElement.querySelector('[data-testid="lesson-relationships-panel"]')
      ).toBeNull();
    });

    it('does not render the panel when there are no relationships', fakeAsync(() => {
      const eprResolverSpy = TestBed.inject(LAMAD_EPR_RESOLVER);
      (eprResolverSpy.resolveEprHead as Mock).mockReturnValue(
        of({
          version: 1,
          id: 'test-concept',
          content: 'bafk-test',
          lamad: { title: 'Test', contentType: 'concept' },
          shefa: {},
          qahal: {},
          relationships: [],
        })
      );

      component.content = mockContent;
      component.ngOnChanges({
        content: {
          currentValue: mockContent,
          previousValue: undefined,
          firstChange: true,
          isFirstChange: () => true,
        },
      });
      fixture.detectChanges();
      tick();
      fixture.detectChanges();

      const panel = fixture.nativeElement.querySelector(
        '[data-testid="lesson-relationships-panel"]'
      );
      expect(panel).toBeNull();
    }));
  });
});
