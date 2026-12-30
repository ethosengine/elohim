// CD-no-fingerprint (shadow): the fingerprint over a gate-only project's declared inputs.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { classifyGate, inputFingerprint, report } from './gate-input-fingerprint.mjs';
import { resolveBin } from './gate-evidence.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';

const REPO = realpathSync(resolve(import.meta.dirname, '../..'));
const britBin = resolveBin('brit', ['BRIT_BIN']);
const dirs = [];
process.on('exit', () => { for (const d of dirs) rmSync(d, { recursive: true, force: true }); });

// Fixture repository plumbing: a throwaway repo in the OS temp dir, as the house tests build.
function vcs(cwd, ...args) {
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_')));
  return execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args], {
    cwd, env: { ...env, HOME: cwd, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' },
  }).toString().trim();
}
function put(root, rel, text) {
  mkdirSync(dirname(join(root, rel)), { recursive: true });
  writeFileSync(join(root, rel), text);
}
function commit(root, msg) { vcs(root, 'add', '-A'); vcs(root, 'commit', '-q', '-m', msg); return vcs(root, 'rev-parse', 'HEAD'); }

function fixture() {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'gate-input-fp-')));
  dirs.push(root);
  vcs(root, 'init', '-q', '.');
  put(root, '.gitignore', '**/local-dev/\n');
  put(root, 'lib/a.txt', 'a\n');
  put(root, 'lib/b.txt', 'b\n');
  put(root, 'other/x.txt', 'x\n');
  put(root, 'build-manifest.json', JSON.stringify({
    manifestVersion: '1.0', pipeline: 'fx', description: 'fixture',
    steps: { build: { description: 'b', depends: [], executor: { stage: 's', function: null },
      outputs: { artifacts: [], verify: 'true' }, inputs: { sources: ['other/**'], buildProcess: [] } } },
    gate: { projects: {
      'other-inputs': { dir: 'other', inputs: { sources: ['other/**'] }, run: { kind: 'root-just', recipe: 'r' } },
      'only-inputs': { dir: 'lib', inputs: { sources: ['lib/**'], buildProcess: ['tool.sh'] }, run: { kind: 'root-just', recipe: 'r' } },
      'with-steps': { dir: 'other', steps: ['build'], run: { kind: 'root-just', recipe: 'r' } },
      'neither': { dir: 'other', inputs: { sources: [], buildProcess: [] }, run: { kind: 'root-just', recipe: 'r' } },
    } },
  }));
  put(root, 'tool.sh', '#!/bin/sh\n');
  const c0 = commit(root, 'base');
  return { root, c0 };
}

const registryOf = root => loadGateRegistry(root);
const fp = (root, name, c) => inputFingerprint(registryOf(root).get(name), c, { britBin, root });

test('brit is available', () => { assert.ok(britBin, 'brit not found (set BRIT_BIN or PATH)'); });

test('fingerprint holds on same commit, moves on declared change, holds on undeclared change', () => {
  const { root, c0 } = fixture();
  const a = fp(root, 'only-inputs', c0);
  assert.ok(a.fingerprint, JSON.stringify(a));
  assert.equal(a.inputCount, 3); // lib/a.txt lib/b.txt tool.sh
  assert.deepEqual(fp(root, 'only-inputs', c0), a);

  put(root, 'other/x.txt', 'x2\n');
  const c1 = commit(root, 'undeclared');
  assert.equal(fp(root, 'only-inputs', c1).fingerprint, a.fingerprint);

  put(root, 'lib/a.txt', 'a2\n');
  const c2 = commit(root, 'declared edit');
  const b = fp(root, 'only-inputs', c2);
  assert.notEqual(b.fingerprint, a.fingerprint);

  put(root, 'lib/new.txt', 'n\n');
  const c3 = commit(root, 'declared new file');
  const c = fp(root, 'only-inputs', c3);
  assert.notEqual(c.fingerprint, b.fingerprint);
  assert.equal(c.inputCount, 4);

  put(root, 'tool.sh', '#!/bin/sh\necho\n');
  const c4 = commit(root, 'buildProcess edit');
  assert.notEqual(fp(root, 'only-inputs', c4).fingerprint, c.fingerprint);
});

test('one Brit process matches individual results even when reversed, dirty or missing', () => {
  const { root, c0 } = fixture();
  const names = ['only-inputs', 'other-inputs'];
  const expected = names.map(name => fp(root, name, c0));
  put(root, 'lib/a.txt', 'uncommitted change');
  for (const mode of ['reverse', 'missing', 'duplicate', 'failure']) {
    let calls = 0;
    const spawn = (...args) => {
      const result = spawnSync(...args);
      if (++calls !== 1) return result;
      if (mode === 'failure') return { status: 1 };
      const parsed = JSON.parse(result.stdout);
      const parts = parsed.fingerprints;
      if (mode === 'reverse') parts.reverse();
      if (mode === 'missing') parts.pop();
      if (mode === 'duplicate') parts.push(parts[0]);
      return { status: 0, stdout: JSON.stringify(parsed) };
    };
    const rows = report({ root, commit: c0, spawn });
    assert.equal(calls, mode === 'reverse' ? 1 : 3);
    assert.deepEqual(rows.filter(r => names.includes(r.name))
      .map(({ fingerprint, inputCount }) => ({ fingerprint, inputCount })), expected);
    assert.equal(existsSync(join(root, 'genesis', 'local-dev')), false);
  }
});

