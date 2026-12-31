// Re-export WorkProjectMeta from generated types (schema is source of truth)
export type { WorkProjectMeta } from '../generated/metadata-types';

import type { WorkProjectMeta } from '../generated/metadata-types';
import type { ContentMetadata } from '@app/lamad/models/content-node.model';

export interface BoardColumn {
  id: string;
  name: string;
  /** Work that arrives here is finished: moving a story in records the work. */
  isTerminal?: boolean;
}

export const DEFAULT_BOARD_COLUMNS: BoardColumn[] = [
  { id: 'backlog', name: 'Backlog' },
  { id: 'todo', name: 'To do' },
  { id: 'in-progress', name: 'In progress' },
  { id: 'review', name: 'In review' },
  { id: 'done', name: 'Done', isTerminal: true },
];

export function parseWorkProjectMeta(raw: ContentMetadata): WorkProjectMeta {
  return {
    columns: DEFAULT_BOARD_COLUMNS,
    visibility: 'private',
    ...raw,
  } as WorkProjectMeta;
}
