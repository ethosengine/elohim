/**
 * SophiaWrapperComponent - Angular component wrapping Sophia custom element.
 *
 * This component provides an Angular-friendly interface to the Sophia
 * assessment renderer, handling both mastery and discovery/reflection modes.
 *
 * @example
 * ```html
 * <app-sophia-question
 *   [moment]="momentData"
 *   [mode]="'reflection'"
 *   (recognized)="handleRecognition($event)"
 *   (answerChanged)="handleAnswerChange($event)">
 * </app-sophia-question>
 * ```
 */

import { CommonModule } from '@angular/common';
import {
  Component,
  Input,
  Output,
  EventEmitter,
  AfterViewInit,
  OnDestroy,
  OnChanges,
  SimpleChanges,
  ElementRef,
  ViewChild,
  CUSTOM_ELEMENTS_SCHEMA,
  ChangeDetectionStrategy,
  ChangeDetectorRef,
  inject,
} from '@angular/core';

// @coverage: 29.9% (2026-02-24)

import {
  registerSophiaElement,
  type SophiaQuestionElement,
  type UserInputMap,
  getSophiaElement,
} from './sophia-element-loader';

import type { Moment, Recognition } from './sophia-moment.model';

@Component({
  selector: 'app-sophia-question',
  standalone: true,
  imports: [CommonModule],
  template: `
    @if (!initialized) {
      <elohim-state-panel [attr.state]="loadError ? 'could-not-load' : 'loading'" (retry)="retry()">
        @if (loadError) {
          <h2 slot="heading">We couldn't load this question</h2>
          <p>The part of the app that draws questions did not arrive.</p>
        } @else {
          <h2 slot="heading">Loading the question</h2>
        }
      </elohim-state-panel>
    }
    <div class="sophia-wrapper" #container>
      <sophia-question
        #sophiaElement
        [attr.review-mode]="reviewMode ? '' : null"
        [attr.mode]="mode"
      ></sophia-question>
    </div>
  `,
  styles: [
    `
      :host {
        display: block;
      }

      /* Sophia draws the question in its own shadow root and reads these. */
      sophia-question {
        font-family: inherit;
        --sophia-container-padding: 0;
        --sophia-bg-color: transparent;
        --sophia-bg-secondary: var(--el-surface-2);
        --sophia-surface-color: var(--el-surface);
        --sophia-text-color: var(--el-text-strong);
        --sophia-text-secondary: var(--el-text);
        --sophia-text-tertiary: var(--el-text-muted);
        --sophia-border-color: var(--el-border);
        --sophia-border-focus: var(--el-focus-ring);
        /* Sophia writes in white on this colour, so it stays deep by day and by night. */
        --sophia-primary-color: var(--el-green-deep);
        --sophia-primary-hover: var(--el-action-hover);
        --sophia-primary-active: var(--el-green-deep);
        --sophia-hover-overlay: var(--el-surface-hover);
        --sophia-selection-bg: var(--el-action-soft);
        --sophia-input-bg: var(--el-surface);
        --sophia-input-border: var(--el-border-control);
        --sophia-input-focus: var(--el-focus-ring);
        --sophia-success: var(--el-success);
        --sophia-success-bg: var(--el-success-soft);
        --sophia-correct-highlight: var(--el-success-soft);
        --sophia-error: var(--el-error);
        --sophia-error-bg: var(--el-error-soft);
        --sophia-incorrect-highlight: var(--el-error-soft);
      }
    `,
  ],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SophiaWrapperComponent implements AfterViewInit, OnDestroy, OnChanges {
  private readonly cdr = inject(ChangeDetectorRef);

  // ─────────────────────────────────────────────────────────────────────────
  // Inputs
  // ─────────────────────────────────────────────────────────────────────────

  /** The Sophia Moment to render */
  @Input() moment: Moment | null = null;

  /** Assessment mode: mastery (graded), discovery, or reflection (psychometric) */
  @Input() mode: 'mastery' | 'discovery' | 'reflection' = 'mastery';

  /** Instrument ID for psyche-core lookup */
  @Input() instrumentId: string | null = null;

  /** Review mode (read-only with results) */
  @Input() reviewMode = false;

  /** Initial user input for answer persistence (set before moment when navigating back) */
  @Input() initialUserInput: UserInputMap | null = null;

  /** Auto-focus on load */
  @Input() autoFocus = false;

  // ─────────────────────────────────────────────────────────────────────────
  // Outputs
  // ─────────────────────────────────────────────────────────────────────────

  /** Emitted when a recognition result is produced */
  @Output() recognized = new EventEmitter<Recognition>();

  /** Emitted when the answer state changes */
  @Output() answerChanged = new EventEmitter<boolean>();

  /** Emitted when the component is ready */
  @Output() ready = new EventEmitter<void>();

  // ─────────────────────────────────────────────────────────────────────────
  // View References
  // ─────────────────────────────────────────────────────────────────────────

  @ViewChild('container') private readonly container!: ElementRef<HTMLDivElement>;

  private sophiaElement: SophiaQuestionElement | null = null;
  initialized = false;
  loadError: string | null = null;
  private pendingMoment: Moment | null = null;
  private hasPendingMomentChange = false;

  // ─────────────────────────────────────────────────────────────────────────
  // Lifecycle
  // ─────────────────────────────────────────────────────────────────────────

  ngAfterViewInit(): void {
    void this.initializeAsync();
  }

  /** Ask again for the element that draws questions. */
  retry(): void {
    this.loadError = null;
    this.cdr.markForCheck();
    void this.initializeAsync();
  }

  private async initializeAsync(): Promise<void> {
    try {
      // Lazy load React and register the custom element
      await registerSophiaElement();

      // Get reference to the custom element
      this.sophiaElement = getSophiaElement(this.container.nativeElement);

      if (!this.sophiaElement) throw new Error('No Sophia element on this page');
      this.initializeElement();
    } catch (error) {
      this.loadError = error instanceof Error ? error.message : 'Failed to load Sophia';
      this.cdr.markForCheck();
    }
  }

  private initializeElement(): void {
    if (!this.sophiaElement) return;

    // Set up event callbacks
    this.setupEventCallbacks();

    // Set mode and instrument ID
    this.sophiaElement.mode = this.mode;
    if (this.instrumentId) {
      this.sophiaElement.instrumentId = this.instrumentId;
    }

    // Apply pending moment
    this.applyPendingMoment();

    // Apply review mode
    this.sophiaElement.reviewMode = this.reviewMode;

    // Auto-focus if requested
    if (this.autoFocus) {
      setTimeout(() => this.sophiaElement?.focusInput(), 100);
    }

    this.initialized = true;
    this.ready.emit();
    this.cdr.markForCheck();
  }

  private setupEventCallbacks(): void {
    if (!this.sophiaElement) return;

    this.sophiaElement.onRecognition = (result: Recognition) => {
      this.recognized.emit(result);
      this.cdr.markForCheck();
    };

    this.sophiaElement.onAnswerChange = (hasAnswer: boolean) => {
      this.answerChanged.emit(hasAnswer);
      this.cdr.markForCheck();
    };
  }

  private applyPendingMoment(): void {
    if (!this.sophiaElement) return;

    const momentToApply = this.hasPendingMomentChange ? this.pendingMoment : this.moment;
    if (momentToApply) {
      // Set initialUserInput BEFORE moment for answer restoration
      this.sophiaElement.initialUserInput = this.initialUserInput ?? null;
      if (this.initialUserInput) {
        // Initial user input set above for answer restoration
      }

      this.sophiaElement.moment = momentToApply;
      this.hasPendingMomentChange = false;
    }
  }

  ngOnChanges(changes: SimpleChanges): void {
    // Track moment changes that arrive before element is ready
    if (changes['moment']) {
      this.pendingMoment = changes['moment'].currentValue as Moment | null;
      this.hasPendingMomentChange = true;
    }

    if (!this.sophiaElement || !this.initialized) {
      return;
    }

    // Handle initialUserInput changes BEFORE moment changes (important for answer restoration)
    if (changes['initialUserInput']) {
      this.sophiaElement.initialUserInput = this.initialUserInput;
    }

    if (changes['moment'] && changes['moment'].currentValue !== changes['moment'].previousValue) {
      this.sophiaElement.moment = this.moment;
      this.hasPendingMomentChange = false;
    }

    if (changes['mode']) {
      this.sophiaElement.mode = this.mode;
    }

    if (changes['reviewMode']) {
      this.sophiaElement.reviewMode = this.reviewMode;
    }

    if (changes['instrumentId']) {
      this.sophiaElement.instrumentId = this.instrumentId;
    }
  }

  ngOnDestroy(): void {
    if (this.sophiaElement) {
      this.sophiaElement.onRecognition = null;
      this.sophiaElement.onAnswerChange = null;
    }
    this.sophiaElement = null;
  }

  // ─────────────────────────────────────────────────────────────────────────
  // Public Methods
  // ─────────────────────────────────────────────────────────────────────────

  /**
   * Get the recognition result for the current answer.
   */
  getRecognition(): Recognition | null {
    if (!this.sophiaElement) {
      return null;
    }
    return this.sophiaElement.getRecognition();
  }

  /**
   * Focus the input.
   */
  focus(): void {
    this.sophiaElement?.focusInput();
  }

  /**
   * Check if the component is ready.
   */
  isReady(): boolean {
    return this.initialized && this.sophiaElement !== null;
  }

  /**
   * Get the current state for persistence.
   */
  getState(): unknown {
    return this.sophiaElement?.getState() ?? null;
  }

  /**
   * Restore from a saved state.
   */
  restoreState(state: unknown): void {
    this.sophiaElement?.restoreState(state);
  }
}