test('classifyGate names the causes and the policy standing', () => {
  const { root } = fixture();
  const reg = registryOf(root);
  const policy = { gate_reuse: { projects: ['with-steps'], withheld: { 'only-inputs': 'no step fingerprint: gate-only inputs' } } };
  const o = classifyGate(reg.get('only-inputs'), policy);
  assert.equal(o.cause, 'inputs-no-steps');
  assert.equal(o.reuse, 'withheld');
  assert.equal(o.reason, 'no step fingerprint: gate-only inputs');
  assert.equal(o.sources, 1);
  assert.equal(o.buildProcess, 1);
  const s = classifyGate(reg.get('with-steps'), policy);
  assert.equal(s.cause, 'steps');
  assert.equal(s.reuse, 'enrolled');
  assert.equal(s.steps, 1);
  const n = classifyGate({ name: 'n', steps: [], inputs: { sources: [], buildProcess: [] }, run: {} }, policy);
  assert.equal(n.cause, 'no-inputs-no-steps');
  assert.equal(n.reuse, 'neither');
  assert.equal(classifyGate({ name: 'a', steps: [], inputs: null, run: { kind: 'attested' } }, {}).cause, 'attested');
});

test('scratch manifest is gone after success and after a forced brit failure; status stays clean', () => {
  const { root, c0 } = fixture();
  const project = registryOf(root).get('only-inputs');
  const scratch = join(root, 'genesis', 'local-dev');
  assert.ok(inputFingerprint(project, c0, { britBin, root }).fingerprint);
  assert.equal(existsSync(scratch), false);
  assert.equal(vcs(root, 'status', '--porcelain'), '');

  let seen = null;
  const failing = (_bin, args) => {
    seen = args[2];
    assert.ok(existsSync(seen), 'manifest exists while brit runs');
    return { status: 3, stdout: '', stderr: 'boom\n' };
  };
  const r = inputFingerprint(project, c0, { britBin, root, spawn: failing });
  assert.match(r.error, /boom/);
  assert.equal(existsSync(seen), false);
  assert.equal(existsSync(scratch), false);
  const thrower = () => { throw new Error('spawn blew up'); };
  assert.match(inputFingerprint(project, c0, { britBin, root, spawn: thrower }).error, /spawn blew up/);
  assert.equal(existsSync(scratch), false);
  assert.equal(vcs(root, 'status', '--porcelain'), '');
});

test('a file a killed run left is removed after an hour; a fresh one and any other file stay', () => {
  const { root, c0 } = fixture();
  const scratch = join(root, 'genesis', 'local-dev', 'gate-input-fingerprint');
  const [old, fresh, other] = ['.fp-7-0123456789ab.json', '.fp-8-0123456789ab.json', 'notes.json'];
  mkdirSync(scratch, { recursive: true });
  for (const name of [old, fresh, other]) writeFileSync(join(scratch, name), '{}');
  const twoHoursAgo = new Date(Date.now() - 2 * 60 * 60 * 1000);
  for (const name of [old, other]) utimesSync(join(scratch, name), twoHoursAgo, twoHoursAgo);
  const project = { name: 'gate-x', inputs: { sources: ['lib/**'], buildProcess: [] } };
  assert.ok(inputFingerprint(project, c0, { britBin, root }).fingerprint);
  assert.deepEqual(readdirSync(scratch).sort(), [fresh, other].sort());
});

test('real registry: every inputs-no-steps gate gets a fingerprint; nothing is left behind', () => {
  // What is asked here is the answer, not its speed: brit reads the whole tree, and needs more than the
  // program's own 60 s on a machine that builds at the same time.
  const patient = (bin, args, options) => spawnSync(bin, args, { ...options, timeout: 300_000 });
  const rows = report({ root: REPO, commit: 'HEAD', spawn: patient });
  const gated = rows.filter(r => r.cause === 'inputs-no-steps');
  assert.ok(gated.length > 0, 'registry has no inputs-no-steps gate to measure');
  for (const r of gated) {
    assert.ok(r.fingerprint && !r.error, `${r.name}: ${r.error}`);
  }
  assert.deepEqual(rows.map(r => r.name), rows.map(r => r.name).sort());
  const scratch = join(REPO, 'genesis', 'local-dev', 'gate-input-fingerprint');
  // Only this process's own files: another gate may be at work, or have been killed (backlog row 329).
  const own = name => name.startsWith(`.fp-${process.pid}-`);
  assert.deepEqual(existsSync(scratch) ? readdirSync(scratch).filter(own) : [], []);
});
