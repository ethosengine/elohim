/**
 * AppealWizardComponent - Multi-step appeal filing wizard
 *
 * Guides users through filing an appeal against stewardship grants or policies.
 * Appeals are an inalienable right - this feature can never be disabled.
 *
 * Steps:
 * 1. Select appeal type
 * 2. Provide grounds and evidence
 * 3. Optional: Request advocate
 * 4. Review and submit
 */

import 'elohim-core/register';

import { DatePipe } from '@angular/common';
import {
  Component,
  OnInit,
  inject,
  signal,
  computed,
  input,
  output,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, RouterModule } from '@angular/router';

// @coverage: 98.1% (2026-02-24)

import { STEWARDSHIP_POLICY } from '../../interfaces/stewardship-policy.interface';
import {
  type StewardshipGrant,
  type StewardshipAppeal,
  type AppealType,
  type FileAppealInput,
  type AuthorityBasis,
  type StewardCapabilityTier,
  getAuthorityBasisLabel,
  getStewardTierLabel,
} from '../../models/stewardship.model';

/** Appeal wizard step */
type WizardStep = 'type' | 'grounds' | 'advocate' | 'review';

/** Predefined grounds for appeals */
const APPEAL_GROUNDS: Record<AppealType, string[]> = {
  scope: [
    'Authority does not extend to these capabilities',
    'Grant exceeds original agreement',
    'Capabilities should be narrower',
    'Changed circumstances require scope reduction',
  ],
  excessive: [
    'Restrictions are disproportionate to need',
    'Less restrictive alternatives available',
    'Restrictions harm my wellbeing',
    'Pattern of over-restriction',
  ],
  invalid_evidence: [
    'Evidence was falsified or misleading',
    'Evidence no longer applies',
    'Evidence was obtained improperly',
    'Verifier was not qualified',
  ],
  capability_request: [
    'Demonstrated responsibility over time',
    'Changed circumstances support expansion',
    'Need capability for legitimate purpose',
    'Restriction no longer necessary',
  ],
};

const NOT_SENT =
  'Your appeal was not recorded. What you wrote is still here, so you can try again.';

@Component({
  selector: 'app-appeal-wizard',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DatePipe, FormsModule, RouterModule],
  templateUrl: './appeal-wizard.component.html',
  styleUrl: '../identity-page.css',
})
export class AppealWizardComponent implements OnInit {
  private readonly stewardship = inject(STEWARDSHIP_POLICY);
  private readonly route = inject(ActivatedRoute);

  // ===========================================================================
  // Inputs/Outputs
  // ===========================================================================

  /** Grant ID to appeal (from route or input) */
  readonly grantId = input<string | undefined>(undefined);

  /** Policy ID to appeal */
  readonly policyId = input<string | undefined>(undefined);

  /** Emitted when appeal is filed */
  readonly appealFiled = output<StewardshipAppeal>();

  // ===========================================================================
  // State
  // ===========================================================================

  readonly isLoading = signal(true);
  readonly isSubmitting = signal(false);
  readonly error = signal<string | null>(null);
  readonly currentStep = signal<WizardStep>('type');

  /** The grant being appealed */
  readonly grant = signal<StewardshipGrant | null>(null);

  /** The appeal as the server recorded it. Null until it says it holds one. */
  readonly filed = signal<StewardshipAppeal | null>(null);

  // Form state
  readonly appealType = signal<AppealType | null>(null);
  readonly selectedGrounds = signal<string[]>([]);
  readonly customGrounds = signal('');
  readonly evidenceDescription = signal('');
  readonly wantsAdvocate = signal(false);
  readonly advocateNotes = signal('');

  // ===========================================================================
  // Computed State
  // ===========================================================================

  /** Steps and their completion status */
  readonly steps = computed<{ id: WizardStep; label: string; completed: boolean }[]>(() => {
    const type = this.appealType();
    const grounds = this.selectedGrounds();

    return [
      { id: 'type', label: 'Appeal Type', completed: type !== null },
      {
        id: 'grounds',
        label: 'Grounds',
        completed: grounds.length > 0 || this.customGrounds().length > 0,
      },
      { id: 'advocate', label: 'Advocate', completed: true }, // Optional step
      { id: 'review', label: 'Review', completed: false },
    ];
  });

  /** Current step index */
  readonly currentStepIndex = computed(() => {
    const steps = this.steps();
    const current = this.currentStep();
    return steps.findIndex(s => s.id === current);
  });

  /** Whether can proceed to next step */
  readonly canProceed = computed(() => {
    const step = this.currentStep();

    switch (step) {
      case 'type':
        return this.appealType() !== null;
      case 'grounds':
        return this.selectedGrounds().length > 0 || this.customGrounds().trim().length > 0;
      case 'advocate':
        return true; // Optional
      case 'review':
        return false; // Submit instead
      default:
        return false;
    }
  });

  /** Available grounds for selected appeal type */
  readonly availableGrounds = computed(() => {
    const type = this.appealType();
    if (!type) return [];
    return APPEAL_GROUNDS[type] || [];
  });

  /** Current appeal type label for display */
  readonly appealTypeLabel = computed(() => {
    const type = this.appealType();
    if (!type) return '';
    const option = this.appealTypeOptions.find(o => o.value === type);
    return option?.label ?? type;
  });

