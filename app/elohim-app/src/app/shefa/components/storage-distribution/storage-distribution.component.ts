/**
 * Storage Distribution Component
 *
 * Shows breakdown of what types of content are stored where:
 * - By content type (videos, documents, learning materials, etc.)
 * - By reach level (private to commons)
 * - By node (which nodes store what)
 *
 * Helps users understand their digital footprint distribution.
 */

import { CommonModule } from '@angular/common';
import {
  Component,
  EventEmitter,
  Input,
  OnDestroy,
  OnInit,
  Output,
  inject,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';

// @coverage: 47.8% (2026-02-24)

import { Subject, takeUntil } from 'rxjs';

import { COMPUTE_DASHBOARD } from '../../interfaces';
import {
  StorageContentDistribution,
  ContentTypeStorage,
  NodeStorageBreakdown,
} from '../../models/shefa-dashboard.model';

type StorageViewType = 'type' | 'reach' | 'node';

@Component({
  selector: 'app-storage-distribution',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule],
  templateUrl: './storage-distribution.component.html',
  styleUrls: ['./storage-distribution.component.scss'],
})
export class StorageDistributionComponent implements OnInit, OnDestroy {
  /** Operator ID to load storage data for */
  @Input() operatorId!: string;

  /** Display mode: 'summary' for compact, 'full' for all breakdowns */
  @Input() displayMode: 'summary' | 'full' = 'full';

  /** Which breakdown view to show initially */
  @Input() initialView: StorageViewType = 'type';

  /** Emits when a content type is selected */
  @Output() contentTypeSelected = new EventEmitter<ContentTypeStorage>();

  /** Emits when a node is selected */
  @Output() nodeSelected = new EventEmitter<NodeStorageBreakdown>();

  // State
  distribution: StorageContentDistribution | null = null;
  isLoading = true;
  error: string | null = null;
  activeView: StorageViewType = 'type';

  private readonly destroy$ = new Subject<void>();

  private readonly shefaCompute = inject(COMPUTE_DASHBOARD);

  ngOnInit(): void {
    this.activeView = this.initialView;

    if (!this.operatorId) {
      this.error = 'No operator ID provided';
      this.isLoading = false;
      return;
    }

    this.loadDistribution();
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  /**
   * Load storage distribution data
   */
  private loadDistribution(): void {
    this.shefaCompute
      .getStorageContentDistribution(this.operatorId)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: dist => {
          this.distribution = dist;
          this.isLoading = false;
        },
        error: _err => {
          this.error = 'Failed to load storage distribution';
          this.isLoading = false;
        },
      });
  }

  /**
   * Switch active view
   */
  setActiveView(view: StorageViewType): void {
    this.activeView = view;
  }

  /**
   * Select a content type for details
   */
  selectContentType(ct: ContentTypeStorage): void {
    this.contentTypeSelected.emit(ct);
  }

  /**
   * Select a node for details
   */
  selectNode(node: NodeStorageBreakdown): void {
    this.nodeSelected.emit(node);
  }

  /**
   * Format GB to human readable
   */
  formatSize(gb: number): string {
    if (gb >= 1000) {
      return `${(gb / 1000).toFixed(1)} TB`;
    }
    if (gb < 1) {
      return `${(gb * 1024).toFixed(0)} MB`;
    }
    return `${gb.toFixed(1)} GB`;
  }

  /**
   * Get progress bar width
   */
  getProgressWidth(value: number, max: number): string {
    if (max <= 0) return '0%';
    return `${Math.min(100, Math.max(0, (value / max) * 100))}%`;
  }

  /**
   * Get color class for replication status
   */
  getReplicationClass(status: string): string {
    switch (status) {
      case 'met':
        return 'replication-met';
      case 'under':
        return 'replication-under';
      case 'over':
        return 'replication-over';
      default:
        return '';
    }
  }

  /**
   * Get color class for node status
   */
  getNodeStatusClass(status: string): string {
    return `node-${status}`;
  }

  /**
   * Get icon for content type
   */
  getContentTypeIcon(type: string): string {
    const icons: Record<string, string> = {
      video: 'movie',
      audio: 'music_note',
      image: 'image',
      document: 'description',
      application: 'computer',
      learning: 'learning',
      other: 'package_2',
    };
    return icons[type] || 'package_2';
  }

  /**
   * Get icon for reach level
   */
  getReachIcon(level: number): string {
    const icons = [
      'private',
      'care',
      'household',
      'group',
      'neighbour',
      'community',
      'commons',
      'everyone',
    ];
    return icons[level] || 'place';
  }

  /**
   * Get largest content type for summary
   */
  get largestContentType(): ContentTypeStorage | null {
    if (!this.distribution?.byContentType.length) return null;
    return [...this.distribution.byContentType].sort((a, b) => b.sizeGB - a.sizeGB)[0];
  }
}
