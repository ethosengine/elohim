import type { ReadOptions } from '../../../core/read/read';

/**
 * What the dashboard asks of a tab. The dashboard calls `refresh()` when the tab opens, on its
 * own timer (`{ timer: true }`) for the live tabs, and with `{ asked: true }` when a person
 * presses Refresh. A tab does not read by itself on init. `refresh()` ends true when the doorway
 * answered at least one of its reads.
 */
export interface DashboardTab {
  refresh(options?: ReadOptions): Promise<boolean>;
}
