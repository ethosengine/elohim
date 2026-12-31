import { Injectable, OnDestroy, effect, inject, untracked } from '@angular/core';

// @coverage: 90.8% (2026-02-24)

import { takeUntil } from 'rxjs/operators';

import { BehaviorSubject, Observable, Subject } from 'rxjs';

import { ContentNode } from '@app/lamad/models/content-node.model';
import {
  HumanAffinity,
  AffinityStats,
  AffinityChangeEvent,
  CategoryAffinityStats,
  TypeAffinityStats,
} from '@app/qahal/models/human-affinity.model';

import { SessionHumanService } from '@elohim/identity';

import { SignedInPersonService } from './signed-in-person.service';

/**
 * Service for tracking human affinity (relationship strength) to content nodes.
 *
 * A signed-in person's marks are kept under their own id. A visitor's are kept under
 * this browser's session, or a default key when there is none. The session outlives a
 * sign-out, so whoever used it last is unknown: its marks are never copied to the next
 * person who signs in.
 * Affinity values range from 0.0 (no connection) to 1.0 (strong connection).
 *
 * Holochain migration:
 * - Now: localStorage, keyed by person or session
 * - Holochain: Agent's private source chain
 */
@Injectable({
  providedIn: 'root',
})
export class AffinityTrackingService implements OnDestroy {
  private readonly destroy$ = new Subject<void>();
  private readonly DEFAULT_STORAGE_KEY = 'elohim-human-affinity';
  private readonly AUTO_INCREMENT_DELTA = 0.2; // Bump on first view
  private readonly AUTO_INCREMENT_THRESHOLD = 0.01; // Only auto-increment if below this

  private readonly sessionHumanService = inject(SessionHumanService, { optional: true });
  private readonly signedIn = inject(SignedInPersonService);

  /** The storage key the marks in `affinitySubject` were read from. */
  private loadedKey = this.getStorageKey();
  private readonly affinitySubject = new BehaviorSubject<HumanAffinity>(this.loadFromStorage());
  private readonly changeSubject = new BehaviorSubject<AffinityChangeEvent | null>(null);

  public readonly affinity$: Observable<HumanAffinity> = this.affinitySubject.asObservable();
  public readonly changes$: Observable<AffinityChangeEvent | null> =
    this.changeSubject.asObservable();

