/**
 * Revocation Service — wraps M4 revocation primitives.
 *
 * POST /api/v1/account/self-revocation          → selfRevoke()
 * POST /api/v1/account/recovery/:id/vote        → voteOnRecovery()
 *
 * The server does not carry out either change yet and answers 503. The service
 * says so in `error` rather than throwing, so the UI can still render the
 * revocation history (read side).
 *
 * GET /api/v1/account/revocations               → listRevocations()
 * GET /api/v1/account/pending-recovery          → listPendingRecovery()
 */

import { HttpClient } from '@angular/common/http';
import { Injectable, computed, inject, signal } from '@angular/core';

import { firstValueFrom } from 'rxjs';

import { AuthService } from '@app/imagodei';

import { asSignedIn, changeFailureWords, readFailureWords } from './account-request';

import type { KeyRevocationView, RecoveryRequestView } from '../models/account.model';

@Injectable({ providedIn: 'root' })
export class RevocationService {
  private readonly http = inject(HttpClient);
  private readonly auth = inject(AuthService);

  private readonly revocationsSignal = signal<KeyRevocationView[]>([]);
  private readonly pendingRecoverySignal = signal<RecoveryRequestView[]>([]);
  private readonly revocationsErrorSignal = signal<string | null>(null);
  private readonly pendingRecoveryErrorSignal = signal<string | null>(null);
  private readonly changeErrorSignal = signal<string | null>(null);

  // ---------------------------------------------------------------------------
  // Public signals
  // ---------------------------------------------------------------------------

  readonly revocations = this.revocationsSignal.asReadonly();
  readonly pendingRecovery = this.pendingRecoverySignal.asReadonly();

  /** Why a list is not there, in words for the person. Null with an empty list means empty. */
  readonly revocationsError = this.revocationsErrorSignal.asReadonly();
  readonly pendingRecoveryError = this.pendingRecoveryErrorSignal.asReadonly();

  /** The last failure of any kind, a refused change first. */
  readonly error = computed(
    () =>
      this.changeErrorSignal() ?? this.revocationsErrorSignal() ?? this.pendingRecoveryErrorSignal()
  );

  // ---------------------------------------------------------------------------
  // Read
  // ---------------------------------------------------------------------------

  async listRevocations(): Promise<void> {
    this.revocationsErrorSignal.set(null);
    try {
      const data = await firstValueFrom(
        this.http.get<KeyRevocationView[]>('/api/v1/account/revocations', asSignedIn(this.auth))
      );
      this.revocationsSignal.set(data);
    } catch (e) {
      this.revocationsErrorSignal.set(readFailureWords(e, this.auth));
    }
  }

  async listPendingRecovery(): Promise<void> {
    this.pendingRecoveryErrorSignal.set(null);
    try {
      const data = await firstValueFrom(
        this.http.get<RecoveryRequestView[]>(
          '/api/v1/account/pending-recovery',
          asSignedIn(this.auth)
        )
      );
      this.pendingRecoverySignal.set(data);
    } catch (e) {
      this.pendingRecoveryErrorSignal.set(readFailureWords(e, this.auth));
    }
  }

  // ---------------------------------------------------------------------------
  // Write
  // ---------------------------------------------------------------------------

  /**
   * Initiate self-revocation of the given agent public key.
   * Returns true on success, false when nothing was changed (see `error`).
   */
  async selfRevoke(revokedPubKey: string): Promise<boolean> {
    this.changeErrorSignal.set(null);
    try {
      await firstValueFrom(
        this.http.post('/api/v1/account/self-revocation', { revokedPubKey }, asSignedIn(this.auth))
      );
      return true;
    } catch (e) {
      this.changeErrorSignal.set(changeFailureWords(e, this.auth));
      return false;
    }
  }

  /**
   * Cast a vote on a pending recovery request.
   * Returns true on success, false when nothing was changed (see `error`).
   */
  async voteOnRecovery(
    recoveryRequestId: string,
    decision: 'approve' | 'reject'
  ): Promise<boolean> {
    this.changeErrorSignal.set(null);
    try {
      await firstValueFrom(
        this.http.post(
          `/api/v1/account/recovery/${recoveryRequestId}/vote`,
          { decision },
          asSignedIn(this.auth)
        )
      );
      return true;
    } catch (e) {
      this.changeErrorSignal.set(changeFailureWords(e, this.auth));
      return false;
    }
  }
}
