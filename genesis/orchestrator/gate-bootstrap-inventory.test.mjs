import { spawnSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, readFileSync, realpathSync, writeFileSync, chmodSync, renameSync, rmSync, statSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { bootstrapInventoryAt } from './gate-bootstrap-inventory.mjs';
import { isSiblingGovernancePath, SIBLING_REUSE_GOVERNANCE_PATHS } from './gate-governance-paths.mjs';
import { gitEnv, treeEntries } from './suite-inventory.mjs';

const SOURCE = fileURLToPath(new URL('../..', import.meta.url));
const MODULE = 'genesis/orchestrator/gate-bootstrap-inventory.mjs';
const DECLARATION = 'genesis/orchestrator/gate-bootstrap-inventory.json';
const RUNNER = 'genesis/orchestrator/gate-runner.mjs';
const STYLE = 'genesis/orchestrator/rust-style-build-env.sh';
const LK = 'pnpm-lock.yaml';
const POLICY = '.epr-meta/rust-style-policy.json';
const SIGNAL = 'ran-candidate-bootstrap';
const DECLARED = JSON.parse(readFileSync(join(SOURCE, DECLARATION), 'utf8'));
const PROJECT = JSON.parse(readFileSync(join(SOURCE, 'genesis/orchestrator/build-manifest.json'), 'utf8')).gate.projects.orchestrator;

function git(cwd, ...args) {
  const result = spawnSync('git', args, {
    cwd, encoding: 'utf8', env: {
      ...gitEnv(), GIT_AUTHOR_NAME: 'Bootstrap fixture', GIT_COMMITTER_NAME: 'Bootstrap fixture',
      GIT_AUTHOR_EMAIL: 'fixture@example.invalid', GIT_COMMITTER_EMAIL: 'fixture@example.invalid',
    },
  });
  assert.equal(result.status, 0, result.stderr || String(result.error));
  return result.stdout.trim();
}

function record(root, message) {
  git(root, 'add', '--', '.');
  git(root, 'commit', '-m', message);
  return git(root, 'rev-parse', 'HEAD');
}

function fixture(t, { old = false, nested = false } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'gate-bootstrap-test-'));
  t.after(() => rmSync(root, { force: true, recursive: true }));
  git(root, 'init', '-q');
  const head = git(SOURCE, 'rev-parse', 'HEAD');
  const tracked = treeEntries(SOURCE, head, gitEnv())
    .filter(row => row.type === 'blob'
      && (isSiblingGovernancePath(row.path) || row.path.split('/').at(-1) === 'build-manifest.json'
        || row.path.startsWith('elohim/ark/')));
  const files = new Map(tracked.map(({ path, mode }) => [path, mode]));
  for (const [path, { mode }] of Object.entries(DECLARED.programs)) files.set(path, mode);
  for (const path of Object.keys(DECLARED.data)) if (!files.has(path)) files.set(path, '100644');
  for (const path of [MODULE, DECLARATION]) {
    if (old) files.delete(path);
    else files.set(path, '100644');
  }
  for (const [path, mode] of files) {
    const target = resolve(root, path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, readFileSync(resolve(SOURCE, path)));
    chmodSync(target, mode === '100755' ? 0o755 : 0o644);
  }
  const module = join(root, 'elohim/brit');
  mkdirSync(module, { recursive: true });
  git(module, 'init', '-q');
  writeFileSync(join(module, 'build-manifest.json'), '{"pipeline":"fixture-brit"}\n');
  if (nested) {
    const child = join(module, 'nested');
    mkdirSync(child);
    git(child, 'init', '-q');
    writeFileSync(join(child, 'build-manifest.json'), '{"pipeline":"fixture-child"}\n');
    record(child, 'local nested pinned submodule manifest');
  }
  record(module, 'local pinned submodule manifest');
  const commit = record(root, 'real bootstrap sources and controls');
  return { root, commit };
}

