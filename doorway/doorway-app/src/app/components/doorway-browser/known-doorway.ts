import { gatewayDomain } from '../../core/gateway-domain';
import type { ReadState } from '../../core/read/read';
import type { DoorwayStatus, PeerAnswer } from '../../models/doorway.model';
import {
  doorwayGateway,
  type FederationDoorway,
  type FederationDoorwaysResponse,
} from '../../services/doorway-federation.service';

/** How a listed doorway stands, as the doorway serving this page sees it. */
export type DoorwayStanding = 'here' | 'checking' | PeerAnswer | 'unchecked';

export interface KnownDoorway {
  id: string;
  /** The address people know it by: the part after the @ in an account there. */
  name: string;
  /** Where its pages really are. Shown wherever that is not its name. */
  address: string;
  /** Another doorway in the list has the same name. */
  nameShared: boolean;
  region: string | null;
  standing: DoorwayStanding;
  listed: FederationDoorway;
}

/**
 * The listed doorways with what this doorway found when it last asked each one.
 *
 * The list itself says "online" for every doorway, so it is not read for that. A doorway this
 * one did not ask is "unchecked", never assumed to be well or unwell.
 */
export function knownDoorways(
  list: FederationDoorwaysResponse,
  status: ReadState<DoorwayStatus>
): KnownDoorway[] {
  const addresses = list.doorways.map(doorwayAddress);
  const names = addresses.map(gatewayDomain);
  return list.doorways.map((listed, i) => ({
    id: listed.id,
    name: names[i],
    address: addresses[i],
    nameShared: names.filter(name => name === names[i]).length > 1,
    region: listed.region ?? null,
    standing: listed.id === list.self_id ? 'here' : standingOf(listed.id, status),
    listed,
  }));
}

function standingOf(id: string, status: ReadState<DoorwayStatus>): DoorwayStanding {
  if (status.kind === 'loading') return 'checking';
  if (status.kind !== 'ok') return 'unchecked';
  return status.value.federation.peers.find(peer => peer.doorwayId === id)?.answer ?? 'unchecked';
}

function doorwayAddress(doorway: FederationDoorway): string {
  const address = doorwayGateway(doorway);
  return URL.canParse(address) ? new URL(address).host : address;
}
