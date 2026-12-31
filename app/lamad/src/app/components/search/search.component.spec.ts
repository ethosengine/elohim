import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, provideRouter, Router } from '@angular/router';

import { NEVER, of, Subject, throwError } from 'rxjs';
import { vi, type Mock } from 'vitest';

import { SearchResult } from '../../models/search.model';
import { SearchService } from '../../services/search.service';

import { SearchComponent } from './search.component';

const result = (over: Partial<SearchResult>): SearchResult =>
  ({
    id: 'r1',
    title: 'Result 1',
    description: 'First',
    contentType: 'epic',
    tags: [],
    ...over,
  }) as SearchResult;

const provenance = {
  recipeCid: 'bafyreianswerrecipecid',
  rankingKnown: true,
  foldState: 'present',
  unresolved: [],
  omissions: [],
};

describe('SearchComponent', () => {
  let fixture: ComponentFixture<SearchComponent>;
  let search: Mock;
  let params: Subject<Record<string, string>>;

  const page = (): HTMLElement => fixture.nativeElement as HTMLElement;
  const all = (testid: string): HTMLElement[] =>
    Array.from(page().querySelectorAll<HTMLElement>(`[data-testid="${testid}"]`));
  const panel = (): HTMLElement | null => page().querySelector('elohim-state-panel');

  beforeEach(() => {
    params = new Subject();
    search = vi.fn(() => of({ results: [result({})], provenance }));
    TestBed.configureTestingModule({
      imports: [SearchComponent],
      providers: [
        provideRouter([]),
        { provide: ActivatedRoute, useValue: { queryParams: params } },
        { provide: SearchService, useValue: { search } },
      ],
    });
    fixture = TestBed.createComponent(SearchComponent);
    fixture.detectChanges();
  });

  function open(q?: string): void {
    params.next(q === undefined ? {} : { q });
    fixture.detectChanges();
  }

  it('answers the question in the address', () => {
    open('trust');
    expect(search).toHaveBeenCalledWith({ text: 'trust' });
    expect(page().querySelector<HTMLInputElement>('#search-box')?.value).toBe('trust');
    expect(all('result-card')).toHaveLength(1);
    expect(page().querySelector('h2')?.textContent).toContain('1 result');
  });

  it('asks nothing until there is something to ask', () => {
    open();
    open('   ');
    expect(search).not.toHaveBeenCalled();
    expect(panel()?.getAttribute('state')).toBe('empty');
  });

  it('puts a new question in the address, so it can be shared and stepped back from', () => {
    const navigate = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    open('trust');
    page().querySelector<HTMLInputElement>('#search-box')!.value = 'care';
    page()
      .querySelector('form')!
      .dispatchEvent(new Event('submit', { cancelable: true }));
    expect(navigate).toHaveBeenCalledWith(['/search'], { queryParams: { q: 'care' } });
  });

  it('never reads "no answer came" as "nothing found"', () => {
    for (const reply of [
      () => of({ results: [], provenance: { ...provenance, foldState: 'unreachable' } }),
      () => throwError(() => new Error('offline')),
    ]) {
      search.mockImplementation(reply);
      open('trust');
      expect(panel()?.getAttribute('state')).toBe('could-not-load');
      expect(panel()?.textContent).not.toContain('Nothing found');
    }

    search.mockReturnValue(of({ results: [], provenance }));
    panel()!.dispatchEvent(new Event('retry'));
    fixture.detectChanges();
    expect(panel()?.getAttribute('state')).toBe('empty');
    expect(panel()?.textContent).toContain('Nothing found');
  });

  it('says it is searching while it waits', () => {
    search.mockReturnValue(NEVER);
    open('trust');
    expect(panel()?.getAttribute('state')).toBe('loading');
  });

  it('says what the answer left out, and that the order is unknown when it is', () => {
    search.mockReturnValue(
      of({
        results: [result({}), result({ id: 'r2' })],
        provenance: { ...provenance, omissions: ['some matches were withheld by reach'] },
      })
    );
    open('trust');
    expect(page().querySelector('h2')?.textContent).toContain('The 2 best matches');
    expect(all('search-provenance')[0].textContent).toContain('bafyreianswerrecipecid');
    expect(all('search-provenance')[0].textContent).toContain('withheld by reach');

    search.mockReturnValue(
      of({ results: [], provenance: { ...provenance, rankingKnown: false, foldState: 'absent' } })
    );
    open('care');
    expect(all('search-provenance')[0].textContent).toContain('No order was worked out');
  });

  it('counts the automated test records it leaves out, and shows them when asked', () => {
    search.mockReturnValue(
      of({ results: [result({}), result({ id: 'e2e-lesson-1', tags: ['e2e'] })], provenance })
    );
    open('lesson');
    expect(all('result-card')).toHaveLength(1);
    const note = all('search-test-records')[0];
    expect(note.textContent).toContain('1 record left by automated tests is not shown');
    note.querySelector('button')!.click();
    fixture.detectChanges();
    expect(all('result-card')).toHaveLength(2);
  });

  it('leads a path to its page here and everything else to its universal address', () => {
    search.mockReturnValue(
      of({
        results: [result({ id: 'p', contentType: 'path' }), result({ id: 'has space' })],
        provenance,
      })
    );
    open('trust');
    expect(all('result-card').map(a => a.getAttribute('href'))).toEqual([
      '/path/p',
      '/epr/has%20space',
    ]);
  });

  it('asks again when the same question is sent, and nothing when the box is empty', () => {
    const navigate = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    const send = (words: string): void => {
      page().querySelector<HTMLInputElement>('#search-box')!.value = words;
      page()
        .querySelector('form')!
        .dispatchEvent(new Event('submit', { cancelable: true }));
    };
    open('trust');
    send('  ');
    expect(search).toHaveBeenCalledTimes(1);
    send('trust');
    expect(search).toHaveBeenCalledTimes(2);
    expect(navigate).not.toHaveBeenCalled();
  });

  it('never shows a late answer to an earlier question', () => {
    const slow = new Subject();
    search.mockReturnValueOnce(slow);
    open('trust');
    open('care');
    slow.next({ results: [result({ title: 'Too late' })], provenance });
    fixture.detectChanges();
    expect(all('result-card').map(a => a.textContent?.trim())).toEqual(['Result 1']);
  });

  it('says why nothing was searched, instead of that nothing was found', () => {
    search.mockReturnValue(of({ results: [], provenance: { ...provenance, foldState: 'absent' } }));
    open('trust');
    expect(panel()?.textContent).toContain('Search is not ready yet');

    search.mockReturnValue(of({ results: [], provenance: { ...provenance, rankingKnown: false } }));
    open('of');
    expect(panel()?.textContent).toContain('too short to search for');
  });

  it('says in words what kind of thing each result is', () => {
    search.mockReturnValue(
      of({ results: [result({ contentType: 'book-chapter' as never })], provenance })
    );
    open('trust');
    expect(page().querySelector('.result-type')?.textContent?.trim()).toBe('Book chapter');
  });
});
