/**
 * CapabilitiesDashboardComponent - Transparency view for device policies
 *
 * Shows a person the limits on their account and how much time they have left.
 * A limit that could not be read is unknown, and is never reported as freedom.
 *
 * Philosophy: "Everyone has limits - even the most capable benefit from
 * exploring their own constraints."
 *
 * Features:
 * - Time status (session/daily remaining)
 * - Active restrictions with explanations
 * - Who looks after the account
 */

import 'elohim-core/register';

import { DatePipe } from '@angular/common';
import {
  Component,
  OnInit,
  OnDestroy,
  inject,
  signal,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { RouterModule } from '@angular/router';

// @coverage: 96.6% (2026-02-24)

import { interval, Subscription } from 'rxjs';

import { STEWARDSHIP_POLICY } from '../../interfaces/stewardship-policy.interface';
import {
  type ComputedPolicy,
  type StewardshipGrant,
  type TimeAccessDecision,
  type StewardCapabilityTier,
  type AuthorityBasis,
  getStewardTierLabel,
  getAuthorityBasisLabel,
} from '../../models/stewardship.model';

/** Restriction display item */
interface RestrictionItem {
  type: 'feature' | 'route' | 'category' | 'time' | 'age_rating' | 'reach';
  label: string;
  description: string;
  canAppeal: boolean;
}

@Component({
  selector: 'app-capabilities-dashboard',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DatePipe, RouterModule],
  templateUrl: './capabilities-dashboard.component.html',
  styleUrl: '../identity-page.css',
})
export class CapabilitiesDashboardComponent implements OnInit, OnDestroy {
  private readonly stewardship = inject(STEWARDSHIP_POLICY);
  private timerSubscription?: Subscription;

  // ===========================================================================
  // State
  // ===========================================================================

  readonly isLoading = signal(true);
  readonly error = signal<string | null>(null);
  readonly policy = signal<ComputedPolicy | null>(null);
  readonly stewards = signal<StewardshipGrant[]>([]);
  readonly timeAccess = signal<TimeAccessDecision | null>(null);

  // Time display updates every minute
  readonly currentTime = signal(new Date());

  // ===========================================================================
  // Computed State
  // ===========================================================================

  /**
   * The state to show in place of the limits, or null when they were read. The
   * policy service answers null for any failure, so null means unknown.
   */
  readonly panel = computed(() => {
    if (this.isLoading()) return 'loading' as const;
    return this.error() !== null || this.policy() === null ? ('could-not-load' as const) : null;
  });

  /** Whether there are any active restrictions */
  readonly hasRestrictions = computed(() => {
    const p = this.policy();
    if (!p) return false;

    return (
      p.blockedCategories.length > 0 ||
      p.disabledFeatures.length > 0 ||
      p.disabledRoutes.length > 0 ||
      p.sessionMaxMinutes !== undefined ||
      p.dailyMaxMinutes !== undefined ||
      p.ageRatingMax !== undefined ||
      p.reachLevelMax !== undefined
    );
  });

  /** Time remaining in session (formatted) */
  readonly sessionRemaining = computed(() => {
    const ta = this.timeAccess();
    if (ta?.status !== 'allowed' || ta.remainingSession === undefined) {
      return null;
    }
    return this.formatMinutes(ta.remainingSession);
  });

  /** Time remaining today (formatted) */
  readonly dailyRemaining = computed(() => {
    const ta = this.timeAccess();
    if (ta?.status !== 'allowed' || ta.remainingDaily === undefined) {
      return null;
    }
    return this.formatMinutes(ta.remainingDaily);
  });

  /**
   * What to say about time, or null for nothing. A failed check also answers
   * "allowed", so that alone, without a figure, says nothing to the person.
   */
  readonly timeStatus = computed(() => {
    const ta = this.timeAccess();
    if (!ta) return null;

    switch (ta.status) {
      case 'allowed':
        return ta.remainingSession === undefined && ta.remainingDaily === undefined
          ? null
          : { status: 'ok', message: 'You have time left.' };
      case 'outside_window':
        return { status: 'blocked', message: 'You are outside the hours set for your account.' };
      case 'session_limit':
        return { status: 'blocked', message: 'You have used the time set for one session.' };
      case 'daily_limit':
        return { status: 'blocked', message: 'You have used the time set for today.' };
      default:
        return null;
    }
  });

