// gate-preflight.mjs: each seconds check refuses the careless miss it names, says its cure, and
// stays silent when the selected gates cannot be affected. Habit `careless-reds-cost-seconds`.
import { resolveArk } from './gate-ark.mjs';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  checkElementDists, checkEvidenceRecordable, checkMeasureView, checkNodeModules, checkReadSets, checkSophiaUmd,
  main, cargoInputChange, decisionChanges, checkEprBin, checkArk, checkCargoDeny, checkCargoLocks, checkCBaselineOffer, checkStorageClientDist, checkWorkspaceDists, checkSubmodules, checkTmpdir, emitLive, NAMED_READ_SET_PROJECTS, PREFLIGHT_READ_SET_PROJECTS, onRedPolicy,
  fleetRollRows, docCutRows, stationTickRows, stationCheckRows, stationCheckLines, runPreflight, checkSubmodulePins, checkReviewedTexts, pushedReviewedTexts, auditedPinRows, pushedPinRows,
} from './gate-preflight.mjs';
import { checkAuditedPins, heldPins } from './gate-audited-pins.mjs';
import { REVIEWED, reviewedDigest } from './landing-checks.mjs';
import { orderByCost } from './gate-runner.mjs';
import { appendEvent, closeRun, formatEvent, formatHarvest, harvest, openRun, outlook } from './gate-live.mjs';

