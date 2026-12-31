/**
 * StewardshipDashboardComponent - View and manage content stewardship.
 *
 * Philosophy (from Manifesto Part IV-C):
 * "Content isn't ever owned by who might create it, it's stewarded by whoever
 * has the most relational connection to the content itself."
 *
 * Features:
 * - View content being stewarded with allocation ratios
 * - Recognition accumulated totals
 * - Pending disputes indicator
 */

import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component, OnInit, inject, signal, computed } from '@angular/core';
import { RouterModule } from '@angular/router';

// @coverage: 98.0% (2026-02-24)

import { DataLoaderService } from '@app/elohim/services/data-loader.service';
import { type GovernanceState } from '@app/lamad/models/stewardship-allocation.model';
import {
  StewardshipAllocationService,
  type StewardPortfolio,
} from '@app/lamad/services/stewardship-allocation.service';

import { IdentityService } from '../../services/identity.service';

import type { StewardshipAllocationView } from '@elohim/storage-client/generated';

/** Display-ready allocation with content info */
interface AllocationDisplay {
  allocation: StewardshipAllocationView;
  contentTitle: string;
  stateLabel: string;
  stateColor: string;
}

/** What stands in for a title we do not hold. An id is not a title. */
const NO_TITLE = 'Content whose title has not arrived';

const NOT_READ = 'It is still yours: we just could not reach the record of it.';

@Component({
  selector: 'app-stewardship-dashboard',
  standalone: true,
  imports: [RouterModule],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './stewardship-dashboard.component.html',
  styleUrl: '../identity-page.css',
})
export class StewardshipDashboardComponent implements OnInit {
  private readonly identityService = inject(IdentityService);
  private readonly stewardshipService = inject(StewardshipAllocationService);

  private readonly content = inject(DataLoaderService);

  // ===========================================================================
  // State
  // ===========================================================================

  readonly lamadHref = '/lamad'; // route-literal-ok: cross-bundle mount link, not a minted content link

  readonly isLoading = signal(true);
  readonly error = signal<string | null>(null);
  readonly portfolio = signal<StewardPortfolio | null>(null);
  readonly allocations = signal<AllocationDisplay[]>([]);

  // ===========================================================================
  // Computed State
  // ===========================================================================

  /** Human profile for display */
  readonly profile = computed(() => this.identityService.profile());

  /** Presence ID for the current user (if linked) */
  readonly presenceId = computed(() => {
    // The human's presence ID is typically derived from their identity
    // For bootstrap, we use a convention: human-id → presence-{human-id}
    const humanId = this.identityService.humanId();
    return humanId ?? null;
  });

  /** Total recognition accumulated */
  readonly totalRecognition = computed(() => {
    const p = this.portfolio();
    return p ? p.totalRecognition : 0;
  });

  /** Number of content pieces stewarded */
  readonly contentCount = computed(() => {
    const p = this.portfolio();
    return p ? p.contentCount : 0;
  });

  /** Number of active disputes */
  readonly disputeCount = computed(() => {
    const p = this.portfolio();
    return p ? p.activeDisputeCount : 0;
  });

  /** Whether user has any allocations */
  readonly hasAllocations = computed(() => this.allocations().length > 0);

  /** The state to show in place of the list, or null when there is a list. */
  readonly panel = computed(() => {
    if (this.isLoading()) return 'loading' as const;
    if (this.error() !== null) return 'could-not-load' as const;
    return this.hasAllocations() ? null : ('empty' as const);
  });

  // ===========================================================================
  // Lifecycle
  // ===========================================================================

  ngOnInit(): void {
    void this.loadPortfolio();
  }

  // ===========================================================================
  // Data Loading
  // ===========================================================================

  /**
   * Load the steward's portfolio.
   */
  loadPortfolio(): void {
    const presenceId = this.presenceId();
    if (!presenceId) {
      this.isLoading.set(false);
      this.error.set(NOT_READ);
      return;
    }

    this.isLoading.set(true);
    this.error.set(null);

    this.stewardshipService.getStewardPortfolio(presenceId).subscribe({
      next: portfolio => {
        this.portfolio.set(portfolio);
        this.allocations.set(portfolio.allocations.map(a => this.toAllocationDisplay(a)));
        this.isLoading.set(false);
        this.loadTitles(portfolio.allocations.map(a => a.contentId));
      },
      error: _err => {
        this.error.set(NOT_READ);
        this.isLoading.set(false);
      },
    });
  }

  /** Put each title in place of its stand-in, as far as the records hold one. */
  private loadTitles(contentIds: string[]): void {
    if (contentIds.length === 0) return;
    this.content.batchGetContent(contentIds).subscribe(nodes => {
      this.allocations.update(items =>
        items.map(item => {
          const node = nodes.get(item.allocation.contentId);
          return node && node.contentType !== 'placeholder'
            ? { ...item, contentTitle: node.title }
            : item;
        })
      );
    });
  }

  /**
   * Refresh portfolio data.
   */
  refresh(): void {
    void this.loadPortfolio();
  }

  // ===========================================================================
  // Display Helpers
  // ===========================================================================

  /**
   * Convert allocation to display format.
   */
  private toAllocationDisplay(allocation: StewardshipAllocationView): AllocationDisplay {
    return {
      allocation,
      contentTitle: NO_TITLE,
      stateLabel: this.getStateLabel(allocation.governanceState as GovernanceState),
      stateColor: this.getStateColor(allocation.governanceState as GovernanceState),
    };
  }

  /**
   * Get human-readable label for governance state.
   */
  private getStateLabel(state: GovernanceState): string {
    const labels: Record<GovernanceState, string> = {
      active: 'Active',
      disputed: 'Disputed',
      pending_review: 'Being looked at',
      superseded: 'Replaced by a newer share',
    };
    return labels[state] ?? state;
  }

  /**
   * Get color class for governance state.
   */
  private getStateColor(state: GovernanceState): string {
    const colors: Record<GovernanceState, string> = {
      active: 'green',
      disputed: 'orange',
      pending_review: 'blue',
      superseded: 'gray',
    };
    return colors[state] ?? 'gray';
  }

  /**
   * Format allocation ratio as percentage.
   */
  formatRatio(ratio: number): string {
    return `${Math.round(ratio * 100)}%`;
  }

  /**
   * Format recognition value for display.
   */
  formatRecognition(value: number): string {
    if (value >= 1000000) {
      return `${(value / 1000000).toFixed(1)}M`;
    }
    if (value >= 1000) {
      return `${(value / 1000).toFixed(1)}K`;
    }
    return value.toFixed(0);
  }

  /**
   * Clear error message.
   */
  clearError(): void {
    this.error.set(null);
  }
}
