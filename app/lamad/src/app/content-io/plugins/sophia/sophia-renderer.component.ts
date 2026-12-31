/**
 * SophiaRendererComponent - Content renderer for Sophia assessments.
 *
 * This component implements the InteractiveRenderer interface to integrate
 * with the lamad content system. It renders Sophia moments and emits
 * completion events with Recognition results.
 *
 * Features:
 * - Unified mastery and discovery/reflection mode rendering
 * - Progress tracking for multi-moment assessments
 * - Subscale aggregation for discovery assessments
 * - Recognition-based completion events
 */

import { CommonModule } from '@angular/common';
import {
  Component,
  Input,
  Output,
  EventEmitter,
  ViewChild,
  OnInit,
  OnDestroy,
  OnChanges,
  SimpleChanges,
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  ElementRef,
  inject,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { RouterModule } from '@angular/router';

// @coverage: 92.7% (2026-02-24)

import { Subject } from 'rxjs';

import { isAssessmentNode } from '../../../generated/content-node-types';
import { ContentNode } from '../../../models/content-node.model';
import { AssessmentCompletionSummaryComponent } from '../../../quiz-engine/components/assessment-completion-summary/assessment-completion-summary.component';
// Importing the instruments registers them; without them no answer has a meaning.
import '../../../quiz-engine/instruments';
import {
  ContentRenderer,
  InteractiveRenderer,
  RendererCompletionEvent,
} from '../../interfaces/content-format-plugin.interface';

import {
  getPsycheAPI,
  type PsycheAPI,
  type AggregatedReflection,
  type ReflectionRecognition,
  type UserInputMap,
} from './sophia-element-loader';
import { contributionsOf, type Moment, type Recognition } from './sophia-moment.model';
import { SophiaWrapperComponent } from './sophia-wrapper.component';

// ─────────────────────────────────────────────────────────────────────────────
// Mode Configuration
// ─────────────────────────────────────────────────────────────────────────────

type AssessmentMode = 'mastery' | 'discovery' | 'reflection';

interface ModeConfig {
  submitButtonText: string;
  nextButtonText: string;
  showFeedback: boolean;
  showCorrectness: boolean;
  trackSubscales: boolean;
}

// Discovery and reflection modes use the same configuration (no correct answers)
const DISCOVERY_CONFIG: ModeConfig = {
  submitButtonText: 'Continue',
  nextButtonText: 'Continue',
  showFeedback: false,
  showCorrectness: false,
  trackSubscales: true,
};

const MODE_PRESETS: Record<AssessmentMode, ModeConfig> = {
  mastery: {
    submitButtonText: 'Check Answer',
    nextButtonText: 'Next Question',
    showFeedback: true,
    showCorrectness: true,
    trackSubscales: false,
  },
  discovery: DISCOVERY_CONFIG,
  reflection: DISCOVERY_CONFIG,
};

@Component({
  selector: 'app-sophia-renderer',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [
    CommonModule,
    RouterModule,
    SophiaWrapperComponent,
    AssessmentCompletionSummaryComponent,
  ],
  template: `
    <div class="sophia-renderer">
      <!-- Results View -->
      @if (showResults) {
        <app-assessment-completion-summary
          [mode]="assessmentMode"
          [title]="title"
          [contentNodeId]="node?.id ?? ''"
          [instrumentId]="resolvedInstrumentId"
          [subscaleScores]="aggregatedReflection?.subscaleTotals ?? null"
          [normalizedScores]="aggregatedReflection?.normalizedScores ?? null"
          [primaryType]="resolvedPrimaryType"
          [score]="assessmentMode === 'mastery' ? masteryScorePercent : null"
          [passed]="assessmentMode === 'mastery' ? masteryPassed : null"
          [correctCount]="assessmentMode === 'mastery' ? demonstratedCount : null"
          [totalCount]="totalMoments"
          [canContinue]="nextStepButton() !== null"
          (continue)="completeAndContinue()"
          data-testid="sophia-completion-summary"
        />
      } @else if (node && totalMoments === 0) {
        <elohim-state-panel state="could-not-load" no-retry data-testid="sophia-no-questions">
          <h2 slot="heading">This quiz has no questions to show</h2>
          <p>Its record arrived, but no question in it could be read.</p>
        </elohim-state-panel>
      } @else {
        <!-- Header (hidden during results) -->
        <header class="quiz-header" *ngIf="showHeader && (!titleShown || totalMoments > 1)">
          <h3 class="quiz-title" *ngIf="!titleShown">{{ title }}</h3>
          <div class="quiz-progress" *ngIf="totalMoments > 1">
            <span class="progress-text">{{ currentMomentIndex + 1 }} of {{ totalMoments }}</span>
            <div class="progress-bar" aria-hidden="true">
              <div class="progress-fill" [style.width.%]="progressPercentage"></div>
            </div>
          </div>
        </header>

        <!-- Moment Area -->
        <div class="moment-container">
          <app-sophia-question
            #momentComponent
            [moment]="currentMoment"
            [mode]="assessmentMode"
            [initialUserInput]="currentInitialUserInput"
            [reviewMode]="reviewMode"
            (recognized)="handleRecognition($event)"
            (answerChanged)="handleAnswerChange($event)"
            (ready)="handleReady()"
          ></app-sophia-question>
        </div>

        <!-- Feedback (mastery mode only) -->
        <div
          class="feedback-container"
          *ngIf="showFeedback && modeConfig.showCorrectness && lastRecognition?.mastery"
        >
          <div
            class="feedback"
            role="status"
            [class.correct]="lastRecognition?.mastery?.demonstrated"
            [class.incorrect]="lastRecognition && !lastRecognition.mastery?.demonstrated"
          >
            <span class="feedback-icon">
              <elohim-icon
                [attr.name]="lastRecognition?.mastery?.demonstrated ? 'check' : 'refresh'"
              ></elohim-icon>
            </span>
            <span class="feedback-text">
              {{ lastRecognition?.mastery?.demonstrated ? 'Correct!' : 'Not quite.' }}
            </span>
            <span class="feedback-message" *ngIf="lastRecognition?.mastery?.message">
              {{ lastRecognition?.mastery?.message }}
            </span>
          </div>
        </div>

        <!-- Controls -->
        <div class="quiz-controls" *ngIf="!reviewMode">
          <!-- Mastery mode: Check Answer button with feedback -->
          <ng-container *ngIf="modeConfig.showFeedback">
            <button
              type="button"
              class="btn btn-primary"
              [disabled]="!hasAnswer || isSubmitting || showFeedback"
              (click)="submitAnswer()"
            >
              {{ submitButtonText }}
            </button>
            <button
              type="button"
              class="btn btn-secondary"
              *ngIf="showNextButton"
              (click)="nextMoment()"
            >
              {{ isLastMoment ? 'See Results' : 'Next Question' }}
            </button>
          </ng-container>

          <!-- Discovery/Reflection mode: single-click flow with Back -->
          <ng-container *ngIf="!modeConfig.showFeedback">
            <button
              type="button"
              class="btn btn-secondary"
              *ngIf="currentMomentIndex > 0"
              (click)="previousMoment()"
            >
              <elohim-icon name="arrow_back"></elohim-icon>
              Back
            </button>

            <!-- Continue button - submits and auto-advances -->
            <button
              type="button"
              class="btn btn-primary"
              [disabled]="!hasAnswer || isSubmitting"
              (click)="submitAnswer()"
              data-testid="sophia-continue"
            >
              {{ isLastMoment ? 'Finish' : 'Continue' }}
            </button>
          </ng-container>
        </div>
      }
    </div>
  `,
  styles: [
    `
      :host {
        display: block;
      }

      .sophia-renderer {
        padding: 1rem;
      }

      .quiz-header {
        margin-bottom: 1.5rem;
      }

      .quiz-title {
        margin: 0 0 0.5rem;
        font-size: 1.25rem;
        font-weight: 600;
        color: var(--el-text-strong);
      }

      .quiz-progress {
        display: flex;
        align-items: center;
        gap: 1rem;
      }

      .progress-text {
        font-size: 0.875rem;
        color: var(--el-text);
      }

      .progress-bar {
        flex: 1;
        height: 6px;
        background: var(--el-surface-3);
        border-radius: 3px;
        overflow: hidden;
      }

      .progress-fill {
        height: 100%;
        background: var(--el-action);
        border-radius: 3px;
        transition: width 0.3s ease;
      }

      .moment-container {
        margin-bottom: 1.5rem;
      }

      .feedback-container {
        margin-bottom: 1rem;
      }

      .feedback {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        padding: 0.75rem 1rem;
        border-radius: var(--el-radius-md);
        font-size: 0.9375rem;
      }

      .feedback.correct {
        background: var(--el-success-soft);
        color: var(--el-success);
      }

      .feedback.incorrect {
        background: var(--el-error-soft);
        color: var(--el-error);
      }

      .feedback-icon {
        font-size: 1.25rem;
        font-weight: bold;
      }

      .feedback-message {
        margin-left: auto;
        font-size: 0.875rem;
      }

      .quiz-controls {
        display: flex;
        flex-wrap: wrap;
        gap: 0.75rem;
        padding-top: 1rem;
        border-top: 1px solid var(--el-border);
      }

      .btn {
        display: inline-flex;
        align-items: center;
        gap: 0.5rem;
        min-block-size: 44px;
        padding: 0.625rem 1.25rem;
        border: 1px solid transparent;
        border-radius: var(--el-radius-md);
        font: inherit;
        font-size: 1rem;
        font-weight: 500;
        cursor: pointer;
        transition: background-color 0.2s;
      }

      .btn:focus-visible {
        outline: 2px solid var(--el-focus-ring);
        outline-offset: 2px;
      }

      .btn:disabled {
        background: var(--el-surface-3);
        color: var(--el-text-muted);
        cursor: not-allowed;
      }

      .btn-primary:not(:disabled) {
        background: var(--el-action);
        color: var(--el-on-action);
      }

      .btn-primary:hover:not(:disabled) {
        background: var(--el-action-hover);
      }

      .btn-secondary {
        background: var(--el-surface-2);
        border-color: var(--el-border-control);
        color: var(--el-text-strong);
      }

      .btn-secondary:hover:not(:disabled) {
        background: var(--el-surface-3);
      }
    `,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SophiaRendererComponent
  implements ContentRenderer, InteractiveRenderer, OnInit, OnChanges, OnDestroy
{
  private readonly cdr = inject(ChangeDetectorRef);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly destroy$ = new Subject<void>();

  // ─────────────────────────────────────────────────────────────────────────
  // ContentRenderer Interface
  // ─────────────────────────────────────────────────────────────────────────

  @Input() node!: ContentNode;

  // ─────────────────────────────────────────────────────────────────────────
  // InteractiveRenderer Interface
  // ─────────────────────────────────────────────────────────────────────────

  @Output() complete = new EventEmitter<RendererCompletionEvent>();

  // ─────────────────────────────────────────────────────────────────────────
  // Additional Inputs
  // ─────────────────────────────────────────────────────────────────────────

  @Input() showHeader = true;
  /** The page around this one already shows the record's title as its h1. */
  @Input() titleShown = false;
  @Input() reviewMode = false;

  // ─────────────────────────────────────────────────────────────────────────
  // View References
  // ─────────────────────────────────────────────────────────────────────────

  @ViewChild('momentComponent') momentComponent!: SophiaWrapperComponent;

  // ─────────────────────────────────────────────────────────────────────────
  // State
  // ─────────────────────────────────────────────────────────────────────────

  moments: Moment[] = [];
  currentMomentIndex = 0;
  hasAnswer = false;
  isSubmitting = false;
  showFeedback = false;
  showNextButton = false;
  showResults = false;
  private completionEmitted = false;
  lastRecognition: Recognition | null = null;

  // Scoring
  recognitions: Recognition[] = [];
  demonstratedCount = 0;

  // Assessment mode
  assessmentMode: AssessmentMode = 'mastery';
  modeConfig: ModeConfig = MODE_PRESETS.mastery;

  // Psyche API for discovery/reflection aggregation (loaded lazily)
  private psycheAPI: PsycheAPI | null = null;

  // Reflection recognitions for psyche-core aggregation, one per moment: an answer
  // changed after going back replaces the earlier one.
  private readonly reflectionRecognitions = new Map<string, ReflectionRecognition>();

  // Answer persistence for navigation (momentId → userInput)
  private readonly answersMap = new Map<string, UserInputMap>();

  // Aggregated reflection data (populated via Psyche API)
  aggregatedReflection: AggregatedReflection | null = null;

  // ─────────────────────────────────────────────────────────────────────────
  // Computed Properties
  // ─────────────────────────────────────────────────────────────────────────

  get title(): string {
    return this.node?.title ?? 'Assessment';
  }

  get currentMoment(): Moment | null {
    return this.moments[this.currentMomentIndex] ?? null;
  }

  get totalMoments(): number {
    return this.moments.length;
  }

  get progressPercentage(): number {
    if (this.totalMoments === 0) return 0;
    return ((this.currentMomentIndex + 1) / this.totalMoments) * 100;
  }

  get isLastMoment(): boolean {
    return this.currentMomentIndex >= this.totalMoments - 1;
  }

  get submitButtonText(): string {
    if (this.isSubmitting) return 'Processing...';
    if (this.showFeedback && this.modeConfig.showFeedback) return 'Submitted';
    return this.modeConfig.submitButtonText;
  }

  /** Get stored user input for current moment (for answer restoration on navigation) */
  get currentInitialUserInput(): UserInputMap | null {
    if (!this.currentMoment) return null;
    return this.answersMap.get(this.currentMoment.id) ?? null;
  }

  /** Mastery score as percentage (0-100) */
  get masteryScorePercent(): number {
    if (this.totalMoments === 0) return 0;
    return Math.round((this.demonstratedCount / this.totalMoments) * 100);
  }

  /** Whether mastery assessment was passed (70% threshold) */
  get masteryPassed(): boolean {
    return this.masteryScorePercent >= 70;
  }

  /** Instrument ID from the first moment's metadata (discovery/reflection mode) */
  get resolvedInstrumentId(): string | null {
    return this.moments[0]?.metadata?.instrumentId ?? null;
  }

  /** Primary type result derived from Psyche API interpretation (discovery mode) */
  get resolvedPrimaryType(): {
    typeId: string;
    name: string;
    score: number;
  } | null {
    if (!this.psycheAPI || !this.aggregatedReflection) return null;
    const instId = this.resolvedInstrumentId;
    if (!instId) return null;

    try {
      const interp = this.psycheAPI.interpretReflection(instId, this.aggregatedReflection);
      if (interp?.primaryType && this.leadsAlone(interp.primaryType.typeId)) {
        return {
          typeId: interp.primaryType.typeId,
          name: interp.primaryType.typeName,
          score: interp.primaryType.confidence,
        };
      }
    } catch {
      // Interpretation failed — return null for generic summary
    }
    return null;
  }

  /** A tie, or no answer that counted, is not a result. */
  private leadsAlone(typeId: string): boolean {
    const scores = this.aggregatedReflection?.subscaleTotals ?? {};
    if (!(typeId in scores)) return true;
    const others = Object.entries(scores).filter(([id]) => id !== typeId);
    return scores[typeId] > 0 && others.every(([, score]) => score < scores[typeId]);
  }

  // ─────────────────────────────────────────────────────────────────────────
  // Lifecycle
  // ─────────────────────────────────────────────────────────────────────────

  ngOnInit(): void {
    // Initialize Psyche API for discovery/reflection aggregation
    this.psycheAPI = getPsycheAPI();
  }

  ngOnChanges(changes: SimpleChanges): void {
    if (changes['node'] && this.node) {
      this.loadMoments();
      this.cdr.markForCheck();
    }
  }

  ngOnDestroy(): void {
    this.destroy$.next();
    this.destroy$.complete();
  }

  // ─────────────────────────────────────────────────────────────────────────
  // Event Handlers
  // ─────────────────────────────────────────────────────────────────────────

  handleReady(): void {
    this.cdr.markForCheck();
  }

  handleAnswerChange(hasAnswer: boolean): void {
    // Ignore spurious false events when we have a stored answer for this moment
    // (protects against timing edge cases during answer restoration)
    if (!hasAnswer && this.currentMoment && this.answersMap.has(this.currentMoment.id)) {
      return;
    }
    this.hasAnswer = hasAnswer;
    this.cdr.markForCheck();
  }

  handleRecognition(recognition: Recognition): void {
    this.lastRecognition = recognition;
    this.cdr.markForCheck();
  }

  // ─────────────────────────────────────────────────────────────────────────
  // Actions
  // ─────────────────────────────────────────────────────────────────────────

  submitAnswer(): void {
    if (!this.momentComponent || this.isSubmitting || this.showFeedback) {
      return;
    }

    this.isSubmitting = true;
    this.cdr.markForCheck();

    // Get recognition from the Sophia element
    const recognition = this.momentComponent.getRecognition();

    if (recognition) {
      this.processRecognition(recognition);
    }

    this.isSubmitting = false;
    this.cdr.markForCheck();
  }

  private processRecognition(recognition: Recognition): void {
    this.lastRecognition = recognition;

    // Store user input for answer persistence during navigation
    if (this.currentMoment) {
      this.answersMap.set(this.currentMoment.id, recognition.userInput);
    }

    // Update or append recognition (for cases where user changes answer on previous question)
    this.updateRecognitionsList(recognition);
    this.demonstratedCount = this.recognitions.filter(r => r.mastery?.demonstrated).length;

    const isDiscoveryOrReflection =
      this.assessmentMode === 'discovery' || this.assessmentMode === 'reflection';

    if (isDiscoveryOrReflection) {
      this.handleDiscoverySubmission(recognition);
    } else {
      this.handleMasterySubmission();
    }
  }

  private updateRecognitionsList(recognition: Recognition): void {
    const existingIndex = this.recognitions.findIndex(r => r.momentId === recognition.momentId);
    if (existingIndex >= 0) {
      this.recognitions[existingIndex] = recognition;
    } else {
      this.recognitions.push(recognition);
    }
  }

  private handleDiscoverySubmission(recognition: Recognition): void {
    // Use Psyche API for aggregation
    this.aggregateViaAPI(recognition);
    // Auto-advance: submit AND move to next in one action (no double-click)
    this.isSubmitting = false;
    if (this.isLastMoment) {
      this.finishAssessment();
    } else {
      this.currentMomentIndex++;
      this.resetMomentState();
      // Note: sophia-question now emits onAnswerChange(true) when initialUserInput
      // restores a valid answer, so we don't need to manually set hasAnswer here
    }
    this.cdr.markForCheck();
  }

  private handleMasterySubmission(): void {
    this.showFeedback = true;
    this.showNextButton = true;
  }

  nextMoment(): void {
    if (this.isLastMoment) {
      this.finishAssessment();
    } else {
      this.currentMomentIndex++;
      this.resetMomentState();
    }
    this.cdr.markForCheck();
  }

  previousMoment(): void {
    if (this.currentMomentIndex > 0) {
      // Save current answer before navigating back (so it persists if user returns)
      if (this.momentComponent && this.currentMoment && this.hasAnswer) {
        const recognition = this.momentComponent.getRecognition();
        if (recognition) {
          this.answersMap.set(this.currentMoment.id, recognition.userInput);
        }
      }

      this.currentMomentIndex--;
      this.hasAnswer = true; // Previous answer will be restored via initialUserInput
      this.showFeedback = false;
      this.showNextButton = false;
      this.lastRecognition =
        this.recognitions.find(r => r.momentId === this.currentMoment?.id) ?? null;
    }
    this.cdr.markForCheck();
  }

  // ─────────────────────────────────────────────────────────────────────────
  // Private Methods
  // ─────────────────────────────────────────────────────────────────────────

  private loadMoments(): void {
    if (!this.node?.content) {
      return;
    }

    const content = this.parseContent();
    if (content === null) {
      return;
    }

    this.moments = this.convertToMoments(content);

    this.initializeAssessmentMode();
  }

  private parseContent(): object | null {
    let content: string | object = this.node?.content;

    // Parse JSON string if needed
    if (typeof content === 'string') {
      try {
        const parsed: unknown = JSON.parse(content);
        if (typeof parsed === 'object' && parsed !== null) {
          content = parsed;
        } else {
          return null;
        }
      } catch {
        return null;
      }
    }

    // Final type guard - content should be object at this point
    return content;
  }

  private convertToMoments(content: object): Moment[] {
    if (Array.isArray(content)) {
      return content.map((item: unknown) => this.toMoment(item as object));
    }
    return [this.toMoment(content)];
  }

  private initializeAssessmentMode(): void {
    if (this.moments.length === 0) return;

    // Typed metadata override: if the node has AssessmentMetadata.mode, use it
    if (isAssessmentNode(this.node)) {
      const metadataMode = this.node.metadata.mode;
      if (metadataMode) {
        this.assessmentMode = metadataMode;
        this.modeConfig = MODE_PRESETS[this.assessmentMode];
        return;
      }
    }

    // Fall back to detecting mode from the first moment's purpose field
    const firstMoment = this.moments[0];
    this.assessmentMode = this.detectModeFromPurpose(firstMoment.purpose);
    this.modeConfig = MODE_PRESETS[this.assessmentMode];

    // Ensure Psyche API is available for discovery/reflection modes
    if (this.assessmentMode !== 'mastery' && !this.psycheAPI) {
      this.psycheAPI = getPsycheAPI();
    }
  }

  private detectModeFromPurpose(purpose: string): 'mastery' | 'discovery' | 'reflection' {
    if (purpose === 'mastery') return 'mastery';
    if (purpose === 'discovery') return 'discovery';
    return 'reflection';
  }

  /**
   * Convert various content formats to a Sophia Moment.
   */
  private toMoment(item: object): Moment {
    const obj = item as Record<string, unknown>;

    // Already a Moment format. Answers are kept per id, so each moment needs one.
    if (obj['purpose'] && obj['content']) {
      const moment = item as Moment;
      return moment.id ? moment : { ...moment, id: this.generateMomentId() };
    }

    // Perseus item format (has 'question' property)
    if (obj['question']) {
      const purpose =
        obj['discoveryMode'] || obj['purpose'] === 'discovery' || obj['purpose'] === 'reflection'
          ? 'reflection'
          : 'mastery';

      return {
        id:
          typeof obj['id'] === 'string' || typeof obj['id'] === 'number'
            ? String(obj['id'])
            : this.generateMomentId(),
        purpose,
        content: obj['question'] as Moment['content'],
        hints: obj['hints'] as Moment['hints'],
        subscaleContributions: obj['subscaleContributions'] as Moment['subscaleContributions'],
        metadata: obj['metadata'] as Moment['metadata'],
      };
    }

    // Default: treat as raw content (requires explicit cast through unknown)
    return {
      id: this.generateMomentId(),
      purpose: 'mastery',
      content: obj as unknown as Moment['content'],
    };
  }

  /**
   * Generate a unique moment ID.
   * Uses crypto.randomUUID for secure random IDs when available.
   */
  private generateMomentId(): string {
    // Use crypto.randomUUID if available (modern browsers)
    if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
      return `moment-${crypto.randomUUID().substring(0, 9)}`;
    }
    // Fallback: use crypto.getRandomValues for better randomness than Math.random
    const array = new Uint32Array(1);
    crypto.getRandomValues(array);
    return `moment-${array[0].toString(36).substring(0, 9)}`;
  }

  /**
   * Aggregate recognition data using the Psyche API.
   * This delegates to sophia's built-in aggregation functions.
   */
  private aggregateViaAPI(recognition: Recognition): void {
    // Convert to ReflectionRecognition format for the Psyche API
    const reflectionRecognition: ReflectionRecognition = {
      momentId: recognition.momentId,
      purpose: 'reflection',
      userInput: recognition.userInput,
      reflection: recognition.reflection ?? {
        subscaleContributions:
          recognition.resonance?.subscaleContributions ??
          contributionsOf(
            this.moments.find(moment => moment.id === recognition.momentId),
            recognition.userInput
          ),
      },
      timestamp: recognition.timestamp ?? Date.now(),
    };

    this.reflectionRecognitions.set(recognition.momentId, reflectionRecognition);
    const current = [...this.reflectionRecognitions.values()];

    // Ensure Psyche API is available
    this.psycheAPI ??= getPsycheAPI();

    // Use Psyche API for aggregation if available
    this.aggregatedReflection = this.psycheAPI
      ? this.psycheAPI.aggregateReflections(current, { normalization: 'sum' })
      : aggregateWithoutPsyche(current);
  }

  private resetMomentState(): void {
    this.hasAnswer = false;
    this.showFeedback = false;
    this.showNextButton = false;
    this.lastRecognition = null;
  }

  private finishAssessment(): void {
    // Show results view for all assessment modes
    this.showResults = true;
    // The assessment is complete here, whether or not the learner goes on to a next step.
    this.emitCompletion();
    this.cdr.markForCheck();
  }

  /** Called when the learner chooses "Continue" on the results view. */
  completeAndContinue(): void {
    this.emitCompletion();
    // Let the path take in the completion before it moves on.
    setTimeout(() => this.nextStepButton()?.click(), 100);
  }

  /**
   * The step player's own "Next" button, or null when this assessment is not in
   * a path or is its last step. There is then nowhere to continue to.
   */
  nextStepButton(): HTMLButtonElement | null {
    const player = this.host.nativeElement.closest('app-path-navigator');
    return player?.querySelector('[data-testid="path-nav-next"]:not([disabled])') ?? null;
  }

  private emitCompletion(): void {
    if (this.completionEmitted) return;
    this.completionEmitted = true;

    const isDiscoveryOrReflection =
      this.assessmentMode === 'discovery' || this.assessmentMode === 'reflection';
    if (isDiscoveryOrReflection) {
      this.emitReflectionCompletion();
    } else {
      this.emitMasteryCompletion();
    }
  }

  private emitMasteryCompletion(): void {
    const score = this.demonstratedCount / Math.max(this.totalMoments, 1);
    const passed = score >= 0.7;

    const event: RendererCompletionEvent = {
      type: 'quiz',
      passed,
      score: Math.round(score * 100),
      details: {
        correct: this.demonstratedCount,
        total: this.totalMoments,
        recognitions: this.recognitions,
        moments: this.moments.map((m, i) => ({
          id: m.id,
          correct: this.recognitions[i]?.mastery?.demonstrated ?? false,
          score: this.recognitions[i]?.mastery?.score ?? 0,
        })),
      },
    };

    this.complete.emit(event);
  }

  private emitReflectionCompletion(): void {
    // Guard against null/undefined aggregatedReflection
    if (!this.aggregatedReflection?.subscaleTotals) {
      // Emit basic completion event without subscale details
      const event: RendererCompletionEvent = {
        type: 'quiz',
        passed: true,
        score: 100,
        details: {
          assessmentMode: this.assessmentMode,
          recognitions: this.recognitions,
          total: this.totalMoments,
          correct: this.totalMoments,
        },
      };
      this.complete.emit(event);
      return;
    }

    // Calculate primary subscale (highest scoring)
    let primarySubscale = '';
    const totals = this.aggregatedReflection.subscaleTotals;

    // Use manual calculation to avoid Psyche API edge cases
    if (totals && typeof totals === 'object') {
      let maxScore = 0;
      for (const [subscale, score] of Object.entries(totals)) {
        if (typeof score === 'number' && score > maxScore) {
          maxScore = score;
          primarySubscale = subscale;
        }
      }
    }

    const event: RendererCompletionEvent = {
      type: 'quiz',
      passed: true, // Discovery/reflection always "passes"
      score: 100,
      details: {
        assessmentMode: this.assessmentMode,
        subscaleTotals: { ...this.aggregatedReflection.subscaleTotals },
        normalizedScores: { ...this.aggregatedReflection.normalizedScores },
        primarySubscale,
        aggregatedReflection: { ...this.aggregatedReflection },
        recognitions: this.recognitions,
        total: this.totalMoments,
        correct: this.totalMoments,
      },
    };

    this.complete.emit(event);
  }
}

/**
 * Sums each subscale over the current answers. Used only when the Psyche API has
 * not loaded.
 */
function aggregateWithoutPsyche(answers: ReflectionRecognition[]): AggregatedReflection {
  const subscaleTotals: Record<string, number> = {};
  const subscaleCounts: Record<string, number> = {};
  for (const answer of answers) {
    for (const [subscale, value] of Object.entries(
      answer.reflection?.subscaleContributions ?? {}
    )) {
      subscaleTotals[subscale] = (subscaleTotals[subscale] ?? 0) + value;
      subscaleCounts[subscale] = (subscaleCounts[subscale] ?? 0) + 1;
    }
  }

  const total = Object.values(subscaleTotals).reduce((sum, value) => sum + value, 0) || 1;
  return {
    subscaleTotals,
    subscaleCounts,
    normalizedScores: Object.fromEntries(
      Object.entries(subscaleTotals).map(([subscale, value]) => [subscale, value / total])
    ),
    momentCount: answers.length,
    momentIds: answers.map(answer => answer.momentId),
    aggregatedAt: Date.now(),
  };
}
