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

import {
  Component,
  ElementRef,
  effect,
  inject,
  input,
  signal,
  viewChild,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';
import { Router } from '@angular/router';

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
              (flag)="onFlagAction($event)"
            />
          }
          @case (1) {
            <app-reaction-bar [entityType]="entityType()" [entityId]="entityId()" />
          }
          @case (2) {
            <app-graduated-feedback [entityType]="entityType()" [entityId]="entityId()" />
            <app-reaction-bar [entityType]="entityType()" [entityId]="entityId()" />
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

      <!-- Signal aggregate - shows what others thought -->
      <app-feedback-aggregate [entityType]="entityType()" [entityId]="entityId()" />

      <!-- Accumulation status badges -->
      @if (accumulationStatus(); as status) {
        @if (status.readyForSensemaking) {
          <button
            type="button"
            class="accumulation-badge sensemaking sensemaking-link"
            data-testid="sensemaking-link"
            (click)="navigateToSensemaking()"
          >
            Diverse perspectives on this content — sensemaking available
          </button>
        }
        @if (status.controversyDetected) {
          <div class="accumulation-badge controversy">Active discussion</div>
        }
        @if (status.settled) {
          <div class="accumulation-badge settled">Community consensus</div>
        }
      }
    } @else {
      <div class="gateway-loading">Loading governance...</div>
    }
  `,
  styles: `
    :host {
      display: block;
      position: relative;
    }

    .gateway-loading {
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 0.75rem;
      font-size: 0.8125rem;
      color: var(--text-secondary, #999);
    }

    /*
     * Native <dialog> + showModal() — top-layer rendering escapes any
     * ancestor stacking/clipping (lesson-view overflow:hidden, transformed
     * sidebars, focused-view containers, etc.).
     */
    .challenge-dialog {
      border: none;
      padding: 0;
      margin: auto;
      background: transparent;
      width: 90%;
      max-width: 560px;
      max-height: 90vh;
      overflow: visible;
      color: inherit;
    }

    .challenge-dialog::backdrop {
      background: rgba(0, 0, 0, 0.5);
    }

    .challenge-panel {
      position: relative;
      max-height: 90vh;
      overflow-y: auto;
      background: var(--surface, #fff);
      border-radius: 12px;
      box-shadow: 0 8px 32px rgba(0, 0, 0, 0.2);
    }

    .challenge-close {
      position: absolute;
      top: 0.5rem;
      right: 0.5rem;
      width: 32px;
      height: 32px;
      display: flex;
      align-items: center;
      justify-content: center;
      border: none;
      border-radius: 6px;
      background: transparent;
      font-size: 1.25rem;
      color: var(--text-secondary, #666);
      cursor: pointer;
      z-index: 1;
    }

    .challenge-close:hover {
      background: var(--surface-elevated, #f5f5f5);
      color: var(--text-primary, #333);
    }

    .accumulation-badge {
      display: inline-block;
      margin-top: 0.5rem;
      padding: 0.25rem 0.625rem;
      font-size: 0.75rem;
      font-weight: 500;
      border-radius: 999px;
      line-height: 1.4;
    }

    .accumulation-badge.sensemaking {
      background: var(--sensemaking-bg, #e8f0fe);
      color: var(--sensemaking-fg, #1a56db);
    }

    .sensemaking-link {
      cursor: pointer;
      border: none;
      font-family: inherit;
      transition: opacity 0.15s ease;
    }

    .sensemaking-link:hover {
      opacity: 0.85;
      text-decoration: underline;
    }

    .accumulation-badge.controversy {
      background: var(--controversy-bg, #fef3c7);
      color: var(--controversy-fg, #92400e);
    }

    .accumulation-badge.settled {
      background: var(--settled-bg, #d1fae5);
      color: var(--settled-fg, #065f46);
    }

    @media (prefers-color-scheme: dark) {
      .challenge-panel {
        background: var(--surface, #1a1a1a);
        box-shadow: 0 8px 32px rgba(0, 0, 0, 0.5);
      }

      .challenge-close:hover {
        background: var(--surface-elevated, #2a2a2a);
      }

      .accumulation-badge.sensemaking {
        background: var(--sensemaking-bg, #1e3a5f);
        color: var(--sensemaking-fg, #93bbfc);
      }

      .accumulation-badge.controversy {
        background: var(--controversy-bg, #4a3520);
        color: var(--controversy-fg, #fbbf24);
      }

      .accumulation-badge.settled {
        background: var(--settled-bg, #14432a);
        color: var(--settled-fg, #6ee7b7);
      }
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

  private readonly router = inject(Router);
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

  /** Whether governance data has been loaded (distinguishes null-state from not-yet-loaded). */
  private readonly loaded = signal(false);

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

  /**
   * Handle "Flag" action from ContextMenuOnly.
   * Navigates to the community governance area (placeholder for future flag handling).
   */
  onFlagAction(_event: ContextMenuAction): void {
    // Flag handling will be wired in a future sprint
  }

  /** Close the inline challenge form. */
  closeChallengeForm(): void {
    this.showChallengeForm.set(false);
  }

  /** Navigate to the sensemaking page with entity context as query params. */
  navigateToSensemaking(): void {
    void this.router.navigate(['/community/governance/sensemaking'], {
      queryParams: {
        entityType: this.entityType(),
        entityId: this.entityId(),
      },
    });
  }

  /** Handle successful challenge filing — close form and reload governance state. */
  onChallengeFiled(_challenge: ChallengeView): void {
    this.showChallengeForm.set(false);
    void this.loadGovernanceData(this.entityType(), this.entityId());
  }

  /**
   * Handle ballot submission from PsephosBallotWrapper (Task 6).
   * Will be wired when PsephosBallotWrapper is created.
   */
  onBallotSubmitted(_event: unknown): void {
    // Reload governance data after a ballot is submitted
    void this.loadGovernanceData(this.entityType(), this.entityId());
  }

  private async loadGovernanceData(entityType: string, entityId: string): Promise<void> {
    this.loaded.set(false);

    // M-POLICY-2: getMechanismSelection() replaces the three-argument
    // selectMechanism(governanceState, contentType, activeProposal) call.
    // The substrate joins GovernanceState × Content.contentType × Proposal? ×
    // pillar-projection Manifest to produce the level + flags. We still fetch
    // the active proposals list so the psephos ballot wrapper has the full
    // ProposalView for its template binding (MechanismSelectionView carries
    // activeProposalId as a string only).
    const [mechanismView, proposals, accumulation] = await Promise.all([
      this.governanceApi.getMechanismSelection(entityType, entityId),
      this.governanceApi.queryProposals(entityId, 'active'),
      this.governanceApi.getAccumulationStatus(entityType, entityId),
    ]);

    this.selection.set(mechanismView);
    this.activeProposal.set(proposals.length > 0 ? proposals[0] : undefined);
    this.accumulationStatus.set(accumulation);
    this.loaded.set(true);
  }
}
