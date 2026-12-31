import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { of, throwError } from 'rxjs';
import { LamadHomeComponent } from './lamad-home.component';
import { PathService } from '../../services/path.service';
import { PathFilterService } from '../../services/path-filter.service';
import { LAMAD_PROFILE, LAMAD_IDENTITY } from '../../interfaces/cross-pillar.interface';
import { LAMAD_AGENT, type ILamadAgent } from '../../interfaces/agent.interface';
import { PathIndex, PathIndexEntry } from '../../models/learning-path.model';
import { vi, Mock } from 'vitest';

describe('LamadHomeComponent', () => {
  let component: LamadHomeComponent;
  let fixture: ComponentFixture<LamadHomeComponent>;
  let pathService: any;
  let pathFilterService: any;
  let profileService: any;
  let agentService: any;
  let identityService: any;

  const mockPaths: PathIndexEntry[] = [
    {
      id: 'elohim-protocol',
      title: 'Elohim Protocol',
      description: 'Learn the Elohim Protocol',
      difficulty: 'beginner',
      estimatedDuration: '2 hours',
      stepCount: 5,
      tags: ['protocol', 'intro'],
    },
    {
      id: 'learning-platform',
      title: 'Learning Platform',
      description: 'Understanding Lamad',
      difficulty: 'intermediate',
      estimatedDuration: '1 hour',
      stepCount: 3,
      tags: ['learning', 'platform'],
    },
  ];

  const mockPathIndex: PathIndex = {
    lastUpdated: '2025-01-01T00:00:00.000Z',
    totalCount: 2,
    paths: mockPaths,
  };

  beforeEach(async () => {
    const pathServiceSpy = { listPaths: vi.fn() };
    const pathFilterServiceSpy = { getFeaturedPaths: vi.fn() };
    const profileServiceSpy = { getCurrentFocus: vi.fn() };
    const agentServiceSpy = { getCurrentAgentId: vi.fn(), getAgentProgress: vi.fn() };
    const identityServiceSpy = { mode: vi.fn() };
    // mode() returns 'anonymous' by default (unauthenticated)
    identityServiceSpy.mode.mockReturnValue('anonymous');

    await TestBed.configureTestingModule({
      imports: [LamadHomeComponent],
      providers: [
        { provide: PathService, useValue: pathServiceSpy },
        { provide: PathFilterService, useValue: pathFilterServiceSpy },
        provideRouter([]),
        { provide: LAMAD_PROFILE, useValue: profileServiceSpy },
        { provide: LAMAD_AGENT, useValue: agentServiceSpy },
        { provide: LAMAD_IDENTITY, useValue: identityServiceSpy },
      ],
    }).compileComponents();

    pathService = TestBed.inject(PathService) as { [K in keyof PathService]?: Mock };
    pathFilterService = TestBed.inject(PathFilterService) as {
      [K in keyof PathFilterService]?: Mock;
    };
    profileService = TestBed.inject(LAMAD_PROFILE) as { [key: string]: Mock };
    agentService = TestBed.inject(LAMAD_AGENT) as { [key: string]: Mock };
    identityService = TestBed.inject(LAMAD_IDENTITY) as { [key: string]: Mock };

    pathService.listPaths.mockReturnValue(of(mockPathIndex));
    pathFilterService.getFeaturedPaths.mockImplementation((paths: PathIndexEntry[]) => paths);
    profileService.getCurrentFocus.mockReturnValue(of([]));
    agentService.getCurrentAgentId.mockReturnValue('test-agent');
    agentService.getAgentProgress.mockReturnValue(of([]));

    fixture = TestBed.createComponent(LamadHomeComponent);
    component = fixture.componentInstance;
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  it('should load paths on init', () => {
    fixture.detectChanges();

    expect(pathService.listPaths).toHaveBeenCalled();
    expect(component.isLoading).toBe(false);
  });

  it('should set featured path to elohim-protocol if available', () => {
    fixture.detectChanges();

    expect(component.featuredPath?.id).toBe('elohim-protocol');
  });

  it('offers the featured path once, with a way into its first step', () => {
    fixture.detectChanges();

    const page: HTMLElement = fixture.nativeElement;
    const begin = page.querySelector<HTMLAnchorElement>('[data-testid="home-featured-begin"]');
    expect(begin?.getAttribute('href')).toBe('/path/elohim-protocol/step/0');
    const cards = page.querySelectorAll('[data-testid="home-path-grid"] h3');
    expect(Array.from(cards, card => card.textContent)).toEqual(['Learning Platform']);
  });

  it('says there are none only when the answer was none', () => {
    pathService.listPaths.mockReturnValue(
      of({ lastUpdated: '2025-01-01T00:00:00.000Z', totalCount: 0, paths: [] })
    );
    fixture.detectChanges();

    const page: HTMLElement = fixture.nativeElement;
    expect(page.querySelector('elohim-state-panel')?.getAttribute('state')).toBe('empty');
  });

  it('should set featured path to first path if elohim-protocol not found', () => {
    const pathsWithoutElohim: PathIndex = {
      lastUpdated: '2025-01-01T00:00:00.000Z',
      totalCount: 1,
      paths: [mockPaths[1]],
    };
    pathService.listPaths.mockReturnValue(of(pathsWithoutElohim));

    fixture.detectChanges();

    expect(component.featuredPath?.id).toBe('learning-platform');
  });

  it('should handle empty paths array', () => {
    pathService.listPaths.mockReturnValue(
      of({
        lastUpdated: '2025-01-01T00:00:00.000Z',
        totalCount: 0,
        paths: [],
      })
    );

    fixture.detectChanges();

    expect(component.paths.length).toBe(0);
    expect(component.featuredPath).toBeNull();
  });

  it('says when the paths failed to load, and reads again when asked', () => {
    pathService.listPaths.mockReturnValue(throwError(() => new Error('Network error')));
    fixture.detectChanges();

    const page: HTMLElement = fixture.nativeElement;
    const panel = page.querySelector('elohim-state-panel')!;
    expect(panel.getAttribute('state')).toBe('could-not-load');

    pathService.listPaths.mockReturnValue(of(mockPathIndex));
    panel.dispatchEvent(new Event('retry'));
    fixture.detectChanges();
    expect(page.querySelector('[data-testid="home-featured-begin"]')).not.toBeNull();
  });

  it('should cleanup on destroy', () => {
    fixture.detectChanges();

    vi.spyOn(component['destroy$'], 'next');
    vi.spyOn(component['destroy$'], 'complete');

    component.ngOnDestroy();

    expect(component['destroy$'].next).toHaveBeenCalled();
    expect(component['destroy$'].complete).toHaveBeenCalled();
  });

  it('should return null for getPathProgress when no progress exists', () => {
    expect(component.getPathProgress('non-existent-path')).toBeNull();
  });

  it('should return progress percentage from pathProgressMap', () => {
    component.pathProgressMap.set('test-path', 50);
    expect(component.getPathProgress('test-path')).toBe(50);
  });

  it('should populate pathProgressMap from agent progress', () => {
    // Set identity mode to 'hosted' so agent progress is fetched (requires network authentication)
    identityService.mode.mockReturnValue('hosted');

    const mockAgentProgress = [
      {
        agentId: 'test-agent',
        pathId: 'elohim-protocol',
        currentStepIndex: 2,
        completedStepIndices: [0, 1],
        startedAt: '2025-01-01T00:00:00.000Z',
        lastActivityAt: '2025-01-02T00:00:00.000Z',
        stepAffinity: {},
        stepNotes: {},
        reflectionResponses: {},
        attestationsEarned: [],
      },
      {
        agentId: 'test-agent',
        pathId: 'learning-platform',
        currentStepIndex: 3,
        completedStepIndices: [0, 1, 2],
        startedAt: '2025-01-01T00:00:00.000Z',
        lastActivityAt: '2025-01-03T00:00:00.000Z',
        completedAt: '2025-01-03T00:00:00.000Z',
        stepAffinity: {},
        stepNotes: {},
        reflectionResponses: {},
        attestationsEarned: [],
      },
    ];
    agentService.getAgentProgress.mockReturnValue(of(mockAgentProgress));

    fixture.detectChanges();

    // elohim-protocol has 5 steps, 2 completed = 40%
    expect(component.pathProgressMap.get('elohim-protocol')).toBe(40);
    // learning-platform is completed = 100%
    expect(component.pathProgressMap.get('learning-platform')).toBe(100);
  });

  it('leads someone signed in back to the step they were on last', () => {
    identityService.mode.mockReturnValue('hosted');
    const focus = (pathId: string, currentStepIndex: number, lastActiveAt: string): object => ({
      pathId,
      pathTitle: pathId,
      currentStepIndex,
      lastActiveAt,
    });
    profileService.getCurrentFocus.mockReturnValue(
      of([
        focus('elohim-protocol', 1, '2025-01-01T00:00:00.000Z'),
        focus('learning-platform', 2, '2025-03-01T00:00:00.000Z'),
      ])
    );
    fixture.detectChanges();

    const page: HTMLElement = fixture.nativeElement;
    expect(page.querySelector('[data-testid="home-resume-journey"]')?.getAttribute('href')).toBe(
      '/path/learning-platform/step/2'
    );
    expect(page.querySelector('[data-testid="home-featured-begin"]')).toBeNull();
    const cards = page.querySelectorAll('[data-testid="home-path-grid"] h3');
    expect(Array.from(cards, card => card.textContent)).toEqual(['Elohim Protocol']);
  });

  it('still lists the paths when what someone was doing could not be read', () => {
    identityService.mode.mockReturnValue('hosted');
    profileService.getCurrentFocus.mockReturnValue(throwError(() => new Error('offline')));
    agentService.getAgentProgress.mockReturnValue(throwError(() => new Error('offline')));
    fixture.detectChanges();

    const page: HTMLElement = fixture.nativeElement;
    expect(page.querySelector('[data-testid="home-featured-begin"]')).not.toBeNull();
  });

  it('shows a few paths first, and all of them when asked', () => {
    const many = Array.from({ length: 9 }, (_, i) => ({ ...mockPaths[1], id: `p${i}` }));
    pathService.listPaths.mockReturnValue(of({ ...mockPathIndex, paths: many }));
    pathFilterService.getFeaturedPaths.mockImplementation(
      (paths: PathIndexEntry[], limit: number) => paths.slice(0, limit)
    );
    fixture.detectChanges();

    const page: HTMLElement = fixture.nativeElement;
    const cards = (): number => page.querySelectorAll('.path-card').length;
    const toggle = page.querySelector<HTMLElement>('[data-testid="home-toggle-all-paths"]')!;
    expect(cards()).toBe(6);
    expect(toggle.textContent).toContain('Show all 8');
    toggle.click();
    fixture.detectChanges();
    expect(cards()).toBe(8);
  });
});
