/**
 * PsephosBallotWrapperComponent - Psephos Integration Seam
 *
 * Bridges the FeedbackMechanismGateway (qahal) to the PsephosBallotComponent
 * (psephos-plugin). Loads proposal options, builds ballot props, mounts the
 * Psephos custom element, handles BallotRecognition callbacks, and submits
 * ranked votes to the backend.
 *
 * Governance levels 3-7 route here via the gateway's renderTarget === 'psephos'.
 */

import 'elohim-core/register';

import { DecimalPipe } from '@angular/common';
import {
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
} from '@angular/core';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { GovernanceApiService } from '@elohim/service';

import { plainWords, proposalKindLabel } from '../../utils/plain-words';
import { SignInStepComponent } from '../sign-in-step/sign-in-step.component';

import type {
  ProposalView,
  ProposalOptionView,
  CastRankedVoteInputView,
  TallyResult,
  BallotEntry,
} from '@elohim/storage-client/generated';

/** Shape of the ballot object passed to PsephosBallotComponent. */
interface PsephosBallot {
  mechanism: string;
  options: {
    id: string;
    label: string;
    description: string;
    position: number;
    source: string | null;
    sourceJustification: string | null;
  }[];
  config: {
    scoreMin: number | null;
    scoreMax: number | null;
    dotsPerVoter: number | null;
  };
  context: {
    proposalId: string;
    title: string;
    description: string;
  };
  hygiene: {
    randomizeOrder: boolean;
    equalVisualWeight: boolean;
    requireReasoning: boolean;
    showResultsAfterVote: boolean;
    confirmBeforeSubmit: boolean;
    hideVoterCount: boolean;
  };
}

/** Recognition event emitted by PsephosBallotComponent on vote submission. */
interface BallotRecognition {
  ballots: BallotEntry[];
  reasoning?: string;
}

