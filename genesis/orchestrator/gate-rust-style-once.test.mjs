// CD-rust-style-once: the scoped Rust style comparison is computed once per baseline, tree, scope
// and checker within one run, and read by every cargo gate of that run. These tests hold the key and
// the result file; gate-runner.test.mjs holds the runner's use of them (two gates scan once).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import {
  STYLE_ONCE_ENV, readStyleResult, styleComparisonKey, writeStyleResult,
} from './gate-rust-style-once.mjs';

const COMMIT = 'c'.repeat(40);

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'style-once-root-'));
  const dir = mkdtempSync(join(tmpdir(), 'style-once-dir-'));
  t.after(() => { rmSync(root, { recursive: true, force: true }); rmSync(dir, { recursive: true, force: true }); });
  mkdirSync(join(root, 'genesis/orchestrator/rust-style/src'), { recursive: true });
  writeFileSync(join(root, 'genesis/orchestrator/rust-style/src/main.rs'), 'fn main() {}\n');
  writeFileSync(join(root, 'genesis/orchestrator/rust-style.sh'), '#!/usr/bin/env bash\n');
  return { root, dir };
}

// A Git that answers the four reads the key makes, from mutable state.
function fakeGit(state) {
  const calls = [];
  const spawn = (command, args) => {
    calls.push([command, ...args]);
    assert.equal(command, 'git');
    const ok = stdout => ({ status: 0, stdout: `${stdout}\n`, stderr: '' });
    if (args[0] === 'status') return { status: 0, stdout: state.dirty || '', stderr: '' };
    if (args[0] === 'merge-base') return ok(state.base);
    if (args[0] === 'rev-parse') {
      const ref = args.at(-1);
      if (ref === 'origin/dev^{commit}') return ok(state.dev);
      if (ref.endsWith('^{tree}')) return ok(state.tree);
      if (ref.endsWith('^{commit}')) return ok(state.head);
    }
    return { status: 128, stdout: '', stderr: 'unexpected' };
  };
  return { spawn, calls };
}

function state(overrides = {}) {
  return { dev: 'd'.repeat(40), base: 'b'.repeat(40), head: COMMIT, tree: '7'.repeat(40), ...overrides };
}

function key(root, git, { scope = '.', env = { GATE_COMMIT: COMMIT }, childEnv = { PATH: '/bin' } } = {}) {
  return styleComparisonKey({ root, env, childEnv, scope, args: ['--scope', scope, '--head', COMMIT], spawn: git.spawn });
}

test('the result directory is named by one environment variable', () => {
  assert.equal(STYLE_ONCE_ENV, 'GATE_RUST_STYLE_ONCE_DIR');
});

test('one baseline, tree, scope and checker give one comparison id; each of them moves it', t => {
  const { root } = fixture(t);
  const s = state();
  const git = fakeGit(s);
  const first = key(root, git);
  assert.match(first.id, /^[0-9a-f]{64}$/);
  assert.equal(first.key.base, s.base);
  assert.equal(first.key.tree, s.tree);
  assert.equal(first.key.mode, 'commit');
  assert.equal(key(root, git).id, first.id, 'stable for the same inputs');

  s.base = 'e'.repeat(40);
  const moved = key(root, git);
  assert.notEqual(moved.id, first.id, 'a different baseline is a different comparison');
  s.base = 'b'.repeat(40);

  s.tree = 'f'.repeat(40);
  assert.notEqual(key(root, git).id, first.id, 'a different tree is a different comparison');
  s.tree = '7'.repeat(40);

  assert.notEqual(key(root, git, { scope: 'elohim/eprfs' }).id, first.id, 'a different scope is a different comparison');
  assert.notEqual(key(root, git, { childEnv: { PATH: '/bin', RUST_STYLE_SHADOW_V2: '1' } }).id, first.id,
    'a checker knob in the environment is part of the comparison');

  writeFileSync(join(root, 'genesis/orchestrator/rust-style/src/main.rs'), 'fn main() { /* changed */ }\n');
  assert.notEqual(key(root, git).id, first.id, 'a changed checker source is a different comparison');
});

