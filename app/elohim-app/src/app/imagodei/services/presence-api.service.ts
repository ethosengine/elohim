/**
 * PresenceApiService — Thin HTTP client for contributor presence lifecycle.
 *
 * Calls doorway `/api/v1/presence/*` endpoints, implementing IPresenceLifecycle.
 * The addresses, body fields and query names are the node's own, declared in
 * `elohim/elohim-storage/src/api/presence.rs`. The node ignores a query name it
 * does not know and answers with every record, so a wrong name fails silently.
 */

import { HttpClient } from '@angular/common/http';
import { Injectable, inject } from '@angular/core';

import { catchError, map } from 'rxjs/operators';

import { firstValueFrom, of, throwError } from 'rxjs';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { readList } from '@app/elohim/utils/list-answer';
import { failureKind } from '@app/elohim/utils/request-failure';

import type { IPresenceLifecycle } from '../interfaces/presence.interface';
import type {
  ContributorPresenceView,
  CreatePresenceRequest,
  InitiateClaimRequest,
  PresenceState,
} from '../models/presence.model';

const PRESENCES = '/api/v1/presence';

const presenceUrl = (id: string): string => `${PRESENCES}/${encodeURIComponent(id)}`;

@Injectable({ providedIn: 'root' })
export class PresenceApiService implements IPresenceLifecycle {
  private readonly http = inject(HttpClient);
  private readonly me = inject(SignedInPersonService);

  async createPresence(request: CreatePresenceRequest): Promise<ContributorPresenceView> {
    return firstValueFrom(this.http.post<ContributorPresenceView>(PRESENCES, request));
  }

  async beginStewardship(presenceId: string): Promise<ContributorPresenceView> {
    const { humanId } = this.me.require();
    return firstValueFrom(
      this.http.post<ContributorPresenceView>(`${presenceUrl(presenceId)}/stewardship`, {
        stewardAgentId: humanId,
      })
    );
  }

  async getMyStewardedPresences(): Promise<ContributorPresenceView[]> {
    return this.list({ stewardId: this.me.require().humanId });
  }

  async initiateClaim(request: InitiateClaimRequest): Promise<ContributorPresenceView> {
    const { humanId } = this.me.require();
    const { presenceId, claimEvidence, verificationMethod } = request;
    return firstValueFrom(
      this.http.post<ContributorPresenceView>(`${presenceUrl(presenceId)}/claim`, {
        claimingAgentId: humanId,
        verificationMethod,
        claimEvidence,
      })
    );
  }

  async verifyClaim(presenceId: string): Promise<ContributorPresenceView> {
    return firstValueFrom(
      this.http.post<ContributorPresenceView>(`${presenceUrl(presenceId)}/verify-claim`, {})
    );
  }

  async getPresenceById(id: string): Promise<ContributorPresenceView | null> {
    return firstValueFrom(
      this.http
        .get<ContributorPresenceView>(presenceUrl(id))
        .pipe(
          catchError((error: unknown) =>
            failureKind(error) === 'not-found' ? of(null) : throwError(() => error)
          )
        )
    );
  }

  async getPresencesByState(state: PresenceState): Promise<ContributorPresenceView[]> {
    return this.list({ presenceState: state });
  }

  private async list(params: Record<string, string>): Promise<ContributorPresenceView[]> {
    return firstValueFrom(
      this.http
        .get<unknown>(PRESENCES, { params })
        .pipe(map(answer => readList<ContributorPresenceView>(answer)))
    );
  }
}
