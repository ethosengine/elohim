// The declared recipe contracts of the native gates (eprfs, its live corpus, storage, Doorway and
// steward-node): each is covered as declared, and every departure withholds coverage.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { execRootExpectation } from './gate-evidence.mjs';
import { join } from 'node:path';
import { contractTextRows, gateMachineryInventoryAt } from './gate-recipe-key.mjs';
import { JUST, skip, PATH, env, git, commitFiles, execRootFixture } from './gate-recipe-fixtures.mjs';

// ---------------------------------------------------------------- F3 H3: eprfs under its recipe contract

const EPRFS_SCRIPT = 'genesis/orchestrator/gate-eprfs.sh';
const EPRFS_DECLARED = JSON.parse(readFileSync(join(import.meta.dirname, 'gate-bootstrap-inventory.json'), 'utf8')).recipes;

function eprfsProject(root, commit) {
  const manifest = JSON.parse(git(root, ['show', `${commit}:elohim/eprfs/build-manifest.json`]));
  return { name: 'eprfs', manifestPath: 'elohim/eprfs/build-manifest.json', ...manifest.gate.projects.eprfs };
}

test('F3 H3: eprfs is covered by its recipe contract, with its cargo working directory', { skip }, t => {
  const { root, base } = execRootFixture(t);
  const project = eprfsProject(root, base);
  const inventory = gateMachineryInventoryAt(root, base, '_gate-eprfs', { env, project });
  assert.match(inventory.digest || '', /^[0-9a-f]{64}$/, inventory.unresolved.join('; '));
  assert.deepEqual(inventory.cargoCwds, ['elohim/eprfs']);
  for (const path of [EPRFS_SCRIPT, 'genesis/orchestrator/eprfs-ingest.sh', 'genesis/orchestrator/eprfs-produce.sh',
    'scripts/ci/publish_eprfs.py', 'genesis/orchestrator/gate-steps.sh', 'genesis/orchestrator/cargo-lint.mjs',
    'genesis/orchestrator/c-baseline.mjs', 'genesis/orchestrator/device-epr.mjs']) {
    assert.ok(inventory.programs.inputs.some(([row]) => row === path), path);
  }
  // The real expectation for a candidate that changes only source: E's rows and the cargo cwds.
  git(root, ['switch', '-qc', 'candidate']);
  const candidate = commitFiles(root, { 'elohim/eprfs/epr-cli/src/lib.rs': '// candidate source\n' }, 'candidate source only');
  const answer = execRootExpectation({ root, execRoot: base, commit: candidate, project: 'eprfs', env });
  assert.equal(answer.ok, true, answer.why);
  assert.deepEqual(answer.trusted.lookups.cargo.cwds, ['elohim/eprfs']);
  assert.deepEqual(answer.candidate.lookups.cargo.audited, ['.cargo/config.toml']);
});

