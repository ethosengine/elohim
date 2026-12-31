// Re-export WorkStoryMeta from generated types (schema is source of truth)
export type { WorkStoryMeta } from '../generated/metadata-types';

import type { WorkStoryMeta } from '../generated/metadata-types';
import type { ContentMetadata } from '@app/lamad/models/content-node.model';

export type WorkStoryStatus = 'backlog' | 'todo' | 'in-progress' | 'review' | 'done';
export type WorkVisibility = 'private' | 'community' | 'exchange';
export type WorkPriority = 'low' | 'medium' | 'high' | 'urgent';
export type CadenceInterval = 'daily' | 'weekly' | 'monthly' | 'custom';

export interface WorkCadence {
  interval: CadenceInterval;
  customIntervalDays?: number;
  resetToStatus: 'backlog' | 'todo';
  nextOccurrence: string; // ISO date
}

const DEFAULTS: WorkStoryMeta = {
  projectId: '',
  status: 'backlog',
  visibility: 'private',
  priority: 'medium',
};

export function parseWorkStoryMeta(raw: ContentMetadata): WorkStoryMeta {
  return { ...DEFAULTS, ...raw } as WorkStoryMeta;
}

/** Whether a story was given to this person. A story may name them by id or by key. */
export function isAssignedTo(
  meta: WorkStoryMeta,
  person: { humanId: string; agentPubKey: string | null } | null
): boolean {
  if (!person || !meta.assigneeId) return false;
  return meta.assigneeId === person.humanId || meta.assigneeId === person.agentPubKey;
}

/** Who a story was given to, in words. A name is not known here, and an id is never shown as one. */
export function assigneeWords(
  meta: WorkStoryMeta,
  person: Parameters<typeof isAssignedTo>[1]
): string {
  if (!meta.assigneeId) return 'No one yet';
  return isAssignedTo(meta, person) ? 'You' : 'A member whose name has not arrived';
}
