import type {
  DoorwayStatus,
  P2PStatusView,
  StabilityStatusView,
} from '../../../models/doorway.model';

/** One connection the doorway keeps to a node, in words a person can read. */
export interface NodeConnection {
  /** The doorway's own name for it: Technical details only. */
  id: string;
  state: 'connected' | 'troubled' | 'offline';
  words: string;
}

/**
 * elohim-compute's `ServiceHealth`, as `SelfHealingView.peers[].status` spells it. The doorway
 * uses Degraded both for a node it lost and is trying again, and for a connected one whose news
 * it once fell behind on. The answer does not say which, so the words name both.
 */
const CONNECTION_WORDS: Record<string, Pick<NodeConnection, 'state' | 'words'>> = {
  Healthy: { state: 'connected', words: 'Connected' },
  Degraded: { state: 'troubled', words: 'Reconnecting or behind' },
  Offline: { state: 'offline', words: 'Not connected' },
};

/** The doorway's node connections, in the order they are set up. They arrive in no order. */
export function nodeConnections(health: StabilityStatusView): NodeConnection[] {
  return health.peers
    .map(({ peer, status }) => ({
      id: peer,
      ...(CONNECTION_WORDS[status] ?? { state: 'troubled' as const, words: 'Not known' }),
    }))
    .sort((a, b) => a.id.localeCompare(b.id, undefined, { numeric: true }));
}

/** "7 of 7" without trouble, or null when the doorway listens to no node and has none to count. */
export function connectedText(connections: readonly NodeConnection[]): string | null {
  if (connections.length === 0) return null;
  const connected = connections.filter(connection => connection.state === 'connected').length;
  return `${connected} of ${connections.length}`;
}

/** Whether the doorway can reach its storage, asked afresh for every answer. */
export function storageReading(storage: DoorwayStatus['storage']): { value: string; note: string } {
  if (!storage.configured) return { value: 'Not set up', note: 'content cannot load from here' };
  if (!storage.reachable) {
    return { value: 'Not reachable', note: 'content may not load until it is back' };
  }
  return storage.healthy === false
    ? { value: 'Reachable', note: 'but it reports a problem' }
    : { value: 'Reachable', note: 'where the content is kept' };
}

/**
 * How many records differ from other nodes' copies. Storage's sweep sends 0 before it has
 * compared anything, and all zeros without `converged` when it could not. The count is a total:
 * it holds the differences that are already ruled on, which `converged` tells apart.
 */
export function differingRecords(reconcile: P2PStatusView['projectionReconcile']): {
  value: number | null;
  missing: string;
  note: string;
} {
  if (!reconcile) return { value: null, missing: 'Not measured', note: '' };
  const { sweeps, peersAsked, converged, divergentAnchor, pending, failed, exhausted } = reconcile;
  const sawNothing = !converged && divergentAnchor + pending + failed + exhausted === 0;
  if (sweeps === 0 || peersAsked === 0 || sawNothing) {
    return { value: null, missing: 'Not compared yet', note: '' };
  }
  return {
    value: divergentAnchor,
    missing: '',
    note:
      converged && divergentAnchor > 0
        ? 'when they were last compared; none of them still needs settling'
        : 'when they were last compared',
  };
}
