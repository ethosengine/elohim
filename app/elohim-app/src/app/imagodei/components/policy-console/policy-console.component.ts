/**
 * PolicyConsoleComponent - Unified policy editor for all steward tiers
 *
 * Same interface for all capability tiers - depth of access determined by
 * earned capabilities:
 * - Self: Edit own capability customizations
 * - Guide: View others' settings, suggest changes
 * - Guardian: Full edit for verified dependents
 * - Coordinator: Org-level baseline policies
 * - Constitutional: Elohim governance rules
 *
 * Philosophy: "Power scales with responsibility, not role assignment."
 */

import 'elohim-core/register';

import {
  Component,
  OnInit,
  inject,
  signal,
  computed,
  input,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterModule, ActivatedRoute } from '@angular/router';

// @coverage: 97.2% (2026-02-24)

import { STEWARDSHIP_POLICY } from '../../interfaces/stewardship-policy.interface';
import {
  type ComputedPolicy,
  type DevicePolicy,
  type StewardshipGrant,
  type PolicyChainLink,
  type ContentFilterRules,
  type TimeLimitRules,
  type FeatureRestrictionRules,
  type TimeWindow,
  type InalienableFeature,
  type StewardCapabilityTier,
  type AuthorityBasis,
  getStewardTierLabel,
  getAuthorityBasisLabel,
  CONTENT_CATEGORIES,
  RESTRICTABLE_FEATURES,
  AGE_RATINGS,
  INALIENABLE_FEATURES,
} from '../../models/stewardship.model';

/** Active tab in the policy editor */
type PolicyTab = 'content' | 'time' | 'features';

const NOT_SAVED = 'We could not save these limits, so the old ones still stand. Try again.';

@Component({
  selector: 'app-policy-console',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [FormsModule, RouterModule],
  templateUrl: './policy-console.component.html',
  styleUrl: '../identity-page.css',
  styles: `
    .page-part {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: var(--el-space-md);
    }
  `,
})
export class PolicyConsoleComponent implements OnInit {
  private readonly stewardship = inject(STEWARDSHIP_POLICY);
  private readonly route = inject(ActivatedRoute);

  // ===========================================================================
  // Inputs
  // ===========================================================================

  /** Subject ID from route or input */
  readonly subjectId = input<string | undefined>(undefined);

  // ===========================================================================
  // State
  // ===========================================================================

  readonly isLoading = signal(true);
  readonly isSaving = signal(false);
  readonly loadFailed = signal(false);
  readonly error = signal<string | null>(null);
  readonly successMessage = signal<string | null>(null);

  /** Active tab */
  readonly activeTab = signal<PolicyTab>('content');

  /** Subject being edited */
  readonly currentSubjectId = signal<string | null>(null);

  /** Current grant (stewardship relationship) */
  readonly grant = signal<StewardshipGrant | null>(null);

  /** Policy inheritance chain */
  readonly policyChain = signal<PolicyChainLink[]>([]);

  /** Policy being edited */
  readonly policy = signal<DevicePolicy | null>(null);

  /** Parent policy (for showing inherited rules) */
  readonly parentPolicy = signal<ComputedPolicy | null>(null);

  /** My steward capability tier */
  readonly myTier = signal<string>('self');

  // Editing state for content rules
  readonly editingContentRules = signal<ContentFilterRules>({
    blockedCategories: [],
    blockedHashes: [],
    ageRatingMax: undefined,
    reachLevelMax: undefined,
  });

  // Editing state for time rules
  readonly editingTimeRules = signal<TimeLimitRules>({
    sessionMaxMinutes: undefined,
    dailyMaxMinutes: undefined,
    timeWindows: [],
    cooldownMinutes: undefined,
  });

  // Editing state for feature rules
  readonly editingFeatureRules = signal<FeatureRestrictionRules>({
    disabledFeatures: [],
    disabledRoutes: [],
    requireApproval: [],
  });

  readonly tabs: { id: PolicyTab; label: string }[] = [
    { id: 'content', label: 'Content' },
    { id: 'time', label: 'Time' },
    { id: 'features', label: 'Features' },
  ];

