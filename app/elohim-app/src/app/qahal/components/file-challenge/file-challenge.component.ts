import 'elohim-core/register';

import {
  CUSTOM_ELEMENTS_SCHEMA,
  Component,
  computed,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import { FormsModule } from '@angular/forms';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { failureKind } from '@app/elohim/utils';

import { GovernanceApiService } from '@elohim/service';

import { GROUNDS_OPTIONS, OUTCOME_OPTIONS, STANDING_OPTIONS } from '../../utils/plain-words';
import { SignInStepComponent } from '../sign-in-step/sign-in-step.component';

import type { ChallengeView } from '@elohim/storage-client/generated';

/** Enough words for whoever answers to know what to look at. */
const EVIDENCE_LENGTH = 100;

/**
 * The form for questioning one thing. The page or dialog around it gives the heading.
 *
 * A challenge is kept under the name of the person who files it, so nobody signed
 * in means a way to sign in and no form.
 */
@Component({
  selector: 'app-file-challenge',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [FormsModule, SignInStepComponent],
  template: `
    @if (!me.isSignedIn()) {
      <app-sign-in-step
        heading="Sign in to file a challenge"
        reason="A challenge is kept under your own name, so whoever answers knows who to answer."
      />
    } @else {
      <form (ngSubmit)="onSubmit()">
        <label>
          What is wrong?
          <select
            [ngModel]="grounds()"
            (ngModelChange)="grounds.set($event)"
            name="grounds"
            required
          >
            <option value="" disabled>Choose the closest</option>
            @for (opt of groundsOptions; track opt.value) {
              <option [value]="opt.value">{{ opt.label }}</option>
            }
          </select>
        </label>

        <div class="field">
          <label [attr.for]="evidenceId">Tell us what you saw, and why it matters</label>
          <textarea
            [id]="evidenceId"
            [ngModel]="evidence()"
            (ngModelChange)="evidence.set($event)"
            name="evidence"
            required
            rows="6"
            [attr.aria-describedby]="evidenceId + '-hint'"
          ></textarea>
          <small [id]="evidenceId + '-hint'">{{ evidenceHint() }}</small>
        </div>

        <label>
          How are you connected to it?
          <select
            [ngModel]="standingBasis()"
            (ngModelChange)="standingBasis.set($event)"
            name="standingBasis"
            required
          >
            <option value="" disabled>Choose the closest</option>
            @for (opt of standingOptions; track opt.value) {
              <option [value]="opt.value">{{ opt.label }}</option>
            }
          </select>
        </label>

        <label>
          What would you like to happen? (optional)
          <select
            [ngModel]="requestedOutcome()"
            (ngModelChange)="requestedOutcome.set($event)"
            name="requestedOutcome"
          >
            @for (opt of outcomeOptions; track opt.value) {
              <option [value]="opt.value">{{ opt.label }}</option>
            }
          </select>
        </label>

        @if (errorMessage()) {
          <p class="error" role="alert">{{ errorMessage() }}</p>
        }

        <button type="submit" [disabled]="!canSubmit()">
          {{ submitting() ? 'Filing' : 'File this challenge' }}
        </button>
      </form>
    }
  `,
  styles: `
    :host {
      display: block;
    }

    form {
      display: grid;
      justify-items: start;
      gap: var(--el-space-md);
    }

    label,
    .field {
      display: grid;
      gap: var(--el-space-2xs);
      inline-size: 100%;
      color: var(--el-text-strong);
    }

    select,
    textarea {
      box-sizing: border-box;
      inline-size: 100%;
      min-block-size: 2.75rem;
      padding: var(--el-space-xs);
      border: 1px solid var(--el-border-control);
      border-radius: var(--el-radius-sm);
      background: var(--el-surface);
      color: var(--el-text-strong);
      font: inherit;
    }

    textarea {
      resize: vertical;
    }

    small {
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }

    .error {
      margin: 0;
      color: var(--el-error);
    }

    button {
      min-block-size: 2.75rem;
      padding: var(--el-space-xs) var(--el-space-md);
      border: 1px solid transparent;
      border-radius: var(--el-radius-md);
      background: var(--el-action);
      color: var(--el-on-action);
      font: inherit;
      font-weight: 600;
      cursor: pointer;
    }

    button:hover:enabled {
      background: var(--el-action-hover);
    }

    button:disabled {
      border-color: var(--el-border-control);
      background: var(--el-surface-2);
      color: var(--el-text-muted);
      cursor: not-allowed;
    }

    :focus-visible {
      outline: 2px solid var(--el-focus-ring);
      outline-offset: 2px;
    }
  `,
})
export class FileChallengeComponent {
  private static nextId = 0;

  /** The type of thing being challenged (e.g. 'content', 'path'). */
  entityType = input.required<string>();

  /** The id of the thing being challenged. */
  entityId = input.required<string>();

  /** Emitted once the node has kept the challenge. */
  challengeFiled = output<ChallengeView>();

  private readonly governanceApi = inject(GovernanceApiService);
  protected readonly me = inject(SignedInPersonService);

  readonly evidenceId = `challenge-evidence-${FileChallengeComponent.nextId++}`;
  readonly grounds = signal('');
  readonly evidence = signal('');
  readonly standingBasis = signal('');
  readonly requestedOutcome = signal('');
  readonly submitting = signal(false);
  readonly errorMessage = signal('');

  readonly groundsOptions = GROUNDS_OPTIONS;
  readonly standingOptions = STANDING_OPTIONS;
  readonly outcomeOptions = OUTCOME_OPTIONS;

  readonly evidenceHint = computed(() => {
    const missing = EVIDENCE_LENGTH - this.evidence().trim().length;
    if (missing === EVIDENCE_LENGTH) return `At least ${EVIDENCE_LENGTH} characters.`;
    return missing > 0 ? `${missing} more characters to go.` : 'That is enough to file it.';
  });

  readonly canSubmit = computed(
    () =>
      this.grounds().length > 0 &&
      this.evidence().trim().length >= EVIDENCE_LENGTH &&
      this.standingBasis().length > 0 &&
      !this.submitting()
  );

  async onSubmit(): Promise<void> {
    const challengerId = this.me.humanId();
    if (!challengerId || !this.canSubmit()) return;

    this.submitting.set(true);
    this.errorMessage.set('');
    try {
      const challenge = await this.governanceApi.fileChallenge({
        entityType: this.entityType(),
        entityId: this.entityId(),
        challengerId,
        standingBasis: this.standingBasis(),
        groundsPrimary: this.grounds(),
        groundsSecondary: null,
        evidence: this.evidence().trim(),
        requestedOutcome: this.requestedOutcome() || null,
      });
      this.resetForm();
      this.challengeFiled.emit(challenge);
    } catch (error) {
      this.errorMessage.set(
        failureKind(error) === 'not-permitted'
          ? 'Your challenge was not filed. You may not question this one.'
          : 'Your challenge was not filed. Your words are still here, so you can try again.'
      );
    } finally {
      this.submitting.set(false);
    }
  }

  private resetForm(): void {
    this.grounds.set('');
    this.evidence.set('');
    this.standingBasis.set('');
    this.requestedOutcome.set('');
  }
}
