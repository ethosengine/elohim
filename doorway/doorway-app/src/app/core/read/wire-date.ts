/**
 * Dates as the doorway sends them.
 *
 * Most answers carry RFC 3339. The account administration ones carry bson's own spelling,
 * "2026-10-15 3:04:05.123 +00:00:00", which `new Date()` cannot read and which makes Angular's
 * date pipe throw and stop the table being drawn.
 */

const WIRE_DATE =
  /^(\d{4})-(\d{1,2})-(\d{1,2})[T ](\d{1,2}):(\d{2}):(\d{2})(?:\.(\d+))? ?(?:Z|([+-]\d{2}):?(\d{2})(?::\d{2})?)?$/;

/** The instant, or null when there is none or it cannot be read. No zone means UTC. */
export function parseWireDate(value: unknown): Date | null {
  if (value instanceof Date) return Number.isNaN(value.getTime()) ? null : value;
  const parts = typeof value === 'string' ? WIRE_DATE.exec(value.trim()) : null;
  if (!parts) return null;
  const [, year, month, day, hour, minute, second, fraction, zoneHour, zoneMinute] = parts;
  const two = (part: string) => part.padStart(2, '0');
  const millis = (fraction ?? '').slice(0, 3).padEnd(3, '0');
  const zone = zoneHour ? `${zoneHour}:${zoneMinute}` : 'Z';
  const date = new Date(
    `${year}-${two(month)}-${two(day)}T${two(hour)}:${minute}:${second}.${millis}${zone}`
  );
  return Number.isNaN(date.getTime()) ? null : date;
}
