// Station Attest-narrow-cargo-reads, the shadow's own rules: which read each narrowed row keeps, what
// stays whole and is said, what the recipe reads that the narrowed key omits, and the printed line.
// The mutation check over the five real gates is in gate-key-moves-read.test.mjs.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';

import { gateKeyMaterial, recipeCrateReads, resolveBin } from './gate-evidence.mjs';
import { RECIPE_PROGRAMS } from './gate-governance-paths.mjs';
import { formatsPathDependencies, formattedFiles, narrowApplies, narrowGlobs } from './gate-input-audit.mjs';
import { narrowLine, narrowMode, narrowReading, omittedReads } from './gate-read-narrow.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';

const CRATE = 'libs/dep';

test('narrowGlobs splits the crate out of a wide glob and keeps every sibling matched', () => {
  const files = ['libs/Cargo.toml', 'libs/dep/Cargo.toml', 'libs/dep/src/lib.rs', 'libs/dep/tests/t.rs',
    'libs/other/src/lib.rs', 'libs/deputy/src/lib.rs', 'app/src/main.rs'];
  const narrowed = narrowGlobs(['app/**', 'libs/**'], { crate: CRATE, files });
  assert.deepEqual(narrowed, ['app/**', 'libs/Cargo.toml', 'libs/other/**', 'libs/deputy/**', 'libs/dep/src/**', 'libs/dep/Cargo.toml']);
  assert.deepEqual(narrowGlobs(['libs/dep/**'], { crate: CRATE, files }), ['libs/dep/src/**', 'libs/dep/Cargo.toml']);
  assert.deepEqual(narrowGlobs(['app/**'], { crate: CRATE, files }), ['app/**'], 'a gate that does not name the crate is unchanged');
  assert.throws(() => narrowGlobs(['libs/*/tests/**'], { crate: CRATE, files }), /matches libs\/dep\/tests\/t\.rs and cannot be split/,
    'a glob that reaches the crate another way narrows nothing');
  assert.throws(() => narrowGlobs(['libs/**'], { crate: CRATE, files: [...files, 'libs/a[1]/x'] }), /cannot be written as a glob/);
});

test('narrowApplies: only a cargo gate outside the crate that declares it whole', () => {
  const project = { name: 'app', dir: 'app', run: { cargo: {} } };
  assert.equal(narrowApplies(project, ['libs/**'], CRATE), true);
  assert.equal(narrowApplies(project, ['libs/dep/**'], CRATE), true);
  assert.equal(narrowApplies(project, ['libs/dep/src/**'], CRATE), false);
  assert.equal(narrowApplies({ ...project, dir: 'libs' }, ['libs/**'], CRATE), false, 'the crate\'s own gate runs its tests');
  assert.equal(narrowApplies({ ...project, dir: CRATE }, ['libs/dep/**'], CRATE), false);
  assert.equal(narrowApplies({ ...project, run: {} }, ['libs/**'], CRATE), false);
});

test('a recipe that formats path dependencies is told apart from one that does not', () => {
  for (const yes of ['cargo fmt --all -- --check', 'cargo fmt --manifest-path x/Cargo.toml --all --check',
    'cd x && cargo fmt --check --all', 'cargo fmt \\\n  --all -- --check']) assert.equal(formatsPathDependencies(yes), true, yes);
  for (const no of ['cargo fmt -- --check', 'cargo fmt --check', 'cargo fmt -- --check && cargo test --all', 'cargo test --all',
    'cargo fmt --check\ncargo clippy --all', 'cargo fmt --all-files']) assert.equal(formatsPathDependencies(no), false, no);
});