test('the real orchestrator gate has a complete committed bootstrap and finite pnpm lookup declaration', t => {
  const { root, commit } = fixture(t);
  const reads = [];
  const capture = (bin, args, options) => {
    reads.push([bin, args]);
    return spawnSync(bin, args, { ...options, env: gitEnv() });
  };
  const covered = bootstrapInventoryAt(root, commit, { project: PROJECT, env: { GATE_TASK: 'on' }, run: capture });
  assert.deepEqual(covered.unresolved, []);
  assert.equal(covered.unavailable, false);
  assert.match(covered.digest, /^[0-9a-f]{64}$/);
  const names = new Set(covered.paths);
  for (const path of [
    RUNNER, 'genesis/orchestrator/gate-task.mjs', 'genesis/orchestrator/run-local-gate.sh', STYLE,
    'genesis/orchestrator/gate-tap.mjs', 'genesis/orchestrator/file-lock.mjs',
    'genesis/orchestrator/attested-list.mjs', 'genesis/orchestrator/enrich-sample.mjs',
    'genesis/agentic/bin/pool-lib.sh', 'genesis/orchestrator/scripts/build-note-epochs.json',
    '.claude/epr-meta/measures.yaml', 'genesis/agentic/pool-policy.json', POLICY,
    'genesis/docs/rust-style-guide.md', 'genesis/orchestrator/build-manifest.json', LK, MODULE,
    '.claude/hooks/held-tool-ensure.py', '.codex/hooks/held-tool-ensure.py',
    '.claude/settings.json', '.codex/hooks.json', 'genesis/agentic/bin/held-tool-watch',
  ]) assert.ok(names.has(path), path);
  assert.ok(covered.lookup.node.packages.every(pkg => pkg.integrity.startsWith('sha512-')));
  assert.deepEqual(covered.lookup.node.packages.map(pkg => pkg.entry), ['index.js', 'dist/index.js']);
  assert.ok(covered.inputs.some(([path, mode]) => path === 'elohim/brit' && mode === '160000'));
  assert.equal(covered.lookup.submodules.requiresPinnedManifestRead, true);
  assert.equal(covered.lookup.python.requiresLiveInterpreterAndSearchPathCheck, true);
  assert.equal(covered.lookup.python.cargoPreflightSupported, true);
  assert.ok(reads.every(([bin]) => bin === 'git'), 'discovery never invokes a gate or candidate interpreter');
  assert.ok(reads.some(([, args]) => args.includes('ls-tree')));
  t.diagnostic(`${covered.inputs.length} committed inputs, ${reads.length} local Git calls`);
});

test('a three-second batch read fits a gate but a short caller budget withholds coverage', t => {
  const { root, commit } = fixture(t);
  let batches = 0;
  const slowGit = (bin, args, options) => {
    if (args.includes('--batch')) {
      batches++;
      assert.equal(options.killSignal, 'SIGKILL');
      assert.ok(options.timeout > 0 && options.timeout <= 60_000);
      if (options.timeout < 3000) return { status: null, error: new Error('ETIMEDOUT') };
    }
    return spawnSync(bin, args, options);
  };
  const options = { project: PROJECT, spawn: slowGit };
  const gate = bootstrapInventoryAt(root, commit, options);
  assert.deepEqual(gate.unresolved, []);
  assert.ok(gate.digest);
  assert.ok(batches > 0);
  batches = 0;
  const short = bootstrapInventoryAt(root, commit, {
    ...options,
    run: (bin, args, opts) => slowGit(bin, args, { ...opts, timeout: Math.min(1500, opts.timeout) }),
  });
  assert.ok(short.unavailable);
  assert.ok(!short.digest);
  assert.match(short.unresolved.join(' '), /ETIMEDOUT/);
  assert.equal(batches, 1, 'the timed out read is not retried');
});

test('unrelated committed bytes are ignored, but a newly computed runner dispatch is unaudited', t => {
  const { root, commit } = fixture(t);
  const initial = bootstrapInventoryAt(root, commit, { project: PROJECT });
  assert.ok(initial.digest);
  writeFileSync(join(root, 'unrelated.txt'), 'safe extra data\n');
  const unrelated = record(root, 'unrelated');
  assert.equal(bootstrapInventoryAt(root, unrelated, { project: PROJECT }).digest, initial.digest);
  const file = join(root, RUNNER);
  writeFileSync(file, `${readFileSync(file, 'utf8')}\nthrow new Error('${SIGNAL}');\nawait import(process.env.EXTRA_BOOTSTRAP);\n`);
  const dynamic = record(root, 'new computed runner import');
  const result = bootstrapInventoryAt(root, dynamic, { project: PROJECT });
  assert.equal(result.digest, null);
  assert.ok(result.unresolved.some(reason => reason.includes(`unaudited bootstrap program: ${RUNNER}`)));
  assert.ok(result.unresolved.every(reason => !reason.includes(SIGNAL)));
  writeFileSync(file, `${readFileSync(file, 'utf8')}\nimport './gate-task';\n`);
  const extensionless = bootstrapInventoryAt(root, record(root, 'extensionless dispatch'), { project: PROJECT });
  assert.equal(extensionless.digest, null);
  assert.ok(extensionless.unresolved.includes(`unsupported bootstrap import in ${RUNNER}`));
});

