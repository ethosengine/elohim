import type { DoorwayHealth, DoorwayStatus } from '../../models/doorway.model';

export interface DoorwayCondition {
  tone: 'good' | 'notice' | 'problem' | 'unknown';
  words: string;
}

/**
 * How this doorway is doing, for someone about to use it.
 *
 * Its health answer alone is not enough: in dev mode, which alpha runs in, it says "online"
 * even when nothing behind the doorway answers. The status answer counts what does.
 */
export function doorwayCondition(
  health: DoorwayHealth | null,
  status: DoorwayStatus | null
): DoorwayCondition {
  switch (health?.status) {
    case 'maintenance':
      return { tone: 'notice', words: 'Closed for maintenance' };
    case 'offline':
      return { tone: 'problem', words: 'Offline' };
    case 'degraded':
      return PARTLY;
    case 'online':
      return status && missesAPart(status) ? PARTLY : { tone: 'good', words: 'Online' };
    default:
      return { tone: 'unknown', words: 'Not known whether everything is working' };
  }
}

const PARTLY: DoorwayCondition = {
  tone: 'notice',
  words: 'Online, but not everything is working',
};

function missesAPart({ conductor, storage }: DoorwayStatus): boolean {
  return (
    (conductor.totalWorkers > 0 && conductor.connectedWorkers === 0) ||
    (storage.configured && !storage.reachable)
  );
}