/** A gate `app` on a path dependency `libs/dep`, whose test joins a format! path and a computed one. */
function fixture(t, { recipe = 'cargo fmt -- --check', declaration = '// gate-reads(libs-gate): libs/dep/tests/fixtures\n' } = {}) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'narrow-fixture-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const put = (path, text) => { mkdirSync(dirname(join(root, path)), { recursive: true }); writeFileSync(join(root, path), text); };
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !key.startsWith('GIT_')));
  const vcs = (...args) => {
    const r = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args], {
      cwd: root, encoding: 'utf8', env: { ...env, HOME: root, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' },
    });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  put('justfile', `gate:\n    ${recipe}\n`);
  put('genesis/orchestrator/run-local-gate.sh', '#!/bin/sh\n');
  put('app/Cargo.toml', '[package]\nname = "app"\n');
  put('app/src/lib.rs', 'pub fn app() {}\n');
  put('libs/Cargo.toml', '[workspace]\n');
  put('libs/other/src/lib.rs', 'pub fn other() {}\n');
  put('libs/dep/Cargo.toml', '[package]\nname = "dep"\n');
  put('libs/dep/README.md', 'dep\n');
  put('libs/dep/src/lib.rs', 'pub fn dep() {}\n');
  put('libs/dep/tests/fixtures/a.json', '{}\n');
  put('libs/dep/tests/reads.rs', `use std::path::Path;
fn schema(name: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../schemas/{name}.json"));
    let _ = std::fs::read_to_string(path);
}
fn computed(which: &str) {
    ${declaration}    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(which);
    let _ = std::fs::read_to_string(path);
}
`);
  put('schemas/a.json', '{}\n');
  put('build-manifest.json', JSON.stringify({
    manifestVersion: '1.0', pipeline: 'fx', description: 'fixture',
    steps: { build: { description: 'b', depends: [], executor: { stage: 's', function: null },
      outputs: { artifacts: [], verify: 'true' }, inputs: { sources: ['app/**', 'libs/**'], buildProcess: [] } } },
  }));
  vcs('init', '-q');
  vcs('add', '-A');
  vcs('commit', '-qm', 'base');
  const project = { name: 'app', dir: 'app', manifestPath: 'build-manifest.json', steps: ['build'],
    run: { kind: 'root-just', recipe: 'gate', cargo: { workspace: 'app' } } };
  const britBin = resolveBin('brit', ['BRIT_BIN']);
  assert.ok(britBin, 'brit not found (set BRIT_BIN or PATH)');
  const change = path => {
    const base = vcs('rev-parse', 'HEAD');
    put(path, `${path} changed\n`);
    vcs('add', '-A');
    vcs('commit', '-qm', path);
    const commit = vcs('rev-parse', 'HEAD');
    const reading = narrowReading(project, { root, commit, base, changed: [path], env: {}, cargoEnv: {}, britBin, crate: CRATE });
    assert.ok(reading.moved, `no reading for ${path}: ${reading.why || reading.baseWhy}`);
    return reading;
  };
  return { root, project, britBin, vcs, change };
}

const row = (reading, side) => [reading.moved[side].held ? 'held' : 'moved', ...reading.moved[side].rows];

test('the narrowed key moves for src, Cargo.toml and the reads the crate\'s tests make elsewhere, and holds for the rest of the crate', t => {
  const { change } = fixture(t);
  const src = change('libs/dep/src/lib.rs');
  assert.deepEqual(src.narrow.blockers, []);
  assert.deepEqual(src.narrow.outside, []);
  assert.deepEqual(row(src, 'narrowed'), ['moved', 'reads', 'steps']);
  assert.deepEqual(src.moved.files, ['libs/dep/src/lib.rs']);
  assert.deepEqual(row(change('libs/dep/Cargo.toml'), 'narrowed'), ['moved', 'reads', 'steps']);
  for (const path of ['libs/dep/tests/reads2.rs', 'libs/dep/README.md', 'libs/dep/tests/fixtures/a.json']) {
    const outside = change(path);
    assert.deepEqual(row(outside, 'real'), ['moved', 'reads', 'steps'], path);
    assert.deepEqual(row(outside, 'narrowed'), ['held'], path);
    assert.deepEqual(outside.moved.files, [], path);
  }
  // Beside the crate, nothing is lost: a sibling directory's glob was split, never dropped.
  assert.deepEqual(row(change('libs/other/src/lib.rs'), 'narrowed'), ['moved', 'steps']);
  // No dependency test is excluded: what the crate's test reads through a format! join still keys the gate.
  const schema = change('schemas/a.json');
  assert.deepEqual(row(schema, 'narrowed'), ['moved', 'reads']);
  assert.deepEqual(schema.moved.files, ['schemas/a.json']);
});