test('F3 H3: every departure from the eprfs contract withholds coverage', { skip }, t => {
  const { root, base } = execRootFixture(t);
  const project = eprfsProject(root, base);
  const read = (commit, options = {}) => gateMachineryInventoryAt(root, commit, options.recipe || '_gate-eprfs',
    { env, project, ...options });
  const at = (files, message) => {
    git(root, ['switch', '-q', '--detach', base]);
    return commitFiles(root, files, message);
  };
  const original = name => git(root, ['show', `${base}:${name}`]) + '\n';
  // A one-byte edit to the script, or to a program it runs.
  for (const path of [EPRFS_SCRIPT, 'genesis/orchestrator/eprfs-ingest.sh', 'scripts/ci/publish_eprfs.py']) {
    const edited = read(at({ [path]: original(path) + '#' }, `edit ${path}`));
    assert.equal(edited.digest, null, path);
    assert.ok(edited.unresolved.includes('unreviewed program lookups: ' + path), `${path}: ${edited.unresolved}`);
  }
  // An extra argument on the bound line: the line no longer binds, and bash is an unresolved command.
  const justfile = original('justfile');
  const extra = read(at({ justfile: justfile.replace('bash genesis/orchestrator/gate-eprfs.sh\n', 'bash genesis/orchestrator/gate-eprfs.sh --x\n') }, 'extra argv'));
  assert.ok(extra.unresolved.includes('_gate-eprfs: unresolved command bash'), extra.unresolved.join('; '));
  // The same line in a recipe the contract does not name does not bind there.
  const foreignLine = at({ justfile: `${justfile}\n_gate-other:\n    bash genesis/orchestrator/gate-eprfs.sh\n` }, 'another recipe');
  assert.ok(read(foreignLine, { recipe: '_gate-other' }).unresolved.includes('_gate-other: unresolved command bash'));
  // Another project dispatching the bound recipe.
  const foreign = read(base, { project: { ...project, name: 'eprfs-live-corpus' } });
  assert.ok(foreign.unresolved.includes('recipe contract dispatched outside its binding: _gate-eprfs'), foreign.unresolved.join('; '));
  // An omitted (missing) child.
  git(root, ['switch', '-q', '--detach', base]);
  git(root, ['rm', '-q', 'genesis/orchestrator/eprfs-ingest.sh']);
  git(root, ['commit', '-q', '--no-verify', '-m', 'child removed']);
  const missing = read(git(root, ['rev-parse', 'HEAD']));
  assert.ok(missing.unresolved.includes('unreadable or non-regular program genesis/orchestrator/eprfs-ingest.sh'), missing.unresolved.join('; '));
  // A refused environment variable.
  for (const name of ['GATE_CARGO_PACKAGES', 'EPR_PRODUCER_BIN', 'CARGO_REGISTRIES_ELOHIM_INDEX']) {
    const refused = read(base, { env: { ...env, [name]: 'x' } });
    assert.ok(refused.unresolved.includes('recipe contract lookup override: ' + name), name);
  }
  // A committed cargo configuration shadow on the contract's working directory.
  const shadow = read(at({ 'elohim/eprfs/.cargo/config.toml': '[build]\nrustc-wrapper = "x"\n' }, 'committed shadow'));
  assert.ok(shadow.unresolved.includes('committed cargo lookup: elohim/eprfs/.cargo/config.toml'), shadow.unresolved.join('; '));
});

test('F3b: live corpus accepts docs changes but refuses a changed driver or Cargo lookup', { skip }, t => {
  const { root, base } = execRootFixture(t);
  const project = 'eprfs-live-corpus';
  const script = 'genesis/orchestrator/gate-eprfs-live-corpus.sh';
  const expect = commit => execRootExpectation({ root, execRoot: base, commit, project, env });
  const docs = commitFiles(root, { 'genesis/docs/example.md': 'Updated docs\n' }, 'docs only');
  const result = expect(docs);
  assert.equal(result.ok, true, result.why);
  for (const name of ['CDPATH', 'GREP_OPTIONS', 'GATE_CARGO_PACKAGES']) {
    const override = execRootExpectation({ root, execRoot: base, commit: docs, project,
      env: { ...env, [name]: 'override' } });
    assert.equal(override.ok, false, name);
    assert.match(override.why, new RegExp(name));
  }
  assert.deepEqual(result.trusted.lookups.cargo.cwds, ['elohim/eprfs']);
  assert.deepEqual(result.candidate.lookups.cargo.audited, ['.cargo/config.toml']);
  const line = 'bash ' + script;
  const justfile = git(root, ['show', base + ':justfile']) + '\n';
  for (const [path, text] of [
    [script, git(root, ['show', base + ':' + script]) + '\n# changed\n'],
    ['justfile', justfile.replace(line, line + ' --extra')],
    ['elohim/eprfs/.cargo/config.toml', '[build]\njobs = 1\n'],
  ]) {
    git(root, ['switch', '-q', '--detach', base]);
    const answer = expect(commitFiles(root, { [path]: text }, 'change ' + path));
    assert.equal(answer.ok, false, path);
  }
});

test('F3b: the live corpus driver stops on a missing workspace or a failed test log', { skip }, t => {
  const { root } = execRootFixture(t);
  const run = () => spawnSync('bash', ['genesis/orchestrator/gate-eprfs-live-corpus.sh'], {
    cwd: root, encoding: 'utf8', env: { ...env, PATH: root + ':' + env.PATH },
  });
  const tool = (name, body) => writeFileSync(join(root, name), '#!/bin/sh\n' + body + '\n', { mode: 0o755 });
  tool('cargo', 'echo "test live_corpus_example ... ok"');
  assert.equal(run().status, 0);
  tool('tee', 'cat > "$1"\ncat "$1"\nexit 7');
  assert.equal(run().status, 7);
  rmSync(join(root, 'elohim/eprfs'), { recursive: true });
  assert.equal(run().status, 1);
});

