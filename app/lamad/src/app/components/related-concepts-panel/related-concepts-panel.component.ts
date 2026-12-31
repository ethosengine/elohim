import { CommonModule } from '@angular/common';
import {
  Component,
  Input,
  Output,
  EventEmitter,
  OnChanges,
  SimpleChanges,
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  OnDestroy,
  inject,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';

// @coverage: 87.5% (2026-02-24)

import { takeUntil } from 'rxjs/operators';

import { Subject } from 'rxjs';

import { RelatedConceptsResult } from '../../models/exploration-context.model';
import { RelatedConceptsService } from '../../services/related-concepts.service';
import { ConceptCardComponent } from '../concept-card/concept-card.component';

/**
 * RelatedConceptsPanelComponent - Wikipedia "See also" style panel.
 *
 * Displays related concepts organized by relationship type:
 * - Prerequisites: Concepts that should be understood first
 * - Related Topics: Generally related concepts
 * - Go Deeper: Extensions and advanced topics
 * - Parent/Child: Hierarchical relationships
 *
 * Usage:
 * ```html
 * <app-related-concepts-panel
 *   [contentId]="currentContentId"
 *   [showHierarchy]="true"
 *   (navigate)="onConceptClick($event)">
 * </app-related-concepts-panel>
 * ```
 */
@Component({
  selector: 'app-related-concepts-panel',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule, ConceptCardComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div class="related-concepts-panel" [class.loading]="isLoading" [class.empty]="isEmpty">
      @if (isLoading) {
        <div class="loading-state">
          <span class="loading-spinner"></span>
          <span>Loading related concepts</span>
        </div>
      }

      @if (!isLoading && isEmpty) {
        <div class="empty-state">
          <span>
            {{
              failed
                ? "We couldn't load the related concepts."
                : 'No related concepts are recorded for this yet.'
            }}
          </span>
        </div>
      }

      @if (!isLoading && !isEmpty) {
        <!-- Prerequisites Section -->
        @if (result.prerequisites.length > 0) {
          <section class="relationship-section prerequisites">
            <h4 class="section-header">
              <span class="section-icon"><elohim-icon name="learning"></elohim-icon></span>
              Prerequisites
              <span class="section-count">({{ result.prerequisites.length }})</span>
            </h4>
            <div class="section-content">
              @for (concept of result.prerequisites; track concept.id) {
                <div class="authored-card-wrapper" data-testid="related-concept-card">
                  <app-concept-card
                    [concept]="concept"
                    relationshipType="PREREQUISITE"
                    [compact]="compact"
                    (navigate)="onNavigate($event)"
                  ></app-concept-card>
                </div>
              }
            </div>
          </section>
        }

        <!-- Parent Concepts Section -->
        @if (showHierarchy && result.parents.length > 0) {
          <section class="relationship-section parents">
            <h4 class="section-header">
              <span class="section-icon"><elohim-icon name="arrow_upward"></elohim-icon></span>
              Part Of
              <span class="section-count">({{ result.parents.length }})</span>
            </h4>
            <div class="section-content">
              @for (concept of result.parents; track concept.id) {
                <div class="authored-card-wrapper" data-testid="related-concept-card">
                  <app-concept-card
                    [concept]="concept"
                    relationshipType="CONTAINS"
                    [compact]="compact"
                    (navigate)="onNavigate($event)"
                  ></app-concept-card>
                </div>
              }
            </div>
          </section>
        }

        <!-- Related Topics Section -->
        @if (result.related.length > 0) {
          <section class="relationship-section related">
            <h4 class="section-header">
              <span class="section-icon"><elohim-icon name="link"></elohim-icon></span>
              Related Topics
              <span class="section-count">({{ result.related.length }})</span>
            </h4>
            <div class="section-content">
              @for (concept of result.related; track concept.id) {
                <div class="authored-card-wrapper" data-testid="related-concept-card">
                  <app-concept-card
                    [concept]="concept"
                    relationshipType="RELATES_TO"
                    [compact]="compact"
                    (navigate)="onNavigate($event)"
                  ></app-concept-card>
                </div>
              }
            </div>
          </section>
        }

        <!-- Extensions Section -->
        @if (result.extensions.length > 0) {
          <section class="relationship-section extensions">
            <h4 class="section-header">
              <span class="section-icon"><elohim-icon name="rocket_launch"></elohim-icon></span>
              Go Deeper
              <span class="section-count">({{ result.extensions.length }})</span>
            </h4>
            <div class="section-content">
              @for (concept of result.extensions; track concept.id) {
                <div class="authored-card-wrapper" data-testid="related-concept-card">
                  <app-concept-card
                    [concept]="concept"
                    relationshipType="EXTENDS"
                    [compact]="compact"
                    (navigate)="onNavigate($event)"
                  ></app-concept-card>
                </div>
              }
            </div>
          </section>
        }

        <!-- Child Concepts Section -->
        @if (showHierarchy && result.children.length > 0) {
          <section class="relationship-section children">
            <h4 class="section-header">
              <span class="section-icon"><elohim-icon name="arrow_downward"></elohim-icon></span>
              Contains
              <span class="section-count">({{ result.children.length }})</span>
            </h4>
            <div class="section-content">
              @for (concept of result.children; track concept.id) {
                <div class="authored-card-wrapper" data-testid="related-concept-card">
                  <app-concept-card
                    [concept]="concept"
                    relationshipType="CONTAINS"
                    [compact]="compact"
                    (navigate)="onNavigate($event)"
                  ></app-concept-card>
                </div>
              }
            </div>
          </section>
        }

        <!-- Discovered Section (computed edges — DISCOVERY, not authored truth) -->
        @if (result.discovered.length > 0) {
          <section class="relationship-section discovered">
            <h4 class="section-header">
              <span class="section-icon"><elohim-icon name="auto_awesome"></elohim-icon></span>
              Discovered — you might also explore
              <span class="section-count">({{ result.discovered.length }})</span>
            </h4>
            <div class="section-content">
              @for (concept of result.discovered; track concept.id) {
                <div
                  class="discovered-card-wrapper"
                  data-testid="discovered-concept-card"
                  [attr.inference-source]="discoveredInferenceSource"
                >
                  <app-concept-card
                    [concept]="concept"
                    [compact]="compact"
                    (navigate)="onNavigate($event)"
                  ></app-concept-card>
                </div>
              }
            </div>
          </section>
        }
      }
    </div>
  `,
  styles: [
    `
      .related-concepts-panel {
        display: flex;
        flex-direction: column;
        gap: 1rem;
      }

      .loading-state,
      .empty-state {
        display: flex;
        flex-direction: column;
        align-items: center;
        justify-content: center;
        gap: 0.5rem;
        padding: 1rem;
        color: var(--el-text-muted);
        font-size: 0.875rem;
        text-align: center;
      }

      .loading-spinner {
        width: 1.5rem;
        height: 1.5rem;
        border: 2px solid var(--el-border);
        border-top-color: var(--el-action);
        border-radius: 50%;
        animation: spin 0.8s linear infinite;
      }

      @keyframes spin {
        to {
          transform: rotate(360deg);
        }
      }

      .relationship-section {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }

      .section-header {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        margin: 0;
        padding: 0.25rem 0;
        font-size: 0.8125rem;
        font-weight: 600;
        color: var(--el-text);
        border-bottom: 1px solid var(--el-border);
      }

      .section-icon {
        font-size: 1rem;
      }

      .section-count {
        font-weight: 400;
      }

      .section-content {
        display: flex;
        flex-direction: column;
        gap: 0.5rem;
      }

      /* Section-specific styling */
      .prerequisites .section-header {
        color: var(--el-caution);
      }

      .extensions .section-header {
        color: var(--el-success);
      }

      .related .section-header {
        color: var(--el-info);
      }

      .parents .section-header,
      .children .section-header {
        color: var(--el-text);
      }

      /* Discovered (computed) — visually muted/exploratory, distinct from authored */
      .discovered .section-header {
        color: var(--el-text-muted);
        border-bottom-style: dashed;
      }

      .discovered .discovered-card-wrapper {
        position: relative;
        border-left: 2px dashed var(--el-border);
        padding-left: 0.5rem;
      }
    `,
  ],
})
export class RelatedConceptsPanelComponent implements OnChanges, OnDestroy {
  /** The content ID to find related concepts for */
  @Input({ required: true }) contentId!: string;

  /** Whether to show hierarchical relationships (parents/children) */
  @Input() showHierarchy = true;

  /** Compact mode for cards */
  @Input() compact = false;

  /** Maximum concepts per section */
  @Input() limit = 5;

  /** Emitted when a concept is clicked */
  @Output() navigate = new EventEmitter<string>();

  /**
   * Static inference-source marker for discovered cards.
   *
   * The `discovered` bucket is `ContentNode[]` (no per-node source), but every
   * node in it routed through `RelatedConceptsService.isDiscovered` — i.e. it is
   * non-authored by construction. We surface a single honest non-`explicit`
   * marker so consumers (and the a2o) can distinguish DISCOVERY from authored
   * truth. If a precise per-node source is ever needed, enrich the bucket in the
   * service to `Array<{ node; source }>` and bind `concept.source` here instead.
   */
  readonly discoveredInferenceSource = 'discovered';

  /** Loading state */
  isLoading = true;

  /** Nothing is listed because the read failed, not because nothing is related. */
  failed = false;

  /** Query result */
  result: RelatedConceptsResult = {
    prerequisites: [],
    extensions: [],
    related: [],
    children: [],
    parents: [],
    discovered: [],
    allRelationships: [],
  };

  private readonly destroy$ = new Subject<void>();

  private readonly relatedConceptsService = inject(RelatedConceptsService);
  private readonly cdr = inject(ChangeDetectorRef);

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['contentId'] && this.contentId) {
      this.loadRelatedConcepts();
    }
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  /**
   * Check if result is empty (no related concepts).
   */
  get isEmpty(): boolean {
    return (
      this.result.prerequisites.length === 0 &&
      this.result.extensions.length === 0 &&
      this.result.related.length === 0 &&
      this.result.children.length === 0 &&
      this.result.parents.length === 0 &&
      this.result.discovered.length === 0
    );
  }

  /**
   * Handle navigation to a concept.
   */
  onNavigate(conceptId: string): void {
    this.navigate.emit(conceptId);
  }

  /**
   * Load related concepts for the current content ID.
   */
  private loadRelatedConcepts(): void {
    this.isLoading = true;
    this.failed = false;
    this.cdr.markForCheck();

    this.relatedConceptsService
      .getRelatedConcepts(this.contentId, { limit: this.limit })
      .pipe(takeUntil(this.destroy$))
      .subscribe({
        next: result => {
          this.result = result;
          this.isLoading = false;
          this.cdr.markForCheck();
        },
        error: _err => {
          this.isLoading = false;
          this.failed = true;
          this.cdr.markForCheck();
        },
      });
  }
}
