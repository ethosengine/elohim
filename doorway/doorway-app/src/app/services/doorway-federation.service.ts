/**
 * Doorway Federation Service
 *
 * REST-based doorway discovery for the doorway-app.
 * Fetches federation doorway list from the current doorway's API
 * and builds the addresses that lead a person to another doorway.
 */

import { Injectable, inject } from '@angular/core';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';
import {
  DoorwayAddressResolver,
  DoorwayResolution,
  gatewayCandidates,
} from '@elohim/service/client/doorway-address-resolver';

// =============================================================================
// Types
// =============================================================================

/**
 * Doorway summary from the federation API: routes/federation.rs `DoorwaySummary`, which has no
 * rename_all and so arrives in snake_case. `status` is the literal "online" for every doorway;
 * it says a doorway is listed, not that it answered. DoorwayStatus.federation.peers has that.
 */
export interface FederationDoorway {
  id: string;
  url: string;
  identity_root?: string | null;
  signing_key?: string | null;
  endpoints?: FederationDoorwayEndpoint[];
  record_serial?: number | null;
  record_signature?: number[] | null;
  region?: string;
  tier: string;
  capabilities: string[];
  status: string;
}

export interface FederationDoorwayEndpoint {
  service: string;
  url: string;
  priority: number;
  ttl_secs: number;
}

/** Federation API response shape */
export interface FederationDoorwaysResponse {
  doorways: FederationDoorway[];
  self_id: string | null;
  total: number;
}

/** An app's request to have a person signed in and sent back to it. */
export interface OAuthParams {
  clientId: string;
  redirectUri: string;
  responseType: string;
  state: string;
  scope?: string;
}

// =============================================================================
// Service
// =============================================================================

@Injectable({ providedIn: 'root' })
export class DoorwayFederationService implements DoorwayAddressResolver {
  private readonly http = inject(HttpClient);
  private readonly resolutions = new Map<string, DoorwayResolution>();

  /** Fetch known doorways from this doorway's federation endpoint. Rejects when it cannot. */
  async loadDoorways(): Promise<FederationDoorwaysResponse> {
    const response = await firstValueFrom(
      this.http.get<FederationDoorwaysResponse>('/api/v1/federation/doorways')
    );
    const doorways = response.doorways.map(doorway => ({
      ...doorway,
      // The wire says null for a doorway with no region.
      region: doorway.region ?? undefined,
    }));
    for (const doorway of doorways) {
      const resolution = federationDoorwayResolution(doorway);
      this.resolutions.set(resolution.identity, resolution);
    }
    return { ...response, doorways };
  }

  resolve(identity: string): DoorwayResolution {
    const resolution = this.resolutions.get(identity);
    if (!resolution) {
      throw new Error(`No discovered addresses for doorway identity "${identity}"`);
    }
    return resolution;
  }
}

export function federationDoorwayResolution(doorway: FederationDoorway): DoorwayResolution {
  return {
    identity: doorway.identity_root ?? doorway.signing_key ?? doorway.id,
    source: doorway.record_signature?.length ? 'registration' : 'config',
    endpoints: doorway.endpoints?.map(endpoint => ({
      service: endpoint.service,
      url: endpoint.url,
      priority: endpoint.priority,
      ttlSecs: endpoint.ttl_secs,
    })) ?? [
      {
        service: 'gateway',
        url: doorway.url,
        priority: 0,
      },
    ],
  };
}

/** The address a person's browser goes to for this doorway, with no slash at the end. */
export function doorwayGateway(doorway: FederationDoorway): string {
  return (
    gatewayCandidates(federationDoorwayResolution(doorway))[0] ?? doorway.url.replace(/\/$/, '')
  );
}