test('F3b: storage admits source only and holds its driver, image checker and Cargo profile', { skip }, t => {
  const { root, base: fixture } = execRootFixture(t);
  const project = 'elohim-storage';
  const dir = 'elohim/elohim-storage';
  const config = dir + '/.cargo/config.toml';
  const driver = 'genesis/orchestrator/gate-elohim-storage.sh';
  const checker = 'scripts/ci/check-image-include-targets.py';
  const manifest = 'elohim/holochain/build-manifest.json';
  git(root, ['switch', '-qc', 'storage', fixture]);
  const base = commitFiles(root, {
    [config]: readFileSync(join(import.meta.dirname, '../..', config), 'utf8'),
    [dir + '/Cargo.toml']: '[package]\nname = "elohim-storage"\nversion = "0.1.0"\n',
  }, 'storage profile and workspace');
  const expect = (commit, extra = {}) => execRootExpectation({ root, execRoot: base, commit, project, env: { ...env, ...extra } });
  const change = commitFiles(root, { [dir + '/src/lib.rs']: '// candidate\n' }, 'storage source only');
  const result = expect(change);
  assert.equal(result.ok, true, result.why);
  for (const side of [result.trusted, result.candidate]) {
    assert.deepEqual(side.lookups.cargo.cwds, [dir]);
    assert.deepEqual(side.lookups.cargo.audited, ['.cargo/config.toml', config]);
  }
  for (const name of ['CDPATH', 'GLOBIGNORE', 'BASH_ENV', 'CARGO_TARGET_DIR_OVERRIDE']) {
    const answer = expect(change, { [name]: 'override' });
    assert.equal(answer.ok, false, name);
  }
  const original = path => git(root, ['show', base + ':' + path]) + '\n';
  const spec = JSON.parse(original(manifest));
  const cargo = spec.gate.projects[project].run.cargo;
  assert.equal(cargo.env.CARGO_BUILD_JOBS, '1');
  assert.equal(cargo.rustflags, '--cfg getrandom_backend="custom"');
  cargo.env.CARGO_BUILD_JOBS = '2';
  for (const [path, text] of [
    [driver, original(driver) + '# changed\n'],
    [checker, original(checker) + '# changed\n'],
    [manifest, JSON.stringify(spec)],
    ['justfile', original('justfile').replace('bash ' + driver, 'bash ' + driver + ' --extra')],
    [config, original(config) + '[build]\nrustc-wrapper = "changed"\n'],
    [dir + '/.cargo/config', '[build]\njobs = 2\n'],
    ['elohim/.cargo/config.toml', '[build]\njobs = 2\n'],
    [dir + '/rust-toolchain.toml', '[toolchain]\nchannel = "stable"\n'],
  ]) {
    git(root, ['switch', '-q', '--detach', base]);
    const answer = expect(commitFiles(root, { [path]: text }, 'change ' + path));
    assert.equal(answer.ok, false, path);
  }
});

