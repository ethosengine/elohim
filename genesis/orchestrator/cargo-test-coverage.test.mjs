import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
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
  return { write, sources, manifest, audit: exception => findUnselectedTests(root, [manifest], exception) };
}

test('adding just a Cargo test fails coverage even when another gate and a build select it', t => {
  const { write, sources, audit } = fixture(t);
  assert.deepEqual(audit(), { checked: 0, pending: [], gaps: [] });
  write('crate/tests/fresh.rs');
  write('crate/tests/nested/main.rs');
  write('crate/tests/common/mod.rs'); // helper, not a test binary
  const gaps = audit().gaps;
  assert.deepEqual(gaps.map(gap => gap.path).sort(), ['crate/tests/fresh.rs', 'crate/tests/nested/main.rs']);
  assert.ok(gaps.every(gap => gap.owner === 'owner'));
  sources.push('crate/tests/**');
  assert.deepEqual(audit(), { checked: 2, pending: [], gaps: [] });
});

test('Cargo discovers explicit test paths with autotests disabled', t => {
  const { write, audit } = fixture(t, 'autotests=false\n[[test]]\nname="wire"\npath="contract.rs"\n');
  write('crate/tests/ignored.rs');
  write('crate/contract.rs');
  assert.deepEqual(audit(), { checked: 1, pending: [], gaps: [{ owner: 'owner', path: 'crate/contract.rs' }] });
});

test('a pending roll excuses only its exact owner/path pair on the original manifest', t => {
  const { write, manifest, audit } = fixture(t);
  manifest.content.gate.projects.second = { ...manifest.content.gate.projects.owner };
  write('crate/tests/known.rs');
  write('crate/tests/other.rs');
  const exception = {
    ref: 'self/example-roll@reviewed', manifest: manifest.path,
    before: createHash('sha256').update(JSON.stringify(manifest.content)).digest('hex'),
    targets: { owner: ['crate/tests/known.rs'] },
  };
  const result = audit(exception);
  assert.deepEqual(result.pending, [{ owner: 'owner', path: 'crate/tests/known.rs', ref: exception.ref }]);
  assert.deepEqual(result.gaps.map(g => [g.owner, g.path]).sort(), [
    ['owner', 'crate/tests/other.rs'], ['second', 'crate/tests/known.rs'], ['second', 'crate/tests/other.rs'],
  ]);
  manifest.content.description = 'changed manifest';
  assert.deepEqual(audit(exception).pending, []);
  assert.equal(audit(exception).gaps.length, 4);
});
