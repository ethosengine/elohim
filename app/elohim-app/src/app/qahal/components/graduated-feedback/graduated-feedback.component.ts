import 'elohim-core/register';

import {
  CUSTOM_ELEMENTS_SCHEMA,
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
} from '@angular/core';

import {
  GovernanceSignalService,
  type GraduatedFeedbackInput,
} from '@app/elohim/services/governance-signal.service';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { GovernanceApiService } from '@elohim/service';

import { ResponseRecorderService } from '../../services/response-recorder.service';
import { plainWords } from '../../utils/plain-words';
import { SignInStepComponent } from '../sign-in-step/sign-in-step.component';

import type { GovernanceSignalView } from '@elohim/storage-client/generated';
import type { ElohimGraduatedFeedback } from 'elohim-core';

export type FeedbackContext = GraduatedFeedbackInput['context'];

/**
 * An answer on a scale: the `<elohim-graduated-feedback>` element, joined to the node
 * and to the person who is signed in.
 *
 * The node keeps the chosen step. It has no place for how strongly the person feels or
 * why, so those stay on this device, and the page says so.
 */
@Component({
  selector: 'app-graduated-feedback',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [SignInStepComponent],
  template: `
    @if (me.isSignedIn()) {
      <elohim-graduated-feedback
        [context]="context()"
        [entityType]="entityType()"
        [entityId]="entityId()"
        [distribution]="distribution()"
        [totalResponses]="answers().size"
        [hasSubmitted]="hasAnswered()"
        (feedback-submit)="onSubmit($event)"
      ></elohim-graduated-feedback>
      <p role="status">{{ message() }}</p>
    } @else {
      <app-sign-in-step [compact]="true" heading="Sign in to give your answer" />
    }
  `,
  styles: `
    :host {
      display: block;
    }

    p {
      margin: 0;
      color: var(--el-text);
      font-size: 0.875rem;
    }
  `,
})
export class GraduatedFeedbackComponent {
  readonly entityType = input<string>('content');
  readonly entityId = input.required<string>();
  readonly context = input<FeedbackContext>('usefulness');

  /** Emitted when the node has kept an answer. */
  readonly recorded = output<void>();

  protected readonly me = inject(SignedInPersonService);
  private readonly governanceApi = inject(GovernanceApiService);
  private readonly recorder = inject(ResponseRecorderService);
  private readonly onThisDevice = inject(GovernanceSignalService);

  private readonly signals = signal<GovernanceSignalView[]>([]);
  readonly message = signal('');

  /** Each person's newest answer to this question, as the word on the scale. */
  readonly answers = computed(() => {
    const prefix = `${this.context()}:`;
    const inOrder = this.signals()
      .filter(({ signalValue }) => signalValue.startsWith(prefix))
      .sort((a, b) => a.createdAt.localeCompare(b.createdAt));
    return new Map(
      inOrder.map(({ humanId, signalValue }) => [humanId, signalValue.slice(prefix.length)])
    );
  });

  /** How many people chose each step, under the step's own name. */
  readonly distribution = computed(() => {
    const chosen: Record<string, number> = {};
    for (const step of this.answers().values()) {
      const name = step.split('-').map(plainWords).join(' ');
      chosen[name] = (chosen[name] ?? 0) + 1;
    }
    return chosen;
  });

  readonly hasAnswered = computed(() => this.answers().has(this.me.humanId() ?? ''));

  constructor() {
    effect(() => {
      this.message.set('');
      this.signals.set([]);
      if (this.me.isSignedIn()) void this.load(this.entityType(), this.entityId());
    });
  }

  async onSubmit(event: Event): Promise<void> {
    const feedback = (event as CustomEvent<GraduatedFeedbackInput>).detail;
    const scale = event.target as ElohimGraduatedFeedback;
    const humanId = this.me.humanId();
    // The scale waits until the node has answered.
    event.preventDefault();
    if (!humanId) {
      scale.settle(false);
      return;
    }

    const [entityType, entityId] = [this.entityType(), this.entityId()];
    const isBlock = feedback.context === 'proposal' && feedback.positionIndex === 0;
    this.message.set('');
    try {
      await this.recorder.record({
        entityType,
        entityId,
        humanId,
        signalType: 'graduated',
        signalValue: `${feedback.context}:${feedback.position.toLowerCase().replaceAll(/\s+/g, '-')}`,
        mechanismLevel: 2,
        participationType: isBlock ? 'block' : 'graduated-feedback',
      });
    } catch {
      scale.settle(false);
      this.message.set('That was not saved. Please try again.');
      return;
    }
    scale.settle(true);
    this.onThisDevice.recordGraduatedFeedback(entityId, feedback).subscribe();
    this.message.set(
      'Your answer is kept, under your name. How strongly you feel and your reasons stay on this device.'
    );
    this.recorded.emit();
    await this.load(entityType, entityId);
  }

  private async load(entityType: string, entityId: string): Promise<void> {
    try {
      const signals = await this.governanceApi.getSignals(entityType, entityId);
      if (this.entityId() !== entityId) return;
      this.signals.set(signals.filter(({ signalType }) => signalType === 'graduated'));
    } catch {
      // Without the list a person can still answer; what others said is not shown.
    }
  }
}
