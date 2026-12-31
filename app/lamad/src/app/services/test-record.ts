/**
 * Whether a record was left by an automated test. The rule reads only the mark
 * the tests put on their own records, an `e2e` tag or an id that starts with
 * `e2e-`, so a person's record is never caught by how it reads.
 */
export function isTestRecord(record: { id: string; tags?: readonly string[] | null }): boolean {
  return record.id.startsWith('e2e-') || (record.tags ?? []).includes('e2e');
}
