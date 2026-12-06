import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { checkCargoCoverage } from './cargo-target-coverage.mjs';
import { findUnselectedTests } from './cargo-test-coverage.mjs';

function fixture(t, cargo = '') {
  const root = mkdtempSync(join(tmpdir(), 'cargo-owner-'));
  execFileSync('git', ['init', '-q'], { cwd: root });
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
  assert.deepEqual(audit(), { checked: 0, pending: [], gaps: [], stale: [], diagnostics: [], manifestCount: 1 });
  write('crate/tests/fresh.rs');
  write('crate/tests/nested/main.rs');
  write('crate/tests/common/mod.rs'); // helper, not a test binary
  const gaps = audit().gaps;
  assert.deepEqual(gaps.map(gap => gap.path).sort(), ['crate/tests/common/mod.rs', 'crate/tests/fresh.rs', 'crate/tests/nested/main.rs']);
  assert.ok(gaps.every(gap => gap.owner === 'owner'));
  sources.push('crate/tests/fresh.rs', 'crate/tests/nested/**');
  assert.deepEqual(audit().gaps, [{ owner: 'owner', path: 'crate/tests/common/mod.rs' }]);
  sources.push('crate/tests/common/**');
  assert.deepEqual(audit(), { checked: 3, pending: [], gaps: [], stale: [], diagnostics: [], manifestCount: 1 });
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
    stale: exception, diagnostics: [], manifestCount: 1 });
});

test('Cargo failure, unavailable executable and timeout each name one manifest, reason and cure', t => {
  const { root, write, audit } = fixture(t);
  const cargo = join(root, 'cargo');
  const messages = options => audit([], { cargo, ...options }).diagnostics;
  assert.deepEqual(messages(), ['cannot examine crate/Cargo.toml: cargo is unavailable (install Cargo and put it on PATH)']);
  write('cargo', '#!/bin/sh\necho "error: could not load workspace" >&2\nexit 101\n');
  chmodSync(cargo, 0o755);
  assert.match(messages()[0], /^cannot examine crate\/Cargo.toml: error: could not load workspace \(run cargo metadata [^\n]+\)$/);
  write('cargo', '#!/bin/sh\nexec /bin/sleep 10\n');
  assert.match(messages({ timeoutMs: 100 })[0], /^cannot examine crate\/Cargo.toml: cargo metadata timed out after 100 ms \(try cargo metadata [^\n]+\)$/);
});

test('command reports independent broken manifests, an uncovered test and a legacy bench gap in one run', t => {
  const { root, write, manifest } = fixture(t, '\n[[bench]]\nname="latency"\n');
  manifest.content.steps.build.inputs.sources = ['crate/Cargo.toml'];
  write('build-manifest.json', JSON.stringify(manifest.content));
  write('crate/benches/latency.rs');
  write('crate/tests/new.rs');
  write('bad-one/Cargo.toml', '[broken');
  write('bad-two/Cargo.toml', '[broken');
  t.mock.method(console, 'log', () => {});
  const errors = t.mock.method(console, 'error', () => {});
  assert.equal(checkCargoCoverage(root, []), 1);
  const lines = errors.mock.calls.map(call => call.arguments[0]);
  assert.equal(lines.filter(line => /^cannot examine bad-(one|two)\/Cargo.toml: [^\n]+ \([^)]+\)$/.test(line)).length, 2);
  assert.ok(lines.some(line => line.includes("crate/tests/new.rs does not select its Cargo gate 'owner'")));
  assert.ok(lines.some(line => line.includes("[[bench]] 'latency'")));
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

test('tree discovery finds untracked crates, skips target and submodules, and rejects a stale unowned declaration', t => {
  const { root, write, manifest, audit } = fixture(t);
  const extra = 'brand-new';
  write(`${extra}/Cargo.toml`, '[package]\nname="new-test-crate"\nversion="1.0.0"\n');
  write(`${extra}/src/lib.rs`);
  write(`${extra}/tests/sample.rs`);
  write('target/old/Cargo.toml', '[broken');
  write('nested-repo/Cargo.toml', '[broken');
  execFileSync('git', ['update-index', '--add', '--cacheinfo',
    '160000,1111111111111111111111111111111111111111,nested-repo'], { cwd: root });
  const result = audit();
  assert.equal(result.manifestCount, 2);
  assert.equal(result.diagnostics.length, 1);
  assert.match(result.diagnostics[0], /unowned Cargo test sources in brand-new\/Cargo.toml: brand-new\/tests\/sample.rs/);
  const unowned = [{ package: 'brand-new/Cargo.toml', testCount: 1, runsToday: 'none', reason: 'fixture without a gate' }];
  assert.deepEqual(audit([], { unowned }).diagnostics, []);
  manifest.content.gate.projects.newgate = { dir: extra, inputs: { sources: ['brand-new/**'] }, run: { cargo: {} } };
  assert.match(audit([], { unowned }).diagnostics[0], /stale unowned declaration for brand-new\/Cargo.toml/);
});

test('named targets own all nested helpers and keep unrelated top-level siblings scoped', t => {
  const { write, sources, manifest, audit } = fixture(t);
  sources.push('crate/tests/**');
  write('justfile', '_gate-epr-storage:\n  cargo test --test first_case\n');
  write('crate/tests/first_case.rs', 'mod other;'); // top-level siblings retain their own target ownership
  write('crate/tests/other.rs');
  write('crate/tests/support/deep/common.rs');
  write('crate/tests/second_case/main.rs');
  const named = { dir: 'crate', inputs: { sources: ['crate/tests/first_case.rs'] }, run: { cargo: {} } };
  manifest.content.gate.projects['epr-storage'] = named;
  assert.deepEqual(audit().gaps.map(g => g.path).sort(), ['crate/tests/second_case/main.rs', 'crate/tests/support/deep/common.rs']);
  named.inputs.sources.push('crate/tests/*/**/*.rs');
  assert.deepEqual(audit().gaps, []);
});

test('symlinks under tests, including a link at tests itself, are explicitly unexamined', t => {
  const { root, write, audit } = fixture(t);
  write('outside/data.rs');
  write('crate/tests/ordinary.rs');
  symlinkSync(join(root, 'outside'), join(root, 'crate/tests/folder'));
  symlinkSync(join(root, 'missing'), join(root, 'crate/tests/broken.data'));
  assert.equal(audit().diagnostics.filter(line => line.includes('symlink under crate/tests')).length, 2);
  rmSync(join(root, 'crate/tests'), { recursive: true });
  symlinkSync(join(root, 'outside'), join(root, 'crate/tests'));
  assert.match(audit().diagnostics[0], /cannot examine crate\/tests: symlink/);
});
