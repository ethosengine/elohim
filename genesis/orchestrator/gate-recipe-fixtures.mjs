// The repositories the recipe-key tests read: a small root justfile with one gate, and the real gate
// bootstrap copied from this checkout. Shared by gate-recipe-key, gate-recipe-exec-root and
// gate-recipe-contracts, which are separate files so that the suite runs them side by side.
import assert from 'node:assert/strict';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { isSiblingGovernancePath } from './gate-governance-paths.mjs';
import { gitEnv, treeEntries } from './suite-inventory.mjs';
import { dirname, join } from 'node:path';

const which = spawnSync('bash', ['-c', 'command -v just'], { encoding: 'utf8' });
export const JUST = which.status === 0 ? which.stdout.trim() : null;
export const skip = JUST ? false : 'just is not installed';
export const GIT = spawnSync('bash', ['-c', 'command -v git'], { encoding: 'utf8' }).stdout.trim();
// PATH holding just and git; a test that wants just missing passes a PATH without it.
export const PATH = [...new Set([JUST && dirname(JUST), '/usr/local/bin', '/usr/bin', '/bin'].filter(Boolean))].join(':');
export const env = { PATH };

export const BASE = `# The root justfile of a fixture.
set dotenv-load := false

root := justfile_directory()

# Recipe A: depends on dep, runs helper.
_gate-a: dep
    echo a {{ root }}
    just _helper build

_gate-b:
    echo b

dep:
    echo dep

_helper mode:
    echo helper

_unrelated:
    echo unrelated
`;

export const DATE = { GIT_AUTHOR_DATE: '2026-11-21T00:00:00Z', GIT_COMMITTER_DATE: '2026-11-21T00:00:00Z' };
export function git(repo, args) {
  const r = spawnSync(GIT, ['-c', 'core.hooksPath=/dev/null', '-c', 'commit.gpgsign=false', ...args], {
    cwd: repo, encoding: 'utf8',
    env: { ...process.env, ...DATE, GIT_AUTHOR_NAME: 'f', GIT_AUTHOR_EMAIL: 'f@x', GIT_COMMITTER_NAME: 'f', GIT_COMMITTER_EMAIL: 'f@x' },
  });
  assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
  return r.stdout.trim();
}
// Generate fixture modules in the temporary repository. Their specifiers
// belong to that repository, not to this test module's own import graph.
export const fixtureImport = (file, clause = 'import') => `${clause} './${file}';\n`;

export function commitFiles(repo, files, message) {
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(repo, path)), { recursive: true });
    writeFileSync(join(repo, path), text);
  }
  git(repo, ['add', '-A']);
  git(repo, ['commit', '-q', '--no-verify', '-m', message]);
  return git(repo, ['rev-parse', 'HEAD']);
}

const fixtureManifest = JSON.stringify({
  pipeline: 'fixture',
  steps: { s: { inputs: { sources: ['p/**'], buildProcess: [] } } },
  gate: { projects: { 'fixture-gate': { dir: 'p', steps: ['s'], run: { kind: 'root-just', recipe: '_gate-a' } } } },
});

/** `branch` at a base commit; HEAD on a feature branch whose justfile is `next`. */
export function fixtureRepo(t, next, { extra = {}, branch = 'dev' } = {}) {
  const repo = mkdtempSync(join(tmpdir(), 'gate-recipe-key-'));
  t.after(() => rmSync(repo, { recursive: true, force: true }));
  git(repo, ['init', '-q', '-b', branch]);
  const files = {
    '.gitignore': '.claude/\n',
    justfile: BASE,
    'p/build-manifest.json': fixtureManifest,
    'p/x.txt': 'x\n',
    'genesis/orchestrator/run-local-gate.sh': '#!/bin/sh\n',
    ...extra,
  };
  const base = commitFiles(repo, files, 'base');
  git(repo, ['switch', '-q', '-c', 'feature']);
  const head = next === BASE ? base : commitFiles(repo, { justfile: next }, 'edit');
  return { repo, base, head };
}

// The committed repository the X2 checks read: the real bootstrap (as gate-bootstrap-inventory.test
// copies it) and the real schema-dna gate with its checker, declarations and lookup data.
export function execRootFixture(t) {
  const source = join(import.meta.dirname, '../..');
  const root = mkdtempSync(join(tmpdir(), 'gate-exec-root-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  git(root, ['init', '-q', '-b', 'dev']);
  const declared = JSON.parse(readFileSync(join(source, 'genesis/orchestrator/gate-bootstrap-inventory.json'), 'utf8'));
  const head = git(source, ['rev-parse', 'HEAD']);
  const files = new Map();
  for (const row of treeEntries(source, head, gitEnv())) {
    if (row.type !== 'blob') continue;
    const dna = row.path.startsWith('elohim/sdk/schemas/v1/enums/') ||
      /^elohim\/sdk\/domains\/(?:imagodei|lamad|infrastructure|mishpat)\/manifest(?:\.json|\/(?:attestations|governance-actions)\.json)$/.test(row.path) ||
      row.path.startsWith('elohim/holochain/dna/elohim/zomes/content_store_integrity/src/');
    if (dna || isSiblingGovernancePath(row.path) || row.path.split('/').at(-1) === 'build-manifest.json' ||
        row.path.startsWith('elohim/ark/')) files.set(row.path, row.mode);
  }
  for (const [path, { mode }] of Object.entries(declared.programs)) files.set(path, mode);
  for (const [path, { mode }] of Object.entries(declared.recipes)) files.set(path, mode);
  for (const path of [...Object.keys(declared.data), 'justfile', 'package.json', 'elohim/sdk/schemas/scripts/check-dna.mjs']) {
    if (!files.has(path)) files.set(path, '100644');
  }
  for (const [path, mode] of files) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), readFileSync(join(source, path)));
    chmodSync(join(root, path), mode === '100755' ? 0o755 : 0o644);
  }
  const module = join(root, 'elohim/brit');
  mkdirSync(module, { recursive: true });
  git(module, ['init', '-q']);
  commitFiles(module, { 'build-manifest.json': '{"pipeline":"fixture-brit"}\n' }, 'pinned module manifest');
  const base = commitFiles(root, {}, 'real bootstrap and schema-dna gate');
  return { root, base };
}
