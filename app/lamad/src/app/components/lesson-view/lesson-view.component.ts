import { CommonModule } from '@angular/common';
import {
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  Input,
  Output,
  EventEmitter,
  OnChanges,
  OnDestroy,
  SecurityContext,
  SimpleChanges,
  ViewChild,
  ViewContainerRef,
  ComponentRef,
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  inject,
} from '@angular/core';
import { DomSanitizer } from '@angular/platform-browser';
import { RouterModule } from '@angular/router';

// @coverage: 100.0% (2026-02-24)

import { takeUntil } from 'rxjs/operators';

import { Subject, Subscription } from 'rxjs';

import { marked } from 'marked';

import {
  LAMAD_EPR_NAV,
  LAMAD_EPR_RESOLVER,
  type ILamadEprNav,
  type ILamadEprResolver,
} from '../../interfaces/cross-pillar.interface';

import { ContentNode } from '../../models/content-node.model';
import { PathContext } from '../../models/exploration-context.model';
import {
  RendererRegistryService,
  ContentRenderer,
  InteractiveRenderer,
  RendererCompletionEvent,
} from '../../renderers/renderer-registry.service';
import { ExplorationSidebarComponent } from '../exploration-sidebar/exploration-sidebar.component';

import type { EprHead, EprRelationship } from '@elohim/storage-client';
import { GovernanceApiService, eprToUniversalHref } from '@elohim/service';
import type { AccumulationStatus, MechanismSelection } from 'elohim-core';

import { reachIcon, type IconName } from 'elohim-core/icons';

import { getContentTypeIcon } from '../../utils/content-icons';

// TODO: Quiz engine requires Perseus/React dependencies - enable when ready
// import { InlineQuizComponent, InlineQuizCompletionEvent } from '../../quiz-engine';

// Temporary stub types until quiz-engine is ready
interface InlineQuizCompletionEvent {
  streak: number;
  totalCorrect: number;
}

