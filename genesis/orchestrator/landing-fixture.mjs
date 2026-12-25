// Throwaway repositories for the landing tests, each under a fresh temporary directory. Commits are
// made without a checkout, so a test can hold any path, mode or pin.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after } from 'node:test';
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
  .filter(name => name.endsWith('.mjs') && !name.endsWith('.test.mjs')).map(name => dir + name)).concat('landing-push/pre-push')
  .map(name => [`genesis/orchestrator/${name}`, readFileSync(join(import.meta.dirname, name), 'utf8')]));

/**
 * The files of a small gate that has a method and an input, as `changes` for a commit that holds
 * `ownPrograms()` too. Only the gate named `orchestrator` has such a pair, so that is its name. The
 * document `selectedBy` selects it, and `testText` is the one test file that it runs.
 */
export const smallGate = ({ selectedBy, testText = "import { test } from 'node:test';\ntest('small', () => {});\n" }) => ({
  ...Object.fromEntries(['../../.ci-ignore', '../../.gitmodules', 'attested-submodules.txt', 'gate-bootstrap-inventory.json', 'run-local-gate.sh', 'scripts/build-note-epochs.json']
    .map(path => [join('genesis/orchestrator', path), readFileSync(join(import.meta.dirname, path), 'utf8')])),
  ...Object.fromEntries(['.npmrc', 'package.json', 'pnpm-lock.yaml', 'pnpm-workspace.yaml'].map(path => [path, path === 'package.json' ? '{}\n' : '\n'])),
  'genesis/agentic/pool-policy.json': '{}\n',
  'genesis/orchestrator/.epr-meta/manifest.md': '# small\n',
  'genesis/orchestrator/justfile': 'gate:\n    node suite-run.mjs named\n',
  'genesis/orchestrator/small.test.mjs': testText,
  'genesis/orchestrator/suite-reads.json': JSON.stringify({ tools: [['bash', '-c', ''], ['git', '--version'], ['python3', '-I', '-S', '-c', ''], ['sleep', '0'], ['curl', '--version']], allowedSkips: [], modules: {}, groups: [{ runner: 'node', files: [{ file: 'small.test.mjs', reads: [] }] }] }),
  'genesis/orchestrator/build-manifest.json': JSON.stringify({ manifestVersion: '1.0', pipeline: 'small', jenkinsPath: 'j', manualOnly: false, triggersGenesis: false, cascades: false, dependsOn: [], description: 'small',
    steps: { check: { description: 'small', inputs: { sources: ['genesis/orchestrator/**', selectedBy], buildProcess: [] }, outputs: { artifacts: [], verify: null }, depends: [], executor: { stage: 's', function: null } } },
    gate: { projects: { orchestrator: { dir: 'genesis/orchestrator', run: { kind: 'just', recipe: 'gate' } } } } }),
});

/** `run` and `commit` for a repository that is there. */
function openRepo(dir) {
  const env = { ...gitEnv(), ...WHO, GIT_INDEX_FILE: join(dir, 'test-index') };
  const run = (args, options = {}) => git(args, { cwd: dir, env, ...options }).trim();
  const data = text => `data ${Buffer.byteLength(text)}\n${text}\n`;
  // One Git process for the whole commit. The branch it needs is gone again at the end.
  const commit = (parent, changes, message = 'change') => run(['fast-import', '--quiet', '--force', '--date-format=now'], { input: [
    `commit refs/test/new\nmark :1\ncommitter t <t@t> now\n${data(message)}${parent ? `from ${parent}\n` : ''}`,
    ...Object.entries(changes).map(([path, value]) => {
      if (value === null) return `D ${path}\n`;
      const { mode = '100644', content, oid } = typeof value === 'string' ? { content: value } : value;
      return `M ${mode} ${oid ?? 'inline'} ${path}\n${oid ? '' : data(content)}`;
    }),
    `\nget-mark :1\nreset refs/test/new\nfrom ${'0'.repeat(40)}\n\n`,
  ].join('') });
  return { dir, run, commit };
}

/**
 * `commit(parent, changes, message)` returns the new commit id. In `changes`, a string is a file's
 * content, `null` removes the path, and `{ mode, content }` or `{ mode, oid }` sets the entry whole.
 */
export function scratchRepo(dir) {
  const repo = openRepo(dir);
  repo.run(['init', '-q', '--template=', '-b', 'dev']);
  return repo;
}

/**
 * Builds one repository for a whole test file. The answer gives each test its own copy of it:
 * `{ dir, repo, made }`, where `made` is what `build` returned and `repo` lies in `dir`.
 */
export function sharedRepo(build) {
  const first = mkdtempSync(join(tmpdir(), 'landing-test-'));
  after(() => rmSync(first, { recursive: true, force: true }));
  const made = build(scratchRepo(first));
  return t => {
    const dir = scratchDir(t);
    mkdirSync(join(dir, 'repo'));
    cpSync(first, join(dir, 'repo'), { recursive: true });
    return { dir, repo: openRepo(join(dir, 'repo')), made };
  };
}