  constructor() {
    // Show the marks of whoever is signed in now
    effect(() => {
      this.signedIn.humanId();
      untracked(() => {
        if (this.loadedKey !== this.getStorageKey()) this.reload();
      });
    });

    // Re-load if session changes
    if (this.sessionHumanService) {
      this.sessionHumanService.session$.pipe(takeUntil(this.destroy$)).subscribe(session => {
        if (session) {
          this.reload();
        }
      });
    }
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  private reload(): void {
    this.loadedKey = this.getStorageKey();
    this.affinitySubject.next(this.loadFromStorage());
  }

  /**
   * The marks of whoever is here now. Between a sign-in and the reload that follows it,
   * `affinitySubject` still holds the last person's, which must be neither shown nor saved.
   */
  private ownMarks(): HumanAffinity {
    return this.loadedKey === this.getStorageKey()
      ? this.affinitySubject.value
      : this.loadFromStorage();
  }

  /** Where the marks of whoever is here now are kept. */
  private getStorageKey(): string {
    const humanId = this.signedIn.humanId();
    if (humanId) return `lamad-person-${humanId}-affinity`;
    if (this.sessionHumanService) {
      return this.sessionHumanService.getAffinityStorageKey();
    }
    return this.DEFAULT_STORAGE_KEY;
  }

  /** The signed-in person's id, or the visitor's session id. */
  private getHumanId(): string {
    const humanId = this.signedIn.humanId();
    if (humanId) return humanId;
    if (this.sessionHumanService) {
      return this.sessionHumanService.getSessionId() || 'anonymous';
    }
    return 'anonymous';
  }

  /**
   * Get affinity value for a specific node
   * @param nodeId The node ID
   * @returns Affinity value (0.0 to 1.0), defaults to 0.0
   */
  getAffinity(nodeId: string): number {
    return this.ownMarks().affinity[nodeId] ?? 0;
  }

  /**
   * Set affinity value for a specific node
   * @param nodeId The node ID
   * @param value Affinity value (0.0 to 1.0)
   */
  setAffinity(nodeId: string, value: number): void {
    // Clamp value between 0.0 and 1.0
    const clampedValue = Math.max(0, Math.min(1, value));
    const oldValue = this.getAffinity(nodeId);

    if (oldValue === clampedValue) {
      return; // No change
    }

    const current = this.ownMarks();
    const updated: HumanAffinity = {
      ...current,
      affinity: {
        ...current.affinity,
        [nodeId]: clampedValue,
      },
      lastUpdated: new Date().toISOString(),
    };

    this.loadedKey = this.getStorageKey();
    this.affinitySubject.next(updated);
    this.saveToStorage(updated);

    // Emit change event
    this.changeSubject.next({
      nodeId,
      oldValue,
      newValue: clampedValue,
      timestamp: new Date().toISOString(),
    });

    // M-AGGR-1: affinity-change tracking now flows via EconomicEvents to the
    // substrate. No local session recording needed here.
  }

  /**
   * Increment affinity value by a delta
   * @param nodeId The node ID
   * @param delta Amount to increment (can be negative to decrement)
   */
  incrementAffinity(nodeId: string, delta: number): void {
    const current = this.getAffinity(nodeId);
    this.setAffinity(nodeId, current + delta);
  }

  /**
   * Auto-increment affinity when human views content
   * Only increments if current affinity is below threshold
   * @param nodeId The node ID
   */
  trackView(nodeId: string): void {
    // M-AGGR-1: view tracking now flows via EconomicEvents to the substrate.
    const current = this.getAffinity(nodeId);
    if (current < this.AUTO_INCREMENT_THRESHOLD) {
      this.setAffinity(nodeId, this.AUTO_INCREMENT_DELTA);
    }
  }

  /**
   * Get aggregate statistics across all nodes
   * @param nodes All content nodes in the system
   */
  getStats(nodes: ContentNode[]): AffinityStats {
    const affinity = this.ownMarks().affinity;
    const totalNodes = nodes.length;
    let engagedNodes = 0;
    let totalAffinity = 0;

    const distribution = {
      unseen: 0,
      low: 0,
      medium: 0,
      high: 0,
    };

    const categoryMap = new Map<string, number[]>();
    const typeMap = new Map<string, number[]>();

    nodes.forEach(node => {
      const nodeAffinity = affinity[node.id] || 0;

      // Track engagement
      if (nodeAffinity > 0) {
        engagedNodes++;
      }
      totalAffinity += nodeAffinity;

      // Distribution
      if (nodeAffinity === 0) {
        distribution.unseen++;
      } else if (nodeAffinity <= 0.33) {
        distribution.low++;
      } else if (nodeAffinity <= 0.66) {
        distribution.medium++;
      } else {
        distribution.high++;
      }

      // By category
      const category = (node.metadata?.['category'] as string) ?? 'uncategorized';
      if (!categoryMap.has(category)) {
        categoryMap.set(category, []);
      }
      categoryMap.get(category)!.push(nodeAffinity);

      // By type
      const type = node.contentType;
      if (!typeMap.has(type)) {
        typeMap.set(type, []);
      }
      typeMap.get(type)!.push(nodeAffinity);
    });

    // Calculate category stats
    const byCategory = new Map<string, CategoryAffinityStats>();
    categoryMap.forEach((affinities, category) => {
      const engaged = affinities.filter(a => a > 0).length;
      const avg = affinities.reduce((sum, a) => sum + a, 0) / affinities.length;
      byCategory.set(category, {
        category,
        nodeCount: affinities.length,
        averageAffinity: avg,
        engagedCount: engaged,
      });
    });

    // Calculate type stats
    const byType = new Map<string, TypeAffinityStats>();
    typeMap.forEach((affinities, type) => {
      const engaged = affinities.filter(a => a > 0).length;
      const avg = affinities.reduce((sum, a) => sum + a, 0) / affinities.length;
      byType.set(type, {
        type,
        nodeCount: affinities.length,
        averageAffinity: avg,
        engagedCount: engaged,
      });
    });

    return {
      totalNodes,
      engagedNodes,
      averageAffinity: totalNodes > 0 ? totalAffinity / totalNodes : 0,
      distribution,
      byCategory,
      byType,
    };
  }

  /**
   * Reset all affinity data
   */
  reset(): void {
    const fresh: HumanAffinity = {
      humanId: this.getHumanId(),
      affinity: {},
      lastUpdated: new Date().toISOString(),
    };
    this.loadedKey = this.getStorageKey();
    this.affinitySubject.next(fresh);
    this.saveToStorage(fresh);
  }

  /**
   * Load affinity data from localStorage
   */
  private loadFromStorage(): HumanAffinity {
    const storageKey = this.getStorageKey();
    try {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: inside try/catch SSR fallback
      const stored = localStorage.getItem(storageKey);
      if (stored) {
        const parsed = JSON.parse(stored) as Record<string, unknown>;
        // Ensure lastUpdated is ISO 8601 string (migration from Date objects)
        if (parsed['lastUpdated'] && typeof parsed['lastUpdated'] !== 'string') {
          parsed['lastUpdated'] = new Date(parsed['lastUpdated'] as string | number).toISOString();
        }
        // Migrate old userId field to humanId
        if (parsed['userId'] && !parsed['humanId']) {
          parsed['humanId'] = parsed['userId'];
          delete parsed['userId'];
        }
        return parsed as unknown as HumanAffinity;
      }
    } catch {
      // localStorage read failure - will use default affinity
    }

    // Return default
    return {
      humanId: this.getHumanId(),
      affinity: {},
      lastUpdated: new Date().toISOString(),
    };
  }

  /**
   * Save affinity data to localStorage
   */
  private saveToStorage(affinity: HumanAffinity): void {
    const storageKey = this.getStorageKey();
    try {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: inside try/catch SSR fallback
      localStorage.setItem(storageKey, JSON.stringify(affinity));
    } catch {
      // localStorage write failure is non-critical
    }
  }
}