test('the ark route inventories committed freshness inputs but does not attest their live mtimes', t => {
  const { root, commit } = fixture(t);
  const ark = 'elohim/ark/cli/src/main.rs';
  const options = { project: PROJECT, env: { GATE_TASK: 'on' } };
  const before = bootstrapInventoryAt(root, commit, options);
  assert.ok(before.digest);
  assert.ok(before.paths.includes(ark));
  assert.equal(before.lookup.ark.requiresLiveExecutableAndMtimeCheck, true);
  const file = join(root, ark);
  writeFileSync(file, `${readFileSync(file, 'utf8')}\n// a new ark input\n`);
  const after = bootstrapInventoryAt(root, record(root, 'ark tracked source changed'), options);
  assert.ok(after.digest);
  assert.notEqual(after.digest, before.digest);
  writeFileSync(join(root, '.family'), 'different-slot\n');
  const family = bootstrapInventoryAt(root, record(root, 'new Ark family override'), options);
  assert.equal(family.digest, null);
  assert.ok(family.paths.includes('.family'));
  assert.ok(family.unresolved.includes('committed bootstrap Ark family lookup: .family'));
  rmSync(join(root, '.family'));
  const route = join(root, 'elohim/ark');
  rmSync(route, { recursive: true });
  symlinkSync('/dev/null', route);
  const obstructed = bootstrapInventoryAt(root, record(root, 'ark freshness path replaced'), options);
  assert.equal(obstructed.digest, null);
  assert.ok(obstructed.paths.includes('elohim/ark'));
  assert.ok(obstructed.unresolved.includes('committed file obstructs the Ark freshness lookup'));
});

test('typed Cargo preflight is supported (python3 -I -S); Python interpreter overrides still withhold coverage', t => {
  const { root, commit } = fixture(t);
  const cargo = { ...PROJECT, run: { ...PROJECT.run, cargo: { workspace: 'elohim/ark/cli' } } };
  assert.ok(bootstrapInventoryAt(root, commit, { project: cargo, env: {} }).digest);
  const result = bootstrapInventoryAt(root, commit, {
    project: cargo, env: { PYTHON: '/override', PYTHONPYCACHEPREFIX: '/override/cache', PYTHONPATH: '/override/path' },
  });
  assert.equal(result.digest, null);
  assert.deepEqual(result.unresolved, [
    'bootstrap lookup override: PYTHON',
    'bootstrap lookup override: PYTHONPATH',
    'bootstrap lookup override: PYTHONPYCACHEPREFIX',
  ]);
  assert.deepEqual(result.cargoCwds, ['elohim/ark/cli']);
});

test('F3 H3: a committed cargo configuration or toolchain file along a cargo working directory withholds coverage', t => {
  const { root, commit } = fixture(t);
  const cargo = { ...PROJECT, run: { ...PROJECT.run, cargo: { workspace: 'elohim/ark/cli' } } };
  const at = (files, message, options = {}) => {
    for (const [path, text] of Object.entries(files)) {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      writeFileSync(join(root, path), text);
    }
    const id = record(root, message);
    for (const path of Object.keys(files)) rmSync(join(root, path), { force: true });
    return bootstrapInventoryAt(root, id, { project: cargo, env: {}, ...options });
  };
  for (const path of ['elohim/ark/cli/.cargo/config.toml', 'elohim/.cargo/config', 'elohim/ark/rust-toolchain.toml',
    'rust-toolchain']) {
    const found = at({ [path]: '[build]\n' }, `committed ${path}`);
    assert.equal(found.digest, null, path);
    assert.ok(found.unresolved.includes(`committed cargo lookup: ${path}`), `${path}: ${found.unresolved}`);
  }
  // A recipe contract's working directory (gate-recipe-key.mjs) is held the same way.
  const contracted = at({ 'genesis/orchestrator/.cargo/config.toml': '' }, 'shadow on a contract cwd',
    { cargoCwds: ['genesis/orchestrator'] });
  assert.ok(contracted.unresolved.includes('committed cargo lookup: genesis/orchestrator/.cargo/config.toml'));
  assert.deepEqual(contracted.cargoCwds, ['elohim/ark/cli', 'genesis/orchestrator']);
  // The audited root configuration (a pinned row) stays allowed.
  const clean = bootstrapInventoryAt(root, record(root, 'clean again'), { project: cargo, env: {} });
  assert.ok(clean.digest, clean.unresolved.join('; '));
});

