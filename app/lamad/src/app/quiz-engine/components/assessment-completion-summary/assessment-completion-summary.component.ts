/**
 * Assessment Completion Summary — Common feedback interface for both
 * discovery and mastery assessment completion.
 *
 * Discovery mode: records attestation, shows personalized result ("You're a match for Value Scanner!"),
 * hex badge preview, subscale breakdown bars.
 *
 * Mastery mode: shows score/pass-fail, XP/streak preview, dashboard link.
 *
 * Reflection mode: says the questions are answered; nothing is graded or kept.
 */

import { CommonModule } from '@angular/common';
import {
  Component,
  ChangeDetectionStrategy,
  input,
  output,
  computed,
  inject,
  signal,
  OnInit,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';

import { LAMAD_AGENT, signedInPersonId } from '../../../interfaces/agent.interface';
import {
  LAMAD_ELOHIM_PRESENCE,
  LAMAD_EPR_NAV,
  type ILamadElohimPresence,
  type LamadPresenceMoment,
} from '../../../interfaces/cross-pillar.interface';
import { MasteryStatsService } from '@app/lamad/services/mastery-stats.service';

import { getInstrument, type InstrumentRegistryEntry } from '../../instruments/instrument-registry';
import {
  type DiscoveryResult,
  type DiscoveryResultSummary,
  getCategoryIcon,
  subscaleIcon,
} from '../../models/discovery-assessment.model';
import { DiscoveryAttestationService } from '../../services/discovery-attestation.service';
import { RecommendationListComponent } from '../recommendation-list/recommendation-list.component';

import type { ContentRecommendation } from '../../services/path-adaptation.service';

// ─────────────────────────────────────────────────────────────────────────────
// Types
// ─────────────────────────────────────────────────────────────────────────────

export type CompletionMode = 'mastery' | 'discovery' | 'reflection';

export interface SubscaleBar {
  key: string;
  name: string;
  icon: string;
  color: string;
  score: number;
  percent: number;
}

// ─────────────────────────────────────────────────────────────────────────────
// Component
// ─────────────────────────────────────────────────────────────────────────────

@Component({
  selector: 'app-assessment-completion-summary',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule, RecommendationListComponent],
  template: `
    <div class="completion-summary" [attr.data-mode]="mode()" data-testid="completion-summary">
      <!-- Result Card -->
      <div
        class="result-card"
        [class.passed]="mode() === 'mastery' && passed()"
        [class.failed]="mode() === 'mastery' && passed() === false"
        data-testid="completion-result-card"
      >
        <div class="result-icon" data-testid="completion-icon">
          <elohim-icon [attr.name]="icon()"></elohim-icon>
        </div>
        <h3 class="result-title" data-testid="completion-headline">
          {{ headline() }}
        </h3>
        <p class="result-description" data-testid="completion-description">
          {{ description() }}
        </p>
      </div>

      <!-- Discovery: Hex Badge Preview -->
      @if (mode() === 'discovery' && badgeDisplay()) {
        <div class="badge-reveal" data-testid="completion-badge-reveal">
          <span class="badge-label">Your new badge</span>
          <div
            class="hex-badge"
            [style.--badge-color]="badgeDisplay()!.color"
            data-testid="completion-hex-badge"
          >
            <span class="hex-badge__icon">
              <elohim-icon [attr.name]="badgeDisplay()!.icon"></elohim-icon>
            </span>
            <span class="hex-badge__label">{{ badgeDisplay()!.label }}</span>
          </div>
        </div>
      }

      <!-- Discovery: Subscale Breakdown -->
      @if (mode() === 'discovery' && subscaleBars().length > 0) {
        <div class="subscale-breakdown" data-testid="completion-subscales">
          <h4 class="subscale-heading">How your answers add up</h4>
          @for (bar of subscaleBars(); track bar.key) {
            <div class="subscale-row" [attr.data-testid]="'subscale-' + bar.key">
              <span class="subscale-label">
                <span class="subscale-icon">
                  <elohim-icon [attr.name]="bar.icon"></elohim-icon>
                </span>
                {{ bar.name }}
              </span>
              <div class="subscale-bar">
                <div
                  class="subscale-fill"
                  [style.width.%]="bar.percent"
                  [style.backgroundColor]="bar.color"
                ></div>
              </div>
              <span class="subscale-percent">{{ bar.percent | number: '1.0-0' }}%</span>
            </div>
          }
        </div>
      }

      <!-- Mastery: Score Display -->
      @if (mode() === 'mastery') {
        <div class="score-display" data-testid="completion-score">
          <span class="score-value">{{ score() }}%</span>
          <span class="score-label">Score</span>
          <span class="score-detail">{{ correctCount() }} of {{ totalCount() }} correct</span>
        </div>

        <!-- Mastery: Learner Profile Preview -->
        @if (learnerProfile$ | async; as profile) {
          <div class="mastery-preview" data-testid="completion-mastery-preview">
            <div class="preview-item">
              <span class="preview-icon">
                <elohim-icon [attr.name]="profile.learnerLevel.icon"></elohim-icon>
              </span>
              <div class="preview-content">
                <strong>{{ profile.learnerLevel.label }}</strong>
                <span class="preview-detail">{{ profile.totalXP | number }} points</span>
              </div>
            </div>
            <div class="preview-item">
              <span class="preview-icon">
                <elohim-icon name="local_fire_department"></elohim-icon>
              </span>
              <div class="preview-content">
                <strong>{{ dayCount(profile.streak.currentStreak) }} in a row</strong>
                <span class="preview-detail">
                  Longest run: {{ dayCount(profile.streak.bestStreak) }}
                </span>
              </div>
            </div>
            <div class="preview-item">
              <span class="preview-icon"><elohim-icon name="learning"></elohim-icon></span>
              <div class="preview-content">
                <strong>{{ profile.nodesAboveGate }} you can apply</strong>
                <span class="preview-detail">{{ profile.totalMasteredNodes }} seen</span>
              </div>
            </div>
          </div>
        }
      }

      <!-- Mastery: Graph-Aware Recommendations (shown on failure) -->
      @if (mode() === 'mastery' && passed() === false && recommendations().length > 0) {
        <app-recommendation-list
          [recommendations]="recommendations()"
          (dismiss)="dismissRecommendation.emit($event)"
          data-testid="completion-recommendations"
        ></app-recommendation-list>
      }

      <!-- Elohim Presence Insight -->
      @if (elohimLoading()) {
        <div class="elohim-insight loading" data-testid="elohim-insight-loading">
          <span class="insight-text">Looking for a next step for you...</span>
        </div>
      }
      @if (elohimMoment(); as moment) {
        <div class="elohim-insight" data-testid="elohim-insight">
          <div class="insight-header">
            <span class="insight-icon"><elohim-icon name="auto_awesome"></elohim-icon></span>
            <span class="insight-label">A suggestion for you</span>
          </div>
          <p class="insight-message" data-testid="elohim-insight-message">
            {{ moment.message }}
          </p>
          <details class="insight-reasoning" data-testid="elohim-insight-reasoning">
            <summary>Why this was suggested</summary>
            <p class="reasoning-principle">
              {{ moment.reasoning.primaryPrinciple }}
            </p>
            <p class="reasoning-interpretation">
              {{ moment.reasoning.interpretation }}
            </p>
          </details>
        </div>
      }

      <!-- Navigation -->
      <div class="completion-nav" data-testid="completion-nav">
        @if (profileLink(); as link) {
          <a
            class="profile-link"
            [href]="link.href"
            (click)="followProfileLink($event, link.href)"
            data-testid="completion-profile-link"
          >
            {{ link.label }}
          </a>
        }
        @if (canContinue()) {
          <button
            type="button"
            class="btn btn-primary"
            (click)="continue.emit()"
            data-testid="completion-continue"
          >
            Continue
          </button>
        }
      </div>
    </div>
  `,
  styles: [
    `
      .completion-summary {
        padding: 1.5rem;
        text-align: center;
      }

      /* Result Card */
      .result-card {
        background: var(--el-surface);
        border-radius: var(--el-radius-md);
        padding: 2rem;
        margin-bottom: 1.5rem;
        box-shadow: var(--el-shadow-soft);
        color: var(--el-text-strong);
      }

      .result-card.passed {
        border: 2px solid var(--el-success);
      }

      .result-card.failed {
        border: 2px solid var(--el-caution);
      }

      .result-icon {
        font-size: 3rem;
        margin-bottom: 1rem;
      }

      .result-title {
        font-size: 1.25rem;
        font-weight: 600;
        margin: 0 0 0.5rem;
        color: var(--el-text-strong);
      }

      .result-description {
        font-size: 0.9rem;
        color: var(--el-text);
        margin: 0;
        line-height: 1.5;
      }

      /* Hex Badge Reveal */
      .badge-reveal {
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 0.5rem;
        margin-bottom: 1.5rem;
      }

      .badge-label {
        font-size: 0.8rem;
        font-weight: 500;
        color: var(--el-text);
      }

      .hex-badge {
        display: inline-flex;
        align-items: center;
        gap: 0.375rem;
        padding: 0.75rem 1.5rem;
        background: color-mix(in srgb, var(--badge-color, var(--el-action)) 12%, var(--el-surface));
        border: 2px solid color-mix(in srgb, var(--badge-color, var(--el-action)) 35%, transparent);
        clip-path: polygon(10% 0%, 90% 0%, 100% 50%, 90% 100%, 10% 100%, 0% 50%);
        color: var(--badge-color, var(--el-action));
        font-size: 1rem;
        font-weight: 700;
      }

      .hex-badge__icon {
        font-size: 1rem;
      }

      /* Subscale Breakdown */
      .subscale-breakdown {
        text-align: left;
        background: var(--el-surface-2);
        border-radius: 8px;
        padding: 1rem 1.25rem;
        margin-bottom: 1.5rem;
      }

      .subscale-heading {
        font-size: 0.85rem;
        font-weight: 600;
        color: var(--el-text-strong);
        margin: 0 0 0.75rem;
      }

      .subscale-row {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: 0.25rem 0.5rem;
        margin-bottom: 0.5rem;
      }

      .subscale-row:last-child {
        margin-bottom: 0;
      }

      .subscale-label {
        display: flex;
        align-items: center;
        gap: 0.25rem;
        flex: 0 1 11rem;
        font-size: 0.875rem;
        font-weight: 500;
        color: var(--el-text-strong);
      }

      .subscale-icon {
        font-size: 0.85rem;
      }

      .subscale-bar {
        flex: 1 1 7rem;
        height: 8px;
        background: var(--el-surface-3);
        border-radius: 4px;
        overflow: hidden;
      }

      .subscale-fill {
        height: 100%;
        border-radius: 4px;
        transition: width 0.6s ease;
      }

      .subscale-percent {
        min-width: 36px;
        text-align: right;
        font-size: 0.875rem;
        font-weight: 600;
        color: var(--el-text);
      }

      /* Score Display */
      .score-display {
        display: flex;
        flex-direction: column;
        align-items: center;
        margin-bottom: 1.5rem;
        padding: 1rem;
        background: var(--el-surface-2);
        border-radius: 8px;
      }

      .score-value {
        font-size: 2.5rem;
        font-weight: 700;
        color: var(--el-action);
      }

      .score-label {
        font-size: 0.8rem;
        font-weight: 500;
        color: var(--el-text-muted);
      }

      .score-detail {
        font-size: 0.85rem;
        color: var(--el-text);
        margin-top: 0.25rem;
      }

      /* Mastery Preview */
      .mastery-preview {
        background: var(--el-surface-2);
        border-radius: 8px;
        padding: 1rem;
        margin-bottom: 1.5rem;
        color: var(--el-text-strong);
        text-align: left;
      }

      .preview-item {
        display: flex;
        align-items: center;
        gap: 0.75rem;
        padding: 0.5rem 0;
      }

      .preview-item:not(:last-child) {
        border-bottom: 1px solid var(--el-border);
      }

      .preview-icon {
        font-size: 1.25rem;
      }

      .preview-content {
        display: flex;
        flex-direction: column;
        gap: 0.125rem;
      }

      .preview-content strong {
        font-size: 0.9rem;
        color: var(--el-text-strong);
      }

      .preview-detail {
        font-size: 0.8rem;
        color: var(--el-text-muted);
      }

      /* Navigation */
      .completion-nav {
        display: flex;
        flex-direction: column;
        align-items: center;
        gap: 0.75rem;
        padding-top: 0.5rem;
      }

      .profile-link {
        display: inline-flex;
        align-items: center;
        min-block-size: 44px;
        color: var(--el-link);
      }

      .profile-link:hover {
        color: var(--el-link-hover);
      }

      /* Elohim Insight */
      .elohim-insight {
        text-align: left;
        background: var(--el-info-soft);
        border: 1px solid var(--el-info-line);
        border-radius: 8px;
        padding: 1rem 1.25rem;
        margin-bottom: 1.5rem;
      }

      .elohim-insight.loading {
        display: flex;
        align-items: center;
        gap: 0.5rem;
        color: var(--el-text-muted);
        font-style: italic;
      }

      .insight-header {
        display: flex;
        align-items: center;
        gap: 0.375rem;
        margin-bottom: 0.5rem;
      }

      .insight-icon {
        font-size: 1rem;
        color: var(--el-info);
      }

      .insight-label {
        font-size: 0.75rem;
        font-weight: 600;
        color: var(--el-info);
      }

      .insight-message {
        font-size: 0.9rem;
        color: var(--el-text);
        margin: 0 0 0.75rem;
        line-height: 1.5;
      }

      .insight-reasoning {
        font-size: 0.8rem;
        color: var(--el-text-muted);
      }

      .insight-reasoning summary {
        cursor: pointer;
        font-weight: 500;
        color: var(--el-text-muted);
      }

      .reasoning-principle {
        font-weight: 500;
        margin: 0.375rem 0 0.25rem;
        color: var(--el-text-muted);
      }

      .reasoning-interpretation {
        margin: 0 0 0.25rem;
      }

      .btn {
        display: inline-flex;
        align-items: center;
        justify-content: center;
        padding: 0.75rem 2rem;
        border: none;
        border-radius: var(--el-radius-md);
        font: inherit;
        font-weight: 500;
        cursor: pointer;
        transition: background-color 0.2s;
      }

      .btn:focus-visible,
      .profile-link:focus-visible {
        outline: 2px solid var(--el-focus-ring);
        outline-offset: 2px;
      }

      .btn-primary {
        background: var(--el-action);
        color: var(--el-on-action);
        min-width: 160px;
      }

      .btn-primary:hover {
        background: var(--el-action-hover);
      }
    `,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AssessmentCompletionSummaryComponent implements OnInit {
  private readonly discoveryService = inject(DiscoveryAttestationService);
  private readonly masteryStats = inject(MasteryStatsService);
  /** A suggestion is an extra. Without somebody to ask, the result stands on its own. */
  private readonly presenceService = inject<ILamadElohimPresence>(LAMAD_ELOHIM_PRESENCE, {
    optional: true,
  });
  private readonly agent = inject(LAMAD_AGENT, { optional: true });
  private readonly eprNav = inject(LAMAD_EPR_NAV, { optional: true });

  /** Elohim presence moment after discovery completion */
  readonly elohimMoment = signal<LamadPresenceMoment | null>(null);
  readonly elohimLoading = signal(false);

  // ─── Inputs ──────────────────────────────────────────────────────────────────

  /** Completion mode: mastery, discovery, or reflection */
  readonly mode = input.required<CompletionMode>();

  /** Assessment title */
  readonly title = input.required<string>();

  /** Content node ID for linking back to the source assessment */
  readonly contentNodeId = input<string>('');

  /** Instrument ID for registry lookup (discovery mode) */
  readonly instrumentId = input<string | null>(null);

  /** Raw subscale totals from aggregated reflection */
  readonly subscaleScores = input<Record<string, number> | null>(null);

  /** Normalized subscale percentages from aggregated reflection */
  readonly normalizedScores = input<Record<string, number> | null>(null);

  /** Primary type result from Psyche API interpretation */
  readonly primaryType = input<DiscoveryResultSummary | null>(null);

  /** Mastery score percentage (0-100) */
  readonly score = input<number | null>(null);

  /** Mastery pass/fail */
  readonly passed = input<boolean | null>(null);

  /** Mastery correct count */
  readonly correctCount = input<number | null>(null);

  /** Total question count */
  readonly totalCount = input<number>(0);

  /** Whether there is a next step to go to. False on a page that shows only this quiz. */
  readonly canContinue = input(false);

  /** Active recommendations for failed mastery quizzes */
  readonly recommendations = input<ContentRecommendation[]>([]);

  // ─── Outputs ─────────────────────────────────────────────────────────────────

  /** User clicks Continue */
  readonly continue = output<void>();

  /** Emitted when a recommendation is dismissed */
  readonly dismissRecommendation = output<string>();

  /** A visitor's result is kept apart, and no profile will show it. */
  private readonly signedIn = computed(() => !!this.agent && !!signedInPersonId(this.agent));

  // ─── Observables ─────────────────────────────────────────────────────────────

  readonly learnerProfile$ = this.masteryStats.learnerProfile$;

  // ─── Computed ────────────────────────────────────────────────────────────────

  /** Resolved instrument entry from registry */
  readonly instrument = computed<InstrumentRegistryEntry | undefined>(() => {
    const id = this.instrumentId();
    return id ? getInstrument(id) : undefined;
  });

  /** Celebration icon */
  readonly icon = computed(() => {
    const m = this.mode();
    if (m === 'mastery') return this.passed() ? 'check_circle' : 'learning';
    if (m === 'discovery') {
      return (
        this.badgeDisplay()?.icon ??
        getCategoryIcon(this.instrument()?.config.category ?? 'personality')
      );
    }
    return 'check_circle';
  });

  /** Main headline */
  readonly headline = computed(() => {
    const m = this.mode();
    if (m === 'mastery') return this.passed() ? 'Well Done!' : 'Keep Learning';
    if (m === 'discovery') {
      const pt = this.primaryType();
      if (pt) return `You're a match for ${pt.name}!`;
      return 'Assessment Complete';
    }
    return 'Assessment Complete';
  });

  /** Description text */
  readonly description = computed(() => {
    const m = this.mode();
    if (m === 'mastery') {
      return `You got ${this.correctCount() ?? 0} of ${this.totalCount()} correct.`;
    }
    if (m === 'discovery') {
      const pt = this.primaryType();
      if (!pt) return 'There is no single result from these answers, so nothing was kept.';
      const kept = this.signedIn()
        ? 'This result is kept on this device.'
        : 'You are not signed in, so it will not be on anyone’s profile.';
      return `Your answers point to ${pt.name} most strongly. ${kept}`;
    }
    return 'There are no right answers here, so nothing is graded.';
  });

  /** Badge display for hex badge preview (discovery mode) */
  readonly badgeDisplay = computed(() => {
    if (this.mode() !== 'discovery') return null;
    const recorded = this.recordedResult();
    if (recorded) return this.discoveryService.getBadgeDisplay(recorded);
    return null;
  });

  /** Subscale breakdown bars (discovery mode) */
  readonly subscaleBars = computed<SubscaleBar[]>(() => {
    if (this.mode() !== 'discovery') return [];
    const scores = this.normalizedScores() ?? this.subscaleScores();
    if (!scores) return [];

    const total = Object.values(scores).reduce((sum, v) => sum + v, 0) || 1;
    const inst = this.instrument();
    const subscaleDefs = inst?.subscales ?? [];

    return Object.entries(scores)
      .map(([key, value]) => {
        const def = subscaleDefs.find(s => s.id === key);
        return {
          key,
          name: def?.name ?? key,
          icon: subscaleIcon(def?.icon),
          color: def?.color ?? 'var(--el-action)',
          score: value,
          percent: (value / total) * 100,
        };
      })
      .sort((a, b) => b.score - a.score);
  });

  /** Where this result can be seen again, or null when there is no such page. */
  readonly profileLink = computed<{ href: string; label: string } | null>(() => {
    if (this.mode() === 'mastery') {
      return { href: '/lamad/me', label: 'View your Dashboard' }; // route-literal-ok: a page of this app, reached from two bundles
    }
    return this.recordedResult() && this.signedIn()
      ? { href: '/identity/profile', label: 'View on your profile' }
      : null;
  });

  // ─── State ───────────────────────────────────────────────────────────────────

  /** The recorded discovery result (set during ngOnInit) */
  private readonly recordedResult = signal<DiscoveryResult | null>(null);

  // ─── Lifecycle ───────────────────────────────────────────────────────────────

  ngOnInit(): void {
    if (this.mode() === 'discovery') {
      this.recordAttestation();
      this.requestElohimInsight();
    }
  }

  /** Plain clicks stay in the app; a modified click keeps the browser's own behaviour. */
  followProfileLink(event: MouseEvent, href: string): void {
    if (!this.eprNav || event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey) {
      return;
    }
    event.preventDefault();
    // A bundle's router knows its own pages without the mount it is served under.
    const own = href.replace(/^\/lamad(?=\/)/, ''); // route-literal-ok: strips this bundle's own mount
    this.eprNav.navigate(own !== href && this.eprNav.ownsPath(own) ? own : href);
  }

  dayCount(days: number): string {
    return `${days} ${days === 1 ? 'day' : 'days'}`;
  }

  // ─── Private ─────────────────────────────────────────────────────────────────

  private recordAttestation(): void {
    const instId = this.instrumentId();
    const pt = this.primaryType();
    const scores = this.subscaleScores();
    if (!instId || !pt || !scores) return;

    this.recordedResult.set(
      this.discoveryService.recordFromCompletion({
        contentNodeId: this.contentNodeId(),
        assessmentTitle: this.title(),
        instrumentId: instId,
        subscaleScores: scores,
        primaryType: pt,
      })
    );
  }

  private requestElohimInsight(): void {
    const nodeId = this.contentNodeId();
    const learnerId = this.agent && signedInPersonId(this.agent);
    if (!this.presenceService || !nodeId || !learnerId) return;

    this.elohimLoading.set(true);
    this.presenceService.onDiscoveryCompleted(nodeId, this.title(), learnerId).subscribe({
      next: response => {
        this.elohimLoading.set(false);
        if (response.status === 'fulfilled') {
          this.elohimMoment.set({
            id: response.requestId,
            type: 'insight',
            capability: 'path-recommendation',
            message:
              `Based on your ${this.title()} results, I have a learning path recommendation. ` +
              `(Guided by: ${response.constitutionalReasoning.primaryPrinciple})`,
            reasoning: response.constitutionalReasoning,
            cost: response.cost as LamadPresenceMoment['cost'],
            dismissible: true,
            createdAt: response.respondedAt,
          });
        }
      },
      error: () => this.elohimLoading.set(false),
    });
  }
}