function scratch(t) {
  const dir = mkdtempSync(join(tmpdir(), 'gate-preflight-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}
const put = (root, path, text = '') => {
  mkdirSync(join(root, path, '..'), { recursive: true });
  writeFileSync(join(root, path), text);
};
const app = { name: 'elohim-app', dir: 'app/elohim-app', run: { kind: 'root-just' } };
const storage = { name: 'elohim-storage', dir: 'elohim/elohim-storage', run: { kind: 'just', cargo: {} } };

test('submodules: an uninitialised attested submodule refuses with the init command', () => {
  const spawn = () => ({ status: 0, stdout: '-abc elohim/brit\n abc elohim/rakia (v1)\n abc sophia\n' });
  const r = checkSubmodules({ root: '/x', spawn });
  assert.equal(r.level, 'REFUSED');
  assert.match(r.cure, /git submodule update --init elohim\/brit/);
  // Row 25: a fresh worktree is told the one command that readies it, and where to run it.
  assert.match(r.cure, /^just dev prep, run in \/x \(or by hand: /);
});

test('tmpdir: a temp root inside a git repository refuses in the first second, naming both', () => {
  const root = mkdtempSync(join(tmpdir(), 'preflight-tmpdir-'));
  try {
    mkdirSync(join(root, '.git'));
    mkdirSync(join(root, 'scratch/deeper'), { recursive: true });
    const red = checkTmpdir({ projects: [{ name: 'eprfs' }], env: { TMPDIR: join(root, 'scratch/deeper') } });
    assert.equal(red.level, 'REFUSED');
    assert.match(red.why, /scratch\/deeper is inside the git repository at /);
    assert.match(red.cure, /export TMPDIR=/);
    const clean = mkdtempSync(join(tmpdir(), 'preflight-tmpdir-clean-'));
    try {
      // Injected: a sandbox whose real /tmp sits in a repository must not red this case.
      assert.equal(checkTmpdir({ projects: [{ name: 'eprfs' }], env: { TMPDIR: clean }, exists: () => false }).level, 'ok');
    } finally { rmSync(clean, { recursive: true, force: true }); }
    assert.equal(checkTmpdir({ projects: [], env: { TMPDIR: root } }), null);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

test('submodules: a checked-out commit off the pin warns, never refuses', () => {
  const spawn = () => ({ status: 0, stdout: ' abc elohim/brit\n+def sophia\n' });
  assert.equal(checkSubmodules({ root: '/x', spawn }).level, 'WARN');
});

test('node_modules: required only by a non-cargo gate', (t) => {
  const root = scratch(t);
  assert.equal(checkNodeModules({ root, projects: [storage] }), null);
  const red = checkNodeModules({ root, projects: [app] });
  assert.equal(red.level, 'REFUSED');
  assert.equal(red.cure, `just dev prep, run in ${root} (or by hand: pnpm install --frozen-lockfile --prefer-offline)`);
  assert.deepEqual(red.commands, [['pnpm', 'install', '--frozen-lockfile', '--prefer-offline']], 'executable argv is unchanged');
  put(root, 'node_modules/.modules.yaml');
  assert.equal(checkNodeModules({ root, projects: [app] }).level, 'ok');
});

test('element dists: only the element packages a selected project imports, unless its prebuild builds them', (t) => {
  const root = scratch(t);
  for (const name of ['elohim-core', 'unimported-element']) {
    put(root, `app/elohim-elements/${name}/package.json`, JSON.stringify({
      exports: { './register': { import: './dist/register.js' }, './tokens.scss': './src/tokens.scss', './styles.css': './dist/styles.css' },
    }));
  }
  put(root, 'app/elohim-app/package.json', JSON.stringify({ dependencies: { 'elohim-core': 'workspace:*' } }));
  put(root, 'doorway/doorway-app/package.json', JSON.stringify({ dependencies: { 'elohim-core': 'workspace:*' }, scripts: { prebuild: 'pnpm run elements' } }));
  const doorwayApp = { name: 'doorway-app', dir: 'doorway/doorway-app', run: { kind: 'just' } };
  assert.equal(checkElementDists({ root, projects: [storage] }), null, 'no element importer selected');
  assert.equal(checkElementDists({ root, projects: [doorwayApp] }), null, 'its prebuild builds its elements');
  const red = checkElementDists({ root, projects: [app] });
  assert.equal(red.level, 'REFUSED');
  assert.match(red.why, /elohim-core/);
  assert.doesNotMatch(red.why, /unimported-element/, 'an element no selected gate imports is never required');
  assert.match(red.cure, /--filter elohim-core/);
  put(root, 'app/elohim-elements/elohim-core/dist/register.js');
  assert.equal(checkElementDists({ root, projects: [app] }).level, 'ok', 'a declared CSS asset with no build step is never required');
});

test('storage-client dist refuses for genesis-a2o, warns for app gates; a missing sophia UMD only warns', (t) => {
  const root = scratch(t);
  const a2o = { name: 'genesis-a2o', dir: 'genesis/a2o', run: { kind: 'just' } };
  assert.equal(checkStorageClientDist({ root, projects: [storage] }), null);
  assert.equal(checkStorageClientDist({ root, projects: [app] }).level, 'WARN', 'elohim-app prebuild builds it');
  assert.equal(checkStorageClientDist({ root, projects: [a2o] }).level, 'REFUSED');
  // The measurement runs in its own projected view, whose fixed package list omits storage-client.
  const measure = { name: 'measure-build-forecast', dir: 'genesis/a2o', run: { kind: 'root-just' } };
  assert.equal(checkStorageClientDist({ root, projects: [measure] }), null);
  assert.equal(checkStorageClientDist({ root, projects: [measure, a2o] }).level, 'REFUSED');
  assert.equal(checkSophiaUmd({ root, projects: [{ ...app, name: 'elohim-library' }] }), null);
  assert.equal(checkSophiaUmd({ root, projects: [app] }).level, 'WARN', 'check-sophia.sh can still fetch it');
  put(root, 'sophia/packages/sophia-element/dist/sophia-element.umd.js');
  assert.equal(checkSophiaUmd({ root, projects: [app] }).level, 'ok');
});

test('cargo-deny keeps its old scope: any selection, cargo or not', () => {
  const calls = [];
  const spawn = (cmd, args) => { calls.push([cmd, ...args].join(' ')); return { status: cmd === 'bash' ? 0 : 1, stdout: '', stderr: 'error: banned crate' }; };
  assert.equal(checkCargoDeny({ root: '/x', projects: [], spawn }), null);
  const red = checkCargoDeny({ root: '/x', projects: [app], spawn });
  assert.equal(red.level, 'REFUSED');
  assert.ok(calls.some(call => call.includes('deny --manifest-path elohim/Cargo.toml check bans')));
});

// Thin-device station 3 (backlog row 106): no cargo input in the push, no cargo-deny asked for.
test('cargo-deny: a push that changes no cargo input or deny.toml probes nothing and says so; any such path runs it', (t) => {
  const root = scratch(t);
  put(root, '.gitmodules', '[submodule "sophia"]\n\tpath = sophia\n');
  const calls = [];
  const absent = (cmd, args) => { calls.push([cmd, ...args].join(' ')); return { status: 1, stdout: '', stderr: '' }; };
  const thin = checkCargoDeny({ root, projects: [app], spawn: absent, changed: ['genesis/docs/a.md', 'genesis/orchestrator/x.mjs'] });
  assert.equal(thin.level, 'ok');
  assert.match(thin.why, /^not run: the push changes no deny\.toml, Cargo\.toml, Cargo\.lock/);
  assert.deepEqual(calls, [], 'not even the `command -v cargo-deny` probe');
  for (const path of ['deny.toml', 'elohim/deny.toml', 'elohim/eprfs/Cargo.toml', 'elohim/Cargo.lock', 'rust-toolchain.toml', '.cargo/config.toml', 'genesis/agentic/pool-policy.json', 'sophia', '.gitmodules', 'elohim/eprfs/build-manifest.json']) {
    const warn = checkCargoDeny({ root, projects: [app], spawn: absent, changed: ['a.md', path] });
    assert.equal(warn.level, 'WARN', path);
    assert.match(warn.cure, /cargo install --locked cargo-deny/);
  }
  assert.equal(checkCargoDeny({ root, projects: [app], spawn: absent, changed: null }).level, 'WARN', 'no change list: as before');
  assert.equal(checkCargoDeny({ root, projects: [app], spawn: absent }).level, 'WARN');
  const present = (cmd) => ({ status: cmd === 'bash' ? 0 : 1, stdout: '', stderr: 'error: banned crate' });
  assert.equal(checkCargoDeny({ root, projects: [app], spawn: present, changed: ['elohim/eprfs/Cargo.toml'] }).level, 'REFUSED', 'a violation still refuses');
  rmSync(join(root, '.gitmodules'));
  assert.equal(checkCargoDeny({ root, projects: [app], spawn: absent, changed: ['a.md'] }).level, 'WARN', 'unreadable .gitmodules: the check runs');
  const none = env => runPreflight({ root, projects: [app], env: { TMPDIR: '/preflight-fixture-tmp', ...env }, spawn: absent, registry: new Map(), changed: ['a.md'], hostTriple: 'x' })
    .find(r => r.check === 'cargo-deny-bans').level;
  put(root, '.gitmodules', '');
  assert.equal(none({}), 'ok');
  assert.equal(none({ GATE_NARROW_BASE: 'none' }), 'WARN', 'a fallback range is no change list');
});

function cargoTree(t) {
  const root = scratch(t);
  put(root, 'ws/Cargo.toml', '[workspace]\nmembers = ["a", "b"]\n');
  put(root, 'ws/Cargo.lock', '# lock\n');
  put(root, 'ws/a/Cargo.toml', '[package]\nname = "a"\n');
  put(root, 'ws/b/Cargo.toml', '[package]\nname = "b"\n');
  return root;
}
const pa = { name: 'a', dir: 'ws/a', run: { kind: 'just', cargo: {} } };
const pb = { name: 'b', dir: 'ws/b', run: { kind: 'just', cargo: {} } };
const STALE = 'error: the lock file /x/ws/Cargo.lock needs to be updated but --locked was passed to prevent this\nIf you want to try to generate the lock file without accessing the network, remove the --locked flag and use --offline instead.';

test('cargo-locks: a lock its manifests agree with is ok, checked --locked --offline, never writing', (t) => {
  const root = cargoTree(t);
  const before = readFileSync(join(root, 'ws/Cargo.lock'));
  const calls = [];
  const spawn = (cmd, args, opts) => { calls.push({ cmd, args, opts }); return { status: 0, stderr: '' }; };
  const rows = checkCargoLocks({ root, projects: [pa], spawn, env: { RUSTFLAGS: '--cfg x' } });
  assert.deepEqual(rows.map(r => [r.check, r.level]), [['cargo-lock:ws', 'ok']]);
  assert.deepEqual(calls[0].args.slice(0, 4), ['metadata', '--locked', '--offline', '--format-version']);
  assert.equal(calls[0].opts.env.RUSTFLAGS, '');
  assert.equal('RUSTUP_TOOLCHAIN' in calls[0].opts.env, false, 'no policy pins nothing');
  assert.deepEqual(readFileSync(join(root, 'ws/Cargo.lock')), before, 'the check must not modify the lockfile');
  put(root, 'genesis/agentic/pool-policy.json', JSON.stringify({ cargo_env_overrides: { '*': { RUSTUP_TOOLCHAIN: '9.9.9' } } }));
  checkCargoLocks({ root, projects: [pa], spawn, env: {} });
  assert.equal(calls[1].opts.env.RUSTUP_TOOLCHAIN, '9.9.9', 'the policy pin is the only toolchain source');
});

test('cargo-locks: a stale lock is REFUSED naming the lockfile with the cure', (t) => {
  const root = cargoTree(t);
  const before = readFileSync(join(root, 'ws/Cargo.lock'));
  const [r] = checkCargoLocks({ root, projects: [pa], spawn: () => ({ status: 101, stderr: STALE }) });
  assert.equal(r.level, 'REFUSED');
  assert.match(r.why, /ws\/Cargo\.lock/);
  assert.match(r.cure, /cargo update --workspace --offline --manifest-path ws\/Cargo\.toml/);
  assert.match(r.cure, /commit the lockfile with the manifest change/);
  assert.deepEqual(readFileSync(join(root, 'ws/Cargo.lock')), before);
});

test('cargo-locks: a crate absent from the offline cache is a WARN, not a lock mismatch', (t) => {
  const root = cargoTree(t);
  const stderr = 'error: failed to download `foo v1.0.0`\nCaused by: attempting to make an HTTP request, but --offline was specified';
  const [r] = checkCargoLocks({ root, projects: [pa], spawn: () => ({ status: 101, stderr }) });
  assert.equal(r.level, 'WARN');
  assert.match(r.why, /not a lock mismatch/);
});

test('cargo-locks: two projects in one workspace run cargo once', (t) => {
  const root = cargoTree(t);
  let n = 0;
  const rows = checkCargoLocks({ root, projects: [pa, pb], spawn: () => { n += 1; return { status: 0 }; } });
  assert.equal(n, 1);
  assert.equal(rows.length, 1);
});

test('cargo-locks: a non-cargo project, and a DNA workspace, are not checked', (t) => {
  const root = cargoTree(t);
  put(root, 'elohim/holochain/dna/Cargo.toml', '[workspace]\n');
  const dna = { name: 'dna', dir: 'elohim/holochain/dna', run: { kind: 'just', cargo: {} } };
  const spawn = () => { throw new Error('cargo must not run'); };
  assert.equal(checkCargoLocks({ root, projects: [app, dna], spawn }), null);
});

// Thin-device station 2 (backlog row 106): no cargo input in the push, no cargo asked for.
test('cargo-locks: a push that changes no cargo input runs no cargo and says so in one ok row', (t) => {
  const root = cargoTree(t);
  put(root, '.gitmodules', '[submodule "elohim/brit"]\n\tpath = elohim/brit\n');
  const spawn = () => { throw new Error('cargo must not run'); };
  const r = checkCargoLocks({ root, projects: [pa, pb], spawn, changed: ['genesis/docs/a.md', 'genesis/orchestrator/x.mjs', 'ws/a/src/lib.rs'] });
  assert.equal(r.level, 'ok');
  assert.equal(r.check, 'cargo-lock');
  assert.match(r.why, /^not run for ws: the push changes no Cargo\.toml, Cargo\.lock, rust-toolchain file/);
  assert.equal(checkCargoLocks({ root, projects: [app], spawn, changed: ['a.md'] }), null, 'no cargo project: still no row');
});

test('cargo-locks: any cargo input in the push, no change list, or an unreadable .gitmodules runs the check as before', (t) => {
  const root = cargoTree(t);
  put(root, '.gitmodules', '[submodule "elohim/brit"]\n\tpath = elohim/brit\n');
  for (const path of ['ws/a/Cargo.toml', 'ws/Cargo.lock', 'Cargo.toml', 'elohim/epr/rust-toolchain.toml', 'rust-toolchain',
    '.cargo/config.toml', 'elohim/x/.cargo/config', 'genesis/agentic/pool-policy.json', '.gitmodules', 'elohim/brit',
    // A gate project's own run.cargo.env may pin RUSTUP_TOOLCHAIN: its manifest is a cargo input.
    'elohim/eprfs/build-manifest.json', 'build-manifest.json']) {
    let ran = 0;
    const [r] = checkCargoLocks({ root, projects: [pa], spawn: () => { ran += 1; return { status: 101, stderr: STALE }; }, changed: ['a.md', path] });
    assert.equal(ran, 1, path);
    assert.equal(r.level, 'REFUSED', path);
  }
  let ran = 0;
  const spawn = () => { ran += 1; return { status: 0 }; };
  checkCargoLocks({ root, projects: [pa], spawn, changed: null });
  checkCargoLocks({ root, projects: [pa], spawn });
  assert.equal(ran, 2, 'no change list: the check runs');
  rmSync(join(root, '.gitmodules'));
  checkCargoLocks({ root, projects: [pa], spawn, changed: ['a.md'] });
  assert.equal(ran, 3, 'the submodule paths cannot be read: the check runs');
  assert.equal(cargoInputChange(['a.md'], { root }), '.gitmodules (unreadable)');
});

// 2026-12-22: with no toolchain on the device both rows named the wrong trouble or the wrong repair.
const NO_TOOLCHAIN = "error: toolchain '9.9.9-x86_64-unknown-linux-gnu' is not installed\nhelp: run `rustup toolchain install` to install it";

test('a toolchain that is not installed: cargo-lock and cargo-deny warn, and the cure is its install', (t) => {
  const root = cargoTree(t);
  const spawn = cmd => (cmd === 'cargo' ? { status: 1, stdout: '', stderr: NO_TOOLCHAIN } : { status: 0, stdout: '/x/cargo-deny' });
  const install = 'rustup toolchain install 9.9.9-x86_64-unknown-linux-gnu';
  const [lock] = checkCargoLocks({ root, projects: [pa], spawn });
  assert.deepEqual([lock.level, lock.cure], ['WARN', install]);
  const deny = checkCargoDeny({ root, projects: [pa], spawn });
  assert.deepEqual([deny.level, deny.cure], ['WARN', install]);
  assert.doesNotMatch(deny.why, /violation/);
});

test('any other cargo-deny failure is still a boundary refusal, and any other cargo-lock failure keeps its cure', (t) => {
  const root = cargoTree(t);
  const spawn = cmd => (cmd === 'cargo' ? { status: 1, stdout: '', stderr: 'error[banned]: crate x is not allowed' } : { status: 0 });
  assert.equal(checkCargoDeny({ root, projects: [pa], spawn }).level, 'REFUSED');
  assert.match(checkCargoLocks({ root, projects: [pa], spawn })[0].cure, /^cargo metadata --locked/);
});

test('cargo-locks: under runPreflight a fallback range (GATE_NARROW_BASE=none) is no change list', (t) => {
  const root = cargoTree(t);
  put(root, '.gitmodules', '');
  const asked = [];
  const spawn = (cmd, args) => { asked.push(`${cmd} ${args[0]}`); return { status: 0, stdout: '' }; };
  const run = env => runPreflight({ root, projects: [pa], env: { TMPDIR: '/preflight-fixture-tmp', ...env }, spawn, registry: new Map(), changed: ['genesis/docs/a.md'], hostTriple: 'x' })
    .filter(r => r.check.startsWith('cargo-lock')).map(r => r.check);
  assert.deepEqual(run({}), ['cargo-lock']);
  assert.ok(!asked.includes('cargo metadata'));
  assert.deepEqual(run({ GATE_NARROW_BASE: 'none' }), ['cargo-lock:ws']);
  assert.ok(asked.includes('cargo metadata'));
});

// Review of 42faf6aaa (d): the hook's shared list is read with rename detection, so a Cargo.toml
// renamed away appears only under its new name. The checks read the range again without it.
test('a Cargo.toml renamed away in the push still runs cargo-lock and cargo-deny', (t) => {
  const root = cargoTree(t);
  put(root, '.gitmodules', '');
  const git = (...args) => {
    const r = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.invalid', '-c', 'diff.renames=true', ...args], { cwd: root, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  git('init', '-q', '-b', 'main'); git('add', '-A'); git('commit', '-q', '-m', 'base');
  const base = git('rev-parse', 'HEAD');
  git('mv', 'ws/b/Cargo.toml', 'ws/b/Cargo.toml.aside'); git('commit', '-q', '-m', 'rename');
  const tip = git('rev-parse', 'HEAD');
  const shared = git('diff', '--name-only', base, tip).split('\n'); // as the hook computes GATE_CHANGED_FILES
  assert.deepEqual(shared, ['ws/b/Cargo.toml.aside'], 'the shared list names only the new path');
  const env = { TMPDIR: '/preflight-fixture-tmp', GATE_NARROW_BASE: 'ok', GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` };
  assert.deepEqual(decisionChanges(shared, { env, root }).sort(), ['ws/b/Cargo.toml', 'ws/b/Cargo.toml.aside']);
  const asked = [];
  const spawn = (cmd, args, opts) => {
    if (cmd === 'git') return spawnSync(cmd, args, opts);
    asked.push(`${cmd} ${args[0]}`);
    return { status: cmd === 'cargo' ? 0 : 1, stdout: '', stderr: '' };
  };
  const run = e => runPreflight({ root, projects: [pa], env: e, spawn, registry: new Map(), changed: shared, hostTriple: 'x', fleet: { root, spawn }, docCut: { root, spawn } })
    .filter(r => /^cargo-(lock|deny)/.test(r.check)).map(r => `${r.level} ${r.check}${r.why.startsWith('not run') ? ' (not run)' : ''}`);
  assert.deepEqual(run(env), ['WARN cargo-deny-bans', 'ok cargo-lock:ws']);
  assert.ok(asked.includes('cargo metadata'));
  // The same list with no pushed range to read again is what skipped them before.
  const { GATE_PUSH_REFS: _refs, ...bare } = env;
  assert.deepEqual(run(bare), ['ok cargo-deny-bans (not run)', 'ok cargo-lock (not run)']);
});

// Laptop, 2026-11-26: a first hand-over is a NEW ref, which was no list for the cargo checks, so a
// documents-only push still asked for cargo-deny and a registry download.
test('a first hand-over to a new ref skips the cargo checks by its branch since origin/dev, and runs them when that cannot be read', (t) => {
  const repo = ({ first = 'genesis/docs/a.md', dev = true, unrelated = false } = {}) => {
    const root = cargoTree(t);
    put(root, '.gitmodules', '');
    const git = (...args) => {
      const r = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.invalid', ...args], { cwd: root, encoding: 'utf8' });
      assert.equal(r.status, 0, r.stderr);
      return r.stdout.trim();
    };
    git('init', '-q', '-b', 'main'); git('add', '-A'); git('commit', '-q', '-m', 'base');
    if (dev) git('update-ref', 'refs/remotes/origin/dev', 'HEAD');
    if (unrelated) { git('checkout', '-q', '--orphan', 'other'); git('rm', '-rqf', '--cached', '.'); }
    put(root, first, 'first\n'); git('add', '-A'); git('commit', '-q', '-m', 'first');
    put(root, 'genesis/docs/b.md', 'second\n'); git('add', '-A'); git('commit', '-q', '-m', 'second');
    return { root, tip: git('rev-parse', 'HEAD') };
  };
  const rows = ({ root, tip }) => {
    const spawn = (cmd, args, opts) => (cmd === 'git' ? spawnSync(cmd, args, opts) : { status: cmd === 'cargo' ? 0 : 1, stdout: '', stderr: '' });
    const env = { TMPDIR: '/preflight-fixture-tmp', GATE_NARROW_BASE: 'none', GATE_PUSH_REFS: `refs/heads/self/thin-x ${tip} ${'0'.repeat(40)}` };
    // The hook's list for a new ref names what the tip's diff shows; here only the tip's own path.
    return runPreflight({ root, projects: [pa], env, spawn, registry: new Map(), changed: ['genesis/docs/b.md'], hostTriple: 'x', fleet: { root, spawn }, docCut: { root, spawn } })
      .filter(r => /^cargo-(lock|deny)/.test(r.check)).map(r => `${r.level} ${r.check}${r.why.startsWith('not run') ? ' (not run)' : ''}`);
  };
  const ran = ['WARN cargo-deny-bans', 'ok cargo-lock:ws'];
  assert.deepEqual(rows(repo()), ['ok cargo-deny-bans (not run)', 'ok cargo-lock (not run)']);
  assert.deepEqual(rows(repo({ first: 'ws/b/Cargo.toml' })), ran, 'a Cargo.toml in the branch\'s first commit');
  assert.deepEqual(rows(repo({ first: 'deny.toml' })), ['WARN cargo-deny-bans', 'ok cargo-lock (not run)'], 'a deny.toml there runs the deny check alone');
  assert.deepEqual(rows(repo({ dev: false })), ran, 'no origin/dev');
  assert.deepEqual(rows(repo({ unrelated: true })), ran, 'no merge base');
});

test('rows stream as each check completes', (t) => {
  const root = scratch(t);
  const seen = [];
  const spawn = () => ({ status: 0, stdout: '' });
  runPreflight({ root, projects: [app], env: {}, spawn, registry: new Map(), changed: [], onRow: r => seen.push(r.check) });
  assert.deepEqual(seen.slice(0, 4), ['epr-bin', 'submodules', 'tmpdir', 'node_modules']);
});

test('sibling reuse: flag governance paths once before distributing the selected gates', t => {
  const root = scratch(t);
  put(root, 'genesis/agentic/pool-policy.json', JSON.stringify({ gate_reuse: { projects: [storage.name] } }));
  const read = (changed, projects = [storage, app]) => runPreflight({
    root, projects, changed, env: {}, registry: new Map(), spawn: () => ({ status: 0, stdout: '' }),
  }).filter(r => r.check === 'sibling-reuse');
  const paths = ['elohim/eprfs/eprfs-peer/tests/fetch.rs', 'elohim/eprfs/eprfs-peer/tests/support/custody.rs'];
  const rows = read([...paths, paths[0]]);
  assert.equal(rows.length, 1);
  assert.equal(rows[0].level, 'WARN');
  assert.match(rows[0].why, /1 selected gate\b/);
  for (const path of paths) assert.ok(rows[0].why.includes(path));
  assert.ok(!rows[0].why.includes('more'));
  assert.match(rows[0].cure, /landing device/);
  const many = read(['a\nb', 'two', 'three', 'four'].map(name => `elohim/eprfs/eprfs-peer/${name}`));
  assert.match(many[0].why, /a\\nb.*and 1 more/);
  assert.ok(!many[0].why.includes('four'));
  assert.deepEqual(read(paths, [app]), []);
  assert.deepEqual(read(['genesis/docs/change.md']), []);
  assert.deepEqual(read(null), []);
});

function readSetFixture(t) {
  const root = scratch(t);
  const registry = new Map();
  for (const name of PREFLIGHT_READ_SET_PROJECTS) {
    put(root, `${name}/build-manifest.json`, JSON.stringify({ steps: { s: { inputs: { sources: [`${name}/**`] } } } }));
    registry.set(name, { name, dir: name, manifestPath: `${name}/build-manifest.json`, steps: ['s'] });
  }
  return { root, registry };
}

test('read sets: eprfs is audited, so a new unnamed test-file read refuses before the gates', (t) => {
  const { root, registry } = readSetFixture(t);
  const read = ({ project }) => (project.name === 'eprfs'
    ? { paths: [], unresolved: [{ file: 'eprfs/epr-cli/tests/session_envelope.rs', line: 269, expr: 'CARGO_MANIFEST_DIR/../../..' }] }
    : { paths: [], unresolved: [] });
  const red = checkReadSets({ root, registry, projects: [{ name: 'eprfs' }], changed: ['eprfs/epr-cli/tests/session_envelope.rs'], read });
  assert.equal(red.level, 'REFUSED');
  assert.match(red.why, /session_envelope\.rs:269/);
});

test('read sets: an unnamed read in a changed crate refuses with file:line, unchanged crates are not audited', (t) => {
  const { root, registry } = readSetFixture(t);
  const audited = [];
  const read = ({ project }) => {
    audited.push(project.name);
    return project.name === 'doorway'
      ? { paths: [], unresolved: [{ file: 'doorway/build.rs', line: 4, expr: 'CARGO_MANIFEST_DIR/../x' }] }
      : { paths: [], unresolved: [] };
  };
  const red = checkReadSets({ root, registry, projects: [{ name: 'orchestrator' }], changed: ['doorway/build.rs'], read });
  assert.deepEqual(audited, ['doorway']);
  assert.equal(red.level, 'REFUSED');
  assert.match(red.why, /doorway\/build\.rs:4/);
  assert.match(red.cure, /gate-reads:/);
  const quiet = checkReadSets({ root, registry, projects: [{ name: 'orchestrator' }], changed: ['README.md'], read });
  assert.equal(quiet.level, 'ok');
  assert.equal(checkReadSets({ root, registry, projects: [{ name: 'elohim-app' }], changed: null, read }), null);
});

test('evidence: a dirty closure under a reuse-enabled gate warns before it runs', () => {
  const rows = checkEvidenceRecordable({
    // orchestrator is a JS gate: its reads cannot be named, so it keys on the commit tree.
    root: '/x', projects: [{ name: 'orchestrator' }, { name: 'elohim-app' }], reuse: ['orchestrator'], env: {},
    read: () => { throw new Error('tree-scope projects are not read'); },
    dirty: () => ['.claude/data/ci-findings.jsonl'],
  });
  assert.equal(rows.length, 1);
  assert.equal(rows[0].level, 'WARN');
  assert.match(rows[0].why, /records no evidence/);
});

test('every REFUSED reaches the live run as a failure; ok and WARN do not', () => {
  const appended = [];
  emitLive([
    { check: 'element-dists', level: 'REFUSED', why: 'unbuilt', cure: 'build' },
    { check: 'cargo-deny-bans', level: 'WARN', why: 'absent' },
    { check: 'submodules', level: 'ok' },
  ], { GATE_LIVE_RUN: '/run.jsonl' }, (path, event) => appended.push([path, event]));
  assert.equal(appended.length, 1);
  assert.equal(appended[0][1].project, 'preflight');
  assert.equal(appended[0][1].failure.class, 'element-dists');
});

// Row 29.2: the C-baseline row warns and withholds the producer's offer; it never refuses the gate.
const DECLARED = { 'x86_64-unknown-linux-gnu': { isa: 'x86-64', cflags: '-march=x86-64', workspaces: ['elohim/eprfs'] } };
const eprfs = { name: 'eprfs', dir: 'elohim/eprfs', run: { kind: 'root-just', cargo: { workspace: 'elohim/eprfs' } } };
const orchestrator = { name: 'orchestrator', dir: 'genesis/orchestrator', run: { kind: 'just', cargo: { workspace: 'elohim/eprfs' } } };
const storageWs = { ...storage, run: { kind: 'just', cargo: { workspace: 'elohim/elohim-storage' } } };

test('c-baseline: a project on a declared workspace with a C finding WARNs, names the cure and withholds the offer', () => {
  const finding = { triple: 'x86_64-unknown-linux-gnu', check: 'env', variable: 'CFLAGS', why: 'CFLAGS is set (-O3)', cure: 'unset CFLAGS' };
  const seen = [];
  const r = checkCBaselineOffer({ root: '/x', projects: [orchestrator, app], env: { CFLAGS: '-O3' }, record: DECLARED, hostTriple: 'x86_64-unknown-linux-gnu',
    check: options => { seen.push(options.workspaces); return [finding]; } });
  assert.deepEqual(seen, [['elohim/eprfs']]);
  assert.equal(r.check, 'c-baseline');
  assert.equal(r.level, 'WARN', 'never REFUSED: the device\'s own gate outcome does not change');
  assert.match(r.why, /CFLAGS is set/);
  assert.match(r.why, /offer .*withheld/);
  assert.match(r.cure, /unset CFLAGS/);
  assert.deepEqual(r.withholds, { offer: ['orchestrator'] });
});

test('c-baseline: clean is ok; no declared workspace, another host triple, or no record is silent', () => {
  const clean = checkCBaselineOffer({ root: '/x', projects: [eprfs], env: {}, record: DECLARED, hostTriple: 'x86_64-unknown-linux-gnu', check: () => [] });
  assert.equal(clean.level, 'ok');
  assert.equal(clean.withholds, undefined);
  const never = () => { throw new Error('must not check'); };
  assert.equal(checkCBaselineOffer({ root: '/x', projects: [storageWs, app], env: {}, record: DECLARED, hostTriple: 'x86_64-unknown-linux-gnu', check: never }), null);
  assert.equal(checkCBaselineOffer({ root: '/x', projects: [eprfs], env: {}, record: DECLARED, hostTriple: 'aarch64-unknown-linux-gnu', check: never }), null);
  assert.equal(checkCBaselineOffer({ root: '/x', projects: [eprfs], env: {}, record: null, hostTriple: 'x86_64-unknown-linux-gnu', check: never }), null);
});

test('c-baseline: runPreflight reads the record from pool-policy.json and the row never refuses', (t) => {
  const root = scratch(t);
  put(root, 'genesis/agentic/pool-policy.json', JSON.stringify({ declared_targets: DECLARED }));
  const spawn = (cmd) => (cmd === 'git' || cmd === 'bash' || cmd === 'cargo' ? { status: 0, stdout: '' } : { status: 0, stdout: '#define __AVX2__ 1\n' });
  const rows = runPreflight({ root, projects: [eprfs], env: { CFLAGS: '-O3' }, spawn, registry: new Map(), changed: [], hostTriple: 'x86_64-unknown-linux-gnu' });
  const row = rows.find(r => r.check === 'c-baseline');
  assert.equal(row?.level, 'WARN', JSON.stringify(rows.map(r => [r.check, r.level])));
  assert.match(row.why, /__AVX2__/);
  assert.match(row.why, /CFLAGS/);
});

// The env judged is the one the gate builds with: the caller's, with gateChildEnv's
// GATE_CARGO_ENV map (manifest run.cargo.env, pool-policy cargo_env_overrides, declared
// targets) exported over it as run-local-gate.sh does. A clean caller proves nothing.
const TRIPLE = 'x86_64-unknown-linux-gnu';
const cleanCc = (calls = []) => (cmd, args, opts) => { calls.push({ cmd, args, env: opts?.env }); return { status: 0, stdout: '#define __SSE2__ 1\n', stderr: '' }; };

test('c-baseline: a C-family key the gate itself sets (pool-policy cargo_env_overrides) withholds, from a clean caller', (t) => {
  const root = scratch(t);
  put(root, 'genesis/agentic/pool-policy.json', JSON.stringify({ declared_targets: DECLARED, cargo_env_overrides: { eprfs: { CFLAGS: '-O3 -mavx2' } } }));
  const r = checkCBaselineOffer({ root, projects: [eprfs], env: {}, record: DECLARED, hostTriple: TRIPLE, spawn: cleanCc() });
  assert.equal(r?.level, 'WARN', JSON.stringify(r));
  assert.match(r.why, /CFLAGS="-O3 -mavx2" is set/);
  assert.deepEqual(r.withholds, { offer: ['eprfs'] });
});

test('c-baseline: a manifest run.cargo.env C-family key withholds that project only', (t) => {
  const root = scratch(t);
  put(root, 'genesis/agentic/pool-policy.json', JSON.stringify({ declared_targets: DECLARED }));
  const tuned = { ...orchestrator, run: { ...orchestrator.run, cargo: { workspace: 'elohim/eprfs', env: { CXXFLAGS: '-march=native' } } } };
  const r = checkCBaselineOffer({ root, projects: [eprfs, tuned], env: {}, record: DECLARED, hostTriple: TRIPLE, spawn: cleanCc() });
  assert.equal(r?.level, 'WARN', JSON.stringify(r));
  assert.match(r.why, /CXXFLAGS="-march=native" is set/);
  assert.deepEqual(r.withholds, { offer: ['orchestrator'] });
});

test('c-baseline: the gate\'s own declared flags pass, and the probe runs under the build env', (t) => {
  const root = scratch(t);
  put(root, 'genesis/agentic/pool-policy.json', JSON.stringify({ declared_targets: DECLARED, cargo_env_overrides: { eprfs: { HOST_CC: 'gcc-pinned' } } }));
  const calls = [];
  // A stale declared variable in the caller is overwritten by the record's value in the build.
  const r = checkCBaselineOffer({ root, projects: [eprfs], env: { CFLAGS_x86_64_unknown_linux_gnu: '-march=x86-64-v3' }, record: DECLARED, hostTriple: TRIPLE, spawn: cleanCc(calls) });
  assert.equal(r?.level, 'ok', JSON.stringify(r));
  assert.equal(calls[0].cmd, 'gcc-pinned', 'the compiler the gate env names');
  assert.equal(calls[0].env.CFLAGS_x86_64_unknown_linux_gnu, '-march=x86-64');
  assert.equal(calls[0].env.GATE_CARGO_ENV, undefined, 'run-local-gate.sh exports the map and unsets it');
});

test('a withholding WARN reaches the live run as a notice, never a failure; an ordinary WARN does not', () => {
  const appended = [];
  emitLive([
    { check: 'c-baseline', level: 'WARN', why: 'CFLAGS is set\nsecond line', cure: 'unset CFLAGS', withholds: { offer: ['eprfs'] } },
    { check: 'sophia-umd', level: 'WARN', why: 'absent', cure: 'build' },
    { check: 'c-baseline', level: 'ok', withholds: { offer: ['eprfs'] } },
    { check: 'element-dists', level: 'REFUSED', why: 'unbuilt', cure: 'build' },
  ], { GATE_LIVE_RUN: '/run.jsonl' }, (path, event) => appended.push(event));
  assert.equal(appended.length, 2);
  // The notice contract: { kind: 'notice', project, notice: { class: 'offer-withheld', text } }.
  const [notice, red] = appended;
  assert.deepEqual(Object.keys(notice).sort(), ['kind', 'notice', 'project']);
  assert.equal(notice.kind, 'notice');
  assert.equal(notice.project, 'preflight');
  assert.equal(notice.failure, undefined, 'never a red');
  assert.deepEqual(Object.keys(notice.notice).sort(), ['class', 'text']);
  assert.equal(notice.notice.class, 'offer-withheld');
  assert.equal(notice.notice.text, 'c-baseline: offer of eprfs withheld, the gate still runs: CFLAGS is set second line — cure: unset CFLAGS');
  assert.equal(red.kind, 'failure', 'a REFUSED is still a red');
  assert.equal(red.failure.class, 'element-dists');
});

// A tiny repository whose committed manifests make sdk/** an Edge build input.
function fleetRepo(t) {
  const dir = scratch(t);
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_') || k.startsWith('GIT_CONFIG_')));
  const git = (...args) => {
    const r = spawnSync('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', ...args], { encoding: 'utf8', env });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  put(dir, 'e/build-manifest.json', JSON.stringify({ pipeline: 'elohim-edge', jenkinsPath: 'e/Jenkinsfile', steps: { 'cargo-build-storage': { inputs: { sources: ['sdk/**'] }, depends: [] } } }));
  put(dir, 'a/build-manifest.json', JSON.stringify({ pipeline: 'elohim', jenkinsPath: 'Jenkinsfile', steps: { 'build-app': { inputs: { sources: ['app/**'] }, depends: [] } } }));
  git('init', '--quiet', '-b', 'dev');
  git('add', '-A');
  git('commit', '--quiet', '-m', 'base');
  const base = git('rev-parse', 'HEAD');
  const commit = (path, message) => { put(dir, path, 'x\n'); git('add', '-A'); git('commit', '--quiet', '-m', message); return git('rev-parse', 'HEAD'); };
  const spawn = (cmd, args, opts) => spawnSync(cmd, args, { ...opts, env });
  return { dir, base, commit, spawn, git };
}

test('fleet-roll: an undeclared Edge selection on a dev push is a preflight row, and its REFUSED reaches the live run', (t) => {
  const { dir, base, commit, spawn } = fleetRepo(t);
  const tip = commit('sdk/schema.json', 'feat(sdk): one field');
  const env = { GATE_PUSH_TARGETS: 'refs/heads/dev', GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` };
  const rows = runPreflight({ root: dir, projects: [], env, spawn, registry: new Map(), changed: null, fleet: { root: dir, spawn } });
  const fleet = rows.find(r => r.check === 'fleet-roll');
  assert.equal(fleet?.level, 'REFUSED', JSON.stringify(rows));
  assert.match(fleet.why, /CI would select an Edge build and its deploy step for this push to dev: elohim-edge stale steps cargo-build-storage/);
  const appended = [];
  emitLive(rows, { GATE_LIVE_RUN: '/run.jsonl' }, (path, event) => appended.push(event));
  const red = appended.find(e => e.failure.class === 'fleet-roll');
  assert.equal(red.project, 'preflight');
  assert.match(red.failure.excerpt.at(-1), /^cure: .*\[edge:roll\]/);
  // The early block's mark file, holding exactly this ref list, is the only proof that skips it here.
  const mark = join(dir, 'mark');
  const run = extra => runPreflight({ root: dir, projects: [], env: { ...env, ...extra }, spawn, registry: new Map(), changed: null, fleet: { root: dir, spawn } });
  writeFileSync(mark, env.GATE_PUSH_REFS);
  assert.equal(run({ GATE_FLEET_ROLL_MARK: mark }).some(r => r.check === 'fleet-roll'), false);
  writeFileSync(mark, `refs/heads/dev ${base} ${base}`);
  assert.equal(run({ GATE_FLEET_ROLL_MARK: mark }).some(r => r.check === 'fleet-roll'), true, 'a mark for other refs proves nothing');
  assert.equal(run({ GATE_FLEET_ROLL_DONE: String(process.ppid) }).some(r => r.check === 'fleet-roll'), true, 'a parent pid proves nothing');
});

test('fleet-roll under an older hook (no GATE_PUSH_REFS): silent with no Edge build, refused with one', (t) => {
  const { dir, commit, spawn } = fleetRepo(t);
  commit('app/x.ts', 'feat: app');
  const env = { GATE_PUSH_TARGETS: 'refs/heads/dev' };
  const run = changed => runPreflight({ root: dir, projects: [], env, spawn, registry: new Map(), changed, fleet: { root: dir, spawn } });
  const quiet = run(['app/x.ts']);
  assert.equal(quiet.some(r => r.check === 'fleet-roll'), false);
  assert.equal(quiet.some(r => r.level === 'REFUSED'), false, 'the preflight exits 0');
  const red = run(['sdk/schema.json']).find(r => r.check === 'fleet-roll');
  assert.equal(red.level, 'REFUSED');
  assert.match(red.cure, /^check the launcher first: test -x <worktree>\/\.husky\/_\/pre-push .*-c core\.hooksPath=<worktree>\/\.husky\/_/);
});

test('doc-cut: a document cut on a dev push is a preflight row, its REFUSED reaches the live run, and the mark skips it', (t) => {
  const { dir, spawn } = fleetRepo(t);
  const long = Array.from({ length: 300 }, (_, i) => `row ${i}\n`).join('');
  put(dir, 'docs/plan.md', long);
  const git = (...args) => { const r = spawn('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', ...args], { encoding: 'utf8' }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim(); };
  git('add', '-A'); git('commit', '--quiet', '-m', 'add plan');
  const base = git('rev-parse', 'HEAD');
  put(dir, 'docs/plan.md', 'row 0\n');
  git('add', '-A'); git('commit', '--quiet', '-m', 'docs: append a section');
  const tip = git('rev-parse', 'HEAD');
  const env = { GATE_PUSH_TARGETS: 'refs/heads/dev', GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` };
  const run = extra => runPreflight({ root: dir, projects: [], env: { ...env, ...extra }, spawn, registry: new Map(), changed: null, fleet: { root: dir, spawn }, docCut: { root: dir, spawn } });
  const rows = run({});
  const cut = rows.find(r => r.check === 'doc-cut');
  assert.equal(cut?.level, 'REFUSED', JSON.stringify(rows));
  assert.match(cut.why, /push to dev: docs\/plan\.md falls from 300 to 1 lines/);
  const appended = [];
  emitLive(rows, { GATE_LIVE_RUN: '/run.jsonl' }, (path, event) => appended.push(event));
  const red = appended.find(e => e.failure?.class === 'doc-cut');
  assert.equal(red.project, 'preflight');
  assert.match(red.failure.excerpt.at(-1), /^cure: .*\[doc:cut\]/);
  const mark = join(dir, 'dc-mark');
  writeFileSync(mark, env.GATE_PUSH_REFS);
  assert.equal(run({ GATE_DOC_CUT_MARK: mark }).some(r => r.check === 'doc-cut'), false);
  writeFileSync(mark, `refs/heads/dev ${base} ${base}`);
  assert.equal(run({ GATE_DOC_CUT_MARK: mark }).some(r => r.check === 'doc-cut'), true, 'a mark for other refs proves nothing');
});

test('doc-cut: a guard module that cannot load still gives a row, red on a protected push', () => {
  const error = new Error('Cannot find module x');
  const red = docCutRows({ GATE_PUSH_TARGETS: 'refs/heads/dev' }, {}, null, error);
  assert.equal(red.level, 'REFUSED');
  assert.match(red.why, /^the doc-cut check could not load: Cannot find module x$/);
  assert.equal(docCutRows({ GATE_PUSH_TARGETS: 'refs/heads/self/a' }, {}, null, error).level, 'WARN');
});

test('reviewed-texts: a text changed since landing-checks.mjs was written from it warns with file and digest, and never refuses', t => {
  const top = fileURLToPath(new URL('../../', import.meta.url));
  const HOOK = '.husky/pre-push.bash';
  const CHECKS = 'genesis/orchestrator/landing-checks.mjs';
  const live = path => readFileSync(join(top, path), 'utf8');
  const asked = (edits = {}, changed = [HOOK]) => checkReviewedTexts({ changed,
    read: paths => paths.map(path => (path in edits ? edits[path] : live(path))) });
  // The repository's own table is read whole, and each digest here is the one that landing-checks.mjs makes.
  const gone = asked(Object.fromEntries(Object.keys(REVIEWED).map(path => [path, null])));
  assert.deepEqual(gone.cure.match(/\S+ gone/g), Object.keys(REVIEWED).map(path => `${path} gone`));
  for (const path of Object.keys(REVIEWED)) {
    // A comment or an empty line after a backslash is not passed over: it changes what the text does.
    const edited = `${live(path)}\nx = 1\n\n# a note\n// a note\ny \\\\\n# kept\ny \\\\\n// kept\ny \\\\\n\n`;
    const old = asked({ [path]: edited }, [path]);
    assert.equal(old.level, 'WARN');
    assert.ok(old.why.includes(path) && old.why.includes('This push is not affected'), old.why);
    assert.ok(old.cure.includes(`${path} ${reviewedDigest(path, edited)}`), old.cure);
  }
  // Only a push that changes one of them, or the table, is asked; an unknown range is.
  const edits = { [HOOK]: 'exit 1\n' };
  assert.equal(asked(edits, ['docs/a.md']), null);
  assert.equal(asked(edits, ['genesis/orchestrator/gate-live.mjs']), null);
  assert.equal(asked(edits, [CHECKS]).level, 'WARN');
  assert.equal(asked(edits, null).level, 'WARN');
  // A table of another form is said, not passed over; a tree without the landing programs has none.
  assert.match(asked({ [CHECKS]: 'export const REVIEWED = {};\n' }).why, /could not be read/);
  assert.match(asked({ [CHECKS]: live(CHECKS).replace(`  '${HOOK}': '`, `  '${HOOK}': "`) }).why, /could not be read/);
  assert.equal(asked({ [CHECKS]: null }), null);

  const root = scratch(t);
  for (const path of [CHECKS, ...Object.keys(REVIEWED)]) put(root, path, live(path));
  put(root, HOOK, 'exit 1\n');
  const rows = runPreflight({ root, projects: [], env: {}, spawn: () => ({ status: 1, stdout: '', stderr: '' }), registry: new Map(), changed: [HOOK] });
  assert.equal(rows.find(r => r.check === 'reviewed-texts')?.level, 'WARN', JSON.stringify(rows));
});

/** A repository with a small hook, the table that names it, and a push of dev that changes only the hook and a document. */
function reviewedRepo(t) {
  const { dir, git, spawn } = fleetRepo(t);
  const HOOK = '.husky/pre-push.bash';
  const CHECKS = 'genesis/orchestrator/landing-checks.mjs';
  const table = text => put(dir, CHECKS, `export const REVIEWED = Object.freeze({\n  '${HOOK}': '${reviewedDigest(HOOK, text)}',\n});\n`);
  const commit = () => { git('add', '-A'); git('commit', '--quiet', '-m', 'x'); return git('rev-parse', 'HEAD'); };
  put(dir, HOOK, 'one\n');
  table('one\n');
  const base = commit();
  put(dir, HOOK, 'two\n');
  put(dir, 'docs/a.md', 'a\n');
  const tip = commit();
  const push = (to, from = base, ref = 'refs/heads/dev') => ({ GATE_PUSH_REFS: `${ref} ${to} ${from}` });
  return { dir, spawn, HOOK, table, commit, base, tip, push };
}

test('reviewed-texts: a push of dev is asked by its commit, not by the working files, and the mark skips the later row', t => {
  const { dir, spawn, HOOK, table, commit, base, tip, push } = reviewedRepo(t);
  const asked = [];
  const ask = env => { asked.length = 0; return pushedReviewedTexts({ root: dir, env, spawn: (cmd, args, options) => { asked.push(args[2]); return spawn(cmd, args, options); } }); };
  // The working files hold the renewed table already, and the pushed commit does not.
  table('two\n');
  const [old, ...more] = ask(push(tip));
  assert.deepEqual([old.level, more], ['WARN', []]);
  assert.ok(old.cure.endsWith(`${HOOK} ${reviewedDigest(HOOK, 'two\n')}`), old.cure);
  assert.equal(asked.filter(verb => verb === 'cat-file').length, 3, 'whether the old tip is here, the table, and all texts at once');
  assert.equal(ask({ GATE_PUSH_REFS: `${push(tip).GATE_PUSH_REFS}\n${push(tip, base, 'refs/heads/main').GATE_PUSH_REFS}` }).length, 1, 'the same row once');
  assert.equal(ask(push(tip, base, 'refs/heads/self/x')), null);
  assert.deepEqual(asked, []);
  // And the other way round: the commit is in order, and the working files are not.
  const renewed = commit();
  put(dir, HOOK, 'three\n');
  assert.deepEqual(ask(push(renewed)).map(r => r.level), ['ok']);
  put(dir, 'docs/a.md', 'b\n');
  assert.deepEqual(ask(push(commit(), base)).map(r => r.level), ['WARN']);

  const mark = join(dir, 'rt-mark');
  const later = refs => { writeFileSync(mark, refs); return runPreflight({ root: dir, projects: [], env: { ...push(tip), GATE_REVIEWED_TEXTS_MARK: mark }, spawn, registry: new Map(), changed: [HOOK], fleet: { root: dir, spawn } }).some(r => r.check === 'reviewed-texts'); };
  assert.deepEqual([later(push(tip).GATE_PUSH_REFS), later(push(base).GATE_PUSH_REFS)], [false, true]);
});

test('reviewed-texts: the hook asks early on a push to dev or main, and no answer or an older program stops it', t => {
  const { dir, tip, push } = reviewedRepo(t);
  const hook = readFileSync(fileURLToPath(new URL('../../.husky/pre-push.bash', import.meta.url)), 'utf8');
  const [start, end] = ['# Reviewed texts (seconds', '# ── Reviewed texts end'].map(mark => hook.indexOf(mark));
  assert.ok(start > 0 && end > start && end < hook.indexOf('# Nothing changed — let it through') && end < hook.indexOf('# ── .ci-ignore filter'));
  const PROGRAM = 'genesis/orchestrator/gate-preflight.mjs';
  const run = (env, program) => {
    put(dir, PROGRAM, program);
    const r = spawnSync('bash', ['-c', `${hook.slice(start, end)}\n[ -s "$GATE_REVIEWED_TEXTS_MARK" ] && echo marked\ngate_remove_reviewed_texts_mark\necho goes on`],
      { cwd: dir, env: { ...process.env, GATE_ROOT: dir, ...env }, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout;
  };
  const real = `import { main } from ${JSON.stringify(new URL('./gate-preflight.mjs', import.meta.url).href)};\nprocess.exitCode = main(process.argv.slice(2)); // '--reviewed-texts'\n`;
  assert.match(run(push(tip), real), /^\[preflight\] WARN reviewed-texts: \.husky\/pre-push\.bash changed since .*\n\[preflight\] {3}cure: .*\nmarked\ngoes on\n$/);
  assert.doesNotMatch(run({ GATE_PUSH_REFS: `${push(tip).GATE_PUSH_REFS}\n${push(tip, undefined, 'refs/heads/self/x').GATE_PUSH_REFS}` }, real), /marked/, 'the later preflight still asks for the other branch');
  assert.match(run({ ...push(tip), GATE_ROOT: join(dir, 'gone') }, real), /^\[preflight\] WARN reviewed-texts: it could not be asked: .*\ngoes on\n$/);
  const loud = "console.log('started');\nprocess.exitCode = 1;\n";
  assert.equal(run(push(tip), `${loud}// '--reviewed-texts'\n`), 'started\ngoes on\n');
  assert.equal(run(push(tip), loud), 'goes on\n', 'an older program would run its whole preflight');
  assert.equal(run(push(tip, undefined, 'refs/heads/self/x'), `${loud}// '--reviewed-texts'\n`), 'goes on\n');
});

const PIN_FILES = { inventory: 'genesis/orchestrator/gate-bootstrap-inventory.json', key: 'genesis/orchestrator/gate-recipe-key.mjs' };
const hex = text => createHash('sha256').update(text).digest('hex');
const BODY = [['just body']];

/** A repository whose two pin files hold one pin of each kind, all in order, and a `just` that dumps it. */
function pinnedRepo(t) {
  const { dir, git, spawn: real } = fleetRepo(t);
  const texts = {
    'bin/tool.py': 'tool\n', 'gates/a.sh': 'a\n', 'gates/a.fixture': 'fixture\n', 'crate/justfile': 'crate gate:\n',
    'crate/.cargo/config.toml': '[build]\n', justfile: '_gate-body:\n    just body\n', 'scripts/check-reach.mjs': 'reach\n',
    'genesis/orchestrator/suite-run.mjs': 'run\n', 'genesis/orchestrator/suite-reads.json': '{}\n', 'genesis/orchestrator/justfile': 'gate:\n',
  };
  for (const [path, text] of Object.entries(texts)) put(dir, path, text);
  const key = [
    "export const ADMITTED_JUST = Object.freeze(['just 1.58.0']);",
    "const REACH_PROGRAM = 'scripts/check-reach.mjs';", `const REACH_SHA256 = '${hex('reach\n')}';`,
    'const NAMED_SUITE = {', "  path: 'genesis/orchestrator/suite-run.mjs',", "  list: 'genesis/orchestrator/suite-reads.json',",
    '  binding: {', "    file: 'genesis/orchestrator/justfile', recipe: 'gate',", '  },', '};',
    `  dispatch = sha(sources.get(runner) ?? '') === '${hex('run\n')}' &&`, `    sha(sources.get(list) ?? '') === '${hex('{}\n')}';`,
    `  if (sha(sources.get(file) ?? '') !== '${hex('gate:\n')}') {`, '',
  ].join('\n');
  put(dir, PIN_FILES.key, key);
  const pin = text => ({ mode: '100644', sha256: hex(text) });
  const inventory = {
    programs: { 'bin/tool.py': pin('tool\n'), [PIN_FILES.key]: pin(key) },
    recipes: { 'gates/a.sh': { ...pin('a\n'), fixtureInputs: { 'gates/a.fixture': pin('fixture\n') } } },
    cargoSteps: { body: { dir: 'crate', bodySha256: hex(JSON.stringify(BODY)) }, file: { dir: 'crate', fileSha256: hex('crate gate:\n') } },
    lookup: { cargo: { workspaceConfigs: { 'crate/sub': { directory: 'crate', ...pin('[build]\n') } } }, node: { authenticatedPackageClosure: 'a'.repeat(64) } },
  };
  const write = edit => { const next = structuredClone(inventory); edit?.(next); put(dir, PIN_FILES.inventory, JSON.stringify(next, null, 2)); };
  write();
  const just = { version: 'just 1.58.0', body: BODY };
  const spawn = (cmd, args, options) => (cmd !== 'just' ? real(cmd, args, options) : args[0] === '--version'
    ? { status: 0, stdout: `${just.version}\n` } : { status: 0, stdout: JSON.stringify({ recipes: { '_gate-body': { body: just.body } } }) });
  const commit = () => { git('add', '-A'); git('commit', '--quiet', '--allow-empty', '-m', 'x'); return git('rev-parse', 'HEAD'); };
  const base = commit();
  const push = (tip, ref = 'refs/heads/dev') => ({ GATE_PUSH_REFS: `${ref} ${tip} ${base}` });
  const ask = (env = {}, changed = null, projects = []) => checkAuditedPins({ root: dir, env, changed, projects, spawn });
  return { dir, git, spawn, just, write, commit, base, push, ask, key, texts };
}

test('audited-pins: one stale pin of any kind, in either file, refuses a dev push and is named with its file', t => {
  const { dir, commit, push, ask, just, texts, write, key } = pinnedRepo(t);
  assert.deepEqual(ask(push(commit())).map(r => r.level), ['ok']);
  for (const [path, named] of [
    ['bin/tool.py', `${PIN_FILES.inventory} programs["bin/tool.py"].sha256`],
    ['gates/a.sh', `${PIN_FILES.inventory} recipes["gates/a.sh"].sha256`],
    ['gates/a.fixture', `${PIN_FILES.inventory} recipes["gates/a.sh"].fixtureInputs["gates/a.fixture"].sha256`],
    ['crate/justfile', `${PIN_FILES.inventory} cargoSteps["file"].fileSha256`],
    ['crate/.cargo/config.toml', `${PIN_FILES.inventory} lookup.cargo.workspaceConfigs["crate/sub"].sha256`],
    ['scripts/check-reach.mjs', `${PIN_FILES.key} REACH_SHA256`],
    ['genesis/orchestrator/suite-run.mjs', `${PIN_FILES.key} NAMED_SUITE runner`],
    ['genesis/orchestrator/suite-reads.json', `${PIN_FILES.key} NAMED_SUITE list`],
    ['genesis/orchestrator/justfile', `${PIN_FILES.key} NAMED_SUITE file`],
  ]) {
    put(dir, path, 'edited\n');
    const rows = ask(push(commit()), [path]);
    assert.deepEqual(rows.map(r => r.level), ['REFUSED'], path);
    assert.match(rows[0].why, /^1 stale pin: /, `${path}: ${rows[0].why}`);
    assert.ok(rows[0].why.includes(named), rows[0].why);
    assert.ok(rows[0].cure.includes(hex('edited\n')), rows[0].cure);
    put(dir, path, texts[path]);
  }
  just.body = [['another body']];
  const [body] = ask(push(commit()), ['justfile']);
  assert.equal(body.level, 'REFUSED');
  assert.ok(body.why.includes(`${PIN_FILES.inventory} cargoSteps["body"].bodySha256`), body.why);
  just.body = BODY;
  // A change of the key file moves its own pin in the inventory.
  put(dir, PIN_FILES.key, `${key}// more\n`);
  assert.ok(ask(push(commit()), [PIN_FILES.key])[0].why.includes(`programs["${PIN_FILES.key}"]`));
  put(dir, PIN_FILES.key, key);
  // A file that is gone, and one whose mode moved.
  write(d => { d.programs['bin/gone.py'] = { mode: '100644', sha256: hex('x') }; });
  assert.match(ask(push(commit()))[0].why, /bin\/gone\.py"\]\.sha256 \(pinned [0-9a-f]{12}, the file is gone\)/);
  write(d => { d.programs['bin/tool.py'].mode = '100755'; });
  assert.match(ask(push(commit()))[0].why, /tool\.py"\]\.mode \(pinned 100755, now 100644\)/);
});

test('audited-pins: the pushed commit is judged, not the working files, and only a push of dev or main refuses', t => {
  const { dir, commit, push, ask, base, spawn } = pinnedRepo(t);
  put(dir, 'bin/tool.py', 'edited\n');
  assert.deepEqual(ask(push(base)).map(r => r.level), ['ok'], 'an edit that is not pushed');
  assert.deepEqual(ask().map(r => r.level), ['WARN'], 'by hand the working files are read');
  const tip = commit();
  put(dir, 'bin/tool.py', 'tool\n');
  assert.deepEqual(ask(push(tip)).map(r => r.level), ['REFUSED']);
  assert.deepEqual(ask(push(tip, 'refs/heads/main')).map(r => r.level), ['REFUSED']);
  assert.deepEqual(ask(push(tip, 'refs/heads/self/x')).map(r => r.level), ['WARN']);
  const both = `${push(tip, 'refs/heads/self/x').GATE_PUSH_REFS}\n${push(tip).GATE_PUSH_REFS}`;
  assert.deepEqual(ask({ GATE_PUSH_REFS: both }).map(r => r.level), ['REFUSED'], 'one commit is judged once, at its strictest');
  assert.equal(ask({ GATE_PUSH_REFS: `refs/heads/dev ${'0'.repeat(40)} ${base}` }), null, 'a deletion pushes no commit');
  // A push that touches no pinned file and neither pin file is not asked; an unknown range is.
  assert.equal(ask(push(tip), ['docs/a.md']), null);
  assert.deepEqual(ask(push(tip), null).map(r => r.level), ['REFUSED']);
  // Nor is a pin that was stale before passed over when a gate that holds the pins will run.
  assert.equal(ask(push(tip), ['docs/a.md'], [{ name: 'elohim-app' }]), null);
  assert.deepEqual(ask(push(tip), ['docs/a.md'], [{ name: 'orchestrator' }]).map(r => r.level), ['REFUSED']);
  // And it is a row of the preflight, before any gate.
  const rows = runPreflight({ root: dir, projects: [], env: push(tip), spawn, registry: new Map(), changed: ['bin/tool.py'], fleet: { root: dir, spawn } });
  assert.equal(rows.find(r => r.check === 'audited-pins')?.level, 'REFUSED', JSON.stringify(rows));
});

test('audited-pins: a pin that is missing or mistyped is a stale one', t => {
  const { dir, commit, push, ask, key, write } = pinnedRepo(t);
  const why = edit => { write(edit); const [r] = ask(push(commit())); assert.equal(r.level, 'REFUSED', r.why); return r.why; };
  assert.match(why(d => { delete d.programs['bin/tool.py'].sha256; }), /^1 stale pin: \S+ programs\["bin\/tool\.py"\]\.sha256 \(pinned nothing,/);
  assert.match(why(d => { delete d.programs['bin/tool.py'].mode; }), /^1 stale pin: \S+ programs\["bin\/tool\.py"\]\.mode \(pinned nothing,/);
  assert.match(why(d => { delete d.cargoSteps.body.bodySha256; }), /^1 stale pin: \S+ cargoSteps\["body"\]\.fileSha256 \(pinned nothing,/);
  for (const [digest, name] of [[hex('reach\n'), 'REACH_SHA256'], [hex('run\n'), 'NAMED_SUITE runner']]) {
    const short = key.replace(digest, digest.slice(1));
    put(dir, PIN_FILES.key, short);
    assert.ok(why(d => { d.programs[PIN_FILES.key].sha256 = hex(short); }).startsWith(`1 stale pin: ${PIN_FILES.key} ${name} (`));
  }
});

test('audited-pins: a digest written in two halves is said, not refused', t => {
  const { dir, commit, push, ask, key, write } = pinnedRepo(t);
  for (const digest of [hex('reach\n'), hex('run\n')]) {
    const halves = key.replace(`'${digest}'`, `'${digest.slice(0, 32)}' +\n  '${digest.slice(32)}'`);
    assert.notEqual(halves, key);
    put(dir, PIN_FILES.key, halves);
    write(d => { d.programs[PIN_FILES.key].sha256 = hex(halves); });
    const [r] = ask(push(commit()));
    assert.equal(r.level, 'WARN', r.why);
    assert.match(r.why, /gate-recipe-key\.mjs line \d+ holds a digest in a form this check does not know/);
  }
});

test('audited-pins: a pushed commit is read as it is, and no import of its justfile is followed', t => {
  const { dir, git, spawn, commit, push, texts } = pinnedRepo(t);
  // The fixture's own spawn drops the environment, which is what is under test here.
  const calls = [];
  const asGiven = (cmd, args, options) => { calls.push(cmd); return (cmd === 'just' ? spawn : spawnSync)(cmd, args, options); };
  const ask = env => checkAuditedPins({ root: dir, env, spawn: asGiven });
  const tip = commit();
  put(dir, 'other', 'other\n');
  git('replace', git('rev-parse', `${tip}:bin/tool.py`), git('hash-object', '-w', 'other'));
  assert.deepEqual(ask(push(tip)).map(r => r.level), ['ok']);
  put(dir, 'justfile', `import '/etc/hostname'\n${texts.justfile}`);
  const next = commit();
  calls.length = 0;
  const [r] = ask(push(next));
  assert.equal(r.level, 'WARN');
  assert.match(r.why, /the justfile has an import or module/);
  assert.ok(!calls.includes('just'));
});

test('audited-pins: what could not be compared is said, never passed over', t => {
  const { dir, commit, push, ask, just, key, write } = pinnedRepo(t);
  just.version = 'just 9.9.9';
  const [other] = ask(push(commit()));
  assert.equal(other.level, 'WARN');
  assert.match(other.why, /cargoSteps\["body"\]\.bodySha256 not compared: just 9\.9\.9 is not an admitted version/);
  assert.match(other.cure, /^put an admitted just first on PATH/);
  just.version = 'just 1.58.0';
  const odd = `${key}const ODD = '${'b'.repeat(64)}';\n`;
  put(dir, PIN_FILES.key, odd);
  write(d => { d.programs[PIN_FILES.key].sha256 = hex(odd); d.lookup.odd = 'c'.repeat(64); });
  const [strange] = ask(push(commit()));
  assert.equal(strange.level, 'WARN');
  assert.match(strange.why, /gate-recipe-key\.mjs line \d+ holds a digest in a form this check does not know/);
  assert.match(strange.why, /gate-bootstrap-inventory\.json lookup\["odd"\] holds a digest in a form this check does not know/);
  put(dir, PIN_FILES.inventory, '{');
  const [broken] = ask(push(commit()));
  assert.equal(broken.level, 'REFUSED');
  assert.match(broken.why, /gate-bootstrap-inventory\.json could not be read/);
  assert.equal(checkAuditedPins({ root: scratch(t), env: {} }), null, 'a tree without the inventory');
  const red = auditedPinRows({ env: push('a'.repeat(40)) }, null, new Error('no module'));
  assert.deepEqual([red.level, /could not load: no module/.test(red.why)], ['REFUSED', true]);
});

test('audited-pins: the hook asks before the early passes, a stale pin is a red leg, and the mark skips the later row', t => {
  const { dir, git, spawn, commit, base, push } = pinnedRepo(t);
  const hook = readFileSync(fileURLToPath(new URL('../../.husky/pre-push.bash', import.meta.url)), 'utf8');
  const [start, end] = ['# Audited pins (seconds', '# ── Audited pins end'].map(mark => hook.indexOf(mark));
  assert.ok(start > 0 && end > start && end < hook.indexOf('# Nothing changed — let it through') && end < hook.indexOf('# ── .ci-ignore filter'));
  const run = (env, program) => {
    put(dir, 'genesis/orchestrator/gate-preflight.mjs', program);
    const r = spawnSync('bash', ['-c', `gate_step_reading() { echo "reading $2 $3 $1"; return "$1"; }\nleg_red() { echo "red $1: $2"; }\n${hook.slice(start, end)}
[ -s "$GATE_AUDITED_PINS_MARK" ] && echo marked\ngate_remove_audited_pins_mark\necho goes on`],
    { cwd: dir, env: { ...process.env, GATE_ROOT: dir, GATE_LIVE_RUN: '', ...env }, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout;
  };
  const real = `import { main } from ${JSON.stringify(new URL('./gate-preflight.mjs', import.meta.url).href)};\nprocess.exitCode = main(process.argv.slice(2)); // '--audited-pins'\n`;
  put(dir, 'docs/a.md', 'a\n');
  const plain = commit();
  assert.equal(run(push(plain), real), 'reading audited-pins ran 0\ngoes on\n', 'nothing pinned was pushed: no row, and the later preflight still asks');
  put(dir, 'bin/tool.py', 'edited\n');
  const tip = commit();
  const red = run(push(tip), real);
  assert.match(red, /^\[preflight\] REFUSED audited-pins: \d+ stale pin/);
  assert.match(red, /programs\["bin\/tool\.py"\]\.sha256/);
  assert.match(red, /\nreading audited-pins ran 3\nred audited-pins: the audited-pins check is red \(above\)[^\n]*\nmarked\ngoes on\n$/);
  const other = push(tip, 'refs/heads/self/x');
  assert.match(run(other, real), /^\[preflight\] WARN audited-pins: [\s\S]*\nreading audited-pins ran 0\ngoes on\n$/, 'after a warning the later preflight asks again');
  assert.doesNotMatch(run({ GATE_PUSH_REFS: `${push(tip).GATE_PUSH_REFS}\n${other.GATE_PUSH_REFS}` }, real), /marked/, 'several refs: the later preflight asks again');
  const broken = "process.exitCode = 1; // '--audited-pins'\n";
  assert.match(run(push(tip), broken), /\nred audited-pins: the audited-pins check could not run \(node exit 1, above\) on a push to dev or main\ngoes on\n$/);
  assert.match(run(other, broken), /\n\[preflight\] WARN audited-pins: the check could not run \(node exit 1, above\)[^\n]*\ngoes on\n$/);
  assert.match(run(push(tip), 'process.exitCode = 1;\n'), /^\[preflight\] WARN audited-pins: this worktree's gate-preflight\.mjs is older[^\n]*\ngoes on\n$/, 'an older program would run its whole preflight');
  // A new main at the tip of dev has no range of its own; and one ref's change asks nothing of another ref.
  git('update-ref', 'refs/remotes/origin/dev', tip);
  assert.match(run({ GATE_PUSH_REFS: `refs/heads/main ${tip} ${'0'.repeat(40)}` }, real), /^\[preflight\] REFUSED audited-pins/);
  put(dir, 'docs/a.md', 'b\n');
  const inherits = commit();
  const two = `refs/heads/dev ${inherits} ${tip}\n${other.GATE_PUSH_REFS}`;
  assert.match(run({ GATE_PUSH_REFS: two }, real), /^\[preflight\] WARN audited-pins: [\s\S]*ran 0\ngoes on\n$/);
  assert.deepEqual(pushedPinRows({ root: dir, projects: [{ name: 'orchestrator' }], env: { GATE_PUSH_REFS: two }, spawn, changed: ['bin/tool.py'] })
    .map(r => r.level), ['WARN']);
  // A replacement object cannot take a changed path out of the range.
  git('replace', tip, plain);
  assert.match(run(push(tip), real), /^\[preflight\] REFUSED audited-pins/);
  git('replace', '-d', tip);
  const mark = join(dir, 'pins-mark');
  const later = refs => { writeFileSync(mark, refs); return runPreflight({ root: dir, projects: [], env: { ...push(tip), GATE_AUDITED_PINS_MARK: mark }, spawn, registry: new Map(), changed: ['bin/tool.py'], fleet: { root: dir, spawn } }).some(r => r.check === 'audited-pins'); };
  assert.deepEqual([later(push(tip).GATE_PUSH_REFS), later(push(base).GATE_PUSH_REFS)], [false, true]);
});

test("audited-pins: every digest in this repository's two pin files is in a known form", () => {
  const live = path => readFileSync(fileURLToPath(new URL(`../../${path}`, import.meta.url)), 'utf8');
  const { pins, unknown } = heldPins(live(PIN_FILES.inventory), live(PIN_FILES.key));
  assert.deepEqual(unknown, []);
  assert.deepEqual(pins.filter(pin => pin.file === PIN_FILES.key).map(pin => pin.pin),
    ['REACH_SHA256', 'DNA_SHA256', 'NAMED_SUITE runner', 'NAMED_SUITE list', 'NAMED_SUITE file']);
  assert.ok(pins.filter(pin => pin.file === PIN_FILES.inventory).length > 100);
});

test('station-tick: an unfulfilled tick on a dev push is a WARN preflight row, never a red, and the mark skips it', (t) => {
  const { dir, spawn } = fleetRepo(t);
  const plan = 'genesis/docs/superpowers/plans/p.md';
  const git = (...args) => { const r = spawn('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', ...args], { encoding: 'utf8' }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim(); };
  put(dir, plan, '# P\n\n- [ ] **A** — a station (serves h)\n');
  git('add', '-A'); git('commit', '--quiet', '-m', 'plan');
  const base = git('rev-parse', 'HEAD');
  put(dir, plan, '# P\n\n- [x] **A** — a station (serves h)\n');
  git('add', '-A'); git('commit', '--quiet', '-m', 'tick A by hand');
  const tip = git('rev-parse', 'HEAD');
  const answer = { reconciliation: { assertions: [{ gap_id: 'h/A', authored_state: 'open', station: { path: plan, line: 3 } }], unplaced: [] } };
  const eprSpawn = (cmd, args, opts) => (cmd === 'fake-epr' ? { status: 0, stdout: JSON.stringify(answer), stderr: '' } : spawn(cmd, args, opts));
  const env = { GATE_PUSH_TARGETS: 'refs/heads/dev', GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` };
  const run = extra => runPreflight({ root: dir, projects: [], env: { ...env, ...extra }, spawn, registry: new Map(), changed: null, fleet: { root: dir, spawn }, docCut: { root: dir, spawn }, stationTick: { root: dir, spawn: eprSpawn, epr: 'fake-epr' } });
  const rows = run({});
  const tick = rows.find(r => r.check === 'station-tick');
  assert.equal(tick?.level, 'WARN', JSON.stringify(rows));
  assert.match(tick.why, /ticks station h\/A, which this checkout's ledger reads as open; a box means fulfilled by a registered actor$/);
  assert.equal(rows.some(r => r.level === 'REFUSED'), false);
  const appended = [];
  emitLive(rows, { GATE_LIVE_RUN: '/run.jsonl' }, (path, event) => appended.push(event));
  assert.equal(appended.some(e => e.failure?.class === 'station-tick'), false, 'a WARN is never a live red');
  const mark = join(dir, 'st-mark');
  writeFileSync(mark, env.GATE_PUSH_REFS);
  assert.equal(run({ GATE_STATION_TICK_MARK: mark }).some(r => r.check === 'station-tick'), false);
  assert.equal(run({ GATE_STATION_TICK: 'off' }).some(r => r.check === 'station-tick'), false);
});

test('station-tick: a guard module that cannot load gives one WARN, never a red, and nothing under off', () => {
  const error = new Error('Cannot find module y');
  const warn = stationTickRows({ GATE_PUSH_TARGETS: 'refs/heads/dev', GATE_PUSH_REFS: 'refs/heads/dev a b' }, {}, null, error);
  assert.equal(warn.level, 'WARN');
  assert.match(warn.why, /^the station-tick check could not load, so it is unmeasured: Cannot find module y$/);
  assert.deepEqual(stationTickRows({ GATE_STATION_TICK: 'off' }, {}, null, error), []);
});

test('station-check: a refused stations history on a dev push is a REFUSED preflight row that reaches the live run, and the mark skips it', (t) => {
  const { dir, spawn } = fleetRepo(t);
  const git = (...args) => { const r = spawn('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', ...args], { encoding: 'utf8' }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim(); };
  put(dir, 'a/.epr-meta/alpha.habit.md', 'atom\n');
  git('add', '-A'); git('commit', '--quiet', '-m', 'atom');
  const base = git('rev-parse', 'HEAD');
  put(dir, 'a/.epr-meta/alpha.stations.md', 'stations\n');
  git('add', '-A'); git('commit', '--quiet', '-m', 'declare');
  const tip = git('rev-parse', 'HEAD');
  const line = `${tip.slice(0, 12)} a/.epr-meta/alpha.stations.md: refusal 9: removed — keep the file`;
  const asked = [];
  const eprSpawn = (cmd, args, opts) => {
    if (cmd !== 'fake-epr') return spawn(cmd, args, opts);
    asked.push(args);
    return { status: 3, stdout: `${line}\n`, stderr: '' };
  };
  const env = { GATE_PUSH_TARGETS: 'refs/heads/dev', GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` };
  const run = extra => runPreflight({ root: dir, projects: [], env: { ...env, ...extra }, spawn, registry: new Map(), changed: null, fleet: { root: dir, spawn }, docCut: { root: dir, spawn }, stationTick: { root: dir, spawn }, stationCheck: { root: dir, spawn: eprSpawn, epr: 'fake-epr' } });
  const rows = run({});
  const red = rows.find(r => r.check === 'station-check');
  assert.equal(red?.level, 'REFUSED', JSON.stringify(rows));
  assert.equal(red.why, `push to dev: ${line}`);
  assert.deepEqual(asked, [['flow', 'station', 'check', `${base}..${tip}`, '--root', dir]]);
  const appended = [];
  emitLive(rows, { GATE_LIVE_RUN: '/run.jsonl' }, (path, event) => appended.push(event));
  assert.equal(appended.find(e => e.failure?.class === 'station-check')?.project, 'preflight');
  const mark = join(dir, 'sc-mark');
  writeFileSync(mark, env.GATE_PUSH_REFS);
  assert.equal(run({ GATE_STATION_CHECK_MARK: mark }).some(r => r.check === 'station-check'), false);
  assert.equal(run({ GATE_STATION_CHECK: 'off' }).some(r => r.check === 'station-check'), false);
});

test('station-check: the arm prints one line when the verb read revisions and nothing refused, and nothing when it read none', () => {
  assert.deepEqual(stationCheckLines([{ check: 'station-check', level: 'ok', why: '2 revision(s) read, nothing refused', cure: '' }]),
    ['station-check: 2 revision(s) read, nothing refused']);
  assert.deepEqual(stationCheckLines([]), []);
  assert.deepEqual(stationCheckLines([{ check: 'station-check', level: 'REFUSED', why: 'push to dev: x refusal 4', cure: 'c' }]),
    ['[preflight] REFUSED station-check: push to dev: x refusal 4\n[preflight]   cure: c']);
});

test('station-check: a guard module that cannot load still gives a row, red on a protected push, nothing under off', () => {
  const error = new Error('Cannot find module z');
  const red = stationCheckRows({ GATE_PUSH_TARGETS: 'refs/heads/dev' }, {}, null, error);
  assert.equal(red.level, 'REFUSED');
  assert.match(red.why, /^the station-check check could not load: Cannot find module z$/);
  assert.equal(stationCheckRows({ GATE_PUSH_TARGETS: 'refs/heads/self/a' }, {}, null, error).level, 'WARN');
  assert.deepEqual(stationCheckRows({ GATE_STATION_CHECK: 'off', GATE_PUSH_TARGETS: 'refs/heads/dev' }, {}, null, error), []);
});

test('fleet-roll: a guard module that cannot load still gives a row, red on a protected push in every mode', () => {
  const error = new Error("Cannot find package 'picomatch'");
  const red = fleetRollRows({ GATE_PUSH_TARGETS: 'refs/heads/dev' }, null, {}, null, error);
  assert.equal(red.level, 'REFUSED');
  assert.match(red.why, /^the fleet-roll check could not load: Cannot find package 'picomatch'$/);
  assert.equal(fleetRollRows({ GATE_PUSH_TARGETS: 'refs/heads/self/a' }, null, {}, null, error).level, 'WARN');
  assert.equal(fleetRollRows({}, ['x'], {}, null, error).level, 'WARN');
});

test('on-red policy: env, then pool-policy.json, then continue', (t) => {
  const root = scratch(t);
  assert.deepEqual(onRedPolicy({ env: {}, root }), { mode: 'continue', from: 'default' });
  put(root, 'genesis/agentic/pool-policy.json', JSON.stringify({ gate_on_red: { mode: 'stop' } }));
  assert.equal(onRedPolicy({ env: {}, root }).mode, 'stop');
  assert.equal(onRedPolicy({ env: { GATE_ON_RED: 'continue' }, root }).mode, 'continue');
});

test('gates run cheapest first by recorded p90; attested first, unknown as two minutes, ties stable', () => {
  const row = (project, value) => ({ project, kind: 'pre-push', exit: 'ok', value });
  const rows = [row('eprfs', 5200), row('orchestrator', 900), row('rust-style', 20)];
  const p = (name, kind = 'just') => ({ name, run: { kind } });
  const ordered = orderByCost([p('eprfs'), p('orchestrator'), p('new-a'), p('rust-style'), p('brit', 'attested'), p('new-b')], { rows });
  assert.deepEqual(ordered.map(x => x.name), ['brit', 'rust-style', 'new-a', 'new-b', 'orchestrator', 'eprfs']);
});

test('harvest names recurring reds, late cheap reds and time spent after the first red', (t) => {
  const root = scratch(t);
  // liveRoot needs a git checkout.
  const init = spawnSync('git', ['-C', root, 'init', '--quiet']);
  assert.equal(init.status, 0);
  let clock = Date.parse('2026-11-01T10:00:00Z');
  const now = () => new Date(clock);
  for (const i of [1, 2]) {
    const { path } = openRun({ root, sha: `${i}`.repeat(40), target: 'refs/heads/dev', now });
    clock += 40 * 60 * 1000; // a long gate first
    appendEvent(path, { kind: 'failure', project: 'preflight', failure: { class: 'element-dists', excerpt: ['unbuilt'] } }, { now });
    appendEvent(path, { kind: 'gate-verdict', project: 'preflight', verdict: { exit: 1, seconds: 2 } }, { now });
    clock += 30 * 60 * 1000;
    closeRun(path, 'failed', { now });
    clock += 60 * 1000;
  }
  const result = harvest({ root, last: 10 });
  assert.equal(result.runs, 2);
  const kinds = result.slices.map(s => s.kind);
  assert.ok(kinds.includes('recurring'), kinds.join(','));
  assert.ok(kinds.includes('late-cheap-red'), kinds.join(','));
  assert.ok(kinds.includes('spent-after-red'), kinds.join(','));
  const lines = formatHarvest(result);
  assert.match(lines[0], /QoL slice/);
  assert.ok(lines.some(line => line.includes('preflight/element-dists red in 2 of the last 2 runs')), lines.join('\n'));
});

test('the first red carries what continuing costs and the stop command, once per run; a red shows its cure', async (t) => {
  const root = scratch(t);
  assert.equal(spawnSync('git', ['-C', root, 'init', '--quiet']).status, 0);
  const { path } = openRun({ root, sha: 'a'.repeat(40), target: 'refs/heads/dev' });
  const rows = [{ project: 'eprfs', kind: 'pre-push', exit: 'ok', value: 3000 }];
  const first = await outlook(path, ['eprfs', 'brand-new'], { root, rows });
  assert.equal(first.kind, 'outlook');
  assert.equal(first.total_s, 3120, 'an unknown gate counts as two minutes');
  const line = formatEvent(first);
  assert.match(line, /2 gate\(s\) still to run, ~52 min \(eprfs ~50m, brand-new ~\?\)/);
  assert.ok(line.includes(`gate-live.mjs stop --run ${path}`), line);
  assert.equal(await outlook(path, ['eprfs'], { root, rows }), undefined, 'one decision per run');
  assert.match(formatEvent({ kind: 'outlook', remaining: [] }), /no gate left to run/);
  const red = formatEvent({ kind: 'failure', project: 'preflight', failure: { class: 'element-dists', excerpt: ['unbuilt: elohim-core', 'cure: pnpm --filter elohim-core run build'] } });
  assert.match(red, /RED preflight element-dists — unbuilt: elohim-core · cure: pnpm --filter elohim-core run build/);
});

test('harvest ignores failure-shaped lines from a gate whose verdict was green', (t) => {
  const root = scratch(t);
  assert.equal(spawnSync('git', ['-C', root, 'init', '--quiet']).status, 0);
  let clock = Date.parse('2026-11-01T10:00:00Z');
  const now = () => new Date(clock);
  const { path } = openRun({ root, sha: 'c'.repeat(40), target: 'refs/heads/x', now });
  clock += 20 * 60 * 1000;
  appendEvent(path, { kind: 'failure', project: 'orchestrator', failure: { class: 'test', excerpt: ['mesh: REFUSED — expected by the test'] } }, { now });
  appendEvent(path, { kind: 'gate-verdict', project: 'orchestrator', verdict: { exit: 0, seconds: 1100 } }, { now });
  clock += 60 * 60 * 1000;
  closeRun(path, 'failed', { now });
  assert.deepEqual(harvest({ root, last: 10 }).slices, []);
});

test('ark: required only by agentic-shift, satisfied by ARK_BIN, PATH or the dev slot', () => {
  const shift = { name: 'agentic-shift', dir: 'genesis/agentic' };
  const other = { name: 'orchestrator', dir: 'genesis/orchestrator' };
  const none = () => false;
  assert.equal(checkArk({ projects: [other], env: {}, executable: none }), null);
  const refused = checkArk({ projects: [shift], env: { PATH: '/usr/bin' }, executable: none });
  assert.equal(refused.level, 'REFUSED');
  assert.equal(refused.cure, 'just gate elohim-ark');
  assert.equal(checkArk({ projects: [shift], env: { ARK_BIN: '/x/ark' }, executable: p => p === '/x/ark' }).level, 'ok');
  assert.equal(checkArk({ projects: [shift], env: { PATH: '/a:/b' }, executable: p => p === '/b/ark' }).level, 'ok');
  // A pool path that does not exist: the check marks the slot it finds, and this must not be the device's.
  assert.equal(checkArk({ projects: [shift], env: { CARGO_TARGET_POOL_ROOT: '/no/pool' }, executable: p => p.endsWith('/dev/debug/ark') }).level, 'ok');
});

test('ark: family slot follows this checkout and executable overrides take precedence', t => {
  const pool = mkdtempSync(join(tmpdir(), 'ark-pool-'));
  t.after(() => rmSync(pool, { recursive: true, force: true }));
  const { git } = fleetRepo(t);
  const root = join(pool, '.worktrees/linked');
  git('worktree', 'add', '--quiet', '-b', 'dev-ark', root, 'HEAD');
  mkdirSync(join(root, 'genesis/agentic/bin'), { recursive: true });
  symlinkSync(fileURLToPath(new URL('../agentic/bin/pool-lib.sh', import.meta.url)),
    join(root, 'genesis/agentic/bin/pool-lib.sh'));
  // Keep host tools available to bash without offering a host ark to the resolver.
  const env = { CARGO_TARGET_POOL_ROOT: pool };
  const projects = [{ name: 'agentic-shift' }];
  for (const family of ['dev', 'ethos', 'shem']) {
    if (family === 'ethos') writeFileSync(join(root, '.family'), family);
    if (family === 'shem') env.CARGO_TARGET_POOL_FAMILY = family;
    const expected = join(pool, 'family', family, 'elohim/dev/debug/ark');
    const missing = checkArk({ root, projects, env, executable: () => false });
    assert.equal(missing.level, 'REFUSED');
    assert.ok(missing.why.includes(expected), missing.why);
    mkdirSync(join(expected, '..'), { recursive: true });
    writeFileSync(expected, '', { mode: 0o755 });
    assert.equal(resolveArk({ root, env }).path, expected);
  }
  const executable = () => true;
  // The ark a device landed is on PATH through the store's launcher: this checkout's comes first,
  // and where none is built the launcher does not stand in for it.
  const cargoBin = join(root, 'cargo-bin');
  mkdirSync(cargoBin);
  writeFileSync(join(cargoBin, 'bin-launch'), '', { mode: 0o755 });
  symlinkSync('bin-launch', join(cargoBin, 'ark'));
  env.PATH = `${cargoBin}:/usr/bin:/bin`;
  const built = join(pool, 'family/shem/elohim/dev/debug/ark');
  assert.equal(resolveArk({ root, env, executable }).path, built);
  assert.equal(resolveArk({ root, env, executable: path => path !== built }).path, '/usr/bin/ark');
  assert.match(resolveArk({ root, env, executable: path => path === join(cargoBin, 'ark') }).why, /no executable ark/);
  assert.equal(resolveArk({ root, env: { ...env, ARK_BIN: '/chosen' }, executable }).path, '/chosen');
});

test('measure-view: a carrier that cannot confine a measurement refuses, also when the check throws; nothing else is asked', () => {
  const measure = { name: 'measure-build-forecast', dir: 'genesis/a2o', run: { kind: 'root-just' } };
  const carried = { GATE_RUN_KIND: 'carried' };
  const asked = [];
  const problem = answer => scratch => { assert.ok(existsSync(scratch)); asked.push(scratch); return answer(); };
  const check = (projects, env, answer) => checkMeasureView({ projects, env, problem: problem(answer) });
  const no = () => 'no Landlock';
  assert.equal(check([measure], {}, no), null, 'a run at home says so itself');
  assert.equal(check([app, storage], carried, no), null);
  assert.deepEqual(asked, []);
  const red = check([app, measure], carried, no);
  assert.deepEqual([red.check, red.level], ['measure-view', 'REFUSED']);
  assert.match(red.why, /cannot confine a measurement to its view: no Landlock/);
  assert.ok(red.cure);
  const threw = check([measure], carried, () => { throw new Error('disk full'); });
  assert.equal(threw.level, 'REFUSED', 'a carrier launches on a WARN');
  assert.match(threw.why, /the check threw: disk full/);
  assert.equal(check([measure], carried, () => null).level, 'ok');
  assert.equal(asked.length, 3);
  assert.deepEqual(asked.filter(existsSync), [], 'each scratch directory is removed');
  // The preflight asks it for real. Either answer is right, by the device; a WARN or no row is not.
  const real = env => runPreflight({ root: '/x', projects: [measure], env: { TMPDIR: '/preflight-fixture-tmp', ...env }, spawn: () => ({ status: 0, stdout: '' }), registry: new Map(), changed: [], hostTriple: 'x' })
    .filter(r => r.check === 'measure-view' || r.check === 'checkMeasureView').map(r => r.level);
  assert.match(real(carried).join(), /^(ok|REFUSED)$/);
  assert.deepEqual(real({}), []);
});

test('ark: a push that finds its ark in the pool counts as a use, so the clean-up takes another slot first', t => {
  const pool = mkdtempSync(join(tmpdir(), 'ark-used-'));
  t.after(() => rmSync(pool, { recursive: true, force: true }));
  const env = { CARGO_TARGET_POOL_ROOT: pool, CARGO_TARGET_POOL_FAMILY: 'dev', PATH: '/usr/bin:/bin' };
  const ark = join(pool, 'family/dev/elohim/dev');
  const other = join(pool, 'family/dev/other/dev');
  const old = new Date(Date.now() - 40 * 86400_000), newer = new Date(Date.now() - 86400_000);
  for (const [slot, when] of [[ark, old], [other, newer]]) {
    mkdirSync(join(slot, 'debug'), { recursive: true });
    for (const file of ['debug/.cargo-lock', '.last-build']) {
      writeFileSync(join(slot, file), '');
      utimesSync(join(slot, file), when, when);
    }
  }
  writeFileSync(join(ark, 'debug/ark'), '', { mode: 0o755 });
  // The pool library's own order, not a copy of it.
  const age = slot => Number(spawnSync('/bin/bash', ['-c', 'source "$1" && slot_age_epoch "$2"', '_',
    fileURLToPath(new URL('../agentic/bin/pool-lib.sh', import.meta.url)), slot], { env, encoding: 'utf8' }).stdout);
  assert.ok(age(ark) > 0 && age(ark) < age(other), 'before the push the ark is the older slot');
  assert.equal(checkArk({ projects: [{ name: 'orchestrator' }], env }), null);
  assert.ok(age(ark) < age(other), 'a push that needs no ark marks nothing');
  assert.equal(checkArk({ projects: [{ name: 'agentic-shift' }], env }).level, 'ok');
  assert.ok(age(ark) > age(other), 'the ark was just used');
});

test('workspace dists: a gate whose package.json names @elohim/epr needs its dist', (t) => {
  const root = mkdtempSync(join(tmpdir(), 'preflight-wsdist-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, 'app/x'), { recursive: true });
  writeFileSync(join(root, 'app/x/package.json'), JSON.stringify({ dependencies: { '@elohim/epr': 'workspace:*' } }));
  mkdirSync(join(root, 'tools/y'), { recursive: true });
  writeFileSync(join(root, 'tools/y/package.json'), JSON.stringify({ dependencies: {} }));
  const app = { name: 'x', dir: 'app/x' };
  const other = { name: 'y', dir: 'tools/y' };
  assert.equal(checkWorkspaceDists({ root, projects: [other] }), null);
  const refused = checkWorkspaceDists({ root, projects: [app] });
  assert.equal(refused.level, 'REFUSED');
  assert.equal(refused.cure, 'pnpm --filter @elohim/epr run build');
  mkdirSync(join(root, 'elohim/sdk/epr-ts/dist'), { recursive: true });
  writeFileSync(join(root, 'elohim/sdk/epr-ts/dist/index.js'), '');
  assert.equal(checkWorkspaceDists({ root, projects: [app] }).level, 'ok');
});

// A fixture superproject whose suite list declares one submodule, pinned to a commit made in a second repository.
function pinFixture(t, { present, none = false }) {
  const env = {
    ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1',
    GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@example.invalid', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@example.invalid',
  };
  const run = (cwd, ...args) => {
    const r = spawnSync('git', args, { cwd, env, encoding: 'utf8' });
    assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
    return r.stdout.trim();
  };
  const base = scratch(t);
  const upstream = join(base, 'upstream');
  const root = join(base, 'root');
  mkdirSync(upstream); mkdirSync(root);
  run(upstream, 'init', '-q');
  put(upstream, 'f.txt', 'x');
  run(upstream, 'add', '.');
  run(upstream, 'commit', '-q', '-m', 'pin');
  const oid = run(upstream, 'rev-parse', 'HEAD');
  run(root, 'init', '-q');
  put(root, 'genesis/orchestrator/suite-reads.json', JSON.stringify({
    groups: [{ files: [{ file: 'x.test.mjs', reads: ['**/build-manifest.json', 'vendor/thing'] }] }],
  }));
  if (none) put(root, '.gitmodules', '[submodule "vendor/thing"]\n\tpath = vendor/thing\n\turl = ./x\n\tupdate = none\n');
  run(root, 'add', '.');
  run(root, 'update-index', '--add', '--cacheinfo', `160000,${oid},vendor/thing`);
  run(root, 'commit', '-q', '-m', 'root');
  if (present) run(base, 'clone', '-q', upstream, join(root, 'vendor/thing'));
  return { root, oid };
}
const pinGate = { name: 'orchestrator', dir: 'genesis/orchestrator', run: { kind: 'just' } };

test('submodule pins: a declared submodule whose pin is in no store refuses, naming it and the init cure', (t) => {
  const { root, oid } = pinFixture(t, { present: false });
  const r = checkSubmodulePins({ root, projects: [pinGate] });
  assert.equal(r.level, 'REFUSED');
  assert.match(r.why, new RegExp(`vendor/thing@${oid.slice(0, 12)}`));
  assert.equal(r.cure, 'git submodule update --init vendor/thing');
});

test('submodule pins: the same fixture with the pinned object present passes', (t) => {
  const { root } = pinFixture(t, { present: true });
  assert.equal(checkSubmodulePins({ root, projects: [pinGate] }).level, 'ok');
});

test('submodule pins: no row unless the orchestrator project is selected', (t) => {
  const { root } = pinFixture(t, { present: false });
  assert.equal(checkSubmodulePins({ root, projects: [app] }), null);
});

test('submodule pins: one declared update = none is never named, since init would skip it', (t) => {
  const { root } = pinFixture(t, { present: false, none: true });
  assert.equal(checkSubmodulePins({ root, projects: [pinGate] }).level, 'ok');
});

function eprFixture(t) {
  const root = scratch(t);
  const cid = 'bafyreicurrent';
  const current = join(root, 'store/epr', cid, 'epr');
  put(root, `store/epr/${cid}/epr`);
  put(root, 'store/bin/bin-launch');
  mkdirSync(join(root, '.local/bin'), { recursive: true });
  symlinkSync(join(root, 'store/bin/bin-launch'), join(root, '.local/bin/epr'));
  symlinkSync(cid, join(root, 'store/epr/current'));
  return { root, current, env: { HOME: root } };
}

test('epr-bin: unset is ok without reading a device', () => {
  assert.equal(checkEprBin({ env: {} }).level, 'ok');
});

test('epr-bin: current path, symlink and same store cid are ok', t => {
  const { root, current, env } = eprFixture(t);
  for (const path of [current, join(root, 'store/epr/current/epr')]) {
    assert.equal(checkEprBin({ env: { ...env, EPR_BIN: path } }).level, 'ok');
  }
  const copy = join(root, 'copy/epr/bafyreicurrent/epr');
  put(root, 'copy/epr/bafyreicurrent/epr');
  assert.equal(checkEprBin({ env: { ...env, EPR_BIN: copy } }).level, 'ok');
});

const release = (root, cid, ingestedAt, record = {}) => {
  put(root, `store/epr/${cid}/epr`);
  put(root, `store/epr/${cid}/record.json`, JSON.stringify({ cid, ingestedAt, ...record }));
  return join(root, 'store/epr', cid, 'epr');
};

test('epr-bin: a store release older than the head refuses with both paths, cost and cure; override warns', t => {
  const { root, current, env } = eprFixture(t);
  put(root, 'store/epr/bafyreicurrent/record.json', JSON.stringify({ cid: 'bafyreicurrent', ingestedAt: '2026-11-21T20:18:26Z' }));
  const inherited = release(root, 'bafyreiolder', '2026-11-02T10:00:00Z');
  for (const override of [undefined, '1', '0']) {
    const r = checkEprBin({ env: { ...env, EPR_BIN: inherited, GATE_ALLOW_EPR_BIN: override } });
    assert.equal(r.level, override === '1' ? 'WARN' : 'REFUSED');
    assert.ok(r.why.includes(inherited));
    assert.ok(r.why.includes(current));
    assert.match(r.why, /ingested before its head/);
    assert.match(r.why, /native evaluator; an older one makes evidence unavailable, so nothing is reused/);
    assert.match(r.why, /a new Claude session unsets it at start \(device-arrive\)$/);
    assert.equal(r.cure, 'unset EPR_BIN');
  }
});

test('epr-bin: a candidate outside the store, a newer release, or an undated one warns and is left set', t => {
  const { root, env } = eprFixture(t);
  put(root, 'store/epr/bafyreicurrent/record.json', JSON.stringify({ cid: 'bafyreicurrent', ingestedAt: '2026-11-21T20:18:26Z' }));
  const outside = join(root, 'target/debug/epr');
  put(root, 'target/debug/epr');
  const newer = release(root, 'bafyreinewer', '2026-11-23T05:00:00Z');
  put(root, 'store/epr/bafyreiundated/epr');
  const undated = join(root, 'store/epr/bafyreiundated/epr');
  for (const candidate of [outside, newer, undated]) {
    const r = checkEprBin({ env: { ...env, EPR_BIN: candidate } });
    assert.equal(r.level, 'WARN', candidate);
    assert.match(r.why, /is a candidate, not this device's head epr/);
    assert.match(r.why, /it is left set/);
  }
});

test('epr-bin: release recency derives from the newest first-ingest or source timestamp', t => {
  const { root, env } = eprFixture(t);
  put(root, 'store/epr/bafyreicurrent/record.json', JSON.stringify({
    cid: 'bafyreicurrent', ingestedAt: '2026-11-01T00:00:00Z',
    sources: [{ ingestedAt: '2026-11-25T00:00:00Z' }],
  }));
  const candidate = release(root, 'bafyreicandidate', '2026-11-20T00:00:00Z', {
    sources: [{ ingestedAt: '2026-11-26T00:00:00Z' }],
  });
  assert.equal(checkEprBin({ env: { ...env, EPR_BIN: candidate } }).level, 'WARN');

  release(root, 'bafyreicandidate', '2026-11-20T00:00:00Z', {
    sources: [{ ingestedAt: '2026-11-24T00:00:00Z' }],
  });
  assert.equal(checkEprBin({ env: { ...env, EPR_BIN: candidate } }).level, 'REFUSED');
});

test('epr-bin: shared release-recency fixtures drive the store head comparison', t => {
  const fixtureRoot = fileURLToPath(new URL(
    '../../elohim/eprfs/device-runtime/tests/fixtures/release-recency/', import.meta.url,
  ));
  const expected = JSON.parse(readFileSync(join(fixtureRoot, 'expected.json'), 'utf8'));
  const root = scratch(t);
  const store = join(root, 'store/epr');
  const records = new Map(expected.cases.map(expectedCase => {
    const text = readFileSync(join(fixtureRoot, expectedCase.name, 'record.json'), 'utf8');
    const record = JSON.parse(text);
    put(root, `store/epr/${record.cid}/epr`);
    put(root, `store/epr/${record.cid}/record.json`, text);
    return [expectedCase.name, { ...expectedCase, cid: record.cid }];
  }));

  for (const currentName of expected.order) {
    const current = records.get(currentName);
    put(root, 'store/epr/current.json', JSON.stringify({ cid: current.cid }));
    for (const candidateName of expected.order) {
      const candidate = records.get(candidateName);
      const level = checkEprBin({
        env: { EPR_STORE: store, EPR_BIN: join(store, candidate.cid, 'epr') },
      }).level;
      const expectedLevel = candidate.cid === current.cid
        ? 'ok'
        : Date.parse(candidate.lastIngestedAt) < Date.parse(current.lastIngestedAt)
          ? 'REFUSED'
          : 'WARN';
      assert.equal(level, expectedLevel, `${candidateName} relative to ${currentName}`);
    }
  }
});

test('epr-bin: unreadable current warns, including a malformed authoritative head', t => {
  const { root, env } = eprFixture(t);
  const candidate = { ...env, EPR_BIN: '/candidate/epr' };
  put(root, 'store/epr/current.json', '{broken');
  const r = checkEprBin({ env: candidate });
  assert.equal(r.level, 'WARN');
  assert.equal(r.why, "EPR_BIN is set (/candidate/epr) and this device's current epr could not be read, so it is left set");
  assert.equal(checkEprBin({ env: { ...candidate, HOME: join(root, 'absent') } }).level, 'WARN');
});

test('epr-bin: current.json takes precedence and explicit store overrides locate it', t => {
  const { root, env } = eprFixture(t);
  put(root, 'store/epr/bafyreinew/epr');
  put(root, 'store/epr/current.json', JSON.stringify({ cid: 'bafyreinew' }));
  for (const location of [{}, { BIN_STORE: join(root, 'store') }, { EPR_STORE: join(root, 'store/epr') }]) {
    assert.equal(checkEprBin({ env: { ...env, ...location, EPR_BIN: join(root, 'store/epr/bafyreinew/epr') } }).level, 'ok');
  }
});

test('epr-bin: first preflight row refuses and the single-check CLI exits 3, its own code', t => {
  const { root, env } = eprFixture(t);
  put(root, 'store/epr/bafyreicurrent/record.json', JSON.stringify({ cid: 'bafyreicurrent', ingestedAt: '2026-11-21T20:18:26Z' }));
  const candidate = { ...env, EPR_BIN: release(root, 'bafyreiolder', '2026-11-02T10:00:00Z') };
  const rows = runPreflight({ root, projects: [], env: candidate, registry: new Map(), changed: [],
    spawn: () => ({ status: 0, stdout: '' }) });
  assert.equal(rows[0].check, 'epr-bin');
  assert.equal(rows[0].level, 'REFUSED');
  let output = '';
  t.mock.method(process.stdout, 'write', chunk => { output += chunk; return true; });
  for (const override of ['0', '1']) {
    output = '';
    const status = main(['--epr-bin'], { ...candidate, GATE_ALLOW_EPR_BIN: override });
    assert.equal(status, override === '1' ? 0 : 3);
    assert.match(output, /\[preflight\] (REFUSED|WARN) epr-bin:/);
    assert.match(output, /cure: unset EPR_BIN/);
  }
});
