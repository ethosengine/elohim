import type { BoardColumn } from './work-project.model';
import type { CadenceInterval, WorkPriority, WorkVisibility } from './work-story.model';

/**
 * The words a person reads for each stored value. Every filter, card, list and
 * story page takes them from here, so one thing has one name.
 */
export const PRIORITY_WORDS: Record<WorkPriority, string> = {
  urgent: 'Urgent',
  high: 'High',
  medium: 'Medium',
  low: 'Low',
};

/** Who a story is meant for. A note on the story: it does not decide who can open it. */
export const VISIBILITY_WORDS: Record<WorkVisibility, string> = {
  private: 'Just this project',
  community: 'The community',
  exchange: 'Anyone who can help',
};

export const CADENCE_WORDS: Record<CadenceInterval, string> = {
  daily: 'Every day',
  weekly: 'Every week',
  monthly: 'Every month',
  custom: 'On its own schedule',
};

/** The name of the column a story stands in, or plain words when the board has no such column. */
export function statusWords(columns: readonly BoardColumn[], status: string | undefined): string {
  return columns.find(c => c.id === status)?.name ?? 'Not on this board';
}

export function pointsWords(points: number): string {
  return points === 1 ? '1 point' : `${points} points`;
}

/**
 * A stored date in short words, or null when there is none to read. A date with
 * no time is that day everywhere, so it is not moved into the reader's time zone.
 */
export function dayWords(iso: string | undefined): string | null {
  const date = new Date(iso ?? '');
  if (Number.isNaN(date.getTime())) return null;
  return date.toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    timeZone: iso?.includes('T') ? undefined : 'UTC',
  });
}
