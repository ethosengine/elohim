// Independent cases of one test file, run a bounded number at a time.

/** `run(item, lane)` over `items` in `width` lanes; the results in item order. A lane runs one item at
 * a time, so a lane may own a fixture. Every started item settles before the first failure is thrown. */
export async function inLanes(items, width, run) {
  const results = new Array(items.length);
  const failures = [];
  let next = 0;
  await Promise.all(Array.from({ length: Math.min(width, items.length) }, async (_, lane) => {
    while (next < items.length && !failures.length) {
      const index = next++;
      try { results[index] = await run(items[index], lane); } catch (error) { failures.push({ index, error }); }
    }
  }));
  if (failures.length) throw failures.sort((a, b) => a.index - b.index)[0].error;
  return results;
}