  /** Appeal type options */
  readonly appealTypeOptions: { value: AppealType; label: string; description: string }[] = [
    {
      value: 'scope',
      label: 'It covers too much',
      description: 'It limits things it has no reason to.',
    },
    {
      value: 'excessive',
      label: 'It is too strict',
      description: 'It goes further than the need it was set for.',
    },
    {
      value: 'invalid_evidence',
      label: 'It rests on something untrue',
      description: 'What it was based on is wrong, out of date, or was got unfairly.',
    },
    {
      value: 'capability_request',
      label: 'I am ready for more',
      description: 'I have shown I can be trusted with what is limited.',
    },
  ];

  // ===========================================================================
  // Lifecycle
  // ===========================================================================

  ngOnInit(): void {
    const grantId = this.route.snapshot.paramMap.get('grantId') ?? this.grantId();

    if (grantId) {
      void this.loadGrant(grantId);
    } else {
      this.error.set('No grant specified for appeal.');
      this.isLoading.set(false);
    }
  }

  // ===========================================================================
  // Data Loading
  // ===========================================================================

  async loadGrant(grantId: string): Promise<void> {
    this.isLoading.set(true);
    this.error.set(null);

    try {
      // Load my stewards to find the grant
      const stewards = await this.stewardship.getMyStewards();
      const grant = stewards.find(g => g.id === grantId);

      if (grant) {
        this.grant.set(grant);
      } else {
        this.error.set('Grant not found or you are not the subject of this grant.');
      }
    } catch (error) {
      console.error('[AppealWizard] Failed to load grant:', error);
      this.error.set('Failed to load grant information.');
    } finally {
      this.isLoading.set(false);
    }
  }

  // ===========================================================================
  // Navigation
  // ===========================================================================

  nextStep(): void {
    const current = this.currentStep();
    const steps: WizardStep[] = ['type', 'grounds', 'advocate', 'review'];
    const index = steps.indexOf(current);

    if (index < steps.length - 1) {
      this.currentStep.set(steps[index + 1]);
    }
  }

  previousStep(): void {
    const current = this.currentStep();
    const steps: WizardStep[] = ['type', 'grounds', 'advocate', 'review'];
    const index = steps.indexOf(current);

    if (index > 0) {
      this.currentStep.set(steps[index - 1]);
    }
  }

  goToStep(step: WizardStep): void {
    // Can only go to completed steps or the current step
    const steps = this.steps();
    const targetIndex = steps.findIndex(s => s.id === step);
    const currentIndex = this.currentStepIndex();

    if (targetIndex <= currentIndex || steps[targetIndex - 1]?.completed) {
      this.currentStep.set(step);
    }
  }

  // ===========================================================================
  // Form Handlers
  // ===========================================================================

  selectAppealType(type: AppealType): void {
    this.appealType.set(type);
    // Clear grounds when type changes
    this.selectedGrounds.set([]);
  }

  toggleGround(ground: string): void {
    const current = this.selectedGrounds();
    if (current.includes(ground)) {
      this.selectedGrounds.set(current.filter(g => g !== ground));
    } else {
      this.selectedGrounds.set([...current, ground]);
    }
  }

  isGroundSelected(ground: string): boolean {
    return this.selectedGrounds().includes(ground);
  }

  // ===========================================================================
  // Submit
  // ===========================================================================

  async submitAppeal(): Promise<void> {
    const grant = this.grant();
    const type = this.appealType();

    if (!grant || !type) {
      this.error.set('Missing required information.');
      return;
    }

    this.isSubmitting.set(true);
    this.error.set(null);

    try {
      // Combine selected and custom grounds
      const grounds = [...this.selectedGrounds()];
      const custom = this.customGrounds().trim();
      if (custom) {
        grounds.push(custom);
      }

      // Build evidence JSON
      const evidence = {
        description: this.evidenceDescription(),
        advocateNotes: this.wantsAdvocate() ? this.advocateNotes().trim() || undefined : undefined,
        submittedAt: new Date().toISOString(),
      };

      const input: FileAppealInput = {
        grantId: grant.id,
        policyId: this.policyId(),
        appealType: type,
        grounds,
        evidenceJson: JSON.stringify(evidence),
        advocateId: this.wantsAdvocate() ? 'elohim' : undefined, // Request Elohim as advocate
      };

      const appeal = await this.stewardship.fileAppeal(input);

      // The server can acknowledge an appeal without recording one. Only an
      // appeal with an id exists, so only that is reported as filed.
      if (appeal?.id) {
        this.filed.set(appeal);
        this.appealFiled.emit(appeal);
      } else {
        this.error.set(NOT_SENT);
      }
    } catch (error) {
      console.error('[AppealWizard] Failed to submit appeal:', error);
      this.error.set(NOT_SENT);
    } finally {
      this.isSubmitting.set(false);
    }
  }

  // ===========================================================================
  // Helpers
  // ===========================================================================

  getAuthorityBasisLabel(basis: string): string {
    return getAuthorityBasisLabel(basis as AuthorityBasis);
  }

  getStewardTierLabel(tier: string): string {
    return getStewardTierLabel(tier as StewardCapabilityTier);
  }

  clearError(): void {
    this.error.set(null);
  }
}