test('F3 finding 4: cargo, rustc and rustup settings in the launch environment withhold coverage unless the runner sets them', t => {
  const { root, commit } = fixture(t);
  const cargo = { ...PROJECT, run: { ...PROJECT.run, cargo: { workspace: 'elohim/ark/cli', rustflags: '', env: { CARGO_BUILD_JOBS: '2' } } } };
  const read = env => bootstrapInventoryAt(root, commit, { project: cargo, env });
  // The device's homes and pool root, and what run-local-gate.sh sets itself or from the declared
  // environment (RUSTFLAGS, RUSTC_WRAPPER, CARGO_BUILD_JOBS here, RUSTUP_TOOLCHAIN from the policy).
  assert.ok(read({ CARGO_HOME: '/h', RUSTUP_HOME: '/r', CARGO_TARGET_POOL_ROOT: '/p', RUSTFLAGS: '--cfg x', RUSTC_WRAPPER: 'sccache',
    CARGO_BUILD_JOBS: '24', RUSTUP_TOOLCHAIN: 'nightly', CC: 'gcc' }).digest);
  for (const name of ['CARGO_BUILD_RUSTC_WRAPPER', 'RUSTC', 'RUSTDOC', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTDOCFLAGS',
    'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER', 'RUSTUP_DIST_SERVER', 'CARGO', 'CARGO_UNSTABLE_BUILD_STD', 'RUSTC_BOOTSTRAP']) {
    const found = read({ [name]: 'x' });
    assert.deepEqual(found.unresolved, [`bootstrap cargo setting in the launch environment: ${name}`], name);
  }
  // The hooks' and gate children's own RUSTUP_AUTO_INSTALL=0 is allowed at that value and no other.
  assert.equal(read({ RUSTUP_AUTO_INSTALL: '0' }).digest, read({}).digest);
  assert.deepEqual(read({ RUSTUP_AUTO_INSTALL: '1' }).unresolved, ['bootstrap cargo setting in the launch environment: RUSTUP_AUTO_INSTALL']);
  // RUSTFLAGS reaches cargo unchanged when the project declares no rustflags of its own.
  const inherited = { ...cargo, run: { ...cargo.run, cargo: { workspace: 'elohim/ark/cli' } } };
  assert.deepEqual(bootstrapInventoryAt(root, commit, { project: inherited, env: { RUSTFLAGS: '--cfg x' } }).unresolved,
    ['bootstrap cargo setting in the launch environment: RUSTFLAGS']);
  // A declared name outside the contract, and a declared environment with no toolchain pin.
  const declared = { ...cargo, run: { ...cargo.run, cargo: { workspace: 'elohim/ark/cli', env: { RUSTC_WORKSPACE_WRAPPER: 'w' } } } };
  assert.ok(bootstrapInventoryAt(root, commit, { project: declared, env: {} }).unresolved
    .includes('bootstrap declared cargo environment outside the contract: RUSTC_WORKSPACE_WRAPPER'));
  const policy = join(root, 'genesis/agentic/pool-policy.json');
  const text = readFileSync(policy, 'utf8');
  const parsed = JSON.parse(text);
  delete parsed.cargo_env_overrides['*'].RUSTUP_TOOLCHAIN;
  writeFileSync(policy, JSON.stringify(parsed, null, 2) + '\n');
  const unpinned = bootstrapInventoryAt(root, record(root, 'no toolchain pin'), { project: cargo, env: {} });
  assert.ok(unpinned.unresolved.includes('bootstrap declared cargo environment does not pin RUSTUP_TOOLCHAIN'), unpinned.unresolved.join('; '));
});

test('explicit default source projection retains the bootstrap key', t => {
  const { root, commit } = fixture(t);
  const read = env => bootstrapInventoryAt(root, commit, { project: PROJECT, env });
  const { digest } = read({});
  assert.ok(digest);
  for (const mode of ['on', ' on ', ' ']) {
    assert.equal(read({ GATE_SOURCE_VIEW: mode }).digest, digest);
  }
  for (const mode of ['off', 'shadow', 'unknown']) {
    const result = read({ GATE_SOURCE_VIEW: mode });
    assert.equal(result.digest, null);
    assert.deepEqual(result.unresolved, ['bootstrap lookup override: GATE_SOURCE_VIEW']);
  }
});

test('EPR_STORE and BIN_STORE, which select the bin store a device-epr read resolves, withhold coverage', t => {
  const { root, commit } = fixture(t);
  assert.ok(bootstrapInventoryAt(root, commit, { project: PROJECT, env: {} }).digest);
  for (const name of ['EPR_STORE', 'BIN_STORE']) {
    const result = bootstrapInventoryAt(root, commit, { project: PROJECT, env: { [name]: '/elsewhere/store' } });
    assert.equal(result.digest, null, name);
    assert.deepEqual(result.unresolved, [`bootstrap lookup override: ${name}`]);
  }
});