test('F3b: storage matches the six standalone checks and keeps running after a failure', { skip }, t => {
  const { root } = execRootFixture(t);
  const dir = join(root, 'elohim/elohim-storage');
  const file = join(dir, 'justfile');
  mkdirSync(join(dir, 'migrations/2026-12-13-110000_first'), { recursive: true });
  mkdirSync(join(dir, 'src'));
  writeFileSync(file, readFileSync(join(import.meta.dirname, '../../elohim/elohim-storage/justfile')));
  writeFileSync(join(dir, 'Dockerfile'), 'FROM scratch AS builder\nFROM builder AS check\n');
  const { cargo } = JSON.parse(readFileSync(join(root, 'elohim/holochain/build-manifest.json'))).gate.projects['elohim-storage'].run;
  // Trace the compiler commands without a build. Run the real migration and image checks.
  for (const tool of ['cargo', 'node']) {
    writeFileSync(join(root, tool), [
      '#!/bin/sh',
      'printf "%s %s %s %s" "$0" "$PWD" "$CARGO_BUILD_JOBS" "$RUSTFLAGS"',
      'for arg do printf " <%s>" "$arg"; done',
      'echo',
      'if [ "$1" = fmt ]; then exit "$FMT_EXIT"; fi',
    ].join('\n'), { mode: 0o755 });
  }
  const run = (standalone, fmt = 0) => spawnSync(JUST, standalone
    ? ['--justfile', file, 'jobs_flag=', 'gate'] : ['_gate-elohim-storage'], {
    cwd: standalone ? dir : root, encoding: 'utf8',
    env: { PATH: root + ':' + PATH, ...cargo.env, RUSTFLAGS: cargo.rustflags, FMT_EXIT: String(fmt) },
  });
  const trace = result => result.stdout.replaceAll('../../genesis/', root + '/genesis/');
  const old = run(true);
  const current = run(false);
  assert.equal(old.status, 0, old.stderr);
  assert.equal(current.status, 0, current.stderr);
  assert.equal(trace(current), trace(old));
  assert.equal(current.stdout.match(/^gate-steps: running /gm)?.length, 6);
  mkdirSync(join(dir, 'migrations/2026-12-13-110000_second'));
  writeFileSync(join(dir, 'src/lib.rs'), 'const X: &str = include_str!("../missing.txt");\n');
  const failed = run(false, 7);
  assert.equal(failed.status, 7, failed.stderr);
  assert.match(failed.stderr, /duplicate diesel migration/);
  assert.match(failed.stderr, /MISSING in stage 'builder'/);
  assert.match(failed.stdout, /<test> <--no-fail-fast>/);
});

test('F3b: Doorway accepts source edits but holds the driver, argv and Cargo lookup', { skip }, t => {
  const { root, base: fixture } = execRootFixture(t);
  const project = 'doorway';
  const dir = 'doorway/doorway-service';
  const driver = 'genesis/orchestrator/gate-doorway.sh';
  const manifest = 'elohim/holochain/build-manifest.json';
  git(root, ['switch', '-qc', 'doorway', fixture]);
  const base = commitFiles(root, {
    [dir + '/justfile']: readFileSync(join(import.meta.dirname, '../../doorway/doorway-service/justfile'), 'utf8'),
    [dir + '/Cargo.toml']: '[package]\nname = "doorway"\nversion = "0.1.0"\n',
  }, 'doorway workspace');
  const expect = (commit, extra = {}) => execRootExpectation({ root, execRoot: base, commit, project, env: { ...env, ...extra } });
  const change = commitFiles(root, { [dir + '/src/lib.rs']: '// candidate\n' }, 'doorway source only');
  const result = expect(change);
  assert.equal(result.ok, true, result.why);
  for (const side of [result.trusted, result.candidate]) {
    assert.deepEqual(side.lookups.cargo.cwds, [dir]);
    assert.deepEqual(side.lookups.cargo.audited, ['.cargo/config.toml']);
    assert.ok(side.rows.some(([path]) => path === driver));
  }
  for (const name of ['CDPATH', 'BASH_ENV', 'CARGO_NET_OFFLINE']) {
    assert.equal(expect(change, { [name]: 'override' }).ok, false, name);
  }
  const original = path => git(root, ['show', base + ':' + path]) + '\n';
  const spec = JSON.parse(original(manifest));
  const cargo = spec.gate.projects.doorway.run.cargo;
  assert.equal(cargo.rustflags, '');
  cargo.rustflags = '-C opt-level=1';
  for (const [path, text] of [
    [driver, original(driver) + '# changed\n'],
    [manifest, JSON.stringify(spec)],
    ['justfile', original('justfile').replace('bash ' + driver, 'bash ' + driver + ' --extra')],
    [dir + '/.cargo/config.toml', '[build]\njobs = 1\n'],
    ['doorway/rust-toolchain', 'stable\n'],
  ]) {
    git(root, ['switch', '-q', '--detach', base]);
    const answer = expect(commitFiles(root, { [path]: text }, 'change ' + path));
    assert.equal(answer.ok, false, path);
  }
});

