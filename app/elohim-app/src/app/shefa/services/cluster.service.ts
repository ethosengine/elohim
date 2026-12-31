import { HttpClient } from '@angular/common/http';
import { Injectable, inject, signal } from '@angular/core';

import { firstValueFrom } from 'rxjs';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { VIEWER_HUB_QUERY } from '@elohim/storage-client/graphql';

import { environment } from '../../../environments/environment';

import { pollQuietly } from './poll-quietly';
import { adaptHubResponse } from './topology-graphql.adapter';

import type { MyClusterView } from '@app/generated/my-cluster-view';
import type {
  GraphQLEnvelope,
  ViewerHubResponse,
  ViewerQueryVariables,
} from '@elohim/storage-client/graphql';

@Injectable({ providedIn: 'root' })
export class ClusterService {
  private readonly http = inject(HttpClient);
  private readonly signedIn = inject(SignedInPersonService);

  readonly cluster = signal<MyClusterView | null>(null);
  readonly loading = signal(false);
  readonly error = signal<string | null>(null);
  /** The last failure itself. Pass it to `failureKind` to choose the words for the page. */
  readonly failure = signal<unknown>(null);

  async getMyCluster(): Promise<MyClusterView> {
    this.loading.set(true);
    this.error.set(null);
    this.failure.set(null);
    try {
      const agentCid = this.signedIn.require().humanId;
      const view = environment.features?.useGraphqlTopology
        ? await this.fetchViaGraphql(agentCid)
        : await firstValueFrom(this.http.get<MyClusterView>('/api/v1/cluster'));
      this.cluster.set(view);
      return view;
    } catch (e: unknown) {
      this.failure.set(e);
      this.error.set(e instanceof Error ? e.message : 'Could not load your devices.');
      throw e;
    } finally {
      this.loading.set(false);
    }
  }

  private async fetchViaGraphql(agentCid: string): Promise<MyClusterView> {
    const variables: ViewerQueryVariables = { agentCid };
    const envelope = await firstValueFrom(
      this.http.post<GraphQLEnvelope<ViewerHubResponse>>('/api/v1/graphql', {
        query: VIEWER_HUB_QUERY,
        variables,
      })
    );
    if (envelope.errors?.length) {
      throw new Error(`GraphQL error: ${envelope.errors.map(e => e.message).join('; ')}`);
    }
    if (!envelope.data) {
      throw new Error('GraphQL response contained no data');
    }
    return adaptHubResponse(envelope.data);
  }

  /** Refresh every `intervalMs`, waiting longer after a failure. Returns the stop function. */
  startPolling(intervalMs = 5000): () => void {
    return pollQuietly(() => this.getMyCluster(), intervalMs);
  }
}