test('a committed head ignores working-tree dirt; a working-tree comparison is shared only when clean', t => {
  const { root } = fixture(t);
  const s = state({ dirty: ' M some/crate/src/lib.rs\0' });
  const git = fakeGit(s);
  assert.ok(key(root, git).id, 'the committed tree is read from objects, so dirt does not matter');
  assert.equal(git.calls.some(call => call[1] === 'status'), false, 'commit mode does not read the working tree status');

  const dirty = key(root, git, { env: {} });
  assert.equal(dirty.key, null);
  assert.match(dirty.why, /uncommitted/);

  s.dirty = '';
  const clean = key(root, git, { env: {} });
  assert.equal(clean.key.mode, 'working-tree');
  assert.equal(clean.key.tree, s.tree);
  assert.notEqual(clean.id, key(root, git).id, 'a working-tree comparison never stands for a committed one');
});

test('an unreadable baseline or head gives no key, so the gate computes', t => {
  const { root } = fixture(t);
  const git = fakeGit(state());
  const broken = { spawn: (command, args) => (args[0] === 'merge-base' ? { status: 1, stdout: '', stderr: 'no base' } : git.spawn(command, args)) };
  const none = key(root, broken);
  assert.equal(none.key, null);
  assert.match(none.why, /merge-base/);
});

test('a written green or red reads back once for the same key, and never for another', t => {
  const { root, dir } = fixture(t);
  const s = state();
  const git = fakeGit(s);
  const k = key(root, git);
  for (const status of [0, 1]) {
    assert.equal(writeStyleResult(dir, k, {
      status, observation: { reads: [] }, stdout: `[rust-style] ${status ? 'FAIL' : 'PASS'}\n`,
      stderr: status ? '[rust-style] REFUSED a/b.rs: new finding\n' : '', computedBy: 'alpha',
    }), true);
    const read = readStyleResult(dir, k);
    assert.equal(read.status, status);
    assert.equal(read.computedBy, 'alpha');
    assert.equal(read.stderr, status ? '[rust-style] REFUSED a/b.rs: new finding\n' : '');
  }
  s.tree = 'f'.repeat(40);
  assert.equal(readStyleResult(dir, key(root, git)), null, 'another tree reads nothing');
  assert.deepEqual(readdirSync(dir).filter(name => !name.endsWith('.json')), [], 'no temporary file is left');
});

test('a missing, corrupted, foreign or unshareable result file is ignored', t => {
  const { root, dir } = fixture(t);
  const git = fakeGit(state());
  const k = key(root, git);
  const path = join(dir, `${k.id}.json`);
  assert.equal(readStyleResult(dir, k), null, 'missing');
  assert.equal(readStyleResult(null, k), null, 'no directory');

  writeFileSync(path, '{"version":1,"status":0');
  assert.equal(readStyleResult(dir, k), null, 'truncated JSON');

  const good = { version: 1, id: k.id, key: k.key, status: 0, observation: { reads: [] }, stdout: '', stderr: '', computedBy: 'alpha' };
  writeFileSync(path, JSON.stringify({ ...good, key: { ...k.key, tree: 'f'.repeat(40) } }));
  assert.equal(readStyleResult(dir, k), null, 'a record for another tree at this name');
  writeFileSync(path, JSON.stringify({ ...good, id: 'a'.repeat(64) }));
  assert.equal(readStyleResult(dir, k), null, 'a record that names another id');
  writeFileSync(path, JSON.stringify({ ...good, version: 2 }));
  assert.equal(readStyleResult(dir, k), null, 'another version');
  writeFileSync(path, JSON.stringify({ ...good, status: 2 }));
  assert.equal(readStyleResult(dir, k), null, 'an unmeasured run is never shared');
  writeFileSync(path, JSON.stringify({ ...good, observation: { unreadable: 'x' } }));
  assert.equal(readStyleResult(dir, k), null, 'an unreadable observation is never shared');
  writeFileSync(path, JSON.stringify({ ...good, observation: { reads: [{ store: 's' }] } }));
  assert.equal(readStyleResult(dir, k), null, 'a malformed observation');
  writeFileSync(path, JSON.stringify({ ...good, stdout: 7 }));
  assert.equal(readStyleResult(dir, k), null, 'output that is not text');

  writeFileSync(path, JSON.stringify(good));
  assert.equal(readStyleResult(dir, k).status, 0, 'the well-formed record for this key reads');
});

