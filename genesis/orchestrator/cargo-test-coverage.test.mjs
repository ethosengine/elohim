import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { checkCargoCoverage } from './cargo-target-coverage.mjs';
import { findUnselectedTests } from './cargo-test-coverage.mjs';

function fixture(t, cargo = '') {
  const root = mkdtempSync(join(tmpdir(), 'cargo-owner-'));
  execFileSync('git', ['init', '-q'], { cwd: root });
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const commit = () => execFileSync('git', ['-c', 'user.name=fixture', '-c', 'user.email=test@localhost',
    '-c', 'core.hooksPath=/dev/null', '-c', 'commit.gpgsign=false', 'commit', '-qm', 'fixture', '--allow-empty'], { cwd: root });
  const track = (...paths) => {
    execFileSync('git', ['add', '-f', '--', ...paths], { cwd: root });
    commit();
  };
  const write = (path, contents = '', tracked = true) => {
    const file = join(root, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, contents);
    if (tracked) track(path);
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
  return { root, write, track, commit, sources, manifest, audit: (exception, options) => findUnselectedTests(root, [manifest], exception, options) };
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
  const { root, write, commit, audit } = fixture(t);
  const path = 'crate/tests/removed.rs';
  const exception = [{ ref: 'self/example-roll@reviewed', owner: 'owner', input: path }];
  write(path);
  assert.deepEqual(audit(exception).stale, []);
  rmSync(join(root, path));
  assert.ok(audit(exception).diagnostics.some(line => line.includes(`cannot examine ${path}: committed file is missing`)));
  execFileSync('git', ['rm', '--cached', '--', path], { cwd: root });
  commit();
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

test('tracked crates and helpers are audited even below target; build output and submodules are excluded', t => {
  const { root, write, commit, manifest, audit } = fixture(t);
  const extra = 'target/brand-new';
  write('.gitignore', 'ignored/\n/target/\ncrate/tests/ignored_case.rs\n');
  write(`${extra}/Cargo.toml`, '[package]\nname="new-test-crate"\nversion="1.0.0"\n');
  write(`${extra}/src/lib.rs`);
  write(`${extra}/tests/sample.rs`);
  write(`${extra}/tests/support/helper.rs`);
  const baseline = audit();
  write('untracked/Cargo.toml', '[broken', false);
  write('ignored/Cargo.toml', '[broken', false);
  write('crate/tests/untracked_case.rs', '', false);
  write('crate/tests/ignored_case.rs', '', false);
  write('crate/tests/support/untracked_helper.rs', '', false);
  write('nested-repo/Cargo.toml', '[broken', false);
  execFileSync('git', ['update-index', '--add', '--cacheinfo',
    '160000,1111111111111111111111111111111111111111,nested-repo'], { cwd: root });
  commit();
  write('staged/Cargo.toml', '[broken', false);
  write('crate/tests/staged.rs', '', false);
  execFileSync('git', ['add', '--', 'staged/Cargo.toml', 'crate/tests/staged.rs'], { cwd: root });
  execFileSync('git', ['rm', '--cached', '--', `${extra}/tests/support/helper.rs`], { cwd: root });
  assert.deepEqual(audit(), baseline);
  assert.equal(baseline.manifestCount, 2);
  assert.equal(baseline.diagnostics.length, 1);
  assert.match(baseline.diagnostics[0], /unowned Cargo test sources in target\/brand-new\/Cargo.toml/);
  assert.ok(baseline.diagnostics[0].includes(`${extra}/tests/support/helper.rs`));
  const unowned = [{ package: `${extra}/Cargo.toml`, testCount: 1, runsToday: 'none', reason: 'fixture without a gate' }];
  assert.deepEqual(audit([], { unowned }).diagnostics, []);
  manifest.content.gate.projects.newgate = { dir: extra, inputs: { sources: [`${extra}/**`] }, run: { cargo: {} } };
  assert.match(audit([], { unowned }).diagnostics[0], /stale unowned declaration for target\/brand-new\/Cargo.toml/);
});

test('command excludes untracked build manifests and legacy Cargo targets', t => {
  const { root, write, manifest } = fixture(t);
  write('build-manifest.json', JSON.stringify(manifest.content));
  write('crate/output/build-manifest.json', '[broken', false);
  write('crate/output/Cargo.toml', '[[bench]]\nname="bench"\npath="../outside-coverage.rs"\n', false);
  t.mock.method(console, 'log', () => {});
  assert.equal(checkCargoCoverage(root, []), 0);
});

test('a stuck file listing is bounded', t => {
  const { root, write, audit } = fixture(t);
  write('slow-git', '#!/bin/sh\nexec /bin/sleep 10\n', false);
  const git = join(root, 'slow-git');
  chmodSync(git, 0o755);
  const { diagnostics } = audit([], { git, listingTimeoutMs: 100 });
  assert.match(diagnostics[0], /cannot examine checkout: git ls-tree timed out after \d+ ms/);
});

test('unresponsive metadata calls share one deadline', t => {
  const { root, write, audit } = fixture(t);
  for (let n = 0; n < 8; n++) write(`slow-${n}/Cargo.toml`, '[broken');
  write('slow-cargo', '#!/bin/sh\necho "$8" >> calls\nexec /bin/sleep 10\n', false);
  const cargo = join(root, 'slow-cargo');
  chmodSync(cargo, 0o755);
  const { diagnostics } = audit([], { cargo, timeoutMs: 250, budgetMs: 600 });
  const calls = readFileSync(join(root, 'calls'), 'utf8').trim().split('\n');
  assert.ok(calls.length > 0 && calls.length <= 3, `started ${calls.length} metadata calls`);
  const report = diagnostics.find(line => line.includes('unexamined manifests:'));
  assert.ok(report, 'deadline reports which manifests could not be examined');
  for (let n = 0; n < 8; n++) assert.ok(report.includes(`slow-${n}/Cargo.toml`));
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
  const { root, write, track, audit } = fixture(t);
  write('outside/data.rs');
  write('crate/tests/ordinary.rs');
  symlinkSync(join(root, 'outside'), join(root, 'crate/tests/folder'));
  symlinkSync(join(root, 'missing'), join(root, 'crate/tests/broken.data'));
  assert.deepEqual(audit().diagnostics, []);
  track('crate/tests/folder', 'crate/tests/broken.data');
  assert.equal(audit().diagnostics.filter(line => line.includes('symlink in the committed tree')).length, 2);
  rmSync(join(root, 'crate/tests'), { recursive: true });
  symlinkSync(join(root, 'outside'), join(root, 'crate/tests'));
  track('crate/tests');
  assert.match(audit().diagnostics[0], /cannot examine crate\/tests: symlink/);
});

test('a missing or replaced committed manifest, target or helper fails by path', t => {
  const { root, write, audit } = fixture(t, '[[test]]\nname="custom"\npath="outside.rs"\n');
  write('crate/outside.rs');
  write('crate/tests/source.rs');
  write('crate/tests/support/helper.rs');
  write('another/Cargo.toml', '[package]\nname="second"\nversion="1.0.0"\n');
  write('another/src/lib.rs');
  const paths = ['crate/outside.rs', 'crate/tests/source.rs', 'crate/tests/support/helper.rs', 'another/Cargo.toml'];
  for (const path of paths) rmSync(join(root, path));
  const missing = audit().diagnostics;
  for (const path of paths) assert.ok(missing.some(line => line.startsWith(`cannot examine ${path}: committed file is missing`)), missing.join('\n'));
  for (const path of paths) mkdirSync(join(root, path));
  const changed = audit().diagnostics;
  for (const path of paths) assert.ok(changed.some(line => line.startsWith(`cannot examine ${path}: committed regular file has a different type`)), changed.join('\n'));
});

test('symlink Cargo manifests and test paths are refused even when the checkout contains ordinary files', t => {
  const { root, write, track, audit } = fixture(t);
  write('other/ordinary', '[package]\nname="linked"\nversion="1.0.0"\n');
  const paths = ['other/Cargo.toml', 'crate/tests/linked.rs'];
  mkdirSync(join(root, 'crate/tests'));
  for (const path of paths) symlinkSync(join(root, 'other/ordinary'), join(root, path));
  track(...paths);
  for (const path of paths) {
    rmSync(join(root, path));
    write(path, '', false);
  }
  const { diagnostics } = audit();
  for (const path of paths) assert.ok(diagnostics.some(line => line.startsWith(`cannot examine ${path}: symlink in the committed tree`)));
});