  /** The plain number fields on the time tab. */
  readonly timeLimits = [
    {
      id: 'session-limit',
      field: 'sessionMaxMinutes',
      label: 'Longest time in one go',
      min: 5,
      max: 480,
      set: (minutes: number | undefined): void => this.setSessionLimit(minutes),
    },
    {
      id: 'daily-limit',
      field: 'dailyMaxMinutes',
      label: 'Most time in a day',
      min: 5,
      max: 1440,
      set: (minutes: number | undefined): void => this.setDailyLimit(minutes),
    },
    {
      id: 'break-length',
      field: 'cooldownMinutes',
      label: 'Break between sessions',
      min: 1,
      max: 60,
      set: (minutes: number | undefined): void => this.setCooldown(minutes),
    },
  ] as const;

  // ===========================================================================
  // Computed State
  // ===========================================================================

  /** Whether current user can edit content rules */
  readonly canEditContent = computed(() => {
    const tier = this.myTier();
    return ['guardian', 'coordinator', 'constitutional'].includes(tier);
  });

  /** Whether current user can edit time rules */
  readonly canEditTime = computed(() => {
    const tier = this.myTier();
    return ['guardian', 'coordinator', 'constitutional'].includes(tier);
  });

  /** Whether current user can edit feature rules */
  readonly canEditFeatures = computed(() => {
    const tier = this.myTier();
    return ['guardian', 'coordinator', 'constitutional'].includes(tier);
  });

  /**
   * The state to show in place of the form, or null when there is something to
   * show. Without a grant nobody is offered a form: the page must not look as if
   * a person could set limits for someone they do not look after.
   */
  readonly panel = computed(() => {
    if (this.isLoading()) return 'loading' as const;
    if (this.loadFailed()) return 'could-not-load' as const;
    return this.isEditingSelf() || this.grant() ? null : ('not-permitted' as const);
  });

  /** Whether editing own policy */
  readonly isEditingSelf = computed(() => {
    return !this.currentSubjectId();
  });

  /** Display name for subject */
  readonly subjectDisplayName = computed(() => {
    if (this.isEditingSelf()) return 'Your limits';
    // A grant carries no name, only an id, and an id is not a name.
    return 'Limits for someone in your care';
  });

  /** Available content categories for blocking */
  readonly availableCategories = CONTENT_CATEGORIES;

  /** Available features for restriction */
  readonly availableFeatures = RESTRICTABLE_FEATURES;

  /** Age ratings */
  readonly availableAgeRatings = AGE_RATINGS;

  /** Features that cannot be restricted */
  private readonly inalienableFeatures = INALIENABLE_FEATURES;

  // ===========================================================================
  // Lifecycle
  // ===========================================================================

  ngOnInit(): void {
    // Get subject ID from route or input
    const routeSubjectId = this.route.snapshot.paramMap.get('subjectId');
    const inputSubjectId = this.subjectId();
    const subjectId = routeSubjectId ?? inputSubjectId ?? null;

    this.currentSubjectId.set(subjectId);
    void this.loadData();
  }

  // ===========================================================================
  // Data Loading
  // ===========================================================================

