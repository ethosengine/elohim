/** How Shefa's pages put measured amounts and times into words. */

const UNITS = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'] as const;

/** A size a person can compare: "294 MB", "3.9 TB". A size nobody measured says so. */
export function formatBytes(value: number | string | null | undefined): string {
  const bytes = value === null || value === undefined || value === '' ? Number.NaN : Number(value);
  if (!Number.isFinite(bytes)) return 'not measured';

  let size = Math.abs(bytes);
  let unit = 0;
  while (size >= 1000 && unit < UNITS.length - 1) {
    size /= 1000;
    unit++;
  }
  const digits = size < 10 && !Number.isInteger(size) ? 1 : 0;
  return `${bytes < 0 ? '-' : ''}${size.toFixed(digits)} ${UNITS[unit]}`;
}

/** "1 device", "3 devices". */
export function count(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** How long ago something was, given its age in milliseconds: "just now", "2 hours ago". */
export function ago(ms: number): string {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return 'just now';
  if (minutes < 60) return `${count(minutes, 'minute')} ago`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${count(hours, 'hour')} ago`;
  return `${count(Math.floor(hours / 24), 'day')} ago`;
}
