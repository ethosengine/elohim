/**
 * Compute Needs Component
 *
 * Help-flow component that:
 * - Assesses compute gaps
 * - Shows what's missing (CPU, storage, redundancy)
 * - Recommends nodes to order
 * - Links to Holoport ordering
 *
 * This guides users from "I have a problem" to "here's how to fix it"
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

// @coverage: 23.5% (2026-02-24)

import { Subject, takeUntil } from 'rxjs';

import { COMPUTE_DASHBOARD } from '../../interfaces';
import { ComputeNeedsAssessment, NodeRecommendation } from '../../models/shefa-dashboard.model';

@Component({
  selector: 'app-compute-needs',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule],
  templateUrl: './compute-needs.component.html',
  styleUrls: ['./compute-needs.component.scss'],
})
export class ComputeNeedsComponent implements OnInit, OnDestroy {
  /** Operator ID to assess compute needs for */
  @Input() operatorId!: string;

  /** Display mode: 'card' for compact, 'page' for full help-flow */
  @Input() displayMode: 'card' | 'page' = 'page';

  /** Emits when user clicks to order a node */
  @Output() orderNode = new EventEmitter<NodeRecommendation>();

  /** Emits when assessment is complete */
  @Output() assessmentComplete = new EventEmitter<ComputeNeedsAssessment>();

  // State
  assessment: ComputeNeedsAssessment | null = null;
  isLoading = true;
  error: string | null = null;
  selectedRecommendation: NodeRecommendation | null = null;

  private readonly destroy$ = new Subject<void>();

  private readonly shefaCompute = inject(COMPUTE_DASHBOARD);

  ngOnInit(): void {
    if (!this.operatorId) {
      this.error = 'No operator ID provided';
      this.isLoading = false;
      return;
    }

    this.loadAssessment();
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  /**
   * Load compute needs assessment
   */
  private loadAssessment(): void {
    this.shefaCompute
      .getComputeNeedsAssessment(this.operatorId)
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: assessment => {
          this.assessment = assessment;
          this.isLoading = false;
          this.assessmentComplete.emit(assessment);
        },
        error: _err => {
          this.error = 'Failed to assess compute needs';
          this.isLoading = false;
        },
      });
  }

  /**
   * Select a recommendation for more details
   */
  selectRecommendation(rec: NodeRecommendation): void {
    this.selectedRecommendation = this.selectedRecommendation === rec ? null : rec;
  }

  /**
   * Order a node
   */
  onOrderNode(rec: NodeRecommendation): void {
    this.orderNode.emit(rec);

    // If there's an order URL, open it
    if (rec.orderUrl) {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only surface, never SSR-rendered (onOrderNode is only invoked from a template click handler on the "order node" button)
      window.open(rec.orderUrl, '_blank');
    }
  }

  /**
   * Get severity class for a gap
   */
  getSeverityClass(severity: string): string {
    return `severity-${severity}`;
  }

  /**
   * Get icon for a gap type
   */
  getGapIcon(resource: string): string {
    const icons: Record<string, string> = {
      cpu: 'developer_board',
      memory: 'memory',
      storage: 'hard_drive',
      bandwidth: 'cell_tower',
      redundancy: 'content_copy',
    };
    return icons[resource] || 'settings';
  }

  /**
   * Get icon for severity
   */
  getSeverityIcon(severity: string): string {
    switch (severity) {
      case 'critical':
        return 'report';
      case 'moderate':
        return 'warning';
      default:
        return 'info';
    }
  }

  /**
   * Get icon for node type
   */
  getNodeIcon(type: string): string {
    const icons: Record<string, string> = {
      holoport: 'dns',
      'holoport-plus': 'dns',
      'holoport-nano': 'router',
      'self-hosted': 'household',
      cloud: 'cloud',
    };
    return icons[type] || 'dns';
  }

  /**
   * Get priority class
   */
  getPriorityClass(priority: string): string {
    return `priority-${priority}`;
  }

  /**
   * Format cost
   */
  formatCost(rec: NodeRecommendation): string {
    if (!rec.estimatedCost) return 'Contact for pricing';

    const { value, currency, period } = rec.estimatedCost;
    let cost = `${currency === 'USD' ? '$' : currency}${value}`;

    if (period && period !== 'one-time') {
      cost += `/${period.replace('ly', '')}`;
    }

    return cost;
  }

  /**
   * Get overall health status text
   */
  get healthStatus(): string {
    if (!this.assessment) return 'Unknown';
    switch (this.assessment.overallGapSeverity) {
      case 'none':
        return 'Healthy';
      case 'minor':
        return 'Minor Issues';
      case 'moderate':
        return 'Needs Attention';
      case 'critical':
        return 'Critical';
      default:
        return 'Unknown';
    }
  }

  /**
   * Get health status class
   */
  get healthStatusClass(): string {
    return `health-${this.assessment?.overallGapSeverity ?? 'unknown'}`;
  }
}
