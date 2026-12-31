import { Injectable, inject } from '@angular/core';

import { GovernanceApiService } from '@elohim/service';

/** One person's response to one thing. */
export interface PersonResponse {
  entityType: string;
  entityId: string;
  humanId: string;
  signalType: 'reaction' | 'graduated';
  signalValue: string;
  mechanismLevel: number;
  participationType: 'reaction' | 'graduated-feedback' | 'block';
}

/** Hands a person's response to the node, and says so only once the node has kept it. */
@Injectable({ providedIn: 'root' })
export class ResponseRecorderService {
  private readonly governanceApi = inject(GovernanceApiService);

  /** Rejects when the response was not kept. */
  async record({ participationType, ...response }: PersonResponse): Promise<void> {
    await this.governanceApi.recordSignal({ ...response, proxyElohimId: null });
    const { entityType, entityId, humanId, mechanismLevel } = response;
    this.governanceApi
      .postParticipation({ entityType, entityId, humanId, mechanismLevel, participationType })
      .catch(() => {
        // The response is kept. Crediting the person for taking part is separate, and may fail.
      });
  }
}