test('a computed read with no declaration keeps the whole crate in the narrowed key and is named', t => {
  const { change } = fixture(t, { declaration: '' });
  const reading = change('libs/dep/README.md');
  assert.ok(reading.narrow.blockers.length > 0);
  for (const { file, path } of reading.narrow.blockers) assert.deepEqual([file, path], ['libs/dep/tests/reads.rs', 'libs/dep']);
  assert.deepEqual(row(reading, 'narrowed'), ['moved', 'reads']);
  assert.match(narrowLine('app', reading, CRATE), /NOT NARROWED: libs\/dep\/tests\/reads\.rs:\d+ reads libs\/dep/);
});

test('a declaration for this gate keeps the declared read, said as outside the narrowed one', t => {
  const { change } = fixture(t, { declaration: '// gate-reads(app): libs/dep/tests/fixtures\n' });
  const reading = change('libs/dep/tests/fixtures/a.json');
  assert.deepEqual(reading.narrow.blockers, []);
  assert.deepEqual(reading.narrow.outside, ['libs/dep/tests/fixtures']);
  assert.deepEqual(row(reading, 'narrowed'), ['moved', 'reads']);
});

test('the real key is untouched by a narrowed reading, and the temporary manifest is removed', t => {
  const { root, project, britBin, vcs } = fixture(t);
  const scratch = realpathSync(mkdtempSync(join(tmpdir(), 'narrow-tmp-')));
  t.after(() => rmSync(scratch, { recursive: true, force: true }));
  const commit = vcs('rev-parse', 'HEAD');
  const options = { root, commit, env: {}, cargoEnv: {}, britBin };
  const alone = gateKeyMaterial(project, options);
  assert.ok(alone.key, alone.line);
  assert.equal('narrow' in alone, false);
  const held = process.env.TMPDIR;
  process.env.TMPDIR = scratch;
  let beside;
  try {
    beside = narrowReading(project, { ...options, crate: CRATE, expect: alone.key });
  } finally {
    if (held === undefined) delete process.env.TMPDIR; else process.env.TMPDIR = held;
  }
  assert.equal(beside.real, alone.key);
  assert.match(beside.narrowed, /^[0-9a-f]{64}$/);
  assert.notEqual(beside.narrowed, alone.key);
  assert.deepEqual(readdirSync(scratch), []);
  assert.equal(vcs('status', '--porcelain'), '');
  assert.match(narrowReading(project, { ...options, crate: CRATE, expect: 'another' }).why, /real key was not reproduced/);
});

test('a recipe that formats every path dependency: the files it formats move both rows of the narrowed key', t => {
  const { change } = fixture(t, { recipe: 'cargo fmt --all -- --check' });
  // A test target, a module of one, a target directory and the crate's own rustfmt configuration.
  for (const path of ['libs/dep/tests/extra.rs', 'libs/dep/tests/common/mod.rs', 'libs/dep/examples/demo/main.rs', 'libs/dep/rustfmt.toml']) {
    const reading = change(path);
    assert.deepEqual(row(reading, 'narrowed'), ['moved', 'reads', 'steps'], path);
    assert.deepEqual(reading.moved.files, [path]);
    assert.ok(reading.narrow.formatted.includes(path) && reading.narrow.paths.includes(path) && reading.narrow.globs.includes(path), path);
    assert.deepEqual(reading.omits, [], path);
  }
  for (const path of ['libs/dep/README.md', 'libs/dep/tests/fixtures/a.json']) {
    const outside = change(path);
    assert.deepEqual([row(outside, 'real'), row(outside, 'narrowed')], [['moved', 'reads', 'steps'], ['held']], path);
  }
  assert.match(narrowLine('app', change('libs/dep/tests/reads.rs'), CRATE), /read as src\/\*\*, Cargo\.toml and the 5 files cargo fmt --all formats in the reads/);
  const plain = fixture(t);
  assert.deepEqual(recipeCrateReads(plain.project, { root: plain.root, commit: 'HEAD', crate: CRATE }), []);
});

