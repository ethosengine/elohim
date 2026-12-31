import { ComponentFixture, TestBed, fakeAsync, tick } from '@angular/core/testing';
import { SearchComponent } from './search.component';
import { ActivatedRoute } from '@angular/router';
import { provideHttpClient } from '@angular/common/http';
import { of, throwError, Subject, delay } from 'rxjs';
import { SearchService } from '../../services/search.service';
import { SearchResult } from '../../models/search.model';
import { vi, Mock } from 'vitest';

describe('SearchComponent', () => {
  let component: SearchComponent;
  let fixture: ComponentFixture<SearchComponent>;
  let searchServiceSpy: any;
  let queryParamsSubject: Subject<any>;

  const mockSearchResults = [
    {
      id: 'result-1',
      title: 'Result 1',
      description: 'First result',
      contentType: 'epic',
      tags: ['tag1', 'tag2'],
    },
    {
      id: 'result-2',
      title: 'Result 2',
      description: 'Second result',
      contentType: 'feature',
      tags: ['tag3'],
    },
  ] as SearchResult[];

  /** The provenance line the peer's answer carries (plan Lane S, ruling R-S6). */
  const mockProvenance = {
    recipeCid: 'bafyreianswerrecipecid0000000000000000000000000000000000',
    rankingKnown: true,
    foldState: 'present' as const,
    unresolved: [],
  };

  beforeEach(async () => {
    queryParamsSubject = new Subject();

    const searchSpyObj = {
      search: vi.fn(),
    };

    await TestBed.configureTestingModule({
      imports: [SearchComponent],
      providers: [
        provideHttpClient(),
        {
          provide: ActivatedRoute,
          useValue: {
            queryParams: queryParamsSubject.asObservable(),
          },
        },
        { provide: SearchService, useValue: searchSpyObj },
      ],
    }).compileComponents();

    searchServiceSpy = TestBed.inject(SearchService) as { [K in keyof SearchService]?: Mock };

    // Default spy return - use 'as any' to avoid full interface implementation in test
    searchServiceSpy.search.mockReturnValue(
      of({ results: mockSearchResults, provenance: mockProvenance } as any)
    );

    fixture = TestBed.createComponent(SearchComponent);
    component = fixture.componentInstance;
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  describe('initialization', () => {
    it('should perform search if query param is present', fakeAsync(() => {
      fixture.detectChanges();
      queryParamsSubject.next({ q: 'test query' });
      tick();

      expect(component.query).toBe('test query');
      expect(searchServiceSpy.search).toHaveBeenCalledWith({ text: 'test query' });
      expect(component.hasSearched).toBe(true);
    }));

    it('should not search if query param is empty', fakeAsync(() => {
      fixture.detectChanges();
      queryParamsSubject.next({ q: '' });
      tick();

      expect(searchServiceSpy.search).not.toHaveBeenCalled();
    }));

    it('should not search if no query param', fakeAsync(() => {
      fixture.detectChanges();
      queryParamsSubject.next({});
      tick();

      expect(searchServiceSpy.search).not.toHaveBeenCalled();
    }));
  });

  describe('performSearch', () => {
    beforeEach(() => {
      fixture.detectChanges();
    });

    it('should perform search with current query', fakeAsync(() => {
      component.query = 'test search';
      component.performSearch();
      tick();

      expect(searchServiceSpy.search).toHaveBeenCalledWith({ text: 'test search' });
      expect(component.results).toEqual(mockSearchResults);
      expect(component.hasSearched).toBe(true);
      expect(component.isLoading).toBe(false);
    }));

    it('should not search if query is empty', () => {
      component.query = '';
      component.performSearch();

      expect(searchServiceSpy.search).not.toHaveBeenCalled();
    });

    it('should not search if query is whitespace only', () => {
      component.query = '   ';
      component.performSearch();

      expect(searchServiceSpy.search).not.toHaveBeenCalled();
    });

    it('should handle search error', fakeAsync(() => {
      searchServiceSpy.search.mockReturnValue(throwError(() => new Error('Search failed')));
      component.query = 'test';
      component.performSearch();
      tick();

      expect(component.results).toEqual([]);
      expect(component.isLoading).toBe(false);
    }));

    it('should set isLoading during search', fakeAsync(() => {
      // Use delayed observable to test isLoading state
      searchServiceSpy.search.mockReturnValue(
        of({ results: mockSearchResults } as any).pipe(delay(100))
      );

      component.query = 'test';
      component.performSearch();

      expect(component.isLoading).toBe(true);
      tick(100);
      expect(component.isLoading).toBe(false);
    }));
  });

  describe('getNodeCommands / getNodeHref', () => {
    const contentResult = {
      id: 'test-id',
      title: 'Test',
      description: 'Desc',
      contentType: 'epic',
      tags: [],
    } as unknown as SearchResult;

    const pathResult = {
      id: 'path-id',
      title: 'A Path',
      description: 'Desc',
      contentType: 'path',
      tags: [],
    } as unknown as SearchResult;

    it('should return null commands for cross-bundle content', () => {
      expect(component.getNodeCommands(contentResult)).toBeNull();
    });

    it('should return universal /epr href for cross-bundle content', () => {
      expect(component.getNodeHref(contentResult)).toBe('/epr/test-id');
    });

    it('should URI-encode non-slug ids in the universal href', () => {
      const spaced = { ...contentResult, id: 'has space' } as unknown as SearchResult;
      expect(component.getNodeHref(spaced)).toBe('/epr/has%20space');
    });

    it('should return in-bundle commands for path results', () => {
      expect(component.getNodeCommands(pathResult)).toEqual(['/path', 'path-id']);
    });
  });

  describe('getNodeTypeIcon', () => {
    it('should return correct icon for epic', () => {
      expect(component.getNodeTypeIcon('epic')).toBe('auto_stories');
    });

    it('should return correct icon for feature', () => {
      expect(component.getNodeTypeIcon('feature')).toBe('checklist');
    });

    it('should return correct icon for scenario', () => {
      expect(component.getNodeTypeIcon('scenario')).toBe('checklist');
    });

    it('should return default icon for unknown type', () => {
      expect(component.getNodeTypeIcon('unknown')).toBe('description');
    });
  });

  describe('template', () => {
    // No shared beforeEach detectChanges() here: the results-bearing tests set
    // component.query and call performSearch() (both plain synchronous calls,
    // no ngOnInit dependency) BEFORE their own single detectChanges() call.
    // Rendering the '' baseline first (via a shared beforeEach) and THEN
    // mutating query trips NG0100 under ChangeDetectionStrategy.Eager
    // (Angular 22) once the two-way-bound query value actually changes.

    it('should display search input', () => {
      fixture.detectChanges();
      const input = fixture.nativeElement.querySelector('.search-input');
      expect(input).toBeTruthy();
    });

    it('should display search button', () => {
      fixture.detectChanges();
      const button = fixture.nativeElement.querySelector('.search-btn');
      expect(button).toBeTruthy();
    });

    it('should show results count after search', fakeAsync(() => {
      component.query = 'test';
      component.performSearch();
      fixture.detectChanges();
      tick();

      const resultsSection = fixture.nativeElement.querySelector('.results-section');
      expect(resultsSection).toBeTruthy();
      expect(resultsSection.textContent).toContain('Results (2)');
    }));

    it('should show no results message when empty', fakeAsync(() => {
      searchServiceSpy.search.mockReturnValue(of({ results: [] } as any));
      component.query = 'nonexistent';
      component.performSearch();
      fixture.detectChanges();
      tick();

      const noResults = fixture.nativeElement.querySelector('.no-results');
      expect(noResults).toBeTruthy();
      expect(noResults.textContent).toContain('No results found');
    }));

    it('should display result cards', fakeAsync(() => {
      component.query = 'test';
      component.performSearch();
      fixture.detectChanges();
      tick();

      const resultCards = fixture.nativeElement.querySelectorAll('.result-card');
      expect(resultCards.length).toBe(2);
    }));

    it('should display tags on result cards', fakeAsync(() => {
      component.query = 'test';
      component.performSearch();
      fixture.detectChanges();
      tick();

      const tags = fixture.nativeElement.querySelectorAll('.tag');
      expect(tags.length).toBeGreaterThan(0);
    }));

    it('renders_search_provenance_testid_after_a_search', fakeAsync(() => {
      component.query = 'governance';
      component.performSearch();
      fixture.detectChanges();
      tick();

      const line = fixture.nativeElement.querySelector('[data-testid="search-provenance"]');
      expect(line).toBeTruthy();
      const text = line.textContent.replaceAll(/\s+/g, ' ').trim();
      expect(text).toContain('recipe bafyreianswer');
      expect(text).toContain('ranking known');
      expect(text).toContain('fold present');
    }));

    it('provenance_says_unknown_when_rankingKnown_false', fakeAsync(() => {
      searchServiceSpy.search.mockReturnValue(
        of({
          results: [],
          provenance: {
            recipeCid: 'bafyreianswerrecipecid0000000000000000000000000000000000',
            rankingKnown: false,
            foldState: 'absent',
            unresolved: [],
          },
        } as any)
      );
      component.query = 'governance';
      component.performSearch();
      fixture.detectChanges();
      tick();

      const line = fixture.nativeElement.querySelector('[data-testid="search-provenance"]');
      expect(line).toBeTruthy();
      const text = line.textContent.replaceAll(/\s+/g, ' ').trim();
      expect(text).toContain('ranking unknown');
      expect(text).toContain('fold absent');
    }));
  });
});
