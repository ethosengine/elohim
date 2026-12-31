/**
 * PresenceListComponent - List and manage contributor presences.
 *
 * Features:
 * - Find by name, and filter by state (all, unclaimed, stewarded, claimed)
 * - Begin stewardship of unclaimed presences
 *
 * Adding someone has a page of its own (create-presence).
 */

import 'elohim-core/register';

import { DecimalPipe } from '@angular/common';
import {
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  ElementRef,
  Injector,
  OnInit,
  afterNextRender,
  computed,
  inject,
  signal,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router, RouterModule } from '@angular/router';

// @coverage: 38.3% (2026-02-24)

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { failureKind } from '@app/elohim/utils/request-failure';

import { PRESENCE_LIFECYCLE } from '../../interfaces';
import {
  PresenceStates,
  type ContributorPresenceView,
  type PresenceState,
} from '../../models/presence.model';

type FilterState = 'all' | PresenceState;

/** What came of pressing a card's button, said on that card. */
interface Outcome {
  presenceId: string;
  worked: boolean;
  words: string;
}

/** How many cards a page of the list holds, and how many each "Show more" adds. */
const PAGE = 24;

/** What to say when the person arrives from adding someone. */
function addedMessage(router: Router): string | null {
  const name: unknown = router.currentNavigation()?.extras.state?.['added'];
  return typeof name === 'string' ? `${name} is now credited here.` : null;
}

@Component({
  selector: 'app-presence-list',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DecimalPipe, FormsModule, RouterModule],
  templateUrl: './presence-list.component.html',
  styleUrl: '../identity-page.css',
  styles: `
    .finder {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(100%, 14rem), 1fr));
      gap: var(--el-space-sm);
      max-inline-size: 40rem;
    }

    .note {
      display: -webkit-box;
      overflow: hidden;
      -webkit-box-orient: vertical;
      -webkit-line-clamp: 3;
    }

    .actions {
      align-self: end;
    }

    /* Not 'disabled', which would drop the keyboard's place while the answer is awaited. */
    .button[aria-disabled='true'] {
      border-color: var(--el-border);
      background: var(--el-surface-2);
      color: var(--el-text-muted);
      cursor: default;
    }
  `,
})
export class PresenceListComponent implements OnInit {
  private readonly presenceService = inject(PRESENCE_LIFECYCLE);
  private readonly me = inject(SignedInPersonService);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly injector = inject(Injector);

  // ==========================================================================
  // Component State
  // ==========================================================================

  readonly filter = signal<FilterState>('all');
  readonly isLoading = signal(true);
  readonly loadFailed = signal(false);
  readonly search = signal('');
  private readonly shown = signal(PAGE);
  readonly actionInProgress = signal<string | null>(null);
  readonly outcome = signal<Outcome | null>(null);
  readonly added = addedMessage(inject(Router));
  readonly myStewardedPresences = signal<ContributorPresenceView[]>([]);
  readonly mineFailed = signal(false);

  /** The server answers with at most this many records at a time. */
  readonly pageLimit = 100;
  readonly isCutShort = signal(false);

  // ==========================================================================
  // Identity Signals
  // ==========================================================================

  readonly isSignedIn = this.me.isSignedIn;

  // ==========================================================================
  // Local State
  // ==========================================================================

  /** All loaded presences */
  private readonly allPresencesSignal = signal<ContributorPresenceView[]>([]);

  // ==========================================================================
  // Computed
  // ==========================================================================

  /** Filtered presences based on current filter */
  readonly filteredPresences = computed(() => {
    const all = this.allPresencesSignal();
    const currentFilter = this.filter();
    // A card that has just changed state stays until the person looks elsewhere,
    // or the answer to their press would leave with it.
    const justPressed = this.outcome()?.presenceId;

    const wanted = this.search().trim().toLocaleLowerCase();
    return all.filter(
      p =>
        (currentFilter === 'all' || p.presenceState === currentFilter || p.id === justPressed) &&
        p.displayName.toLocaleLowerCase().includes(wanted)
    );
  });

  /** The part of the list that is on the page now. */
  readonly shownPresences = computed(() => this.filteredPresences().slice(0, this.shown()));

  /** The state to show in place of the list, or null when there is a list. */
  readonly panel = computed(() => {
    if (this.isLoading()) return 'loading' as const;
    if (this.loadFailed()) return 'could-not-load' as const;
    return this.allPresencesSignal().length === 0 ? ('empty' as const) : null;
  });

  /** Count by state for filter badges */
  readonly stateCounts = computed(() => {
    const all = this.allPresencesSignal();
    const inState = (state: PresenceState) => all.filter(p => p.presenceState === state).length;
    return {
      all: all.length,
      unclaimed: inState('unclaimed'),
      stewarded: inState('stewarded'),
      claiming: inState('claiming'),
      claimed: inState('claimed'),
    };
  });