@Component({
  selector: 'app-psephos-ballot-wrapper',
  standalone: true,
  imports: [DecimalPipe, SignInStepComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    @if (loading() || loadFailed()) {
      <elohim-state-panel
        compact
        [attr.state]="loading() ? 'loading' : 'could-not-load'"
        (retry)="loadOptions(proposal().id)"
      >
        <h2 slot="heading">
          {{ loading() ? 'Gathering the choices' : 'We couldn't load the choices' }}
        </h2>
      </elohim-state-panel>
    } @else if (tallyResult(); as tally) {
      <h2>{{ proposal().title }}</h2>
      <p>
        {{ plainWords(tally.recommendation) }}.
        {{ tally.totalVoters === 1 ? '1 person has' : tally.totalVoters + ' people have' }} voted.
      </p>
      <ul>
        @for (result of tally.optionResults; track result.optionId) {
          <li>
            <span>{{ result.label }}</span>
            <progress
              [value]="result.percentage"
              max="100"
              [attr.aria-label]="result.label"
            ></progress>
            <span>{{ result.percentage | number: '1.0-0' }}%</span>
          </li>
        }
      </ul>
    } @else {
      <h2>{{ proposal().title }}</h2>
      <p>{{ proposalKindLabel(mechanism()) }}</p>
      @if (me.isSignedIn()) {
        <app-psephos-ballot [ballot]="ballot()" (recognized)="onRecognized($any($event))" />
        @if (error()) {
          <p class="problem" role="alert">{{ error() }}</p>
        }
      } @else {
        <app-sign-in-step [compact]="true" heading="Sign in to vote" />
      }
    }
  `,
  styles: `
    :host {
      display: grid;
      gap: var(--el-space-xs);
    }

    h2,
    p,
    ul {
      margin: 0;
      padding: 0;
    }

    h2 {
      font-size: 1.125rem;
    }

    ul {
      display: grid;
      gap: var(--el-space-2xs);
      list-style: none;
    }

    li {
      display: grid;
      grid-template-columns: minmax(6rem, 1fr) 1fr 3rem;
      align-items: center;
      gap: var(--el-space-xs);
    }

    progress {
      inline-size: 100%;
      accent-color: var(--el-action);
    }

    .problem {
      color: var(--el-error);
    }
  `,
})
export class PsephosBallotWrapperComponent {
  /** The active proposal to vote on. */
  proposal = input.required<ProposalView>();

  /** The governance mechanism (e.g. 'ranked-choice', 'consent', 'score', 'dot', 'approval'). */
  mechanism = input.required<string>();

  /** Emitted after a ballot is successfully submitted and tallied. */
  ballotSubmitted = output<TallyResult>();

  private readonly governanceApi = inject(GovernanceApiService);
  protected readonly me = inject(SignedInPersonService);

  readonly plainWords = plainWords;
  readonly proposalKindLabel = proposalKindLabel;

  /** Whether we are loading proposal options from the backend. */
  readonly loading = signal(true);

  /** Loaded proposal options. */
  private readonly options = signal<ProposalOptionView[]>([]);

  /** The choices did not arrive, so there is nothing to vote on. */
  readonly loadFailed = signal(false);

  /** What to say when a vote was not kept. */
  readonly error = signal<string | null>(null);

  /** Whether a vote submission is in progress. */
  readonly submitting = signal(false);

  /** Tally results displayed after successful vote. */
  readonly tallyResult = signal<TallyResult | null>(null);

  /** Ballot object computed from proposal + options, consumed by <app-psephos-ballot>. */
  readonly ballot = computed<PsephosBallot | null>(() => {
    const opts = this.options();
    if (opts.length === 0) return null;

    const prop = this.proposal();
    return {
      mechanism: this.mechanism(),
      options: opts.map(o => ({
        id: o.id,
        label: o.label,
        description: o.description,
        position: o.position,
        source: o.source,
        sourceJustification: o.sourceJustification,
      })),
      config: {
        scoreMin: prop.scoreMin,
        scoreMax: prop.scoreMax,
        dotsPerVoter: prop.dotsPerVoter,
      },
      context: {
        proposalId: prop.id,
        title: prop.title,
        description: prop.body,
      },
      hygiene: {
        randomizeOrder: true,
        equalVisualWeight: true,
        requireReasoning: this.mechanism() === 'consent',
        showResultsAfterVote: true,
        confirmBeforeSubmit: true,
        hideVoterCount: true,
      },
    };
  });

  constructor() {
    // Load options whenever the proposal input changes
    effect(() => {
      const prop = this.proposal();
      void this.loadOptions(prop.id);
    });
  }

  /**
   * Handle the (recognized) event from PsephosBallotComponent.
   * Converts the BallotRecognition into a CastRankedVoteInputView and submits.
   */
  async onRecognized(event: BallotRecognition): Promise<void> {
    const humanId = this.me.humanId();
    if (!humanId || this.submitting()) return;

    const { id } = this.proposal();
    const input: CastRankedVoteInputView = {
      humanId,
      ballots: event.ballots,
      reasoning: event.reasoning ?? null,
      proxyElohimId: null,
      proxyJustification: null,
    };
    this.submitting.set(true);
    this.error.set(null);
    try {
      await this.governanceApi.castRankedVotes(id, input);
    } catch {
      this.error.set('Your vote was not saved. Please try again.');
      this.submitting.set(false);
      return;
    }

    try {
      const tally = await this.governanceApi.getTally(id);
      this.tallyResult.set(tally);
      this.ballotSubmitted.emit(tally);
    } catch {
      this.error.set('Your vote is kept. The count so far did not load.');
    } finally {
      this.submitting.set(false);
    }
  }

  async loadOptions(proposalId: string): Promise<void> {
    this.loading.set(true);
    this.loadFailed.set(false);
    this.error.set(null);
    try {
      this.options.set(await this.governanceApi.getProposalOptions(proposalId));
    } catch {
      this.loadFailed.set(true);
    } finally {
      this.loading.set(false);
    }
  }
}