  /** List of restrictions for display */
  readonly restrictions = computed<RestrictionItem[]>(() => {
    const p = this.policy();
    if (!p) return [];

    const items: RestrictionItem[] = [];

    // Blocked categories
    for (const cat of p.blockedCategories) {
      items.push({
        type: 'category',
        label: `${this.formatCategory(cat)} content blocked`,
        description: 'You will not be shown content of this kind.',
        canAppeal: true,
      });
    }

    // Disabled features
    for (const feat of p.disabledFeatures) {
      items.push({
        type: 'feature',
        label: `${this.formatFeature(feat)} disabled`,
        description: 'This is turned off for your account.',
        canAppeal: true,
      });
    }

    // Disabled routes
    for (const route of p.disabledRoutes) {
      items.push({
        type: 'route',
        label: `${route} section disabled`,
        description: 'You can not open this part of the app.',
        canAppeal: true,
      });
    }

    // Time limits
    if (p.sessionMaxMinutes) {
      items.push({
        type: 'time',
        label: `Session limit: ${p.sessionMaxMinutes} minutes`,
        description: 'The longest you can stay in one go.',
        canAppeal: true,
      });
    }

    if (p.dailyMaxMinutes) {
      items.push({
        type: 'time',
        label: `Daily limit: ${p.dailyMaxMinutes} minutes`,
        description: 'The most time you can spend here in a day.',
        canAppeal: true,
      });
    }

    // Age rating
    if (p.ageRatingMax) {
      items.push({
        type: 'age_rating',
        label: `Age rating limit: ${p.ageRatingMax}`,
        description: `You will not be shown content rated above ${p.ageRatingMax}.`,
        canAppeal: true,
      });
    }

    // Reach level
    if (p.reachLevelMax !== undefined) {
      items.push({
        type: 'reach',
        label: `Reach level limit: ${p.reachLevelMax}`,
        description: `You will not be shown content shared more widely than level ${p.reachLevelMax}.`,
        canAppeal: true,
      });
    }

    return items;
  });

  /** Primary steward (first active grant) */
  readonly primarySteward = computed(() => {
    const grants = this.stewards();
    const active = grants.find(g => g.status === 'active');
    return active ?? null;
  });

  // ===========================================================================
  // Lifecycle
  // ===========================================================================

  ngOnInit(): void {
    void this.loadData();

    // Update time display every minute
    this.timerSubscription = interval(60000).subscribe(() => {
      this.currentTime.set(new Date());
      void this.refreshTimeAccess();
    });
  }

  ngOnDestroy(): void {
    this.timerSubscription?.unsubscribe();
  }

  // ===========================================================================
  // Data Loading
  // ===========================================================================

  async loadData(): Promise<void> {
    this.isLoading.set(true);
    this.error.set(null);

    try {
      // Load policy and stewards in parallel
      const [policy, stewards, timeAccess] = await Promise.all([
        this.stewardship.getMyPolicy(),
        this.stewardship.getMyStewards(),
        this.stewardship.checkTimeAccess(),
      ]);

      this.policy.set(policy);
      this.stewards.set(stewards);
      this.timeAccess.set(timeAccess);
    } catch (error) {
      console.error('[CapabilitiesDashboard] Failed to load data:', error);
      this.error.set('Failed to load capabilities information.');
    } finally {
      this.isLoading.set(false);
    }
  }

  async refreshTimeAccess(): Promise<void> {
    try {
      const timeAccess = await this.stewardship.checkTimeAccess();
      this.timeAccess.set(timeAccess);
    } catch (error) {
      // Intentionally silent - time access check failure is non-critical for dashboard display
      console.warn('[CapabilitiesDashboard] Non-critical time access check failed:', error);
    }
  }

  refresh(): void {
    void this.loadData();
  }

  // ===========================================================================
  // Formatters
  // ===========================================================================

  formatMinutes(minutes: number): string {
    if (minutes >= 60) {
      const hours = Math.floor(minutes / 60);
      const mins = minutes % 60;
      return mins > 0 ? `${hours}h ${mins}m` : `${hours}h`;
    }
    return `${minutes}m`;
  }

  formatCategory(category: string): string {
    // Convert snake_case to Title Case
    return category
      .split('_')
      .map(word => word.charAt(0).toUpperCase() + word.slice(1))
      .join(' ');
  }

  formatFeature(feature: string): string {
    // Convert snake_case to Title Case
    return feature
      .split('_')
      .map(word => word.charAt(0).toUpperCase() + word.slice(1))
      .join(' ');
  }

  getStewardTierLabel(tier: string): string {
    return getStewardTierLabel(tier as StewardCapabilityTier);
  }

  getAuthorityBasisLabel(basis: string): string {
    return getAuthorityBasisLabel(basis as AuthorityBasis);
  }

  clearError(): void {
    this.error.set(null);
  }
}
