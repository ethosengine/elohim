/**
 * MasteryService - Domain service for content mastery tracking via elohim-storage.
 *
 * This service provides high-level operations for Bloom's taxonomy mastery:
 * - Querying mastery state for humans and content
 * - Recording mastery level changes
 * - Finding content that needs refresh
 *
 * NOTE: This service uses the elohim-storage SQLite backend via StorageApiService.
 * For local/Holochain dual-backend mastery, see ContentMasteryService.
 *
 * Uses StorageApiService for HTTP communication with elohim-storage.
 */

import { Injectable, inject } from '@angular/core';

// @coverage: 100.0% (2026-02-24)

import { map } from 'rxjs/operators';

import { Observable, forkJoin, of } from 'rxjs';

import { LAMAD_STORAGE_API } from '../interfaces/storage.interface';

import type { MasteryLevel } from '@elohim/service/angular/models/agent.model';
import type { ContentMasteryView } from '@elohim/storage-client/generated';

@Injectable({
  providedIn: 'root',
})
export class MasteryService {
  private readonly storageApi = inject(LAMAD_STORAGE_API);

  // ===========================================================================
  // Query Methods
  // ===========================================================================

  /**
   * Get all mastery records for a human.
   */
  getMasteryForHuman(humanId: string): Observable<ContentMasteryView[]> {
    return this.storageApi.getMasteryRecords({ humanId });
  }

  /**
   * Get mastery for a specific content item.
   */
  getMasteryForContent(humanId: string, contentId: string): Observable<ContentMasteryView | null> {
    return this.storageApi
      .getMasteryRecords({ humanId, contentId })
      .pipe(map(records => (records.length > 0 ? records[0] : null)));
  }

  /**
   * Get mastery state for multiple content IDs.
   * Returns a map of contentId -> mastery record.
   */
  getMasteryState(
    humanId: string,
    contentIds: string[]
  ): Observable<Map<string, ContentMasteryView>> {
    if (contentIds.length === 0) {
      return of(new Map<string, ContentMasteryView>());
    }

    // Fetch all mastery for this human then filter
    return this.getMasteryForHuman(humanId).pipe(
      map(records => {
        const contentIdSet = new Set(contentIds);
        const result = new Map<string, ContentMasteryView>();
        for (const record of records) {
          if (contentIdSet.has(record.contentId)) {
            result.set(record.contentId, record);
          }
        }
        return result;
      })
    );
  }

  /**
   * Get content items that need refresh (freshness decayed).
   */
  getRefreshNeeded(humanId: string): Observable<ContentMasteryView[]> {
    return this.storageApi.getMasteryRecords({
      humanId,
      needsRefresh: true,
    });
  }

  // ===========================================================================
  // Mutation Methods
  // ===========================================================================

  /**
   * Record a mastery engagement (view, practice, assess, etc.).
   * This will create or update the mastery record.
   */
  recordEngagement(
    humanId: string,
    contentId: string,
    engagementType: string
  ): Observable<ContentMasteryView> {
    return this.storageApi.upsertMastery({
      humanId,
      contentId,
      engagementType,
    });
  }

  /**
   * Update mastery level directly (e.g., after assessment).
   */
  updateMasteryLevel(
    humanId: string,
    contentId: string,
    masteryLevel: MasteryLevel
  ): Observable<ContentMasteryView> {
    return this.storageApi.upsertMastery({
      humanId,
      contentId,
      masteryLevel,
    });
  }

  /**
   * Record mastery for multiple content items at once.
   */
  recordBulkEngagement(
    humanId: string,
    contentIds: string[],
    engagementType: string
  ): Observable<ContentMasteryView[]> {
    if (contentIds.length === 0) {
      return of([]);
    }

    const requests = contentIds.map(contentId =>
      this.recordEngagement(humanId, contentId, engagementType)
    );

    return forkJoin(requests);
  }

  // ===========================================================================
  // Utility Methods
  // ===========================================================================

  /**
   * Check if content has been started (any engagement).
   */
  hasStarted(mastery: ContentMasteryView | null): boolean {
    if (!mastery) return false;
    return mastery.masteryLevel !== 'not_started';
  }

  /**
   * Sort mastery records by freshness (needs refresh first).
   */
  sortByFreshness(records: ContentMasteryView[]): ContentMasteryView[] {
    return [...records].sort((a, b) => a.freshnessScore - b.freshnessScore);
  }
}
