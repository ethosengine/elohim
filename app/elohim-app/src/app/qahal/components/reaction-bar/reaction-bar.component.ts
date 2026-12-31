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

import { GovernanceSignalService } from '@app/elohim/services/governance-signal.service';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import {
  DEFAULT_REACTION_CONSTRAINTS,
  type EmotionalReactionConstraints,
  type EmotionalReactionType,
} from '@app/lamad/models/feedback-profile.model';

import { GovernanceApiService } from '@elohim/service';

import { ResponseRecorderService } from '../../services/response-recorder.service';
import { SignInStepComponent } from '../sign-in-step/sign-in-step.component';

import type { GovernanceSignalView } from '@elohim/storage-client/generated';
import type { MediationProceedEvent, ReactionSubmitEvent } from 'elohim-core';

/**
 * How something lands with people: the `<elohim-reaction-bar>` element, joined to the
 * node and to the person who is signed in.
 *
 * A reaction shows as yours once the node has kept it. The node has no way to take one
 * back yet, so pressing it again says that and sends nothing.
 */
@Component({
  selector: 'app-reaction-bar',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [SignInStepComponent],
  template: `
    <h2>How does this land with you?</h2>
    @if (me.isSignedIn()) {
      <elohim-reaction-bar
        [attr.entity-type]="entityType()"
        [attr.entity-id]="entityId()"
        [constraints]="shownConstraints()"
        [counts]="counts()"
        [userReactions]="mine()"
        (reaction-submit)="onSubmit($event)"
        (reaction-remove)="onPressedAgain()"
        (mediation-proceed)="onMediation($event)"
      ></elohim-reaction-bar>
      <p role="status">{{ message() }}</p>
    } @else {
      <app-sign-in-step [compact]="true" heading="Sign in to say how this lands with you" />
    }
  `,
  styles: `
    :host {
      display: block;
    }

    h2 {
      margin: 0;
      font-size: 1.125rem;
    }

    p {
      min-block-size: 1.5rem;
      margin: 0;
      color: var(--el-text);
      font-size: 0.875rem;
    }
  `,
})
export class ReactionBarComponent {
  readonly entityType = input<string>('content');
  readonly entityId = input.required<string>();
  /** What kind of content it is, which decides the reactions it takes. */
  readonly contentType = input<string>('learning-content');
  /** The content's own rules, in place of the ones for its kind. */
  readonly constraints = input<EmotionalReactionConstraints | undefined>(undefined);

  /** Emitted when the node has kept a reaction. */
  readonly recorded = output<void>();

  protected readonly me = inject(SignedInPersonService);
  private readonly governanceApi = inject(GovernanceApiService);
  private readonly recorder = inject(ResponseRecorderService);
  private readonly onThisDevice = inject(GovernanceSignalService);

  private readonly signals = signal<Pick<GovernanceSignalView, 'humanId' | 'signalValue'>[]>([]);
  readonly message = signal('');
  private sending = false;

  /** A mediated reaction is offered too: the element pauses on it and says why. */
  readonly shownConstraints = computed(() => {
    const rules =
      this.constraints() ??
      DEFAULT_REACTION_CONSTRAINTS[this.contentType()] ??
      DEFAULT_REACTION_CONSTRAINTS['learning-content'];
    const mediated = rules.mediatedTypes ?? [];
    return {
      ...rules,
      permittedTypes: [...new Set([...rules.permittedTypes, ...mediated.map(({ type }) => type)])],
    };
  });

  /** People, not presses: the node keeps every press, so the same person may be there twice. */
  readonly counts = computed(() => {
    const people = new Map<string, Set<string>>();
    for (const { signalValue, humanId } of this.signals()) {
      people.set(signalValue, (people.get(signalValue) ?? new Set()).add(humanId));
    }
    return [...people].map(([type, humans]) => ({ type, count: humans.size }));
  });

  readonly mine = computed(() => {
    const humanId = this.me.humanId();
    return this.signals()
      .filter(reaction => reaction.humanId === humanId)
      .map(reaction => reaction.signalValue);
  });

  constructor() {
    effect(() => {
      this.message.set('');
      this.signals.set([]);
      if (this.me.isSignedIn()) void this.load(this.entityType(), this.entityId());
    });
  }

  async onSubmit(event: Event): Promise<void> {
    const { type } = (event as CustomEvent<ReactionSubmitEvent>).detail;
    const humanId = this.me.humanId();
    if (!humanId || this.sending) return;

    const [entityType, entityId] = [this.entityType(), this.entityId()];
    this.sending = true;
    this.message.set('');
    try {
      await this.recorder.record({
        entityType,
        entityId,
        humanId,
        signalType: 'reaction',
        signalValue: type,
        mechanismLevel: 1,
        participationType: 'reaction',
      });
      this.recorded.emit();
      // The node has it, so it shows as theirs even when the list cannot be read again.
      if (this.entityId() === entityId) {
        this.signals.update(all => [...all, { humanId, signalValue: type }]);
      }
      await this.load(entityType, entityId);
      this.message.set('Your reaction is kept, under your name.');
    } catch {
      this.message.set('That was not saved. Please try again.');
    } finally {
      this.sending = false;
    }
  }

  onPressedAgain(): void {
    this.message.set('You have already said this. It cannot be taken back yet.');
  }

  /** The person was asked to think again. What they chose is noted on this device only. */
  onMediation(event: Event): void {
    const detail = (event as CustomEvent<MediationProceedEvent>).detail;
    const rule = this.shownConstraints().mediatedTypes?.find(({ type }) => type === detail.type);
    const userId = this.me.humanId();
    if (!rule || !userId) return;

    this.onThisDevice
      .recordMediationProceed({
        userId,
        contentId: this.entityId(),
        contentType: this.contentType(),
        reactionType: detail.type as EmotionalReactionType,
        reasoningShown: rule.constitutionalReasoning,
        proceededAnyway: detail.proceededAnyway,
        alternativeChosen: detail.alternativeChosen as EmotionalReactionType | undefined,
        loggedAt: new Date().toISOString(),
      })
      .subscribe();
    if (detail.proceededAnyway && !rule.proceedBehavior.visibleToOthers) {
      this.message.set('Kept on this device only. Nobody else sees it.');
    }
  }

  private async load(entityType: string, entityId: string): Promise<void> {
    try {
      const signals = await this.governanceApi.getSignals(entityType, entityId);
      if (this.entityId() !== entityId) return;
      this.signals.set(signals.filter(({ signalType }) => signalType === 'reaction'));
    } catch {
      // Without the list the reactions still work; they only show no numbers.
    }
  }
}
