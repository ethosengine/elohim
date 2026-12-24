// Throwaway repositories for the landing tests, each under a fresh temporary directory. Commits are
// made from an index alone, so a test can hold any path, mode or pin without a checkout.
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { git, gitEnv } from './suite-inventory.mjs';

const WHO = { GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@t', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@t' };

export function scratchDir(t) {
  const dir = mkdtempSync(join(tmpdir(), 'landing-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

/**
 * The orchestrator programs of this checkout, as `changes` for a commit: a predecessor holds them, or
 * the landing tools refuse to judge from here.
 */
export const ownPrograms = () => Object.fromEntries(['', 'scripts/'].flatMap(dir => readdirSync(join(import.meta.dirname, dir))
  .filter(name => name.endsWith('.mjs') && !name.endsWith('.test.mjs'))
  .map(name => [`genesis/orchestrator/${dir}${name}`, readFileSync(join(import.meta.dirname, dir, name), 'utf8')])));

/**
 * `commit(parent, changes, message)` returns the new commit id. In `changes`, a string is a file's
 * content, `null` removes the path, and `{ mode, content }` or `{ mode, oid }` sets the entry whole.
 */
export function scratchRepo(dir) {
  const env = { ...gitEnv(), ...WHO, GIT_INDEX_FILE: join(dir, 'test-index') };
  const run = (args, options = {}) => git(args, { cwd: dir, env, ...options }).trim();
  run(['init', '-q', '--template=', '-b', 'dev']);
  const commit = (parent, changes, message = 'change') => {
    run(parent ? ['read-tree', parent] : ['read-tree', '--empty']);
    const lines = Object.entries(changes).map(([path, value]) => {
      if (value === null) return `0 ${'0'.repeat(40)}\t${path}\0`;
      const { mode = '100644', content, oid } = typeof value === 'string' ? { content: value } : value;
      return `${mode} ${oid ?? run(['hash-object', '-w', '--stdin'], { input: content })}\t${path}\0`;
    });
    run(['update-index', '-z', '--index-info'], { input: lines.join('') });
    return run(['commit-tree', run(['write-tree']), ...(parent ? ['-p', parent] : []), '-m', message]);
  };
  return { dir, run, commit };
}
