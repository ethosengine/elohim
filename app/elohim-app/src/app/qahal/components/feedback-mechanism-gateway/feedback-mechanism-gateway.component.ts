/**
 * FeedbackMechanismGatewayComponent - Core Governance Gateway Shell
 *
 * Orchestrating component that loads governance state from the server-side
 * MechanismSelection projection (M-POLICY-2) and renders the appropriate
 * sub-component based on renderTarget (angular for levels 0-2, psephos for
 * levels 3-7).
 *
 * This is the single entry point for all governance feedback UI on any entity.
 * Host components only need to provide entityType and entityId — the gateway
 * handles mechanism selection, loading state, and routing to the correct renderer.
 *
 * The mechanism selection logic lives in the Rust substrate (GovernanceApiService
 * .getMechanismSelection). No client-side ladder constants — the server derives
 * the level from GovernanceState × Content.contentType × Proposal? ×
 * pillar-projection Manifest.
 */

import 'elohim-core/register';

import {
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  signal,
  viewChild,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { GovernanceApiService } from '@elohim/service';

import {
  ContextMenuOnlyComponent,
  type ContextMenuAction,
} from '../context-menu-only/context-menu-only.component';
import { FeedbackAggregateComponent } from '../feedback-aggregate/feedback-aggregate.component';
import { FileChallengeComponent } from '../file-challenge/file-challenge.component';
import { GraduatedFeedbackComponent } from '../graduated-feedback/graduated-feedback.component';
import { PsephosBallotWrapperComponent } from '../psephos-ballot-wrapper/psephos-ballot-wrapper.component';
import { ReactionBarComponent } from '../reaction-bar/reaction-bar.component';

import type {
  AccumulationStatusView,
  MechanismSelectionView,
  ChallengeView,
  ProposalView,
} from '@elohim/storage-client';

@Component({
  selector: 'app-feedback-mechanism-gateway',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [
    RouterLink,
    ContextMenuOnlyComponent,
    ReactionBarComponent,
    GraduatedFeedbackComponent,
    PsephosBallotWrapperComponent,
    FileChallengeComponent,
    FeedbackAggregateComponent,
  ],
  template: `
    @if (showChallengeForm()) {
      <dialog
        #challengeDialog
        class="challenge-dialog"
        aria-label="File a challenge"
        data-testid="challenge-overlay"
        (click)="onChallengeDialogClick($event)"
        (close)="closeChallengeForm()"
      >
        <div class="challenge-panel">
          <h2>File a challenge</h2>
          <button
            class="challenge-close"
            type="button"
            aria-label="Close challenge form"
            data-testid="close-challenge-form"
            (click)="closeChallengeForm()"
          >
            <elohim-icon name="close"></elohim-icon>
          </button>
          <app-file-challenge
            [entityType]="entityType()"
            [entityId]="entityId()"
            (challengeFiled)="onChallengeFiled($event)"
          />
        </div>
      </dialog>
    }

    @if (selection(); as sel) {
      @if (sel.renderTarget === 'angular') {
        @switch (sel.level) {
          @case (0) {
            <app-context-menu-only
              [entityType]="entityType()"
              [entityId]="entityId()"
              (challenge)="onChallengeAction($event)"
            />
          }
          @case (1) {
            <app-reaction-bar
              [entityType]="entityType()"
              [entityId]="entityId()"
              [contentType]="contentType()"
              (recorded)="onRecorded()"
            />
          }
          @case (2) {
            <app-graduated-feedback
              [entityType]="entityType()"
              [entityId]="entityId()"
              (recorded)="onRecorded()"
            />
            <app-reaction-bar
              [entityType]="entityType()"
              [entityId]="entityId()"
              [contentType]="contentType()"
              (recorded)="onRecorded()"
            />
          }
        }
      }

      @if (sel.renderTarget === 'psephos' && activeProposal()) {
        <app-psephos-ballot-wrapper
          [proposal]="activeProposal()!"
          [mechanism]="sel.mechanism"
          (ballotSubmitted)="onBallotSubmitted($event)"
        />
      }

      <!-- What others said -->
      <app-feedback-aggregate
        [entityType]="entityType()"
        [entityId]="entityId()"
        [refresh]="responses()"
      />

      @if (accumulationStatus(); as status) {
        @if (status.controversyDetected) {
          <p>People are still talking this over.</p>
        }
        @if (status.settled) {
          <p>People have settled this together.</p>
        }
      }
    } @else {
      <elohim-state-panel
        compact
        [attr.state]="failed() ? 'could-not-load' : 'loading'"
        (retry)="reload()"
      >
        <h2 slot="heading">
          {{
            failed() ? "We couldn't load what people have said" : 'Gathering what people have said'
          }}
        </h2>
      </elohim-state-panel>
    }

    <!-- Challenges do not wait on the node's choice of how to respond. -->
    <p>
      <a routerLink="/community/governance/challenges" [queryParams]="about()">
        Is something here wrong? See the challenges, or file one
      </a>
    </p>
  `,
  styles: `
    :host {
      display: grid;
      gap: var(--el-space-sm);
    }

    p {
      display: flex;
      flex-wrap: wrap;
      gap: var(--el-space-sm);
      margin: 0;
    }

    /*
     * Native <dialog> + showModal() — top-layer rendering escapes any
     * ancestor stacking/clipping (focused-view containers, overflow:hidden, etc.).
     */
    .challenge-dialog {
      inline-size: min(90vw, 35rem);
      max-block-size: 90dvh;
      margin: auto;
      padding: 0;
      overflow-y: auto;
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
      box-shadow: var(--el-shadow-medium);
      color: var(--el-text);
    }

    .challenge-dialog::backdrop {
      background: var(--el-scrim);
    }

    .challenge-panel {
      position: relative;
      padding: var(--el-space-md);
    }

    .challenge-panel h2 {
      margin: 0;
      padding-block-end: var(--el-space-sm);
      padding-inline-end: var(--el-space-xl);
    }

    .challenge-close {
      position: absolute;
      inset-block-start: var(--el-space-sm);
      inset-inline-end: var(--el-space-sm);
      display: grid;
      place-items: center;
      inline-size: 2.75rem;
      block-size: 2.75rem;
      border: 0;
      border-radius: var(--el-radius-sm);
      background: transparent;
      color: var(--el-text);
      font-size: 1.25rem;
      cursor: pointer;
    }

    .challenge-close:hover {
      background: var(--el-surface-hover);
    }
  `,
})
export class FeedbackMechanismGatewayComponent {
  /** The type of entity (e.g. 'content', 'path', 'proposal'). */
  entityType = input.required<string>();

  /** The unique identifier of the entity. */
  entityId = input.required<string>();

  /** Optional content type hint for mechanism selection (e.g. 'discussion', 'reflection'). */
  contentType = input<string>('learning-content');

  private readonly governanceApi = inject(GovernanceApiService);

  /** Reference to the native <dialog> element when the challenge form is open. */
  readonly challengeDialog = viewChild<ElementRef<HTMLDialogElement>>('challengeDialog');

  /** Whether the inline challenge form is currently shown. */
  readonly showChallengeForm = signal(false);

  /**
   * Server-side mechanism selection (M-POLICY-2).
   * Replaces the client-side MechanismSelectionService.selectMechanism() call.
   * Null while loading; populated from GovernanceApiService.getMechanismSelection().
   */
  readonly selection = signal<MechanismSelectionView | null>(null);

  /**
   * Active proposal for the psephos ballot wrapper.
   * The MechanismSelectionView carries activeProposalId (string); the full
   * ProposalView is fetched separately for the ballot wrapper's template binding.
   */
  readonly activeProposal = signal<ProposalView | undefined>(undefined);

  /** Accumulation status from server-side projection (M-POLICY-1). */
  readonly accumulationStatus = signal<AccumulationStatusView | null>(null);

  /** The node did not say how people can respond here. */
  readonly failed = signal(false);

  /** How many responses the node has kept since this opened. */
  readonly responses = signal(0);

  /** This thing, as the governance pages name it in their address. */
  readonly about = computed(() => ({ entityType: this.entityType(), entityId: this.entityId() }));

  constructor() {
    // React to input changes and reload governance data
    effect(() => {
      const type = this.entityType();
      const id = this.entityId();
      void this.loadGovernanceData(type, id);
    });

    // When the challenge dialog mounts, open it modally so it renders in
    // the browser's top layer (above all stacking contexts and unaffected
    // by ancestor transforms / overflow:hidden).
    effect(() => {
      if (!this.showChallengeForm()) return;
      const ref = this.challengeDialog();
      if (!ref) return;
      const dialog = ref.nativeElement;
      if (dialog.open) return;
      if (typeof dialog.showModal === 'function') {
        dialog.showModal();
      } else {
        dialog.setAttribute('open', '');
      }
    });
  }

  /**
   * Native click on the dialog. When the backdrop is clicked the click target
   * is the dialog element itself (not a descendant); use that to dismiss.
   */
  onChallengeDialogClick(event: MouseEvent): void {
    const ref = this.challengeDialog();
    // Compare through EventTarget: `event.target` is typed EventTarget | null and
    // the dialog as HTMLDialogElement, which the analyser reads as disjoint even
    // though HTMLDialogElement extends EventTarget.
    if (ref && event.target === (ref.nativeElement as EventTarget)) {
      this.closeChallengeForm();
    }
  }

  /**
   * Handle "Challenge" action from ContextMenuOnly.
   * Opens the inline challenge form overlay.
   */
  onChallengeAction(_event: ContextMenuAction): void {
    this.showChallengeForm.set(true);
  }

  /** Close the inline challenge form. */
  closeChallengeForm(): void {
    this.showChallengeForm.set(false);
  }

  /** A response was kept: read again what everyone has said. */
  onRecorded(): void {
    this.responses.update(count => count + 1);
  }

  reload(): void {
    void this.loadGovernanceData(this.entityType(), this.entityId());
  }

  /** Handle successful challenge filing — close form and reload governance state. */
  onChallengeFiled(_challenge: ChallengeView): void {
    this.showChallengeForm.set(false);
    this.reload();
  }

  /** A ballot was counted. */
  onBallotSubmitted(_event: unknown): void {
    this.reload();
  }

  private async loadGovernanceData(entityType: string, entityId: string): Promise<void> {
    this.failed.set(false);
    this.selection.set(null);

    // M-POLICY-2: the node chooses the way to respond. The proposals are read as well
    // because a ballot needs the whole proposal and the choice carries only its id.
    const [mechanism, proposals, accumulation] = await Promise.allSettled([
      this.governanceApi.getMechanismSelection(entityType, entityId),
      this.governanceApi.queryProposals(entityId, 'active'),
      this.governanceApi.getAccumulationStatus(entityType, entityId),
    ]);
    if (this.entityId() !== entityId) return;

    this.activeProposal.set(proposals.status === 'fulfilled' ? proposals.value[0] : undefined);
    this.accumulationStatus.set(accumulation.status === 'fulfilled' ? accumulation.value : null);
    this.failed.set(mechanism.status === 'rejected');
    this.selection.set(mechanism.status === 'fulfilled' ? mechanism.value : null);
  }
}
