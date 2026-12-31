/**
 * The approved look lives in the Designed stories, and they are only true while they wear the
 * same palette as the apps. A colour written into a story keeps its old value the day the
 * palette moves, and nothing on the screen says so.
 */
import { globSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const HERE = resolve(process.cwd(), 'projects/graphos/src/designed');
const WRITTEN_COLOUR = /#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})\b|\b(?:rgb|hsl)a?\(/gi;

describe('designed stories', () => {
  it('take every colour from the tokens', () => {
    const files = globSync('**/*.{ts,mdx}', { cwd: HERE }).filter(f => !f.endsWith('.spec.ts'));
    expect(files).toContain('core/__docs__/elohim-state-panel.designed.stories.ts');
    const written = files.flatMap(file =>
      readFileSync(resolve(HERE, file), 'utf8')
        .replace(/&#\w+;/g, '') // a character written as a number
        .split('\n')
        .flatMap((line, i) => (line.match(WRITTEN_COLOUR) ?? []).map(c => `${file}:${i + 1} ${c}`))
    );
    expect(written).toEqual([]);
  });
});