test('F3b: Doorway preserves its standalone nested test and runs schema after a failed unit test', { skip }, t => {
  const { root } = execRootFixture(t);
  const dir = join(root, 'doorway/doorway-service');
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'justfile'), readFileSync(join(import.meta.dirname, '../../doorway/doorway-service/justfile')));
  for (const tool of ['cargo', 'node']) {
    writeFileSync(join(root, tool), [
      '#!/bin/sh',
      'printf "%s %s [%s]" "$0" "$PWD" "$RUSTFLAGS"',
      'for arg do printf " <%s>" "$arg"; done',
      'echo',
      'if [ "$2" = --lib ]; then exit "$UNIT_EXIT"; fi',
    ].join('\n'), { mode: 0o755 });
  }
  const run = (standalone, unit) => spawnSync(JUST, [standalone ? 'gate' : '_gate-doorway'], {
    cwd: standalone ? dir : root, encoding: 'utf8',
    env: { PATH: root + ':' + PATH, RUSTFLAGS: '', UNIT_EXIT: String(unit) },
  });
  for (const exit of [0, 7]) {
    const old = run(true, exit);
    const current = run(false, exit);
    assert.equal(old.status, exit, old.stderr);
    assert.equal(current.status, exit, current.stderr);
    assert.equal(current.stdout, old.stdout.replaceAll('../../genesis/', root + '/genesis/'));
    assert.match(current.stdout, /<test> <--lib> <--bins>[\s\S]*<test> <--test> <schema_contract>/);
  }
});

// ---------------------------------------------------------------- F3b: steward-node under its recipe contract

const STEWARD_SCRIPT = 'genesis/orchestrator/gate-steward-node.sh';

function stewardProject(root, commit) {
  const manifest = JSON.parse(git(root, ['show', `${commit}:steward/device/build-manifest.json`]));
  return { name: 'steward-node', manifestPath: 'steward/device/build-manifest.json', ...manifest.gate.projects['steward-node'] };
}

// The fixture holds no crate source; the contract's working directory must be a committed directory.
function stewardFixture(t) {
  const { root, base: fixture } = execRootFixture(t);
  git(root, ['switch', '-qc', 'steward', fixture]);
  const base = commitFiles(root, { 'steward/node/Cargo.toml': '[package]\nname = "elohim-node"\nversion = "0.1.0"\n' },
    'steward-node crate manifest');
  return { root, base };
}

test('F3b: steward-node is covered by its recipe contract, with its cargo working directory', { skip }, t => {
  const { root, base } = stewardFixture(t);
  const project = stewardProject(root, base);
  assert.equal(project.run.kind, 'root-just');
  assert.equal(project.run.recipe, '_gate-steward-node');
  const inventory = gateMachineryInventoryAt(root, base, '_gate-steward-node', { env, project });
  assert.match(inventory.digest || '', /^[0-9a-f]{64}$/, inventory.unresolved.join('; '));
  assert.deepEqual(inventory.cargoCwds, ['steward/node']);
  for (const path of [STEWARD_SCRIPT, 'genesis/orchestrator/gate-steps.sh', 'genesis/orchestrator/cargo-lint.mjs']) {
    assert.ok(inventory.programs.inputs.some(([row]) => row === path), path);
  }
  // The real expectation for a candidate that changes only source: E's rows and the cargo cwds.
  git(root, ['switch', '-qc', 'candidate']);
  const candidate = commitFiles(root, { 'steward/node/src/lib.rs': '// candidate source\n' }, 'candidate source only');
  const answer = execRootExpectation({ root, execRoot: base, commit: candidate, project: 'steward-node', env });
  assert.equal(answer.ok, true, answer.why);
  assert.deepEqual(answer.trusted.lookups.cargo.cwds, ['steward/node']);
  assert.deepEqual(answer.candidate.lookups.cargo.audited, ['.cargo/config.toml']);
});