test("a carried run's private empty bytecode prefix with writes off is the one accepted Python setting form", t => {
  const { root, commit } = fixture(t);
  const scratch = realpathSync(mkdtempSync(join(tmpdir(), 'bootstrap-pycache-')));
  t.after(() => rmSync(scratch, { recursive: true, force: true }));
  // The reader refuses a prefix under a directory that others can write to, so such a TMPDIR would fail the accepted
  // cases below as if the reader were wrong.
  for (let dir = dirname(scratch); ; dir = dirname(dir)) {
    const { mode } = statSync(dir);
    assert.ok(!(mode & 0o022) || (mode & 0o1000),
      `this test needs a TMPDIR that others cannot write to: ${dir} has mode ${(mode & 0o7777).toString(8)} (chmod go-w it, or use another)`);
    if (dir === dirname(dir)) break;
  }
  const make = (name, mode) => { const dir = join(scratch, name); mkdirSync(dir, { recursive: true }); chmodSync(dir, mode); return dir; };
  const own = make('own', 0o700);
  const shared = make('shared', 0o755);
  const sticky = make('sticky', 0o1700);
  const full = make('full', 0o700);
  writeFileSync(join(full, 'x.cpython-312.pyc'), '\0');
  const file = join(scratch, 'file');
  writeFileSync(file, '');
  chmodSync(file, 0o700);
  symlinkSync(own, join(scratch, 'link'));
  const open = make('open', 0o777);
  const underOpen = make('open/prefix', 0o700);
  const stickyOpen = make('sticky-open', 0o1777);
  const underSticky = make('sticky-open/prefix', 0o700);
  const checkout = make('checkout', 0o755);
  mkdirSync(join(checkout, '.git'));
  const underCheckout = make('checkout/prefix', 0o700);
  const inTree = join(root, 'prefix-in-tree');
  mkdirSync(inTree);
  chmodSync(inTree, 0o700);
  const carried = { GATE_RUN_KIND: 'carried', PYTHONDONTWRITEBYTECODE: '1' };
  const read = env => bootstrapInventoryAt(root, commit, { project: PROJECT, env }).unresolved
    .filter(row => row.startsWith('bootstrap lookup override'));
  assert.deepEqual(read({ ...carried, PYTHONPYCACHEPREFIX: own }), []);
  assert.deepEqual(read({ ...carried, PYTHONPYCACHEPREFIX: underSticky }), [], 'a sticky world-writable ancestor (/tmp) is safe');
  assert.deepEqual(read({ PYTHONDONTWRITEBYTECODE: '1' }), [], 'R7: writes off alone changes no lookup');
  assert.deepEqual(read({ PYTHONDONTWRITEBYTECODE: '0' }), ['bootstrap lookup override: PYTHONDONTWRITEBYTECODE']);
  const row = ['bootstrap lookup override: PYTHONPYCACHEPREFIX'];
  for (const [label, env] of [
    ['ordinary run', { PYTHONDONTWRITEBYTECODE: '1', PYTHONPYCACHEPREFIX: own }],
    ['another run kind', { ...carried, GATE_RUN_KIND: 'local', PYTHONPYCACHEPREFIX: own }],
    ['writes on', { GATE_RUN_KIND: 'carried', PYTHONPYCACHEPREFIX: own }],
    ['inside the evaluated checkout', { ...carried, PYTHONPYCACHEPREFIX: realpathSync(inTree) }],
    ['inside another Git checkout', { ...carried, PYTHONPYCACHEPREFIX: underCheckout }],
    ['group- or other-writable ancestor', { ...carried, PYTHONPYCACHEPREFIX: underOpen }],
    ['relative', { ...carried, PYTHONPYCACHEPREFIX: 'own' }],
    ['symlink component', { ...carried, PYTHONPYCACHEPREFIX: join(scratch, 'link') }],
    ['trailing slash', { ...carried, PYTHONPYCACHEPREFIX: `${own}/` }],
    ['dot segment', { ...carried, PYTHONPYCACHEPREFIX: `${own}/.` }],
    ['mode 0755', { ...carried, PYTHONPYCACHEPREFIX: shared }],
    ['sticky bit', { ...carried, PYTHONPYCACHEPREFIX: sticky }],
    ['not empty', { ...carried, PYTHONPYCACHEPREFIX: full }],
    ['not a directory', { ...carried, PYTHONPYCACHEPREFIX: file }],
    ['missing', { ...carried, PYTHONPYCACHEPREFIX: join(own, 'absent') }],
  ]) {
    assert.deepEqual(read(env), row, label);
  }
  assert.deepEqual(read({ ...carried, PYTHONPYCACHEPREFIX: own, PYTHONPATH: own }),
    ['bootstrap lookup override: PYTHONPATH'], 'every other PYTHON* setting still refuses');
});

