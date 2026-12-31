import {
  ChangeDetectionStrategy,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  DestroyRef,
  OnInit,
  computed,
  inject,
  signal,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

// @coverage: 95.8% (2026-02-24)

import { eprToUniversalHref } from '@elohim/service';
import { catchError, map, of, startWith, Subject, switchMap, type Observable } from 'rxjs';

import { SearchService } from '../../services/search.service';
import { isTestRecord } from '../../services/test-record';
import { getContentTypeIcon } from '../../utils/content-icons';

import type { SearchProvenance, SearchResult, SearchResults } from '../../models/search.model';
import type { IconName } from 'elohim-core/icons';

type Answer =
  | { status: 'not-asked' | 'searching' | 'failed' }
  | { status: 'answered'; results: SearchResults };

/**
 * Search, at /lamad/search. The address holds the question, so an answer can be
 * linked to, reloaded and stepped back from. The peer ranks; this page shows its
 * order and says when no answer came, which is not the same as no match.
 */
@Component({
  selector: 'app-search',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink],
  templateUrl: './search.component.html',
  styleUrls: ['./search.component.css'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SearchComponent implements OnInit {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly searchService = inject(SearchService);
  private readonly destroyRef = inject(DestroyRef);
  private readonly ask$ = new Subject<string>();

  /** The question the page is answering, as the address gives it. */
  readonly query = signal('');
  readonly answer = signal<Answer>({ status: 'not-asked' });
  readonly showTestRecords = signal(false);

  private readonly found = computed<SearchResult[]>(() => {
    const answer = this.answer();
    return answer.status === 'answered' ? answer.results.results : [];
  });

  readonly provenance = computed<SearchProvenance | null>(() => {
    const answer = this.answer();
    return answer.status === 'answered' ? (answer.results.provenance ?? null) : null;
  });

  readonly testRecordCount = computed(() => this.found().filter(isTestRecord).length);
  readonly results = computed(() =>
    this.showTestRecords() ? this.found() : this.found().filter(result => !isTestRecord(result))
  );

  readonly countWords = computed(() => {
    const count = this.results().length;
    // The peer answers with its best few and says when it held more back.
    const more = (this.provenance()?.omissions.length ?? 0) > 0;
    if (count === 1) return '1 result';
    return more ? `The ${count} best matches` : `${count} results`;
  });

  readonly panel = computed(() => {
    const answer = this.answer();
    if (answer.status === 'not-asked') {
      return {
        state: 'empty',
        heading: 'What would you like to learn about?',
        words: 'Type a word or two, such as trust or governance.',
      };
    }
    if (answer.status === 'searching') {
      return { state: 'loading', heading: `Searching for “${this.query()}”`, words: '' };
    }
    const provenance = this.provenance();
    if (answer.status === 'failed' || provenance?.foldState === 'unreachable') {
      return {
        state: 'could-not-load',
        heading: "We couldn't load the search results",
        words: 'That does not mean there is nothing to find.',
      };
    }
    if (provenance?.foldState === 'absent') {
      return {
        state: 'could-not-load',
        heading: 'Search is not ready yet',
        words: 'The list it searches has not been built on this peer, so nothing was searched.',
      };
    }
    if (provenance && !provenance.rankingKnown) {
      return {
        state: 'empty',
        heading: 'Those words are too short to search for',
        words: 'Try a longer word.',
      };
    }
    return {
      state: 'empty',
      heading: `Nothing found for “${this.query()}”`,
      words: 'Try another word, or look through the learning paths.',
    };
  });

  ngOnInit(): void {
    this.ask$
      .pipe(
        switchMap(text => this.read(text)),
        takeUntilDestroyed(this.destroyRef)
      )
      .subscribe(answer => this.answer.set(answer));

    this.route.queryParams.pipe(takeUntilDestroyed(this.destroyRef)).subscribe(params => {
      const asked = typeof params['q'] === 'string' ? params['q'].trim() : '';
      this.query.set(asked);
      this.showTestRecords.set(false);
      this.ask$.next(asked);
    });
  }

  submit(event: Event, text: string): void {
    event.preventDefault();
    const asked = text.trim();
    if (!asked) return;
    if (asked === this.query()) this.retry();
    else void this.router.navigate(['/search'], { queryParams: { q: asked } });
  }

  retry(): void {
    this.ask$.next(this.query());
  }

  /** In-bundle commands for path results; null for cross-bundle content (§12.3). */
  getNodeCommands(result: SearchResult): string[] | null {
    return result.contentType === 'path' ? ['/path', result.id] : null;
  }

  /** Universal address for cross-bundle content results. */
  getNodeHref(result: SearchResult): string {
    return eprToUniversalHref({ id: result.id, tier: 'head' });
  }

  getNodeTypeIcon(type: string): IconName {
    return getContentTypeIcon(type);
  }

  /** "book-chapter" as "Book chapter". */
  typeWords(type: string): string {
    const words = type.replace(/[-_]/g, ' ');
    return words.charAt(0).toUpperCase() + words.slice(1);
  }

  private read(text: string): Observable<Answer> {
    if (!text) return of({ status: 'not-asked' });
    return this.searchService.search({ text }).pipe(
      map((results): Answer => ({ status: 'answered', results })),
      catchError(() => of<Answer>({ status: 'failed' })),
      startWith<Answer>({ status: 'searching' })
    );
  }
}