test('F3b: every departure from the steward-node contract withholds coverage', { skip }, t => {
  const { root, base } = stewardFixture(t);
  const project = stewardProject(root, base);
  const read = (commit, options = {}) => gateMachineryInventoryAt(root, commit, options.recipe || '_gate-steward-node',
    { env, project, ...options });
  const at = (files, message) => {
    git(root, ['switch', '-q', '--detach', base]);
    return commitFiles(root, files, message);
  };
  const original = name => git(root, ['show', `${base}:${name}`]) + '\n';
  // A one-byte edit to the script, or to a program it runs.
  for (const path of [STEWARD_SCRIPT, 'genesis/orchestrator/gate-steps.sh']) {
    const edited = read(at({ [path]: original(path) + '#' }, `edit ${path}`));
    assert.equal(edited.digest, null, path);
    assert.ok(edited.unresolved.includes('unreviewed program lookups: ' + path), `${path}: ${edited.unresolved}`);
  }
  // An extra argument on the bound line: the line no longer binds, and bash is an unresolved command.
  const justfile = original('justfile');
  const extra = read(at({ justfile: justfile.replace('bash genesis/orchestrator/gate-steward-node.sh\n', 'bash genesis/orchestrator/gate-steward-node.sh --x\n') }, 'extra argv'));
  assert.ok(extra.unresolved.includes('_gate-steward-node: unresolved command bash'), extra.unresolved.join('; '));
  // The same line in a recipe the contract does not name does not bind there.
  const foreignLine = at({ justfile: `${justfile}\n_gate-other:\n    bash genesis/orchestrator/gate-steward-node.sh\n` }, 'another recipe');
  assert.ok(read(foreignLine, { recipe: '_gate-other' }).unresolved.includes('_gate-other: unresolved command bash'));
  // Another project dispatching the bound recipe, or this project under its old in-crate kind.
  const foreign = read(base, { project: { ...project, name: 'eprfs' } });
  assert.ok(foreign.unresolved.includes('recipe contract dispatched outside its binding: _gate-steward-node'), foreign.unresolved.join('; '));
  const manifest = JSON.parse(original('steward/device/build-manifest.json'));
  manifest.gate.projects['steward-node'].run.kind = 'just';
  const kind = read(at({ 'steward/device/build-manifest.json': JSON.stringify(manifest, null, 2) + '\n' }, 'the old run kind'));
  assert.ok(kind.unresolved.includes('recipe contract dispatched outside its binding: _gate-steward-node'), kind.unresolved.join('; '));
  // An omitted (missing) child.
  git(root, ['switch', '-q', '--detach', base]);
  git(root, ['rm', '-q', 'genesis/orchestrator/cargo-lint.mjs']);
  git(root, ['commit', '-q', '--no-verify', '-m', 'child removed']);
  const missing = read(git(root, ['rev-parse', 'HEAD']));
  assert.ok(missing.unresolved.includes('unreadable or non-regular program genesis/orchestrator/cargo-lint.mjs'), missing.unresolved.join('; '));
  // A committed cargo configuration shadow on the contract's working directory.
  const shadow = read(at({ 'steward/node/.cargo/config.toml': '[build]\nrustc-wrapper = "x"\n' }, 'committed shadow'));
  assert.ok(shadow.unresolved.includes('committed cargo lookup: steward/node/.cargo/config.toml'), shadow.unresolved.join('; '));
});

test('F3 H3: the contract lint names a script run, a working directory, an operand or an import the contract omits', () => {
  const source = name => readFileSync(join(import.meta.dirname, '../..', name), 'utf8');
  for (const [path, contract] of Object.entries(EPRFS_DECLARED)) {
    assert.deepEqual(contractTextRows(path, contract, source(path)), [], path);
  }
  const gate = EPRFS_DECLARED[EPRFS_SCRIPT];
  const text = source(EPRFS_SCRIPT);
  assert.deepEqual(contractTextRows(EPRFS_SCRIPT, gate, `${text}\nbash "$repo/genesis/orchestrator/other.sh"\n`),
    [`recipe contract omits a program ${EPRFS_SCRIPT} runs: genesis/orchestrator/other.sh`]);
  assert.deepEqual(contractTextRows(EPRFS_SCRIPT, gate, `${text}\n(cd elohim/other && true)\n`),
    [`recipe contract omits a working directory of ${EPRFS_SCRIPT}: elohim/other`]);
  assert.deepEqual(contractTextRows(EPRFS_SCRIPT, gate, `${text}\ncargo build --config build.rustc-wrapper=x\n`),
    [`recipe contract script selects cargo configuration by operand: ${EPRFS_SCRIPT}`]);
  assert.deepEqual(contractTextRows(EPRFS_SCRIPT, gate, text.replace('"$repo/genesis/orchestrator/cargo-lint.mjs"', 'cargo-lint')),
    [`recipe contract names a program ${EPRFS_SCRIPT} does not run: genesis/orchestrator/cargo-lint.mjs`]);
  const py = 'scripts/ci/publish_eprfs.py';
  assert.deepEqual(contractTextRows(py, EPRFS_DECLARED[py], `import shadowed\n${source(py)}`),
    [`recipe contract omits an import of ${py}: shadowed`]);
});