  /** Filter options */
  readonly filterOptions: { value: FilterState; label: string }[] = [
    { value: 'all', label: 'Everyone' },
    { value: 'unclaimed', label: 'Not here yet' },
    { value: 'stewarded', label: 'Looked after' },
    { value: 'claiming', label: 'Being confirmed' },
    { value: 'claimed', label: 'Joined' },
  ];

  // ==========================================================================
  // Lifecycle
  // ==========================================================================

  ngOnInit(): void {
    this.load();
  }

  // ==========================================================================
  // Data Loading
  // ==========================================================================

  /** Read everything the page shows; also what "Try again" does. */
  load(): void {
    void this.loadPresences();
    void this.loadMyStewardedPresences();
  }

  /**
   * Load all presences.
   */
  async loadPresences(): Promise<void> {
    this.isLoading.set(true);
    this.loadFailed.set(false);
    try {
      // Load presences by each state and combine
      const answers = await Promise.all(
        Object.values(PresenceStates).map(async state =>
          this.presenceService.getPresencesByState(state)
        )
      );

      // One record each, whatever the answers have in common.
      this.isCutShort.set(answers.some(a => a.length >= this.pageLimit));
      this.allPresencesSignal.set([...new Map(answers.flat().map(p => [p.id, p])).values()]);
    } catch (error) {
      console.error('[PresenceList] Failed to load presences:', error);
      this.loadFailed.set(true);
    } finally {
      this.isLoading.set(false);
    }
  }

  /**
   * Load presences I'm stewarding.
   */
  async loadMyStewardedPresences(): Promise<void> {
    if (!this.isSignedIn()) return;

    this.mineFailed.set(false);
    try {
      const stewarded = await this.presenceService.getMyStewardedPresences();
      this.myStewardedPresences.set(stewarded);
    } catch (error) {
      // The list still stands without it, so only this part says it could not be read.
      console.warn('[PresenceList] Failed to load what you look after:', error);
      this.mineFailed.set(true);
    }
  }

  // ==========================================================================
  // Filter Actions
  // ==========================================================================

  /**
   * Set the current filter.
   */
  setFilter(newFilter: FilterState): void {
    this.filter.set(newFilter);
    this.outcome.set(null);
    this.shown.set(PAGE);
  }

  setSearch(text: string): void {
    this.search.set(text);
    this.outcome.set(null);
    this.shown.set(PAGE);
  }

  showMore(): void {
    this.shown.update(count => count + PAGE);
  }

  // ==========================================================================
  // Stewardship Actions
  // ==========================================================================

  /**
   * Begin stewarding an unclaimed presence.
   */
  async beginStewardship(presence: ContributorPresenceView): Promise<void> {
    if (this.actionInProgress() !== null) return;

    this.actionInProgress.set(presence.id);
    this.outcome.set(null);

    try {
      const changed = await this.presenceService.beginStewardship(presence.id);
      // Only this record changed, so the list stays where the person left it.
      this.allPresencesSignal.update(all => all.map(p => (p.id === changed.id ? changed : p)));
      this.myStewardedPresences.update(mine => [...mine.filter(p => p.id !== changed.id), changed]);
      this.outcome.set({
        presenceId: presence.id,
        worked: true,
        words: `You now look after ${presence.displayName}.`,
      });
      // The button that was pressed is gone; without this the keyboard goes back to the top.
      afterNextRender(
        () => this.host.nativeElement.querySelector<HTMLElement>('[data-outcome]')?.focus(),
        { injector: this.injector }
      );
    } catch (error) {
      console.error('[PresenceList] Failed to begin stewardship:', error);
      this.outcome.set({
        presenceId: presence.id,
        worked: false,
        words: this.whyNot(error, presence.displayName),
      });
    } finally {
      this.actionInProgress.set(null);
    }
  }

  private whyNot(error: unknown, name: string): string {
    switch (failureKind(error)) {
      case 'not-signed-in':
        return `Your sign-in has ended. Sign in again to look after ${name}.`;
      case 'not-permitted':
        return `Looking after ${name} is not open to you.`;
      default:
        return `We could not record that you look after ${name}. Try again in a moment.`;
    }
  }

  /**
   * Check if current user is the steward of a presence.
   */
  isMyStewarded(presence: ContributorPresenceView): boolean {
    return presence.stewardId !== null && presence.stewardId === this.me.humanId();
  }

  // ==========================================================================
  // Display Helpers
  // ==========================================================================

  /** What a state means, in words for the person. */
  getStateLabel(state: PresenceState): string {
    return this.filterOptions.find(option => option.value === state)?.label ?? state;
  }

  /**
   * Format date for display.
   */
  formatDate(dateString: string | undefined | null): string {
    if (!dateString) return '';
    try {
      return new Date(dateString).toLocaleDateString(undefined, {
        year: 'numeric',
        month: 'short',
        day: 'numeric',
      });
    } catch {
      return dateString;
    }
  }
}
