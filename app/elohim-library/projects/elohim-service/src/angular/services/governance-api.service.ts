/**
 * GovernanceApiService — Thin HTTP client for governance endpoints.
 *
 * Calls doorway `/api/v1/governance/*` endpoints, implementing IGovernance.
 *
 * What a caller can rely on:
 * - A read that fails rejects with the HTTP error, so "could not load" is never
 *   mistaken for "there is none". Reading one record answers null only when the
 *   node says there is no such record (404).
 * - A call that names a person rejects with NotSignedInError, and sends nothing,
 *   when the id is a placeholder or a visitor's session id.
 */

import { HttpClient, HttpErrorResponse } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';
import { firstValueFrom, of, throwError, type Observable } from 'rxjs';
import { catchError } from 'rxjs/operators';

import { isPersonId, requirePersonId } from './person-id';

import type { IGovernance } from '../interfaces/governance.interface';
import type {
  GovernanceStateView,
  ChallengeView,
  ProposalView,
  PrecedentView,
  DiscussionView,
  VoteView,
  CreateProposalInputView,
  CastVoteInputView,
  CreateDiscussionInputView,
  PostMessageInputView,
  ProposalOptionView,
  CreateProposalOptionInputView,
  CastRankedVoteInputView,
  RankedVoteView,
  TallyResult,
  RecordSignalInputView,
  GovernanceSignalView,
  SignalAggregateView,
  FileChallengeInputView,
  RespondToChallengeInputView,
  FileAppealInputView,
  AppealView,
  StatementView,
  StatementVoteView,
  CreateStatementInputView,
  VoteOnStatementInputView,
  SensemakingResultView,
  GovernanceDispositionView,
  UpdateDispositionInputView,
  // M-POLICY-1: server-side AccumulationStatus projection
  AccumulationStatusView,
  // M-POLICY-2: server-side MechanismSelection projection
  MechanismSelectionView,
} from '@elohim/storage-client/generated';

/** "There is no such record" is an answer; every other failure is the caller's to handle. */
function noneWhenNotFound(error: HttpErrorResponse): Observable<null> {
  return error.status === 404 ? of(null) : throwError(() => error);
}

@Injectable({ providedIn: 'root' })
export class GovernanceApiService implements IGovernance {
  private readonly http = inject(HttpClient);

  async getGovernanceState(
    entityType: string,
    entityId: string
  ): Promise<GovernanceStateView | null> {
    return firstValueFrom(
      this.http
        .get<GovernanceStateView>('/api/v1/governance/state', {
          params: {
            entityType,
            entityId,
          },
        })
        .pipe(catchError(noneWhenNotFound))
    );
  }

  async queryGovernanceStates(entityType: string): Promise<GovernanceStateView[]> {
    return firstValueFrom(
      this.http.get<GovernanceStateView[]>('/api/v1/governance/states', {
        params: { entityType },
      })
    );
  }

  async getChallengeById(id: string): Promise<ChallengeView | null> {
    return firstValueFrom(
      this.http
        .get<ChallengeView>(`/api/v1/governance/challenges/${encodeURIComponent(id)}`)
        .pipe(catchError(noneWhenNotFound))
    );
  }

  async queryChallenges(contentId: string): Promise<ChallengeView[]> {
    // The list route takes `entityType` + `entityId` and refuses anything else, so
    // a content id is sent as the `content` entity. It has no form for "every
    // challenge": asking without an id would only be refused, so it is not sent.
    if (!contentId) throw new Error('Challenges can only be listed for one thing at a time.');
    return firstValueFrom(
      this.http.get<ChallengeView[]>('/api/v1/governance/challenges', {
        params: { entityType: 'content', entityId: contentId },
      })
    );
  }

  async getProposalById(id: string): Promise<ProposalView | null> {
    return firstValueFrom(
      this.http
        .get<ProposalView>(`/api/v1/governance/proposals/${encodeURIComponent(id)}`)
        .pipe(catchError(noneWhenNotFound))
    );
  }

  async queryProposals(contentId: string, status?: string): Promise<ProposalView[]> {
    const params: Record<string, string> = { contentId };
    if (status) {
      params['status'] = status;
    }
    return firstValueFrom(
      this.http.get<ProposalView[]>('/api/v1/governance/proposals', { params })
    );
  }