test('only a measured green or red is written', t => {
  const { root, dir } = fixture(t);
  const k = key(root, fakeGit(state()));
  const base = { observation: { reads: [] }, stdout: '', stderr: '', computedBy: 'alpha' };
  assert.equal(writeStyleResult(dir, k, { ...base, status: 2 }), false);
  assert.equal(writeStyleResult(dir, k, { ...base, status: null }), false);
  assert.equal(writeStyleResult(dir, k, { ...base, status: 0, observation: { unreadable: 'x' } }), false);
  assert.equal(writeStyleResult(dir, { key: null, why: 'dirty' }, { ...base, status: 0 }), false);
  assert.equal(writeStyleResult(join(dir, 'missing'), k, { ...base, status: 0 }), false, 'an absent directory is not created');
  assert.deepEqual(readdirSync(dir), []);
});

import { preparedBatch, sealPreparation, intactPreparation } from './gate-rust-style-once.mjs';

test('paired preparation requires all scopes and propagates safety-only failures', () => {
  const clean = { version: 1, base: 'old', head: 'new', failures: [], findings: [], crates: {}, scanned_files: 1,
    enrollment: false, effective_policy: { version: 1 } };
  const row = { scope: 'a', report: { ...clean, base: 'old', head: 'new' }, primary_status: 0,
    checks: { 'RS-SAF-01': { ...clean, failures: ['unsafe'] }, 'RS-FMT-02': clean }, status: 1 };
  const batch = { method: 'checker', preparations: 1, parsed_sources: 1, companion_parses: 1, prepared_ms: 0, scopes: [row, { ...row, scope: 'b' }] };
  const valid = (scopes, exit = 1) => preparedBatch({ ...batch, scopes }, new Set(['a', 'b']), 'old', 'new', exit);
  assert.ok(valid(batch.scopes));
  assert.ok(!valid(batch.scopes, 0));
  for (const change of [{ status: 0 }, { checks: {} }, { checks: { ...row.checks, 'RS-FMT-02': { ...clean, head: 'stale' } } }, { scope: 'b' }, { report: { base: 'stale' } }]) {
    assert.ok(!valid([{ ...row, ...change }, batch.scopes[1]]));
  }
  assert.ok(!valid([row]));
  // With implicit refs the runner must still compare every scope on the same snapshots.
  assert.ok(preparedBatch(batch, new Set(['a', 'b']), undefined, undefined, 1));
  const stale = JSON.parse(JSON.stringify(batch));
  for (const report of [stale.scopes[1].report, ...Object.values(stale.scopes[1].checks)]) report.base = 'other';
  assert.equal(preparedBatch(stale, new Set(['a', 'b']), undefined, undefined, 1), false);
  assert.equal(intactPreparation(sealPreparation(stale)), false);
  for (const change of [{ method: true }, { method: ' ' }, { parsed_sources: -1 }, { prepared_ms: null },
    { companion_parses: undefined }, { preparations: 2 }]) {
    assert.equal(preparedBatch({ ...batch, ...change }, new Set(['a', 'b']), 'old', 'new', 1), false);
  }
  for (const change of [{ checks_error: '' }, { report: { ...clean, enrollment: undefined } },
    { checks: { ...row.checks, unknown: clean } }, { report: { ...clean, effective_policy: null } }]) {
    const scopes = [{ ...row, ...change }, batch.scopes[1]];
    assert.equal(valid(scopes), false);
    assert.equal(intactPreparation(sealPreparation({ ...batch, scopes })), false);
  }
  const sealed = sealPreparation(batch);
  assert.ok(intactPreparation(sealed));
  sealed.scopes[0].status = 0;
  assert.ok(!intactPreparation(sealed));
});