// The real key, not the shadow: 2026-12-22, a misformatted elohim/epr-rea/tests/*.rs turned both bridges'
// fmt step red while their reuse keys, which declare that crate's src and Cargo.toml alone, held.
test('formattedFiles: every path dependency, its workspace\'s members and theirs, and the configuration above them', () => {
  const texts = {
    'app/Cargo.toml': '[package]\n[[bin]]\npath = "src/main.rs"\n[dev-dependencies.a]\npath = "../libs/a"\n# b = { path = "../unused" }\n',
    'libs/Cargo.toml': "[workspace]\nmembers = [\n  'a', # one\n  \"group/*\",\n]\n[workspace.dependencies]\nfar = { version = '1', path = '../far' }\n",
    'libs/a/Cargo.toml': '[package]\n[dependencies]\nfar.workspace = true\n',
    'libs/group/b/Cargo.toml': '[package]\n[target.\'cfg(unix)\'.dependencies]\nnear = { path = "../../../near" }\n',
    'libs/loose/Cargo.toml': '[package]\n',
    'far/Cargo.toml': '[package]\nworkspace = "../ring"\n',
    'ring/Cargo.toml': '[workspace]\nmembers = ["../far", "stone"]\n',
    'ring/stone/Cargo.toml': '[package]\n',
    'near/Cargo.toml': '[package]\n',
    'near/fuzz/Cargo.toml': '[workspace]\n',
    'unused/Cargo.toml': '[package]\n',
  };
  const files = [...Object.keys(texts), 'app/src/main.rs', 'libs/a/src/lib.rs', 'libs/a/tests/t.rs', 'libs/a/README.md', 'libs/group/b/build.rs',
    'libs/loose/src/lib.rs', 'libs/rustfmt.toml', 'far/src/lib.rs', 'ring/stone/src/lib.rs', 'near/src/lib.rs', 'near/fuzz/src/lib.rs',
    'near/.rustfmt.toml', 'unused/src/lib.rs', 'unused/rustfmt.toml'];
  const read = path => { assert.ok(texts[path], path); return texts[path]; };
  assert.deepEqual(formattedFiles({ files, start: 'app', read }), ['app/Cargo.toml', 'app/src/main.rs', 'far/Cargo.toml', 'far/src/lib.rs',
    'libs/Cargo.toml', 'libs/a/Cargo.toml', 'libs/a/src/lib.rs', 'libs/a/tests/t.rs', 'libs/group/b/Cargo.toml', 'libs/group/b/build.rs', 'libs/rustfmt.toml',
    'near/.rustfmt.toml', 'near/Cargo.toml', 'near/src/lib.rs', 'ring/Cargo.toml', 'ring/stone/Cargo.toml', 'ring/stone/src/lib.rs']);
  assert.deepEqual(formattedFiles({ files, start: 'gone', read }), []);
});

test('the real key moves for a formatted file no step declares, only where the recipe formats every path dependency', t => {
  const keys = recipe => {
    const { root, project, britBin, vcs } = fixture(t, { recipe });
    const commitOf = (path, text) => {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      writeFileSync(join(root, path), text);
      vcs('add', '-A');
      vcs('commit', '-qm', path);
      const closure = gateKeyMaterial(project, { root, commit: vcs('rev-parse', 'HEAD'), env: {}, cargoEnv: {}, britBin });
      assert.ok(closure.key, closure.line);
      return closure;
    };
    commitOf('app/Cargo.toml', '[package]\nname = "app"\n[dependencies]\nfar = { path = "../far" }\n');
    commitOf('far/Cargo.toml', '[package]\nname = "far"\n');
    let before = commitOf('far/src/lib.rs', 'pub fn far() {}\n');
    const moved = {};
    for (const path of ['far/tests/t.rs', 'rustfmt.toml', 'far/README.md', 'lone/src/lib.rs', 'far/Cargo.toml']) {
      const after = commitOf(path, path.endsWith('Cargo.toml') ? '[package]\nname = "far"\nedition = "2024"\n' : '// changed\n');
      moved[path] = after.key !== before.key;
      if (moved[path]) assert.ok(after.reads.oids.some(read => read.path === path), `${path} is a named read, so an uncommitted edit to it is dirt`);
      before = after;
    }
    return moved;
  };
  assert.deepEqual(keys('cargo fmt --all -- --check'), { 'far/tests/t.rs': true, 'rustfmt.toml': true, 'far/README.md': false, 'lone/src/lib.rs': false, 'far/Cargo.toml': true });
  assert.deepEqual(keys('cargo fmt -- --check'), { 'far/tests/t.rs': false, 'rustfmt.toml': false, 'far/README.md': false, 'lone/src/lib.rs': false, 'far/Cargo.toml': false });
});

