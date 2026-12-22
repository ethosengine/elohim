// A check never starts a toolchain download (backlog steward-device-arrival-open-items row 133).
// Every process that can start a rustup proxy carries RUSTUP_AUTO_INSTALL=0: the hooks, the gate
// children, the key reads and the standalone scripts. The proxies here are stubs that record the
// value they were started with. No real rustup runs.
import { after, test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { RUSTUP_GUARD, pinMissing } from './gate-rustup-guard.mjs';
import { gateChildEnv } from './gate-runner.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';
import { carryExecutionEnv, gateKeyMaterials, rustcHash } from './gate-evidence.mjs';
import { sourceStateEnv } from './gate-source-state.mjs';
import { loadMetadata } from './cargo-affected.mjs';
import { checkCargoDeny, checkCargoLocks } from './gate-preflight.mjs';
import { constructEnv, namedEnv } from './suite-env.mjs';
import { taskEnv } from './gate-task.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, '../..');
const NAME = 'RUSTUP_AUTO_INSTALL';
const PIN = '1.100.0';
const scratch = mkdtempSync(join(tmpdir(), 'rustup-guard-'));
after(() => rmSync(scratch, { recursive: true, force: true }));

const write = (path, text, mode) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, text);
  if (mode) chmodSync(path, mode);
  return path;
};
let made = 0;
/** A bin directory of stub programs, each logging `<name> <first args>|<guard>`, and its reader. */
function stubs(programs = {}) {
  const dir = join(scratch, `stubs-${made++}`);
  const log = join(dir, 'log');
  for (const [name, body] of Object.entries({ cargo: '', rustc: '', rustup: `echo '${PIN}-x86_64-unknown-linux-gnu (active)'`, ...programs })) {
    write(join(dir, 'bin', name), `#!/bin/bash\nprintf '%s %s|%s\\n' ${name} "$1 $2" "\${${NAME}-unset}" >> '${log}'\n${body}\n`, 0o755);
  }
  return { bin: join(dir, 'bin'), seen: () => (existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n') : []) };
}
const assertGuarded = (seen, least = 1) => {
  assert.ok(seen.length >= least, `expected ${least} proxy start(s), saw ${JSON.stringify(seen)}`);
  assert.deepEqual(seen.filter(line => !line.endsWith('|0')), []);
};
/** Records each spawn a module makes through its injected spawn. */
function recorder(answer = () => ({ status: 0, stdout: '', stderr: '' })) {
  const calls = [];
  const spawn = (cmd, args, options = {}) => {
    calls.push({ cmd, args, guard: options.env?.[NAME] });
    return answer(cmd, args);
  };
  return { calls, spawn };
}
const listing = (cmd, args) => (cmd === 'rustup' && args[0] === 'toolchain'
  ? { status: 0, stdout: 'stable-x86_64-unknown-linux-gnu (default)\n' } : { status: 0, stdout: `host: x86_64-unknown-linux-gnu\n` });

test('every registered gate child carries the guard, whatever its caller set, and no key names it', () => {
  const projects = [...loadGateRegistry(ROOT).values()];
  assert.ok(projects.length > 20);
  for (const project of projects) for (const caller of [{}, { [NAME]: '1' }, { [NAME]: '' }]) {
    const env = gateChildEnv(project, { PATH: process.env.PATH, HOME: scratch, ...caller }, ROOT, { warn: () => {} });
    assert.equal(env[NAME], '0', project.name);
    assert.ok(!Object.hasOwn(JSON.parse(env.GATE_CARGO_ENV || '{}'), NAME), `${project.name} declares ${NAME} as key material`);
    assert.equal(taskEnv(env).env[NAME], '0', `${project.name}: ark's scrub drops ${NAME}`);
  }
});

test('the named and tree suite environments carry it over a declared or carried value', () => {
  assert.equal(namedEnv(scratch)[NAME], '0');
  assert.equal(constructEnv({ fixed: { [NAME]: '1' }, carry: { [NAME]: '1' } })[NAME], '0');
});

test('the key reads start rustc, cargo and epr under it', () => {
  const project = { name: 'fixture', dir: '.', run: { cargo: { workspace: 'w' } } };
  const key = recorder((cmd, args) => (cmd === 'rustup' ? { status: 0, stdout: `${PIN}-x (active)\n` } : listing(cmd, args)));
  assert.ok(rustcHash(project, ROOT, { [NAME]: '1' }, { RUSTUP_TOOLCHAIN: PIN }, key.spawn));
  assert.ok(key.calls.some(call => call.cmd === 'rustc'));
  assert.deepEqual(key.calls.filter(call => call.guard !== '0'), []);
  assert.equal(carryExecutionEnv({ [NAME]: '1' }, {}, '/c')[NAME], '0');
  assert.equal(sourceStateEnv({ [NAME]: '1' }, PIN)[NAME], '0');

  const graph = recorder((cmd, args) => (cmd === 'cargo' ? { status: 0, stdout: '{}' } : listing(cmd, args)));
  assert.ok(loadMetadata({ root: ROOT, workspaceDir: 'w', spawn: graph.spawn }));
  assert.deepEqual(graph.calls.map(call => [call.cmd, call.guard]), [['rustc', '0'], ['cargo', '0']]);
});

test('the preflight starts cargo under it', () => {
  const root = join(scratch, 'preflight');
  write(join(root, 'w/Cargo.toml'), '[workspace]\nmembers = []\n');
  const { calls, spawn } = recorder();
  const projects = [{ name: 'fixture', dir: 'w', run: { cargo: { workspace: 'w' } } }];
  checkCargoDeny({ root, projects, spawn });
  checkCargoLocks({ root, projects, spawn, env: { [NAME]: '1' } });
  assert.deepEqual(calls.filter(call => call.cmd === 'cargo').map(call => call.guard), ['0', '0']);
});

test('an absent pin is answered from the installed list, so a rustup that ignores the guard starts no proxy', () => {
  const absent = recorder(listing);
  assert.equal(rustcHash({ name: 'fixture', dir: '.', run: {} }, ROOT, {}, { RUSTUP_TOOLCHAIN: PIN }, absent.spawn), null);
  assert.deepEqual(absent.calls.map(call => call.cmd), ['rustup']);
});

test('an absent pin is named before the native evaluator, rustc or cargo starts', () => {
  const { calls, spawn } = recorder(listing);
  const project = { name: 'fixture', dir: 'elohim/eprfs', manifestPath: 'm.json', run: { cargo: { workspace: 'elohim/eprfs' } } };
  const { results } = gateKeyMaterials(project, {
    env: { PATH: '', [NAME]: '1' }, root: ROOT, commit: 'a'.repeat(40), cargoEnv: { RUSTUP_TOOLCHAIN: PIN }, spawn, britBin: '/none/brit',
  });
  assert.match(results[0].closure.line, new RegExp(`${PIN} is not installed; run: rustup toolchain install ${PIN}`));
  assert.deepEqual(calls.map(call => [call.cmd, ...call.args]), [['rustup', 'toolchain', 'list']]);
});

test('pinMissing is true only on a list that shows the pin absent', () => {
  const says = result => () => result;
  assert.equal(pinMissing(PIN, {}, says({ status: 0, stdout: 'no installed toolchains\n' })), true);
  assert.equal(pinMissing(PIN, {}, says({ status: 0, stdout: `${PIN}-x86_64-unknown-linux-gnu\n` })), false);
  assert.equal(pinMissing('1.10', {}, says({ status: 0, stdout: `${PIN}-x86_64-unknown-linux-gnu\n` })), true);
  assert.equal(pinMissing(PIN, {}, says({ status: 0, stdout: '' })), false);
  assert.equal(pinMissing(PIN, {}, says({ status: 0, stdout: '{"not":"a list"}' })), false);
  assert.equal(pinMissing(PIN, {}, says({ status: null, error: { code: 'ENOENT' } })), false, 'a device with no rustup proceeds');
  assert.equal(pinMissing(PIN, {}, () => { throw new Error('refused'); }), false);
  assert.equal(pinMissing(undefined, {}, () => assert.fail('no pin, no question')), false);
  let asked;
  pinMissing(PIN, { RUSTUP_HOME: '/opt/rust/rustup', RUSTUP_TOOLCHAIN: PIN, GATE_CARGO_ENV: '{}' }, (_c, _a, { env }) => { asked = env; return { status: 1 }; });
  assert.deepEqual(asked, { RUSTUP_HOME: '/opt/rust/rustup', ...RUSTUP_GUARD });
});

test('rust-style.sh starts every cargo under it', () => {
  const root = join(scratch, 'style');
  for (const path of ['genesis/orchestrator/rust-style.sh', 'genesis/orchestrator/rust-style-build-env.sh',
    'genesis/agentic/bin/pool-lib.sh', 'genesis/agentic/pool-policy.json']) cpSync(join(ROOT, path), join(root, path));
  spawnSync('git', ['init', '-q', root]);
  const { bin, seen } = stubs();
  const r = spawnSync('bash', [join(root, 'genesis/orchestrator/rust-style.sh'), '--acceptance', 'x'], {
    encoding: 'utf8', env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, [NAME]: '1', CARGO_TARGET_POOL_ROOT: join(root, 'pool'), CARGO_TARGET_POOL_FAMILY: 'dev' },
  });
  assert.equal(r.status, 0, r.stderr);
  assertGuarded(seen(), 2);
});

test('storage-produce.sh guards describe, and hands key no variable the method lacks', () => {
  const root = join(scratch, 'storage');
  cpSync(join(HERE, 'storage-produce.sh'), join(root, 'genesis/orchestrator/storage-produce.sh'));
  write(join(root, 'elohim/eprfs/epr-cli/src/artifact/storage-floor.json'), '{"sysroot":"s"}');
  mkdirSync(join(root, 'elohim/elohim-storage'), { recursive: true });
  const { bin, seen } = stubs({ epr: '', 'cargo-pool': `echo 'slot_dev=${root}/slot'` });
  const homes = Object.fromEntries(['XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME', 'RUSTUP_HOME', 'CARGO_HOME',
    'EPR_STORAGE_ARCHIVE', 'EPR_STORAGE_CACHE', 'EPR_STORAGE_GCC'].map(name => [name, join(root, name)]));
  const r = spawnSync('bash', [join(root, 'genesis/orchestrator/storage-produce.sh'), '--inputs-only'], {
    encoding: 'utf8', env: { ...process.env, ...homes, HOME: root, EPR_BIN: join(bin, 'epr'), PATH: `${bin}:${process.env.PATH}`, [NAME]: '1' },
  });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(seen().filter(line => line.startsWith('epr ')), ['epr artifact describe|0', 'epr artifact key|unset', 'epr artifact key|unset']);
});

test('pre-commit, and pre-merge-commit through it, start the staged gate under it', () => {
  const root = join(scratch, 'commit');
  spawnSync('git', ['init', '-q', root]);
  write(join(root, '.claude/scripts/epr-meta-git-gate.py'), '');
  for (const hook of ['pre-commit', 'pre-merge-commit']) {
    const { bin, seen } = stubs({ python3: '' });
    const r = spawnSync('sh', ['-e', join(ROOT, '.husky', hook)], {
      cwd: root, encoding: 'utf8', env: { ...process.env, HUSKY: '1', PATH: `${bin}:${process.env.PATH}`, [NAME]: '1' },
    });
    assert.equal(r.status, 0, r.stderr);
    assertGuarded(seen());
  }
});

const HOOK = readFileSync(join(ROOT, '.husky/pre-push.bash'), 'utf8');

test('pre-push exports it with the toolchains, before anything it runs', () => {
  const start = HOOK.indexOf('# ── Load toolchains');
  const line = `\nexport ${NAME}=0\n`;
  const end = HOOK.indexOf(line, start) + line.length;
  assert.ok(start > 0 && end > start, 'the toolchain block exports the guard');
  const { bin, seen } = stubs();
  const r = spawnSync('bash', ['-c', `${HOOK.slice(start, end)}rustc -vV\ncargo -V`], {
    encoding: 'utf8', env: { HOME: scratch, PATH: `${bin}:/usr/bin:/bin`, PNPM_HOME: join(scratch, 'none'), [NAME]: '1' },
  });
  assert.equal(r.status, 0, r.stderr);
  assertGuarded(seen(), 2);
  assert.equal(HOOK.slice(end).includes(NAME), false, 'nothing later in the hook changes it');
});

// Each program that starts a proxy, and why the guard reaches it. A program the scan finds that is
// neither here nor guarded in its own text is a new way to start a download, and turns this red.
const GATE_CHILD = 'runs only as a gate child, under gateChildEnv';
const CI_ONLY = 'CI alone runs it, after the job installs its toolchain on purpose';
const REVIEWED = {
  'gate-runner.mjs': 'its one cargo start uses the environment gateChildEnv returned',
  'cargo-lint.mjs': 'a lint step of a gate recipe or of rust-style.sh, which export it; CI installs its own toolchain',
  'run-local-gate.sh': GATE_CHILD,
  'gate-doorway.sh': GATE_CHILD,
  'gate-elohim-storage.sh': GATE_CHILD,
  'gate-eprfs.sh': GATE_CHILD,
  'gate-steward-node.sh': GATE_CHILD,
  'gate-memory-ceremony.sh': GATE_CHILD,
  'gate-eprfs-live-corpus.sh': GATE_CHILD,
  'eprfs-ingest.sh': GATE_CHILD,
  'rust-style-build-env.sh': 'sourced by rust-style.sh, which exports it, and by rust-style-ci.sh, which installs its toolchain',
  'ci-stage-shadow.mjs': CI_ONLY,
  'rust-style-ci.sh': CI_ONLY,
  'rust-style/cache.mjs': CI_ONLY,
  'scripts/runner-gate-keys.mjs': CI_ONLY,
};
const PROXY = '(?:cargo|rustc|rustup|rustfmt)';
const JS_START = new RegExp(`(?:\\(|\\[\\[|, \\[|\\w = |'metadata', )['"\`]${PROXY}['"\`]\\s*[,}]`);
const SH_START = new RegExp(`(?:^|[;|&(!]|--|\\bstyle_phase [\\w-]+|\\b(?:exec|then|do|if|env))\\s*(?:[A-Z_]+=\\S*\\s+)*${PROXY}\\s+[-+a-z]`);

test('every orchestrator program that starts a proxy is guarded or reviewed', () => {
  const files = [];
  (function walk(dir) {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      if (['node_modules', '__tests__', 'target'].includes(entry.name)) continue;
      const path = join(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (/\.(?:mjs|sh)$/.test(entry.name) && !/\.test\.\w+$/.test(entry.name)) files.push(relative(HERE, path));
    }
  })(HERE);
  const starts = files.filter(file => {
    const pattern = file.endsWith('.sh') ? SH_START : JS_START;
    return readFileSync(join(HERE, file), 'utf8').split('\n').some(line => !/^\s*(?:#|\/\/|\*)/.test(line) && pattern.test(line));
  });
  for (const known of ['cargo-affected.mjs', 'gate-evidence.mjs', 'gate-preflight.mjs', 'gate-read-recipe.mjs', 'cargo-test-inventory.mjs', 'rust-style.sh', 'eprfs-produce.sh']) {
    assert.ok(starts.includes(known), `the scan no longer sees ${known}`);
  }
  const guarded = file => (file.endsWith('.sh') ? new RegExp(`^export ${NAME}=0$`, 'm') : /\.\.\.RUSTUP_GUARD\b/).test(readFileSync(join(HERE, file), 'utf8'));
  assert.deepEqual(starts.filter(file => !guarded(file) && !REVIEWED[file]), [], 'starts a rustup proxy without the guard');
  // Spread last in its literal, or the caller's own value wins.
  assert.deepEqual(files.filter(file => /\.\.\.RUSTUP_GUARD\b(?!\s*\})/.test(readFileSync(join(HERE, file), 'utf8'))), [], 'the guard is not spread last');
  assert.deepEqual(Object.keys(REVIEWED).filter(file => !starts.includes(file)), [], 'reviewed rows that start no proxy any more');
});

test('the library-harness leg shows the last lines of a red test and nothing of a green one', () => {
  const start = HOOK.indexOf('if echo "$CHANGED" | grep -qE "^\\.claude/scripts/"; then');
  const end = HOOK.indexOf('\n# GATE_READ_SELECT, once per push', start);
  assert.ok(start > 0 && end > start, 'the leg is where this test reads it');
  const leg = HOOK.slice(start, end);
  for (const jobs of ['1', '4']) {
    const root = join(scratch, `harness-${jobs}`);
    const dir = join(root, '.claude/scripts/_lib/__tests__');
    write(join(dir, 'green_test.py'), 'print("green says nothing")\n');
    write(join(dir, 'red_test.py'), 'import sys\nfor i in range(40): print("line", i)\nprint("the cause", file=sys.stderr)\nsys.exit(1)\n');
    write(join(dir, 'serial_test.py'), 'print("serial cause")\nraise SystemExit(3)\n');
    write(join(dir, 'SERIAL'), '.claude/scripts/_lib/__tests__/serial_test.py\n');
    mkdirSync(join(root, 'tmp'));
    const r = spawnSync('bash', ['-c', `set -o pipefail
gate_step_reading() { echo "reading $1 $2"; }
leg_red() { echo "red $*"; }
${leg}`], { cwd: root, encoding: 'utf8', env: { ...process.env, CHANGED: '.claude/scripts/x.py', HARNESS_JOBS: jobs, TMPDIR: join(root, 'tmp') } });
    assert.equal(r.status, 0, r.stderr);
    assert.match(r.stdout, /red agentic-library-harnesses \S+red_test\.py \S+serial_test\.py/);
    assert.match(r.stdout, /reading 1 agentic-library-harnesses/);
    assert.match(r.stdout, /red_test\.py\n(?:!!     \| .*\n){15}!!   /, 'fifteen lines, no more');
    assert.match(r.stdout, /!! {5}\| the cause\n/);
    assert.match(r.stdout, /!! {5}\| serial cause\n/);
    assert.doesNotMatch(r.stdout, /green says nothing|line 0\n/);
    assert.deepEqual(readdirSync(join(root, 'tmp')), [], 'the output directory is removed');
    rmSync(join(dir, 'red_test.py'));
    rmSync(join(dir, 'serial_test.py'));
    const green = spawnSync('bash', ['-c', `set -o pipefail
gate_step_reading() { echo "reading $1 $2"; }
leg_red() { echo "red $*"; }
${leg}`], { cwd: root, encoding: 'utf8', env: { ...process.env, CHANGED: '.claude/scripts/x.py', HARNESS_JOBS: jobs, TMPDIR: join(root, 'tmp') } });
    assert.match(green.stdout, /harnesses ✓ \(1 green\)/);
    assert.match(green.stdout, /reading 0 agentic-library-harnesses/);
    assert.deepEqual(readdirSync(join(root, 'tmp')), []);
  }
});
