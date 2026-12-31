import { HttpClient } from '@angular/common/http';
import { Injectable, inject, signal } from '@angular/core';

import { firstValueFrom } from 'rxjs';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import {
  VIEWER_RECIPROCITY_QUERY,
  type GraphQLEnvelope,
  type ViewerQueryVariables,
  type ViewerReciprocityResponse,
} from '@elohim/storage-client/graphql';

import { environment } from '../../../environments/environment';

import { pollQuietly } from './poll-quietly';
import { adaptReciprocityResponse } from './topology-graphql.adapter';

import type { ReciprocityView } from '@app/generated/reciprocity-view';

@Injectable({ providedIn: 'root' })
export class ReciprocityService {
  private readonly http = inject(HttpClient);
  private readonly signedIn = inject(SignedInPersonService);

  readonly reciprocity = signal<ReciprocityView | null>(null);
  readonly loading = signal(false);
  readonly error = signal<string | null>(null);
  /** The last failure itself. Pass it to `failureKind` to choose the words for the page. */
  readonly failure = signal<unknown>(null);

  /**
   * Fetch the viewer's reciprocity ledger. Stewardship-aligned name (no
   * `my*` prefix) — see the L6 viewer.* symmetry pass in
   * `genesis/docs/plans/2026-05-19-viewer-symmetry-reciprocity-qahal-substrate.md`.
   *
   * Routes through `/api/v1/graphql` (Viewer.reciprocity resolver) when
   * `environment.features.useGraphqlTopology` is true; otherwise falls back
   * to the legacy REST handler at `/api/v1/reciprocity`.
   */
  async getReciprocity(): Promise<ReciprocityView> {
    this.loading.set(true);
    this.error.set(null);
    this.failure.set(null);
    try {
      const agentCid = this.signedIn.require().humanId;
      const view = environment.features?.useGraphqlTopology
        ? await this.fetchViaGraphql(agentCid)
        : await firstValueFrom(this.http.get<ReciprocityView>('/api/v1/reciprocity'));
      this.reciprocity.set(view);
      return view;
    } catch (e: unknown) {
      this.failure.set(e);
      this.error.set(
        e instanceof Error ? e.message : 'Could not load what you and others hold for each other.'
      );
      throw e;
    } finally {
      this.loading.set(false);
    }
  }

  private async fetchViaGraphql(agentCid: string): Promise<ReciprocityView> {
    const variables: ViewerQueryVariables = { agentCid };
    const envelope = await firstValueFrom(
      this.http.post<GraphQLEnvelope<ViewerReciprocityResponse>>('/api/v1/graphql', {
        query: VIEWER_RECIPROCITY_QUERY,
        variables,
      })
    );
    if (envelope.errors?.length) {
      throw new Error(`GraphQL error: ${envelope.errors.map(e => e.message).join('; ')}`);
    }
    if (!envelope.data) {
      throw new Error('GraphQL response contained no data');
    }
    return adaptReciprocityResponse(envelope.data);
  }

  /** Refresh every `intervalMs`, waiting longer after a failure. Returns the stop function. */
  startPolling(intervalMs = 30_000): () => void {
    return pollQuietly(() => this.getReciprocity(), intervalMs);
  }
}
