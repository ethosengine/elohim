import { AsyncPipe } from '@angular/common';
import { Component, OnInit, inject } from '@angular/core';

// @coverage: 38.5% (2026-03-03)

import { eprToUniversalHref } from '@elohim/service';
import { Observable, map } from 'rxjs';

import { getFreshnessColor, getFreshnessIcon } from '../../../models/mastery-visualization';
import { ContentMasteryService } from '../../../services/content-mastery.service';

import type { ContentMastery } from '../../../models';

/**
 * Queue of content needing refresh, sorted by freshness priority.
 */
@Component({
  selector: 'app-refresh-queue',
  standalone: true,
  imports: [AsyncPipe],
  template: `
    <div class="refresh-queue">
      <h3 class="queue-title">Practice Queue</h3>
      @if (refreshQueue$ | async; as queue) {
        @if (queue.length > 0) {
          <div class="queue-list">
            @for (item of queue; track item.contentId) {
              <div class="queue-item">
                <div
                  class="freshness-indicator"
                  [style.background-color]="getFreshnessColorValue(item.freshness)"
                >
                  <span class="material-icons" aria-hidden="true">
                    {{ getFreshnessIconValue(item.freshness) }}
                  </span>
                </div>
                <div class="item-content">
                  <div class="item-id">{{ item.contentId }}</div>
                  <div class="item-meta">
                    <span class="freshness-score">
                      {{ formatFreshness(item.freshness) }}% fresh
                    </span>
                    <span class="separator">•</span>
                    <span class="refresh-type">{{ getRefreshTypeLabel(item.refreshType) }}</span>
                  </div>
                </div>
                <a
                  [attr.href]="eprHref(item.contentId)"
                  class="practice-link"
                  data-testid="practice-link"
                  title="Practice this content"
                >
                  <span class="material-icons" aria-hidden="true">play_arrow</span>
                  Practice
                </a>
              </div>
            }
          </div>
        } @else {
          <div class="empty-queue">
            <span class="material-icons empty-icon" aria-hidden="true">check_circle</span>
            <p>All content is fresh! Great work maintaining your mastery.</p>
          </div>
        }
      }
    </div>
  `,
  styles: [
    `
      .refresh-queue {
        padding: 1.5rem;
        background: var(--el-surface);
        border: 1px solid var(--el-border);
        border-radius: 0.5rem;
      }

      .queue-title {
        font-size: 1.125rem;
        font-weight: 600;
        margin: 0 0 1.5rem 0;
        color: var(--el-text-strong);
      }

      .queue-list {
        display: flex;
        flex-direction: column;
        gap: 0.75rem;
      }

      .queue-item {
        display: flex;
        align-items: center;
        gap: 1rem;
        padding: 1rem;
        background: var(--el-surface-2);
        border-radius: 0.375rem;
        transition: background 0.2s ease;
      }

      .queue-item:hover {
        background: var(--el-surface-hover);
      }

      .freshness-indicator {
        flex-shrink: 0;
        width: 2.5rem;
        height: 2.5rem;
        border-radius: 50%;
        display: flex;
        align-items: center;
        justify-content: center;
        color: var(--el-on-action);
      }

      .freshness-indicator .material-icons {
        font-size: 1.25rem;
      }

      .item-content {
        flex: 1;
        min-width: 0;
      }

      .item-id {
        font-size: 0.875rem;
        font-weight: 500;
        color: var(--el-text-strong);
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
        margin-bottom: 0.25rem;
      }

      .item-meta {
        font-size: 0.75rem;
        color: var(--el-text);
      }

      .separator {
        margin: 0 0.375rem;
      }

      .practice-link {
        display: flex;
        align-items: center;
        gap: 0.375rem;
        padding: 0.5rem 1rem;
        background: var(--el-action);
        color: var(--el-on-action);
        text-decoration: none;
        border-radius: 0.375rem;
        font-size: 0.875rem;
        font-weight: 500;
        transition: background 0.2s ease;
        flex-shrink: 0;
      }

      .practice-link:hover {
        background: var(--el-action-hover);
      }

      .practice-link .material-icons {
        font-size: 1rem;
      }

      .empty-queue {
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 1rem;
        padding: 2rem 1rem;
        text-align: center;
        background: var(--el-surface-2);
        border-radius: 0.375rem;
      }

      .empty-icon {
        font-size: 3rem;
        color: var(--el-success);
      }

      .empty-queue p {
        margin: 0;
        font-size: 0.875rem;
        color: var(--el-text);
      }

      @media (max-width: 640px) {
        .queue-item {
          flex-wrap: wrap;
        }

        .practice-link {
          width: 100%;
          justify-content: center;
        }
      }
    `,
  ],
})
export class RefreshQueueComponent implements OnInit {
  private readonly masteryService = inject(ContentMasteryService);

  refreshQueue$!: Observable<ContentMastery[]>;

  ngOnInit(): void {
    this.refreshQueue$ = this.masteryService.getContentNeedingRefresh().pipe(
      map(items => {
        const sorted = [...items].sort((a, b) => a.freshness - b.freshness);
        return sorted.slice(0, 5);
      })
    );
  }

  getFreshnessColorValue(freshness: number): string {
    return getFreshnessColor(freshness);
  }

  getFreshnessIconValue(freshness: number): string {
    return getFreshnessIcon(freshness);
  }

  formatFreshness(freshness: number): number {
    return Math.round(freshness * 100);
  }

  getRefreshTypeLabel(refreshType?: 'review' | 'retest' | 'relearn'): string {
    switch (refreshType) {
      case 'review':
        return 'Review needed';
      case 'retest':
        return 'Retest recommended';
      case 'relearn':
        return 'Relearning required';
      default:
        return 'Practice';
    }
  }

  /** Mint the universal EPR address for a content id (never a literal). */
  eprHref(id: string): string {
    return eprToUniversalHref({ id, tier: 'head' });
  }
}