test('committed Python resolver obstructions are reported without running their payloads', t => {
  const { root, commit } = fixture(t);
  const options = { project: PROJECT };
  assert.ok(bootstrapInventoryAt(root, commit, options).digest);
  for (const [path, symlink] of [
    ['genesis/agentic/bin/functools.py', false],
    ['.claude/scripts/_observation/__init__.py', false],
    ['.claude/scripts/_lib/deadline.abi3.so', false],
    ['.claude/hooks/_lib', true],
    ['.codex/hooks/json/__init__.pyc', false],
    ['sitecustomize.py', false],
  ]) {
    const file = join(root, path);
    mkdirSync(dirname(file), { recursive: true });
    if (symlink) symlinkSync('/dev/null', file);
    else writeFileSync(file, `raise Exception('${SIGNAL}')\n`);
    const candidate = bootstrapInventoryAt(root, record(root, `committed Python lookup at ${path}`), options);
    assert.equal(candidate.digest, null);
    assert.ok(candidate.paths.includes(path));
    assert.ok(candidate.unresolved.includes(`committed bootstrap Python lookup: ${path}`));
    assert.ok(candidate.unresolved.every(reason => !reason.includes(SIGNAL)));
    rmSync(file);
  }
  const pinned = join(root, 'an_import_candidate');
  mkdirSync(pinned);
  git(pinned, 'init', '-q');
  writeFileSync(join(pinned, '__init__.py'), `raise Exception('${SIGNAL}')\n`);
  record(pinned, 'import candidate package inside a pin');
  const candidate = bootstrapInventoryAt(root, record(root, 'pin a module on the Python path'), options);
  assert.equal(candidate.digest, null);
  assert.ok(candidate.paths.includes('an_import_candidate/__init__.py'));
  assert.ok(candidate.unresolved.includes('committed bootstrap Python lookup: an_import_candidate/__init__.py'));
});

test('edited launcher hook bytes withhold the committed bootstrap scope', t => {
  const { root, commit } = fixture(t);
  const options = { project: PROJECT };
  const original = bootstrapInventoryAt(root, commit, options);
  assert.ok(original.digest);
  const path = '.codex/hooks/held-tool-ensure.py';
  const file = join(root, path);
  writeFileSync(file, `${readFileSync(file, 'utf8')}\nimport another_helper\n`);
  const candidate = bootstrapInventoryAt(root, record(root, 'change active launcher hook'), options);
  assert.equal(candidate.digest, null);
  assert.ok(candidate.unresolved.some(reason => reason.startsWith(`unaudited bootstrap program: ${path}`)));
});

test('older commits, unreadable blobs, file modes and interpreter injection are refused independently', t => {
  const old = fixture(t, { old: true });
  assert.equal(bootstrapInventoryAt(old.root, old.commit, { project: PROJECT }).digest, null);

  const { root, commit } = fixture(t);
  const clean = bootstrapInventoryAt(root, commit, { project: PROJECT });
  assert.ok(clean.digest);
  const override = bootstrapInventoryAt(root, commit, {
    project: PROJECT,
    env: { BASH_ENV: 'secret-value', JUST_DOTENV_COMMAND: 'unapproved-command', NODE_OPTIONS: 'private-option' },
  });
  assert.equal(override.digest, null);
  assert.deepEqual(override.unresolved, [
    'bootstrap lookup override: BASH_ENV',
    'bootstrap lookup override: JUST_DOTENV_COMMAND',
    'bootstrap lookup override: NODE_OPTIONS',
  ]);

  const helper = join(root, STYLE);
  chmodSync(helper, 0o755);
  const alteredMode = record(root, 'source helper mode changed');
  const mode = bootstrapInventoryAt(root, alteredMode, { project: PROJECT });
  assert.equal(mode.digest, null);
  assert.ok(mode.unresolved.some(reason => reason.includes(`unaudited bootstrap program: ${STYLE}`)));

  rmSync(helper);
  symlinkSync('/dev/null', helper);
  const symlink = record(root, 'source helper became symlink');
  const unreadable = bootstrapInventoryAt(root, symlink, { project: PROJECT });
  assert.equal(unreadable.digest, null);
  assert.ok(unreadable.unresolved.includes(`missing or non-regular bootstrap input: ${STYLE}`));

  const original = git(root, 'rev-parse', `${commit}:${STYLE}`);
  rmSync(join(root, '.git/objects', original.slice(0, 2), original.slice(2)));
  const missing = bootstrapInventoryAt(root, commit, { project: PROJECT });
  assert.equal(missing.digest, null);
  assert.ok(missing.unresolved.includes(`unreadable bootstrap blob: ${STYLE}`));
});