  async loadData(): Promise<void> {
    this.isLoading.set(true);
    this.loadFailed.set(false);
    this.error.set(null);

    try {
      const subjectId = this.currentSubjectId();

      if (subjectId) {
        // Editing another's policy - need grant
        const [grant, chain, policy, parentPolicy] = await Promise.all([
          this.stewardship.getGrantForSubject(subjectId),
          this.stewardship.getPolicyChain(subjectId),
          this.stewardship.getSubjectPolicy(subjectId),
          this.stewardship.getParentPolicy(subjectId),
        ]);

        this.grant.set(grant);
        this.policyChain.set(chain);
        this.policy.set(policy);
        this.parentPolicy.set(parentPolicy);
        this.myTier.set(grant?.tier ?? 'self');

        // Initialize editing state
        if (policy) {
          this.editingContentRules.set({ ...policy.contentRules });
          this.editingTimeRules.set({ ...policy.timeRules });
          this.editingFeatureRules.set({ ...policy.featureRules });
        }
      } else {
        // Editing own policy
        const [myPolicy, chain] = await Promise.all([
          this.stewardship.getMyPolicy(),
          this.stewardship.getMyPolicyChain(),
        ]);

        this.policyChain.set(chain);
        this.myTier.set('self');

        // The policy service answers null for any failure: unknown, not unlimited.
        if (!myPolicy) this.loadFailed.set(true);

        if (myPolicy) {
          this.editingContentRules.set({
            blockedCategories: myPolicy.blockedCategories,
            blockedHashes: [],
            ageRatingMax: myPolicy.ageRatingMax,
            reachLevelMax: myPolicy.reachLevelMax,
          });
          this.editingTimeRules.set({
            sessionMaxMinutes: myPolicy.sessionMaxMinutes,
            dailyMaxMinutes: myPolicy.dailyMaxMinutes,
            timeWindows: myPolicy.timeWindows ?? [],
            cooldownMinutes: myPolicy.cooldownMinutes,
          });
          this.editingFeatureRules.set({
            disabledFeatures: myPolicy.disabledFeatures,
            disabledRoutes: myPolicy.disabledRoutes,
            requireApproval: [],
          });
        }
      }
    } catch (error) {
      console.error('[PolicyConsole] Failed to load policy data:', error);
      this.loadFailed.set(true);
      this.error.set("We couldn't load these limits.");
    } finally {
      this.isLoading.set(false);
    }
  }

  // ===========================================================================
  // Tab Navigation
  // ===========================================================================

  setActiveTab(tab: PolicyTab): void {
    this.activeTab.set(tab);
  }

  // ===========================================================================
  // Content Rules Editing
  // ===========================================================================

  toggleCategory(category: string): void {
    const rules = this.editingContentRules();
    const categories = [...rules.blockedCategories];
    const index = categories.indexOf(category);

    if (index >= 0) {
      categories.splice(index, 1);
    } else {
      categories.push(category);
    }

    this.editingContentRules.set({ ...rules, blockedCategories: categories });
  }

  isCategoryBlocked(category: string): boolean {
    return this.editingContentRules().blockedCategories.includes(category);
  }

  isCategoryInherited(category: string): boolean {
    const parent = this.parentPolicy();
    return parent?.blockedCategories.includes(category) ?? false;
  }

  setAgeRating(rating: string | undefined): void {
    const rules = this.editingContentRules();
    this.editingContentRules.set({ ...rules, ageRatingMax: rating });
  }

  setReachLevel(level: number | undefined): void {
    const rules = this.editingContentRules();
    this.editingContentRules.set({ ...rules, reachLevelMax: level });
  }

  // ===========================================================================
  // Time Rules Editing
  // ===========================================================================

  setSessionLimit(minutes: number | undefined): void {
    const rules = this.editingTimeRules();
    this.editingTimeRules.set({ ...rules, sessionMaxMinutes: minutes });
  }

  setDailyLimit(minutes: number | undefined): void {
    const rules = this.editingTimeRules();
    this.editingTimeRules.set({ ...rules, dailyMaxMinutes: minutes });
  }

  setCooldown(minutes: number | undefined): void {
    const rules = this.editingTimeRules();
    this.editingTimeRules.set({ ...rules, cooldownMinutes: minutes });
  }

  addTimeWindow(): void {
    const rules = this.editingTimeRules();
    const windows = [...rules.timeWindows];
    windows.push({
      startHour: 9,
      startMinute: 0,
      endHour: 21,
      endMinute: 0,
      daysOfWeek: [1, 2, 3, 4, 5], // Weekdays by default
    });
    this.editingTimeRules.set({ ...rules, timeWindows: windows });
  }

  removeTimeWindow(index: number): void {
    const rules = this.editingTimeRules();
    const windows = [...rules.timeWindows];
    windows.splice(index, 1);
    this.editingTimeRules.set({ ...rules, timeWindows: windows });
  }