/** `experience-story` is a value in a record; "Experience story" is a word on a page. */
function sentenceCase(value: string): string {
  const text = value.replaceAll(/[-_]+/g, ' ').trim();
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/**
 * LessonViewComponent - Primary atomic content display with exploration.
 *
 * This is the core component for displaying learning content within paths.
 * It combines:
 * - Dynamic content rendering (markdown, video, quiz, etc.)
 * - Related concepts panel (Wikipedia "See also" style)
 * - Mini-graph visualization of concept neighborhood
 * - Path context breadcrumbs and return navigation
 *
 * The exploration panel allows learners to discover related content
 * while maintaining their path context for easy return.
 *
 * Usage in PathNavigatorComponent:
 * ```html
 * <app-lesson-view
 *   [content]="stepView.content"
 *   [pathContext]="buildPathContext()"
 *   explorationMode="path"
 *   (exploreContent)="onExploreContent($event)"
 *   (exploreInGraph)="onExploreInGraph()"
 *   (complete)="onStepComplete($event)">
 * </app-lesson-view>
 * ```
 */
@Component({
  selector: 'app-lesson-view',
  standalone: true,
  imports: [
    CommonModule,
    RouterModule,
    ExplorationSidebarComponent,
    // TODO: InlineQuizComponent - requires Perseus/React dependencies
  ],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <div
      class="lesson-view"
      [class.has-path-context]="pathContext"
      [class.standalone]="explorationMode === 'standalone'"
      [class.flow]="layout === 'flow'"
    >
      <!-- Main content area -->
      <div class="lesson-main">
        <!-- Content header -->
        <header class="lesson-header">
          <div class="header-meta">
            <p class="content-type-badge">
              <elohim-icon [attr.name]="getTypeIcon()"></elohim-icon>
              {{ getContentTypeLabel() }}
            </p>
            @for (flag of getFlags(); track flag.type) {
              <p [class]="getFlagClass(flag.type)" data-testid="lesson-content-flag">
                {{ getFlagLabel(flag.type) }}
                @if (flag.reason) {
                  <span class="flag-reason">{{ flag.reason }}</span>
                }
              </p>
            }
            <!-- The record's own page is where a concern is sent, and where a visitor
                 is asked to sign in first. This page has no way to send one. -->
            <a
              class="lesson-feedback-trigger"
              [attr.href]="concernHref()"
              data-testid="lesson-feedback-trigger"
            >
              <elohim-icon name="flag"></elohim-icon>
              Raise a concern
            </a>
          </div>
          <h1 class="lesson-title">
            {{ content.title || 'A lesson with no name yet' }}
          </h1>
          @if (descriptionHtml) {
            <p class="lesson-description" [innerHTML]="descriptionHtml"></p>
          }
          <p class="lesson-facts">
            <span data-testid="lesson-reach-badge">
              <elohim-icon [attr.name]="getReachIcon()"></elohim-icon>
              {{ getReachWords() }}
            </span>
            @if (getStewardWords(); as stewards) {
              <span data-testid="lesson-resilience-info">
                <elohim-icon name="stewardship"></elohim-icon>
                {{ stewards }}
              </span>
            }
          </p>
        </header>

        <!-- Dynamic content renderer -->
        <article class="lesson-content">
          <!-- Renderer host must always be in DOM for ViewChild to work -->
          <ng-container #rendererHost></ng-container>
          <!-- Fallback shown only when no registered renderer -->
          @if (!hasRegisteredRenderer) {
            <div class="content-fallback">
              @if (isMarkdown()) {
                <div class="markdown-content" [innerHTML]="getContentString()"></div>
              } @else {
                <pre class="raw-content">{{ getContentString() }}</pre>
              }
            </div>
          }
        </article>

        <!-- Inline quiz for post-content knowledge check -->
        <!-- TODO: Enable when quiz-engine/Perseus is ready
        @if (showInlineQuiz && humanId) {
          <app-inline-quiz
            [contentId]="content.id"
            [humanId]="humanId"
            [targetStreak]="3"
            [collapseIfAchieved]="true"
            (completed)="onInlineQuizCompleted($event)"
            (attestationEarned)="onPracticedAttestation()">
          </app-inline-quiz>
        }
        -->

        <!-- Feedback Mechanism Gateway (governance at the point of content).
             The element renders "Loading governance..." until it is handed a
             selection, so it is bound here and absent when none resolves. -->
        @if (governanceLoading || mechanismSelection) {
          <elohim-feedback-mechanism-gateway
            [attr.entity-type]="'content'"
            [attr.entity-id]="content.id"
            [selection]="mechanismSelection"
            [accumulationStatus]="accumulationStatus"
            [loading]="governanceLoading"
            (sensemaking-navigate)="openSensemaking()"
          ></elohim-feedback-mechanism-gateway>
        }

        @if (eprRelationships.length > 0) {
          <elohim-epr-relationships-panel
            [relationships]="eprRelationships"
            data-testid="lesson-relationships-panel"
          ></elohim-epr-relationships-panel>
        }
      </div>

      <!-- Shared exploration sidebar (mini-graph + related concepts + explore).
           Suppressed in standalone mode, matching the legacy
           standalone display-none rule on the old inline panel. -->
      @if (explorationMode !== 'standalone') {
        <app-exploration-sidebar
          [contentId]="content.id"
          [collapsible]="true"
          [(open)]="explorationPanelOpen"
          [compact]="true"
          [relatedLimit]="4"
          [graphDepth]="1"
          [graphHeight]="180"
          (exploreContent)="onRelatedConceptClick($event)"
          (exploreInGraph)="onExploreInGraphClick()"
        ></app-exploration-sidebar>
      }
    </div>
  `,
  styles: [
    `
      .lesson-view {
        display: flex;
        width: 100%;
        height: 100%;
        position: relative;
        overflow: hidden;
      }

      /* Main content area */
      .lesson-main {
        flex: 1;
        min-width: 0;
        display: flex;
        flex-direction: column;
        overflow-y: auto;
        padding: 1.5rem;
      }

      .lesson-header {
        margin-bottom: 1.5rem;
      }

      .header-meta {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--el-space-xs) var(--el-space-sm);
        margin-bottom: var(--el-space-xs);
      }

      .header-meta p {
        margin: 0;
      }

      /* At the right edge of the header row. */
      .lesson-feedback-trigger {
        display: inline-flex;
        align-items: center;
        gap: var(--el-space-2xs);
        min-height: 32px;
        margin-left: auto;
        color: var(--el-link);
        font: 500 0.875rem / 1.4 var(--el-font-ui);
        text-decoration: underline;
        text-underline-offset: 0.2em;
      }

      .content-type-badge {
        display: inline-flex;
        align-items: center;
        gap: var(--el-space-2xs);
        color: var(--el-text-muted);
        font-size: 0.875rem;
      }

      .lesson-title {
        margin: 0 0 var(--el-space-xs);
        color: var(--el-text-strong);
        font-family: var(--el-font-display);
        font-size: clamp(1.5rem, 1.2rem + 1.2vw, 2rem);
        font-weight: 600;
        line-height: 1.25;
        text-wrap: balance;
      }

      .lesson-title:focus {
        outline: none;
      }

      .lesson-description {
        margin: 0;
        color: var(--el-text-muted);
        font-size: 1.0625rem;
        line-height: var(--el-leading-body);
      }

      .lesson-facts {
        display: flex;
        flex-wrap: wrap;
        gap: var(--el-space-2xs) var(--el-space-md);
        margin: var(--el-space-sm) 0 0;
        color: var(--el-text-muted);
        font-size: 0.875rem;
      }

      .lesson-facts span {
        display: inline-flex;
        align-items: center;
        gap: var(--el-space-2xs);
      }

      .flag-tag {
        padding: var(--el-space-2xs) var(--el-space-xs);
        color: var(--el-caution);
        background: var(--el-caution-soft);
        border: 1px solid var(--el-caution-line);
        border-radius: var(--el-radius-sm);
        font-size: 0.875rem;
        font-weight: 600;
      }

      .flag-disputed,
      .flag-partial-revocation {
        color: var(--el-error);
        background: var(--el-error-soft);
        border-color: var(--el-error-line);
      }

      .flag-under-review,
      .flag-appeal-pending {
        color: var(--el-info);
        background: var(--el-info-soft);
        border-color: var(--el-info-line);
      }

      .flag-reason {
        font-weight: 400;
      }

      .lesson-content {
        flex: 1;
        min-height: 0;
      }

      .content-fallback {
        line-height: 1.6;
      }

      .markdown-content {
        font-size: 1rem;
      }

      .raw-content {
        font-family: var(--el-font-mono);
        font-size: 0.875rem;
        background: var(--el-surface-2);
        padding: 1rem;
        border-radius: var(--el-radius-md);
        overflow-x: auto;
        white-space: pre-wrap;
      }

      /* Flow layout: the host scrolls the document, so this view must not be
         a scroll box of its own — an inner overflow would clip anything the
         renderer parks outside the column (the wide-screen Contents gutter)
         and would defeat sticky positioning inside it. */
      .lesson-view.flow {
        height: auto;
        overflow: visible;
      }

      /* The host sets the measure and the gutter. */
      .lesson-view.flow .lesson-main {
        overflow: visible;
        padding: 0;
      }

      /* The exploration sidebar's chrome (toggle/panel/backdrop/responsive
         breakpoints) lives in app-exploration-sidebar. Its host uses
         display: contents, so the inner .exploration-panel resolves its
         pinned/off-canvas positioning against this .lesson-view flex container,
         keeping the desktop rail in-flow beside .lesson-main exactly as before. */

      /* Desktop layout — drop the main column's right padding when the rail is
         pinned (path mode), matching the legacy behavior. */
      @media (min-width: 1024px) {
        .lesson-view:not(.standalone) .lesson-main {
          padding-right: 0;
        }
      }
    `,
  ],
})
export class LessonViewComponent implements OnChanges, OnDestroy {
  /** The content node to display */
  @Input({ required: true }) content!: ContentNode;

  /** Optional path context for breadcrumbs and return navigation */
  @Input() pathContext?: PathContext;

  /** Exploration mode - affects layout */
  @Input() explorationMode: 'path' | 'standalone' = 'path';

  /**
   * Scroll model. 'fill' (default) makes this view a fixed-height box whose
   * main column scrolls internally (an embedded activity in focused view). 'flow' lets
   * the document scroll and keeps the view free of inner overflow.
   */
  @Input() layout: 'fill' | 'flow' = 'fill';

  /** Human ID for quiz tracking (required for inline quiz) */
  @Input() humanId?: string;

  /** Whether to show inline quiz after content */
  @Input() showInlineQuiz = false;

  /** Refresh key - when changed, triggers content reload (for focused view) */
  @Input() refreshKey?: number;

  /**
   * The host reserves a left gutter (--markdown-toc-gutter) on wide screens;
   * renderers that carry a table of contents park it there instead of in an
   * overlay. Forwarded to the renderer when it declares the input.
   */
  @Input() tocGutter = false;

  /** Emitted when user clicks on related content to explore */
  @Output() exploreContent = new EventEmitter<string>();

  /** Emitted when user wants to explore in full graph */
  @Output() exploreInGraph = new EventEmitter<void>();

  /** Emitted when an interactive renderer completes */
  @Output() complete = new EventEmitter<RendererCompletionEvent>();

  /** Emitted when inline quiz is completed */
  @Output() quizCompleted = new EventEmitter<InlineQuizCompletionEvent>();

  /** Emitted when practiced attestation is earned from inline quiz */
  @Output() practicedEarned = new EventEmitter<void>();

  /** ViewChild for dynamic renderer injection */
  @ViewChild('rendererHost', { read: ViewContainerRef, static: false })
  rendererHost!: ViewContainerRef;

  /**
   * Whether the exploration panel is open. Desktop (≥1024px — the sidebar's
   * CSS breakpoint) starts OPEN: at that width the panel renders as an in-flow
   * rail, its mobile toggle is display:none, and a closed panel would leave the
   * learner no affordance to ever open it. Mobile starts closed (off-canvas,
   * opened via the Explore toggle).
   */
  explorationPanelOpen = typeof window !== 'undefined' && window.innerWidth >= 1024;

  /** Whether we have a registered renderer for this content */
  hasRegisteredRenderer = false;

  private rendererRef: ComponentRef<ContentRenderer> | null = null;
  private rendererSubscription: Subscription | null = null;
  private readonly destroy$ = new Subject<void>();

  private readonly rendererRegistry = inject(RendererRegistryService);
  private readonly cdr = inject(ChangeDetectorRef);
  private readonly eprResolver: ILamadEprResolver = inject(LAMAD_EPR_RESOLVER);
  private readonly eprNav: ILamadEprNav = inject(LAMAD_EPR_NAV);

  eprRelationships: EprRelationship[] = [];

  private readonly governanceApi = inject(GovernanceApiService);

  /** Substrate governance views bound to <elohim-feedback-mechanism-gateway>. */
  mechanismSelection: MechanismSelection | null = null;
  accumulationStatus: AccumulationStatus | null = null;
  governanceLoading = false;

  private readonly sanitizer = inject(DomSanitizer);
  private descriptionCache: { source: string; html: string | null } | null = null;

  /** Description with inline markdown (links, emphasis) rendered and sanitized. */
  get descriptionHtml(): string | null {
    const source = this.content?.description ?? '';
    if (!this.descriptionCache || this.descriptionCache.source !== source) {
      this.descriptionCache = { source, html: this.renderDescription(source) };
    }
    return this.descriptionCache.html;
  }

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['content'] && this.content) {
      // Load renderer after view updates
      setTimeout(() => this.loadRenderer(), 0);
      // Load EPR relationships (protocol-level relationships from EPR Head)
      this.loadEprRelationships(this.content.id);
      this.loadGovernanceViews(this.content.id);
    }
    // Handle refresh trigger (for focused view mode)
    if (changes['refreshKey'] && !changes['refreshKey'].firstChange) {
      setTimeout(() => this.loadRenderer(), 0);
    }
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
    this.destroyRenderer();
  }

  /**
   * Handle click on related concept.
   */
  onRelatedConceptClick(conceptId: string): void {
    this.exploreContent.emit(conceptId);
  }

  /**
   * Handle explore in full graph button.
   */
  onExploreInGraphClick(): void {
    this.exploreInGraph.emit();
  }

  /**
   * Handle inline quiz completion.
   */
  onInlineQuizCompleted(event: InlineQuizCompletionEvent): void {
    this.quizCompleted.emit(event);
  }

  /**
   * Handle practiced attestation earned from inline quiz.
   */
  onPracticedAttestation(): void {
    this.practicedEarned.emit();
  }

  /** "How it's governed" on the record's own page, where a concern can be sent. */
  concernHref(): string {
    return `${eprToUniversalHref({ id: this.content.id, tier: 'head' })}#governed`;
  }

  /** The page where people say where they agree and differ about this content. */
  openSensemaking(): void {
    const about = new URLSearchParams({ entityType: 'content', entityId: this.content.id });
    this.eprNav.navigate(`/community/governance/sensemaking?${about}`);
  }

  /**
   * Get display label for content type.
   */
  getContentTypeLabel(): string {
    const labels: Record<string, string> = {
      epic: 'Epic',
      feature: 'Feature',
      scenario: 'Scenario',
      concept: 'Concept',
      simulation: 'Simulation',
      video: 'Video',
      assessment: 'Assessment',
      'discovery-assessment': 'Self-Discovery', // Enneagram, learning style, etc.
      organization: 'Organization',
      'book-chapter': 'Chapter',
      tool: 'Tool',
      role: 'Role',
      path: 'Path',
    };
    return labels[this.content.contentType] ?? sentenceCase(this.content.contentType);
  }

  getTypeIcon(): IconName {
    return getContentTypeIcon(this.content.contentType);
  }

  /** Who can see this. A record that does not say is not a record that says everyone. */
  getReachIcon(): IconName | undefined {
    return this.content.reach ? reachIcon(this.content.reach) : 'visibility';
  }

  getReachWords(): string {
    const words: Record<string, string> = {
      commons: 'Open to everyone',
      public: 'Open to everyone',
      community: 'Open to members of a community',
      familiar: 'Open to people who share a circle with its steward',
      trusted: 'Open to people its steward trusts',
      intimate: 'Open to people close to its steward',
      private: 'Open only to the person who made it',
      self: 'Open only to the person who made it',
    };
    return words[this.content.reach ?? ''] ?? 'Who can see this is not recorded';
  }

  /** How many people look after it, or null when the record does not say. */
  getStewardWords(): string | null {
    const stewards = this.content.stewardedBy;
    if (!stewards) return null;
    if (stewards.length === 0) return 'Nobody looks after this yet';
    return stewards.length === 1
      ? 'One person looks after this'
      : `${stewards.length} people look after this`;
  }

  /** Notices put on this content by governance. */
  getFlags(): { type: string; reason: string; flaggedAt: string }[] {
    return this.content?.flags || [];
  }

  getFlagLabel(type: string): string {
    const labels: Record<string, string> = {
      disputed: 'Disputed',
      outdated: 'Outdated',
      'appeal-pending': 'Appeal Pending',
      'under-review': 'Under Review',
      'partial-revocation': 'Partial Revocation',
    };
    return labels[type] ?? sentenceCase(type);
  }

  getFlagClass(type: string): string {
    return `flag-tag flag-${type}`;
  }

  /**
   * Get content as string for fallback rendering.
   */
  getContentString(): string {
    if (!this.content?.content) return '';
    const content = this.content.content;
    return typeof content === 'string' ? content : JSON.stringify(content, null, 2);
  }

  /**
   * Check if content is markdown.
   */
  isMarkdown(): boolean {
    return this.content?.contentFormat === 'markdown';
  }

  /**
   * Content descriptions are authored as markdown (seed data carries
   * `[label](url)` links); render the inline subset and sanitize the result.
   */
  private renderDescription(description: string | undefined): string | null {
    const text = (description ?? '').trim();
    if (!text) return null;
    const html = marked.parseInline(text, { async: false });
    return this.sanitizer.sanitize(SecurityContext.HTML, html) || null;
  }

  /**
   * Load the appropriate renderer for the content.
   */
  private loadRenderer(): void {
    if (!this.content || !this.rendererHost) {
      this.hasRegisteredRenderer = false;
      this.cdr.markForCheck();
      return;
    }

    // Clean up previous renderer
    this.destroyRenderer();
    this.rendererHost.clear();

    // Get the renderer component
    const rendererComponent = this.rendererRegistry.getRenderer(this.content);

    if (!rendererComponent) {
      this.hasRegisteredRenderer = false;
      this.cdr.markForCheck();
      return;
    }

    this.hasRegisteredRenderer = true;

    // Create the renderer
    this.rendererRef = this.rendererHost.createComponent(rendererComponent);
    this.rendererRef.setInput('node', this.content);

    // Set embedded mode if supported
    if ('embedded' in this.rendererRef.instance) {
      this.rendererRef.setInput('embedded', true);
    }
    // This page shows the title and description, so the renderer must not repeat them.
    if ('titleShown' in this.rendererRef.instance) {
      this.rendererRef.setInput('titleShown', true);
    }
    if ('tocGutter' in this.rendererRef.instance) {
      this.rendererRef.setInput('tocGutter', this.tocGutter);
    }

    // Subscribe to completion events if interactive
    const instance = this.rendererRef.instance as InteractiveRenderer;
    if (instance.complete) {
      this.rendererSubscription = instance.complete.subscribe(event => {
        this.complete.emit(event);
      });
    }

    this.cdr.markForCheck();
  }

  /**
   * Load EPR relationships from the EPR Head for this content.
   */
  private loadEprRelationships(contentId: string): void {
    this.eprRelationships = [];
    this.eprResolver
      .resolveEprHead(contentId)
      .pipe(takeUntil(this.destroy$))
      .subscribe(head => {
        if (this.content?.id !== contentId) return; // navigated on
        this.eprRelationships = (head?.relationships ?? []) as EprRelationship[];
        this.cdr.markForCheck();
      });
  }

  /**
   * Fetch the substrate's mechanism selection and accumulation status for this
   * content (the backend decides both; this only binds them to the element).
   * .then/.catch rather than native await: zone.js reports a rejection that an
   * await handles as uncaught.
   */
  private loadGovernanceViews(contentId: string): void {
    this.governanceLoading = true;
    this.mechanismSelection = null;
    this.accumulationStatus = null;
    Promise.all([
      this.governanceApi.getMechanismSelection('content', contentId),
      this.governanceApi.getAccumulationStatus('content', contentId),
    ])
      .then(([mechanismView, accumulationView]) => {
        if (this.content?.id !== contentId) return; // navigated on
        this.mechanismSelection = {
          level: mechanismView.level as 0 | 1 | 2,
          renderTarget: mechanismView.renderTarget as 'angular' | 'psephos',
        };
        this.accumulationStatus = {
          readyForSensemaking: accumulationView.readyForSensemaking,
          controversyDetected: accumulationView.controversyDetected,
          settled: accumulationView.settled,
        };
      })
      .catch(() => {
        // Governance views are supplemental — the gateway is simply not shown.
        if (this.content?.id !== contentId) return;
        this.mechanismSelection = null;
        this.accumulationStatus = null;
      })
      .finally(() => {
        if (this.content?.id !== contentId) return;
        this.governanceLoading = false;
        this.cdr.markForCheck();
      });
  }

  /**
   * Clean up the renderer.
   */
  private destroyRenderer(): void {
    if (this.rendererSubscription) {
      this.rendererSubscription.unsubscribe();
      this.rendererSubscription = null;
    }
    if (this.rendererRef) {
      this.rendererRef.destroy();
      this.rendererRef = null;
    }
  }
}