test('the historical lock binding is enforced and policy changes cannot introduce an undeclared input', t => {
  const { root, commit } = fixture(t);
  assert.ok(bootstrapInventoryAt(root, commit, { project: PROJECT }).digest);
  const lock = join(root, LK);
  writeFileSync(lock, readFileSync(lock, 'utf8').replace(DECLARED.lookup.node.packages[0].integrity, 'sha512-forged'));
  const changedLock = record(root, 'change lock package integrity');
  const state = bootstrapInventoryAt(root, changedLock, { project: PROJECT });
  assert.equal(state.digest, null);
  assert.ok(state.unresolved.some(reason => reason.includes(`unaudited bootstrap program: ${LK}`)));

  const file = join(root, POLICY);
  const policy = JSON.parse(readFileSync(file));
  policy.discipline.guide.path = 'not-a-declared-bootstrap-input.md';
  writeFileSync(file, JSON.stringify(policy));
  const changedPolicy = record(root, 'change style policy lookup');
  const result = bootstrapInventoryAt(root, changedPolicy, { project: PROJECT });
  assert.equal(result.digest, null);
  assert.ok(result.unresolved.includes('Rust style policy has an undeclared discipline input'));

  const poolFile = join(root, 'genesis/agentic/pool-policy.json');
  const pool = JSON.parse(readFileSync(poolFile));
  pool.cargo_env_overrides.orchestrator = { PATH: 'unsafe' };
  writeFileSync(poolFile, JSON.stringify(pool));
  const overridden = bootstrapInventoryAt(root, record(root, 'inject a policy lookup'), { project: PROJECT });
  assert.equal(overridden.digest, null);
  assert.ok(overridden.unresolved.includes('bootstrap lookup override in declared cargo environment: PATH'));
});

test('a committed gitlink without its local pinned manifest store withholds bootstrap coverage', t => {
  const { root, commit } = fixture(t, { nested: true });
  const options = { project: PROJECT };
  const same = bootstrapInventoryAt(root, commit, options).digest;
  assert.ok(same);
  // The outer checkout may hold the same pin for a different consumer (rakia's brit).
  renameSync(join(root, 'elohim/brit/nested'), join(root, 'nested'));
  assert.equal(bootstrapInventoryAt(root, commit, options).digest, same);
  rmSync(join(root, 'nested/.git'), { recursive: true });
  const unavailable = bootstrapInventoryAt(root, commit, options);
  assert.equal(unavailable.digest, null);
  assert.ok(unavailable.unresolved.some(reason => reason.includes('pinned manifests unreadable:') && reason.includes('nested')));
});

test('committed package shadows, symlink parents and store replacements withhold bootstrap coverage', t => {
  const { root, commit } = fixture(t);
  const options = { project: PROJECT };
  assert.ok(bootstrapInventoryAt(root, commit, options).digest);
  for (const [path, lookup, symlink] of [
    ['genesis/orchestrator/node_modules/picomatch/index.js', 'genesis/orchestrator/node_modules/picomatch', false],
    ['genesis/node_modules', 'genesis/node_modules/picomatch', true],
    ['node_modules/.pnpm/yaml@2.8.3/node_modules/yaml/dist/index.js', 'node_modules/.pnpm', false],
  ]) {
    const file = join(root, path);
    mkdirSync(dirname(file), { recursive: true });
    if (symlink) symlinkSync('/dev/null', file);
    else writeFileSync(file, `throw new Error('${SIGNAL}');\n`);
    git(root, 'add', '-f', '--', path);
    const current = record(root, `committed package lookup at ${path}`);
    const inventory = bootstrapInventoryAt(root, current, options);
    assert.equal(inventory.digest, null);
    assert.ok(inventory.paths.includes(path));
    assert.ok(inventory.unresolved.includes(`committed bootstrap package lookup: ${lookup}`));
    assert.ok(inventory.unresolved.every(reason => !reason.includes(SIGNAL)));
  }
});

test('F3b refuses package-name file shadows in both suites', t => {
  const { root } = fixture(t);
  const path = 'genesis/orchestrator/scripts/node_modules/ajv.js';
  mkdirSync(dirname(join(root, path)), { recursive: true });
  writeFileSync(join(root, path), 'throw Error()');
  git(root, 'add', '-f', '--', path);
  const commit = record(root, 'nested package shadow');
  for (const name of ['orchestrator', 'orchestrator-tree']) {
    const project = { name, dir: 'genesis/orchestrator', run: { kind: 'just', recipe: name === 'orchestrator' ? 'gate' : 'gate-tree' } };
    const inventory = bootstrapInventoryAt(root, commit, { project });
    assert.equal(inventory.digest, null);
    assert.ok(inventory.unresolved.includes('committed suite package lookup: ' + path));
  }
});