  updateTimeWindow(
    index: number,
    field: keyof TimeWindow,
    value: TimeWindow[keyof TimeWindow]
  ): void {
    const rules = this.editingTimeRules();
    const windows = [...rules.timeWindows];
    windows[index] = { ...windows[index], [field]: value } as TimeWindow;
    this.editingTimeRules.set({ ...rules, timeWindows: windows });
  }

  /** Set one end of a window from a time field, whose value is "HH:MM". */
  setWindowTime(index: number, end: 'start' | 'end', value: string): void {
    const [hour, minute] = value.split(':').map(Number);
    if (Number.isNaN(hour) || Number.isNaN(minute)) return;
    this.updateTimeWindow(index, `${end}Hour`, hour);
    this.updateTimeWindow(index, `${end}Minute`, minute);
  }

  toggleWindowDay(index: number, day: number): void {
    const days = this.editingTimeRules().timeWindows[index].daysOfWeek;
    this.updateTimeWindow(
      index,
      'daysOfWeek',
      days.includes(day) ? days.filter(d => d !== day) : [...days, day].sort((a, b) => a - b)
    );
  }

  // ===========================================================================
  // Feature Rules Editing
  // ===========================================================================

  toggleFeature(feature: string): void {
    // Cannot disable inalienable features
    if (this.inalienableFeatures.includes(feature as InalienableFeature)) {
      return;
    }

    const rules = this.editingFeatureRules();
    const features = [...rules.disabledFeatures];
    const index = features.indexOf(feature);

    if (index >= 0) {
      features.splice(index, 1);
    } else {
      features.push(feature);
    }

    this.editingFeatureRules.set({ ...rules, disabledFeatures: features });
  }

  isFeatureDisabled(feature: string): boolean {
    return this.editingFeatureRules().disabledFeatures.includes(feature);
  }

  isFeatureInalienable(feature: string): boolean {
    return this.inalienableFeatures.includes(feature as InalienableFeature);
  }

  isFeatureInherited(feature: string): boolean {
    const parent = this.parentPolicy();
    return parent?.disabledFeatures.includes(feature) ?? false;
  }

  // ===========================================================================
  // Save
  // ===========================================================================

  async savePolicy(): Promise<void> {
    if (this.isSaving()) return;

    this.isSaving.set(true);
    this.error.set(null);
    this.successMessage.set(null);

    try {
      const subjectId = this.currentSubjectId();

      const saved = await this.stewardship.upsertPolicy({
        subjectId: subjectId ?? undefined,
        contentRules: this.editingContentRules(),
        timeRules: this.editingTimeRules(),
        featureRules: this.editingFeatureRules(),
      });

      // The service answers null when the server refused or could not be reached.
      if (!saved) {
        this.error.set(NOT_SAVED);
        return;
      }

      // Reload to get computed values
      await this.loadData();
      this.successMessage.set('Limits saved.');
    } catch (error) {
      console.error('[PolicyConsole] Failed to save policy:', error);
      this.error.set(NOT_SAVED);
    } finally {
      this.isSaving.set(false);
    }
  }

  // ===========================================================================
  // Helpers
  // ===========================================================================

  formatCategory(category: string): string {
    return category
      .split('_')
      .map(word => word.charAt(0).toUpperCase() + word.slice(1))
      .join(' ');
  }

  formatFeature(feature: string): string {
    return feature
      .split('_')
      .map(word => word.charAt(0).toUpperCase() + word.slice(1))
      .join(' ');
  }

  getDayName(day: number): string {
    const days = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
    return days[day] || '';
  }

  formatTime(hour: number, minute: number): string {
    const h = hour.toString().padStart(2, '0');
    const m = minute.toString().padStart(2, '0');
    return `${h}:${m}`;
  }

  clearMessages(): void {
    this.error.set(null);
    this.successMessage.set(null);
  }

  getStewardTierLabel(tier: string): string {
    return getStewardTierLabel(tier as StewardCapabilityTier);
  }

  getAuthorityBasisLabel(basis: string): string {
    return getAuthorityBasisLabel(basis as AuthorityBasis);
  }
}
