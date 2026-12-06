import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { checkCargoCoverage } from './cargo-target-coverage.mjs';
import { findUnselectedTests } from './cargo-test-coverage.mjs';

function fixture(t, cargo = '') {
  const root = mkdtempSync(join(tmpdir(), 'cargo-owner-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (path, contents = '') => {
    const file = join(root, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, contents);
  };
  write('crate/Cargo.toml', '[package]\nname="fixture"\nversion="0.1.0"\nedition="2021"\n' + cargo);
  write('crate/src/lib.rs');
  const sources = ['crate/src/**'];
  const projects = {
    owner: { dir: 'crate', inputs: { sources }, run: { cargo: {} } },
    unrelated: { dir: '.', steps: ['build'], run: { kind: 'root-just' } },
  };
  const manifest = { path: './build-manifest.json', content: {
    pipeline: 'fixture', steps: { build: { inputs: { sources: ['crate/**'] }, depends: [] } }, gate: { projects },
  } };
  return { root, write, sources, manifest, audit: (exception, options) => findUnselectedTests(root, [manifest], exception, options) };
}

test('adding just a Cargo test fails coverage even when another gate and a build select it', t => {
  const { write, sources, audit } = fixture(t);
  assert.deepEqual(audit(), { checked: 0, pending: [], gaps: [], stale: [] });
  write('crate/tests/fresh.rs');
  write('crate/tests/nested/main.rs');
  write('crate/tests/common/mod.rs'); // helper, not a test binary
  const gaps = audit().gaps;
  assert.deepEqual(gaps.map(gap => gap.path).sort(), ['crate/tests/common/mod.rs', 'crate/tests/fresh.rs', 'crate/tests/nested/main.rs']);
  assert.ok(gaps.every(gap => gap.owner === 'owner'));
  sources.push('crate/tests/fresh.rs', 'crate/tests/nested/**');
  assert.deepEqual(audit().gaps, [{ owner: 'owner', path: 'crate/tests/common/mod.rs' }]);
  sources.push('crate/tests/common/**');
  assert.deepEqual(audit(), { checked: 3, pending: [], gaps: [], stale: [] });
});

test('Cargo discovers explicit test paths with autotests disabled', t => {
  const { write, audit } = fixture(t, 'autotests=false\n[[test]]\nname="wire"\npath="contract.rs"\n');
  write('crate/tests/ignored.rs');
  write('crate/contract.rs');
  const result = audit();
  assert.equal(result.checked, 2);
  assert.deepEqual(result.gaps.map(gap => gap.path).sort(), ['crate/contract.rs', 'crate/tests/ignored.rs']);
});

test('only a missing owner/path pair can consume its pending roll exception', t => {
  const { write, manifest, audit } = fixture(t);
  manifest.content.gate.projects.second = { ...manifest.content.gate.projects.owner };
  write('crate/tests/known.rs');
  write('crate/tests/other.rs');
  const declaration = { ref: 'self/example-roll@reviewed', owner: 'owner', input: 'crate/tests/known.rs' };
  const exception = [declaration];
  const result = audit(exception);
  assert.deepEqual(result.pending, [{ ...declaration, count: 1 }]);
  assert.deepEqual(result.gaps.map(g => [g.owner, g.path]).sort(), [
    ['owner', 'crate/tests/other.rs'], ['second', 'crate/tests/known.rs'], ['second', 'crate/tests/other.rs'],
  ]);
  manifest.content.description = 'unrelated change';
  assert.deepEqual(audit(exception), result);
  manifest.content.gate.projects.owner.inputs.sources.push('crate/tests/**');
  const stale = [declaration];
  assert.deepEqual(audit(exception).stale, stale);
  delete manifest.content.gate.projects.owner;
  assert.deepEqual(audit(exception).stale, stale);
});

test('removing the last uncovered file makes its exception stale', t => {
  const { root, write, audit } = fixture(t);
  const path = 'crate/tests/removed.rs';
  const exception = [{ ref: 'self/example-roll@reviewed', owner: 'owner', input: path }];
  write(path);
  assert.deepEqual(audit(exception).stale, []);
  rmSync(join(root, path));
  assert.deepEqual(audit(exception), { checked: 0, gaps: [], pending: [],
    stale: exception });
});

test('Cargo failure, unavailable executable and timeout each name one manifest, reason and cure', t => {
  const { root, write, audit } = fixture(t);
  const originalPath = process.env.PATH;
  t.after(() => { process.env.PATH = originalPath; });
  process.env.PATH = root;
  assert.throws(() => audit(), /^Error: cannot examine crate\/Cargo.toml: cargo is unavailable \(install Cargo and put it on PATH\)$/);
  write('cargo', '#!/bin/sh\necho "error: could not load workspace" >&2\nexit 101\n');
  chmodSync(join(root, 'cargo'), 0o755);
  assert.throws(() => audit(), /^Error: cannot examine crate\/Cargo.toml: error: could not load workspace \(run cargo metadata [^\n]+\)$/);
  write('cargo', '#!/bin/sh\nexec /bin/sleep 10\n');
  assert.throws(() => audit(undefined, { timeoutMs: 100 }), /^Error: cannot examine crate\/Cargo.toml: cargo metadata timed out after 100 ms \(try cargo metadata [^\n]+\)$/);
});

test('the command exits nonzero and reports a one-line diagnostic when Cargo cannot launch', () => {
  const cli = new URL('./cargo-target-coverage.mjs', import.meta.url);
  const result = spawnSync(process.execPath, [fileURLToPath(cli)], { encoding: 'utf8', env: { ...process.env, PATH: '' } });
  assert.equal(result.status, 1);
  assert.match(result.stderr.trim(), /^cannot examine [^\n]+Cargo.toml: cargo is unavailable \(install Cargo and put it on PATH\)$/);
});

test('a roll input covers new helpers, then fails the gate when its declaration lands until the exception is removed', t => {
  const { root, write, manifest, sources } = fixture(t);
  const input = 'crate/tests/**';
  const exception = [{ owner: 'owner', input, ref: 'self/example-roll@reviewed' }];
  const save = () => write('build-manifest.json', JSON.stringify(manifest.content));
  t.mock.method(console, 'log', () => {});
  const errors = t.mock.method(console, 'error', () => {});
  write('crate/tests/new/fixtures/data.rs');
  save();
  assert.equal(checkCargoCoverage(root, exception), 0);
  sources.push(input);
  save();
  assert.equal(checkCargoCoverage(root, exception), 1);
  assert.match(errors.mock.calls.at(-1).arguments[0], /stale exception.+owner ← crate\/tests\/\*\*/);
  assert.equal(checkCargoCoverage(root, []), 0);
});
