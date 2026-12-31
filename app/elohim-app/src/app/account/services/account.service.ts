/**
 * Account Service — wraps GET /api/v1/account.
 *
 * Fetches the aggregate AccountView for the signed-in human and exposes it
 * as reactive signals. Thin UI binding: it shapes what the account pillar
 * displays; domain truth lives in elohim-storage.
 */

import { HttpClient } from '@angular/common/http';
import { Injectable, inject, signal, computed } from '@angular/core';

import { firstValueFrom } from 'rxjs';

import { AuthService } from '@app/imagodei';

import { asSignedIn, failureOf, readFailureWords, type AccountFailure } from './account-request';

import type { AccountServiceState } from '../models/account.model';
import type { AccountView } from '@app/generated/account-view';

/** What there is to say about the account right now. */
export type AccountStatus = 'idle' | 'loading' | 'ready' | AccountFailure;

interface State extends AccountServiceState {
  status: AccountStatus;
}

const NOTHING_ASKED: State = { account: null, loading: false, error: null, status: 'idle' };

@Injectable({ providedIn: 'root' })
export class AccountService {
  private readonly http = inject(HttpClient);
  private readonly auth = inject(AuthService);

  private readonly state = signal<State>(NOTHING_ASKED);

  /** Whose account `state` holds, so one person never sees another's. */
  private owner: string | null = null;

  /** Numbers requests: only the newest may answer. */
  private request = 0;

  // ---------------------------------------------------------------------------
  // Public signals (read-only projections)
  // ---------------------------------------------------------------------------

  readonly account = computed(() => this.state().account);
  readonly loading = computed(() => this.state().loading);

  /** A sentence for the person when the last request failed, otherwise null. */
  readonly error = computed(() => this.state().error);

  /**
   * Which state to show. After a failed refresh `account` still holds what was
   * read before, if anything: null with a failure means unknown, never empty.
   */
  readonly status = computed(() => this.state().status);

  // ---------------------------------------------------------------------------
  // Actions
  // ---------------------------------------------------------------------------

  /**
   * Refresh the AccountView from the backend.
   * Started by the accountGuard on every route activation.
   *
   * @returns whether the account was read. Never rejects; `status` and `error`
   *   say what went wrong.
   */
  async refresh(): Promise<boolean> {
    const request = ++this.request;
    const owner = this.auth.humanId();
    const kept = owner === this.owner ? this.state().account : null;
    this.owner = owner;
    this.state.set({ account: kept, loading: true, error: null, status: 'loading' });

    try {
      const account = await firstValueFrom(
        this.http.get<AccountView>('/api/v1/account', asSignedIn(this.auth))
      );
      if (request !== this.request) return false;
      this.state.set({ account, loading: false, error: null, status: 'ready' });
      return true;
    } catch (e) {
      if (request !== this.request) return false;
      const status = failureOf(e, this.auth);
      this.state.set({
        account: status === 'could-not-load' ? kept : null,
        loading: false,
        error: readFailureWords(e, this.auth),
        status,
      });
      return false;
    }
  }

  /**
   * Clear cached account state (e.g., on logout).
   */
  clear(): void {
    this.request++;
    this.owner = null;
    this.state.set(NOTHING_ASKED);
  }
}