test('a read set keyed from one batch of object ids is the one keyed a process a path', t => {
  const { root, project, britBin, vcs } = fixture(t);
  const options = { root, commit: vcs('rev-parse', 'HEAD'), env: {}, cargoEnv: {}, britBin };
  let refused = 0;
  const oneByOne = gateKeyMaterial(project, { ...options, spawn: (bin, args, rest) => {
    if (args[0] === 'cat-file' && args[1]?.includes('%(objectname)')) { refused++; return { status: 1, stdout: '', stderr: '' }; }
    return spawnSync(bin, args, rest);
  } });
  assert.equal(refused, 1);
  assert.equal(oneByOne.material, gateKeyMaterial(project, options).material);
});

// Which gates have the shape, on the real tree: a gate that joins or leaves this list changes what its key must hold.
test('REAL the gates whose own recipe formats every path dependency, and the packages that puts in their keys', () => {
  const repo = resolve(import.meta.dirname, '../..');
  const tracked = spawnSync('git', ['ls-files', '-z'], { cwd: repo, encoding: 'utf8', maxBuffer: 1 << 26 }).stdout.split('\0').filter(Boolean);
  const read = path => readFileSync(join(repo, path), 'utf8');
  const cargo = [...loadGateRegistry(repo).values()].filter(project => project.run?.cargo);
  const formats = cargo.filter(({ run, dir }) => formatsPathDependencies(run.kind === 'just' ? read(`${dir}/justfile`)
    : (RECIPE_PROGRAMS[run.recipe] || []).map(read).join('\n')));
  assert.deepEqual(formats.map(project => project.name).sort(), ['cargo-bridge', 'jenkins-bridge', 'k8s-bridge']);
  assert.equal(formatsPathDependencies(read('justfile')), false, 'a root recipe formats every path dependency: name its gate here');
  for (const { name, dir } of formats) {
    const files = new Set(formattedFiles({ files: tracked, start: dir, read }));
    for (const path of ['elohim/epr-rea/tests/roster_signatures.rs', 'elohim/constitution/src/lib.rs', 'elohim/constitution/Cargo.toml', 'elohim/epr-rea/Cargo.toml', `${dir}/src/lib.rs`]) assert.ok(files.has(path), `${name}: ${path}`);
    for (const path of ['elohim/elohim-storage/src/lib.rs', 'elohim/elohim-storage/Cargo.toml']) assert.ok(!files.has(path), `${name}: ${path}`);
  }
});

test('a file the recipe reads that either row leaves out is named, and the line calls the key unsound', t => {
  const { root, project, change } = fixture(t, { recipe: 'cargo fmt --all -- --check' });
  const reading = change('libs/dep/tests/extra.rs');
  const omits = narrow => omittedReads(project, { root, commit: 'HEAD', crate: CRATE, narrow });
  const both = ['extra', 'reads'].map(name => ({ path: `libs/dep/tests/${name}.rs`, by: 'cargo fmt --all' }));
  const without = list => list.filter(path => !path.startsWith('libs/dep/tests/'));
  assert.deepEqual(omits(reading.narrow), []);
  assert.deepEqual(omits({ ...reading.narrow, paths: without(reading.narrow.paths) }), both);
  assert.deepEqual(omits({ ...reading.narrow, globs: without(reading.narrow.globs) }), both);
  assert.match(narrowLine('app', { ...reading, omits: both }, CRATE), /OMITS 2 files this gate reads \(tests\/extra\.rs, tests\/reads\.rs; cargo fmt --all\), so this narrowed key is unsound for it \| decides nothing$/);
});

test('the knob has no on, and a missing narrowed key is one line with its cause', () => {
  assert.equal(narrowMode({}), 'shadow');
  assert.equal(narrowMode({ GATE_READ_NARROW: 'off' }), 'off');
  assert.equal(narrowMode({ GATE_READ_NARROW: 'on' }), 'shadow');
  assert.equal(narrowLine('app', { why: 'no brit\nmore' }), '[gate] app read-narrow (shadow): no reading (no brit)');
});
