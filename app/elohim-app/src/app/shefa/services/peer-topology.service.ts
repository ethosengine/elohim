import { HttpClient } from '@angular/common/http';
import { Injectable, inject, signal } from '@angular/core';

import { firstValueFrom } from 'rxjs';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { VIEWER_PEERS_QUERY } from '@elohim/storage-client/graphql';

import { environment } from '../../../environments/environment';

import { pollQuietly } from './poll-quietly';
import { adaptPeersResponse } from './topology-graphql.adapter';

import type { PeerTopologyView } from '@app/generated/peer-topology-view';
import type {
  GraphQLEnvelope,
  ViewerPeersResponse,
  ViewerQueryVariables,
} from '@elohim/storage-client/graphql';

@Injectable({ providedIn: 'root' })
export class PeerTopologyService {
  private readonly http = inject(HttpClient);
  private readonly signedIn = inject(SignedInPersonService);

  readonly topology = signal<PeerTopologyView | null>(null);
  readonly loading = signal(false);
  readonly error = signal<string | null>(null);
  /** The last failure itself. Pass it to `failureKind` to choose the words for the page. */
  readonly failure = signal<unknown>(null);

  async getMyPeerTopology(): Promise<PeerTopologyView> {
    this.loading.set(true);
    this.error.set(null);
    this.failure.set(null);
    try {
      const agentCid = this.signedIn.require().humanId;
      const view = environment.features?.useGraphqlTopology
        ? await this.fetchViaGraphql(agentCid)
        : await firstValueFrom(this.http.get<PeerTopologyView>('/api/v1/peer-topology'));
      this.topology.set(view);
      return view;
    } catch (e: unknown) {
      this.failure.set(e);
      this.error.set(e instanceof Error ? e.message : 'Could not load peer households.');
      throw e;
    } finally {
      this.loading.set(false);
    }
  }

  private async fetchViaGraphql(agentCid: string): Promise<PeerTopologyView> {
    const variables: ViewerQueryVariables = { agentCid };
    const envelope = await firstValueFrom(
      this.http.post<GraphQLEnvelope<ViewerPeersResponse>>('/api/v1/graphql', {
        query: VIEWER_PEERS_QUERY,
        variables,
      })
    );
    if (envelope.errors?.length) {
      throw new Error(`GraphQL error: ${envelope.errors.map(e => e.message).join('; ')}`);
    }
    if (!envelope.data) {
      throw new Error('GraphQL response contained no data');
    }
    return adaptPeersResponse(envelope.data);
  }

  /** Refresh every `intervalMs`, waiting longer after a failure. Returns the stop function. */
  startPolling(intervalMs = 5000): () => void {
    return pollQuietly(() => this.getMyPeerTopology(), intervalMs);
  }
}