test('F3b holds the tree launcher to all tsx search paths and the Groovy package link', t => {
  const { root } = fixture(t);
  const project = { name: 'orchestrator-tree', dir: 'genesis/orchestrator', run: { kind: 'just', recipe: 'gate-tree' } };
  for (const target of ['node_modules/tsx', 'genesis/node_modules/tsx', 'genesis/orchestrator/node_modules/tsx',
    'genesis/orchestrator/node_modules/npm-groovy-lint']) {
    const path = target + '/package.json';
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), '{}');
    git(root, 'add', '-f', '--', path);
    const commit = record(root, 'shadow ' + target);
    const inventory = bootstrapInventoryAt(root, commit, { project });
    assert.equal(inventory.digest, null);
    assert.ok(inventory.paths.includes(path));
    assert.ok(inventory.unresolved.includes('committed bootstrap package lookup: ' + target));
    assert.ok(!bootstrapInventoryAt(root, commit, { project: PROJECT }).paths.includes(path));
  }
});

test('the rules split by kind class every tracked path as one walk of the list does', () => {
  const walked = path => SIBLING_REUSE_GOVERNANCE_PATHS.some(rule => {
    if (rule.endsWith('/**')) return path.startsWith(rule.slice(0, -2));
    const [before, after] = rule.split('*');
    return after === undefined ? path === rule : path.startsWith(before) && path.endsWith(after);
  });
  const tracked = treeEntries(SOURCE, git(SOURCE, 'rev-parse', 'HEAD'), gitEnv()).map(row => row.path);
  const rules = SIBLING_REUSE_GOVERNANCE_PATHS.map(rule => rule.replace('/**', '/new/file').replace('*', 'new'));
  assert.ok(rules.every(isSiblingGovernancePath));
  for (const path of [...tracked, ...rules]) {
    for (const near of [path, `${path}x`, `x${path}`, `${path}/x`, dirname(path), `${dirname(path)}/`]) {
      assert.equal(isSiblingGovernancePath(near), walked(near), near);
    }
  }
});

test('a directory in place of a looked-up file, and a file in place of a parent, are both named', t => {
  const { root } = fixture(t);
  const cargo = { ...PROJECT, run: { ...PROJECT.run, cargo: { workspace: 'elohim/ark/cli' } } };
  const plant = path => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), 'x');
    git(root, 'add', '-f', '--', path);
    const found = bootstrapInventoryAt(root, record(root, `plant ${path}`), { project: cargo });
    rmSync(join(root, path));
    assert.equal(found.digest, null, path);
    assert.ok(found.paths.includes(path), path);
    return found.unresolved;
  };
  for (const path of ['elohim/ark/cli/rust-toolchain.toml/deep/file', 'elohim/.cargo/config/file']) {
    assert.ok(plant(path).includes(`committed cargo lookup: ${path}`), path);
  }
  assert.ok(plant('elohim/ark/.cargo').includes('committed cargo configuration directory is not a directory: elohim/ark/.cargo'));
  for (const path of ['genesis/orchestrator/node_modules', 'genesis/orchestrator/node_modules/picomatch']) {
    assert.ok(plant(path).includes('committed bootstrap package lookup: genesis/orchestrator/node_modules/picomatch'), path);
  }
});

test('a failed read is never kept, within an inventory or after it', t => {
  const { root } = fixture(t, { nested: true });
  // Two pins in one folder, so the questions about that folder come up twice.
  const second = join(root, 'elohim/second');
  mkdirSync(second);
  git(second, 'init', '-q');
  writeFileSync(join(second, 'build-manifest.json'), '{"pipeline":"fixture-second"}\n');
  record(second, 'a second pin');
  const commit = record(root, 'pin it');
  const clean = bootstrapInventoryAt(root, commit, { project: PROJECT });
  assert.ok(clean.digest);
  const asked = [];
  const seen = failing => {
    asked.length = 0;
    return bootstrapInventoryAt(root, commit, { project: PROJECT, spawn: (bin, args, options) => {
      const question = `${args.find(arg => !arg.startsWith('-') && arg !== root)} ${options.cwd ?? ''}`;
      asked.push(question);
      if (failing(question, asked.length)) return { status: null, stdout: '', error: new Error('cut') };
      return spawnSync(bin, args, options);
    } });
  };
  assert.deepEqual(seen(() => false), clean);
  const total = asked.length;
  const folders = asked.filter(question => question === `worktree ${root}`).length;
  assert.equal(folders, 1, 'one traversal asks for the main worktree once');
  let refused = 0;
  for (let at = 1; at <= total; at++) {
    const cut = seen((_, number) => number === at);
    // The search for a store goes on past one place that does not answer. Any other cut read refuses.
    if (cut.digest) assert.deepEqual(cut, clean);
    else refused++;
  }
  assert.deepEqual(bootstrapInventoryAt(root, commit, { project: PROJECT }), clean);
  assert.ok(refused >= asked.filter(question => /^(ls-tree|rev-parse) /.test(question)).length, `${refused} of ${total}`);
  let first = true;
  seen(question => question === `worktree ${root}` && first && !(first = false));
  assert.equal(asked.filter(question => question === `worktree ${root}`).length, 2, 'a failed answer is asked again');
});