  async getPrecedentById(id: string): Promise<PrecedentView | null> {
    return firstValueFrom(
      this.http
        .get<PrecedentView>(`/api/v1/governance/precedents/${encodeURIComponent(id)}`)
        .pipe(catchError(noneWhenNotFound))
    );
  }

  async queryPrecedents(contentId: string): Promise<PrecedentView[]> {
    return firstValueFrom(
      this.http.get<PrecedentView[]>('/api/v1/governance/precedents', {
        params: { contentId },
      })
    );
  }

  async getDiscussionById(id: string): Promise<DiscussionView | null> {
    return firstValueFrom(
      this.http
        .get<DiscussionView>(`/api/v1/governance/discussions/${encodeURIComponent(id)}`)
        .pipe(catchError(noneWhenNotFound))
    );
  }

  async queryDiscussions(contentId: string): Promise<DiscussionView[]> {
    return firstValueFrom(
      this.http.get<DiscussionView[]>('/api/v1/governance/discussions', {
        params: { contentId },
      })
    );
  }

  async createProposal(input: CreateProposalInputView): Promise<ProposalView> {
    requirePersonId(input.proposerPresenceId);
    return firstValueFrom(this.http.post<ProposalView>('/api/v1/governance/proposals', input));
  }

  async castVote(proposalId: string, input: CastVoteInputView): Promise<VoteView> {
    requirePersonId(input.humanId);
    return firstValueFrom(
      this.http.post<VoteView>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/votes`,
        input
      )
    );
  }

  async getVotes(proposalId: string): Promise<VoteView[]> {
    return firstValueFrom(
      this.http.get<VoteView[]>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/votes`
      )
    );
  }

  async createDiscussion(input: CreateDiscussionInputView): Promise<DiscussionView> {
    requirePersonId(input.authorPresenceId);
    return firstValueFrom(this.http.post<DiscussionView>('/api/v1/governance/discussions', input));
  }

  async postMessage(discussionId: string, input: PostMessageInputView): Promise<DiscussionView> {
    requirePersonId(input.authorPresenceId);
    return firstValueFrom(
      this.http.post<DiscussionView>(
        `/api/v1/governance/discussions/${encodeURIComponent(discussionId)}/messages`,
        input
      )
    );
  }

  // --- Proposal Options ---

  async getProposalOptions(proposalId: string): Promise<ProposalOptionView[]> {
    return firstValueFrom(
      this.http.get<ProposalOptionView[]>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/options`
      )
    );
  }

  async createProposalOptions(
    proposalId: string,
    options: CreateProposalOptionInputView[]
  ): Promise<ProposalOptionView[]> {
    return firstValueFrom(
      this.http.post<ProposalOptionView[]>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/options`,
        options
      )
    );
  }

  // --- Ranked Votes (multi-mechanism) ---

  async castRankedVotes(
    proposalId: string,
    ballot: CastRankedVoteInputView
  ): Promise<RankedVoteView[]> {
    requirePersonId(ballot.humanId);
    return firstValueFrom(
      this.http.post<RankedVoteView[]>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/ranked-votes`,
        ballot
      )
    );
  }

  async getRankedVotes(proposalId: string): Promise<RankedVoteView[]> {
    return firstValueFrom(
      this.http.get<RankedVoteView[]>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/ranked-votes`
      )
    );
  }

  // --- Tally ---

  async getTally(proposalId: string): Promise<TallyResult> {
    return firstValueFrom(
      this.http.get<TallyResult>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/tally`
      )
    );
  }

  // --- Governance Signals ---

  async recordSignal(signal: RecordSignalInputView): Promise<GovernanceSignalView> {
    requirePersonId(signal.humanId);
    return firstValueFrom(
      this.http.post<GovernanceSignalView>('/api/v1/governance/signals', signal)
    );
  }

  async getSignalAggregate(entityType: string, entityId: string): Promise<SignalAggregateView> {
    return firstValueFrom(
      this.http.get<SignalAggregateView>('/api/v1/governance/signals/aggregate', {
        params: {
          entityType,
          entityId,
        },
      })
    );
  }

  // ---------------------------------------------------------------------------
  // M-POLICY-1: Server-side AccumulationStatus projection
  //
  // Replaces the client-side SignalAccumulationService.getAccumulationStatus().
  // The substrate computes status flags by joining FeedbackSignal aggregates
  // with the standing-policy Manifest thresholds. No client-side arithmetic.
  //
  // The node computes it, but no doorway serves the route (it is missing from the
  // node's route registry), so asking is a 404 on every page. It is not asked.
  // `policyManifestCid: null` says this is not a reading: nothing has been counted.
  // Route: GET /api/v1/governance/{entityType}/{entityId}/accumulation
  // ---------------------------------------------------------------------------

  async getAccumulationStatus(
    entityType: string,
    entityId: string
  ): Promise<AccumulationStatusView> {
    const emptyStatus: AccumulationStatusView = {
      entityType,
      entityId,
      totalSignals: 0n,
      uniqueParticipants: 0n,
      consensusStrength: 0,
      status: 'pending',
      readyForSensemaking: false,
      controversyDetected: false,
      settled: false,
      policyManifestCid: null,
      computedAt: new Date().toISOString(),
    };
    return emptyStatus;
  }

  // ---------------------------------------------------------------------------
  // M-POLICY-2: Server-side MechanismSelection projection
  //
  // Replaces the client-side MechanismSelectionService.selectMechanism().
  // The substrate computes the ladder level by joining GovernanceState ×
  // Content.contentType × active Proposal? with the mechanism_ladder declared
  // in the pillar-projection Manifest. No client-side switch statement.
  //
  // Not asked, for the same reason as the accumulation above. The answer is what
  // is open to everyone before any policy applies: reactions, and nothing more.
  // `policyManifestCid: null` says no policy was read.
  // Route: GET /api/v1/governance/{entityType}/{entityId}/mechanism
  // ---------------------------------------------------------------------------

  async getMechanismSelection(
    entityType: string,
    entityId: string
  ): Promise<MechanismSelectionView> {
    const defaultSelection: MechanismSelectionView = {
      entityType,
      entityId,
      level: 1,
      mechanism: 'reactions',
      renderTarget: 'angular',
      contextMenuOnly: false,
      allowReactions: true,
      allowGraduatedFeedback: false,
      activeProposalId: null,
      activeProposalMechanism: null,
      policyManifestCid: null,
      computedAt: new Date().toISOString(),
    };
    return defaultSelection;
  }

  async getSignals(entityType: string, entityId: string): Promise<GovernanceSignalView[]> {
    return firstValueFrom(
      this.http.get<GovernanceSignalView[]>('/api/v1/governance/signals', {
        params: {
          entityType,
          entityId,
        },
      })
    );
  }

  // --- Challenges & Appeals ---

  async fileChallenge(input: FileChallengeInputView): Promise<ChallengeView> {
    requirePersonId(input.challengerId);
    return firstValueFrom(this.http.post<ChallengeView>('/api/v1/governance/challenges', input));
  }

  async respondToChallenge(id: string, input: RespondToChallengeInputView): Promise<ChallengeView> {
    return firstValueFrom(
      this.http.post<ChallengeView>(
        `/api/v1/governance/challenges/${encodeURIComponent(id)}/respond`,
        input
      )
    );
  }

  async fileAppeal(challengeId: string, input: FileAppealInputView): Promise<AppealView> {
    return firstValueFrom(
      this.http.post<AppealView>(
        `/api/v1/governance/challenges/${encodeURIComponent(challengeId)}/appeal`,
        input
      )
    );
  }

  async getChallengesForEntity(entityType: string, entityId: string): Promise<ChallengeView[]> {
    return firstValueFrom(
      this.http.get<ChallengeView[]>('/api/v1/governance/challenges', {
        params: {
          entityType,
          entityId,
        },
      })
    );
  }

  async getChallenge(id: string): Promise<ChallengeView | null> {
    return firstValueFrom(
      this.http
        .get<ChallengeView>(`/api/v1/governance/challenges/${encodeURIComponent(id)}`)
        .pipe(catchError(noneWhenNotFound))
    );
  }

  async getAppeals(challengeId: string): Promise<AppealView[]> {
    return firstValueFrom(
      this.http.get<AppealView[]>(`/api/v1/governance/appeals/${encodeURIComponent(challengeId)}`)
    );
  }

  // --- Sensemaking ---

  async submitStatement(input: CreateStatementInputView): Promise<StatementView> {
    requirePersonId(input.humanId);
    return firstValueFrom(
      this.http.post<StatementView>('/api/v1/governance/sensemaking/statements', input)
    );
  }

  async voteOnStatement(
    statementId: string,
    input: VoteOnStatementInputView
  ): Promise<StatementVoteView> {
    requirePersonId(input.humanId);
    return firstValueFrom(
      this.http.post<StatementVoteView>(
        `/api/v1/governance/sensemaking/statements/${encodeURIComponent(statementId)}/vote`,
        input
      )
    );
  }

  async getStatements(entityType: string, entityId: string): Promise<StatementView[]> {
    return firstValueFrom(
      this.http.get<StatementView[]>('/api/v1/governance/sensemaking/statements', {
        params: {
          entityType,
          entityId,
        },
      })
    );
  }

  async getStatementVotes(entityType: string, entityId: string): Promise<StatementVoteView[]> {
    return firstValueFrom(
      this.http.get<StatementVoteView[]>('/api/v1/governance/sensemaking/votes', {
        params: {
          entityType,
          entityId,
        },
      })
    );
  }

  async getClusters(entityType: string, entityId: string): Promise<SensemakingResultView> {
    return firstValueFrom(
      this.http.get<SensemakingResultView>('/api/v1/governance/sensemaking/clusters', {
        params: {
          entityType,
          entityId,
        },
      })
    );
  }

  // --- Governance Dispositions ---

  async getDisposition(humanId: string): Promise<GovernanceDispositionView | null> {
    requirePersonId(humanId);
    return firstValueFrom(
      this.http
        .get<GovernanceDispositionView>(
          `/api/v1/governance/dispositions/${encodeURIComponent(humanId)}`
        )
        .pipe(catchError(noneWhenNotFound))
    );
  }

  async computeDisposition(humanId: string): Promise<GovernanceDispositionView> {
    requirePersonId(humanId);
    return firstValueFrom(
      this.http.post<GovernanceDispositionView>(
        `/api/v1/governance/dispositions/${encodeURIComponent(humanId)}/compute`,
        null
      )
    );
  }

  async updateDisposition(
    humanId: string,
    overrides: UpdateDispositionInputView
  ): Promise<GovernanceDispositionView> {
    requirePersonId(humanId);
    return firstValueFrom(
      this.http.put<GovernanceDispositionView>(
        `/api/v1/governance/dispositions/${encodeURIComponent(humanId)}`,
        overrides
      )
    );
  }

  // --- Proxy Voting ---

  async castProxyVotes(
    proposalId: string,
    ballot: CastRankedVoteInputView
  ): Promise<RankedVoteView[]> {
    requirePersonId(ballot.humanId);
    return firstValueFrom(
      this.http.post<RankedVoteView[]>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/proxy-votes`,
        ballot
      )
    );
  }

  // ---------------------------------------------------------------------------
  // M-REA-3: Substrate-side governance recognition participation
  //
  // Replaces client-side GovernanceRecognitionService.recordParticipation() +
  // the WEIGHT_BY_LEVEL constant (F-REA-3 + F-POLICY-3). The substrate reads
  // the recognition_weight_by_level from the standing-policy Manifest and
  // composes the EconomicEvent. No client-side weight arithmetic.
  // Route: POST /api/v1/mishpat/recognition/participation
  // ---------------------------------------------------------------------------

  async postParticipation(intent: {
    entityType: string;
    entityId: string;
    humanId: string;
    mechanismLevel: number;
    participationType: 'reaction' | 'graduated-feedback' | 'vote' | 'block';
  }): Promise<void> {
    requirePersonId(intent.humanId);
    await firstValueFrom(this.http.post('/api/v1/mishpat/recognition/participation', intent));
  }

  async getProxyVotes(proposalId: string): Promise<RankedVoteView[]> {
    if (!isPersonId(proposalId)) throw new Error('Votes cast for you are listed per proposal.');
    return firstValueFrom(
      this.http.get<RankedVoteView[]>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/proxy-votes`
      )
    );
  }

  async overrideProxyVote(
    proposalId: string,
    ballot: CastRankedVoteInputView
  ): Promise<RankedVoteView[]> {
    requirePersonId(ballot.humanId);
    return firstValueFrom(
      this.http.post<RankedVoteView[]>(
        `/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/override-proxy`,
        ballot
      )
    );
  }
}
