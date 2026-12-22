// The tree half's envelope (suite-env.mjs): declared, constructed once, and closed. Every fixture here
// is built under a temporary directory; nothing reads this device's tools, store or HOME.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  ENVELOPE_REFUSED_ENV, REFUSAL_PREFIX, RUN_TEMP_BASE, TREE_ENV_MARKER, declarationProblems, eprIdentity, envelopeRow,
  fileSha256, namedEnv, pnpmRegistry, processStart, processState, repositoryMarkerAbove, resolveTool, sweepRunTops, toolIdentity, treeEnvelope,
} from './suite-env.mjs';
import { nativeGateState } from './gate-source-state.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const LIST = JSON.parse(readFileSync(join(HERE, 'suite-reads.json'), 'utf8'));
const HEAD_CID = 'bafyreiheadheadheadheadheadheadheadheadheadheadheadheadhea';

function fixture(t, { tools = ['just', 'cargo', 'pnpm', 'brit'], neighbours = [] } = {}) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'suite-env-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const bin = join(root, 'bin');
  mkdirSync(bin);
  for (const name of [...tools, ...neighbours]) writeFileSync(join(bin, name), `#!/bin/sh\n[ "$1" = --version ] && echo '${name} 1.0'\nexit 0\n`, { mode: 0o755 });
  // A bin store with a head, as the device's: <store>/current.json names <store>/<cid>/epr.
  const store = join(root, 'store');
  mkdirSync(join(store, HEAD_CID), { recursive: true });
  writeFileSync(join(store, HEAD_CID, 'epr'), '#!/bin/sh\necho head\n', { mode: 0o755 });
  writeFileSync(join(store, 'current.json'), JSON.stringify({ cid: HEAD_CID }));
  const decl = {
    tools, toolDirs: {}, versions: Object.fromEntries(tools.map(name => [name, '(\\d+\\.\\d+(?:\\.\\d+)?)'])),
    fixed: { LANG: 'C.UTF-8', TZ: 'UTC' },
    pass: { HOME: 'presence', EPR_STORE: 'presence' },
    runner: { CARGO_TARGET_POOL_ROOT: 'the slot', GATE_EVIDENCE_RECORD: 'the evidence lookup' },
    launcher: { CARGO_TARGET_DIR: 'the slot', GATE_DEVICE_EPR_READS: 'the read record' },
  };
  const home = join(root, 'home');
  mkdirSync(home);
  return { root, bin, store, decl, base: { PATH: `${bin}:/usr/bin:/bin`, HOME: home, EPR_STORE: store } };
}

test('suite-reads.json declares a usable envelope with no mode switch in it', () => {
  const decl = LIST.treeEnv;
  assert.deepEqual(declarationProblems(decl), []);
  const passed = [...Object.keys(decl.pass), ...Object.keys(decl.runner), ...Object.keys(decl.launcher), ...Object.keys(decl.fixed)];
  for (const name of ['EPR_FOLLOW_SIBLING', 'PNPM_HOME', 'JENKINS_URL', 'JAVA_HOME', 'HTTPS_PROXY', 'https_proxy', 'XDG_CONFIG_HOME', 'NODE_OPTIONS', 'EPR_BIN']) {
    assert.equal(passed.includes(name), false, `${name} is not declared`);
  }
  // No pattern: every passed name is exact and carries its reason.
  for (const field of ['runner', 'launcher']) {
    for (const [name, reason] of Object.entries(decl[field])) {
      assert.match(name, /^[A-Za-z_][A-Za-z0-9_]*$/, `${field}.${name}`);
      assert.ok(reason.trim(), `${field}.${name} has a reason`);
    }
  }
  assert.match(declarationProblems({ ...decl, runner: { 'GATE_*': 'all of them' } }).join(), /runner\.GATE_\* is not an exact variable name/);
  // No value in the declaration names a device, a person or a checkout path.
  assert.doesNotMatch(JSON.stringify({ ...decl, _comment: undefined }), /\/projects|\/home\/|shem|thinkpad|ethosengine|matthew/i);
});

test('seeded EPR_FOLLOW_SIBLING and PNPM_HOME leave the constructed environment and the key row unchanged', t => {
  const f = fixture(t);
  const plain = treeEnvelope(f.base, f.decl);
  const seeded = treeEnvelope({ ...f.base, EPR_FOLLOW_SIBLING: '1', PNPM_HOME: '/somewhere/pnpm', JENKINS_URL: 'https://ci.example' }, f.decl);
  assert.equal(plain.refused, null);
  assert.deepEqual(seeded.env, plain.env);
  for (const name of ['EPR_FOLLOW_SIBLING', 'PNPM_HOME', 'JENKINS_URL']) assert.equal(Object.hasOwn(seeded.env, name), false);
  assert.deepEqual(envelopeRow(f.decl, seeded.env, { deviceEprHead: HEAD_CID }), envelopeRow(f.decl, plain.env, { deviceEprHead: HEAD_CID }));
});

test('the native source state is read in the envelope: a caller\'s EPR_FOLLOW_SIBLING cannot move the key', t => {
  const f = fixture(t);
  writeFileSync(join(f.root, 'build-manifest.json'), '{}\n');
  const project = { name: 'orchestrator-tree', dir: 'genesis/orchestrator', manifestPath: 'build-manifest.json',
    run: { kind: 'just', recipe: 'gate-tree', cargo: { workspace: 'elohim/eprfs' } } };
  const head = 'c'.repeat(40);
  const seen = [];
  // A stand-in evaluator whose closure follows the mode switch, as `epr bin source-state` does.
  const run = (bin, args, options) => {
    if (bin === 'git' && args[0] === 'rev-parse') return { status: 0, stdout: `${head}\n` };
    if (bin === 'git' && args[0] === 'show') return { status: 0, stdout: '{}\n' };
    seen.push(options.env.EPR_FOLLOW_SIBLING ?? null);
    const peer = options.env.EPR_FOLLOW_SIBLING === '1';
    return { status: 0, stdout: JSON.stringify({ clean: true, status: '', head, closure: ['elohim/eprfs'],
      closureCid: `bafkr4i${(peer ? 'p' : 'd').repeat(52)}` }) };
  };
  const key = base => nativeGateState(project, { root: f.root, env: treeEnvelope(base, f.decl).env, run, toolchain: '1.100.0', commit: 'HEAD' }).key;
  const before = key(f.base);
  const after = key({ ...f.base, EPR_FOLLOW_SIBLING: '1' });
  assert.ok(before, 'the stand-in evaluator keyed');
  assert.deepEqual(after, before);
  assert.deepEqual(seen, [null, null], 'the evaluator never saw the mode switch');
  // Without the envelope the keying read strips the switch itself (gate-source-state.mjs, ruling (a)).
  const raw = nativeGateState(project, { root: f.root, env: { ...f.base, EPR_FOLLOW_SIBLING: '1' }, run, toolchain: '1.100.0', commit: 'HEAD' }).key;
  assert.deepEqual(raw, before);
  assert.deepEqual(seen, [null, null, null]);
});

test('two HOME paths give the same key row; the environment differs in HOME and the pnpm cache under it', t => {
  const f = fixture(t);
  const other = join(f.root, 'other-home');
  mkdirSync(other);
  const a = treeEnvelope(f.base, f.decl);
  const b = treeEnvelope({ ...f.base, HOME: other }, f.decl);
  assert.deepEqual(envelopeRow(f.decl, a.env, { deviceEprHead: HEAD_CID }), envelopeRow(f.decl, b.env, { deviceEprHead: HEAD_CID }));
  // pnpm's own cache directory is under HOME when the caller names no other; it is not in the row.
  const stripped = env => ({ ...env, HOME: null, pnpm_config_cache_dir: null });
  assert.deepEqual(stripped(a.env), stripped(b.env));
  assert.notEqual(a.env.HOME, b.env.HOME);
  for (const { env } of [a, b]) assert.equal(env.pnpm_config_cache_dir, join(env.HOME, '.cache', 'pnpm'));
  assert.doesNotMatch(JSON.stringify(envelopeRow(f.decl, a.env, { deviceEprHead: HEAD_CID })), new RegExp(f.root));
});

test('PATH is a private tool directory and the system directories; a neighbour is not found', t => {
  const f = fixture(t, { neighbours: ['undeclared-neighbour'] });
  const { env, toolDir, refused } = treeEnvelope(f.base, f.decl, { execPath: '/opt/node/bin/node' });
  assert.equal(refused, null);
  assert.equal(env.PATH, `${toolDir}:/usr/local/bin:/usr/bin:/bin`);
  assert.deepEqual(readdirSync(toolDir).sort(), [...f.decl.tools, 'node'].sort());
  assert.equal(resolveTool('just', env.PATH).real, join(f.bin, 'just'));
  assert.equal(resolveTool('undeclared-neighbour', env.PATH), null);
  const child = spawnSync('/bin/sh', ['-c', 'command -v undeclared-neighbour || echo absent; command -v just'], { env, encoding: 'utf8' });
  assert.equal(child.stdout, `absent\n${join(toolDir, 'just')}\n`);
});

test('a missing declared tool is one refusal line naming it and its cure, and builds nothing', t => {
  const f = fixture(t, { tools: ['just', 'cargo'] });
  const built = treeEnvelope(f.base, { ...f.decl, tools: ['just', 'cargo', 'never-installed-tool'] });
  assert.equal(built.toolDir, null);
  assert.match(built.refused, new RegExp(`^${REFUSAL_PREFIX}: never-installed-tool does not resolve on PATH \\(install never-installed-tool, then rerun: just gate orchestrator-tree\\)$`));
  assert.doesNotMatch(built.refused, /\/projects|\/home\//);
});

test('EPR_BIN, when set, is the epr that runs and must be a file; unset, it stays unset for the recipe to build', t => {
  const f = fixture(t);
  // Unset: no epr is put in its place (not the device head), so the recipe builds this tree's epr.
  const unset = treeEnvelope(f.base, f.decl);
  assert.equal(unset.refused, null);
  assert.equal(Object.hasOwn(unset.env, 'EPR_BIN'), false);
  assert.equal(envelopeRow(f.decl, unset.env, { deviceEprHead: HEAD_CID }).epr, 'tree-built');
  assert.equal(Object.hasOwn(treeEnvelope({ ...f.base, EPR_BIN: '' }, f.decl).env, 'EPR_BIN'), false);
  // Set to something that is not an executable file: one refusal line naming the cure.
  for (const bad of ['relative/epr', join(f.root, 'no-such-epr'), f.root]) {
    assert.match(treeEnvelope({ ...f.base, EPR_BIN: bad }, f.decl).refused,
      /^envelope cannot be satisfied on this device: EPR_BIN=.* is not an absolute path to an executable file \(unset EPR_BIN so the gate builds this tree's epr, or point it at an epr file, then rerun: just gate orchestrator-tree\)$/);
  }
  const own = join(f.root, 'lane-epr');
  writeFileSync(own, '#!/bin/sh\necho lane\n', { mode: 0o755 });
  assert.equal(treeEnvelope({ ...f.base, EPR_BIN: own }, f.decl).env.EPR_BIN, own);
});

test('the epr identity is keyed once: the head by its CID whatever path names it, others by release or bytes', t => {
  const f = fixture(t);
  let hashed = 0;
  const hash = path => { hashed += 1; return fileSha256(path); };
  const headPath = join(f.store, HEAD_CID, 'epr');
  const env = { ...f.base };
  assert.deepEqual(eprIdentity(headPath, env, { hash }), { head: HEAD_CID });
  assert.equal(hashed, 0, 'the head is named by its store CID, never hashed');
  // The same bytes outside the store are the head.
  const copy = join(f.root, 'copy-of-head');
  writeFileSync(copy, readFileSync(headPath), { mode: 0o755 });
  assert.deepEqual(eprIdentity(copy, env, { hash }), { head: HEAD_CID });
  // A link to the head is the head.
  const link = join(f.root, 'link-to-head');
  symlinkSync(headPath, link);
  assert.deepEqual(eprIdentity(link, env, { hash }), { head: HEAD_CID });
  // Another release in the store is that release.
  const release = 'bafyreiotherotherotherotherotherotherotherotherotherother';
  mkdirSync(join(f.store, release));
  writeFileSync(join(f.store, release, 'epr'), 'other', { mode: 0o755 });
  assert.deepEqual(eprIdentity(join(f.store, release, 'epr'), env, { hash }), { release });
  // Different bytes outside the store are their sha256.
  const lane = join(f.root, 'lane-epr');
  writeFileSync(lane, 'lane bytes', { mode: 0o755 });
  const id = eprIdentity(lane, env, { hash });
  assert.match(id.sha256, /^[0-9a-f]{64}$/);
  // The key row says 'head' when the device-epr row already names that head, so it is one field.
  const headEnv = { ...treeEnvelope(f.base, f.decl).env, EPR_BIN: headPath };
  assert.equal(envelopeRow(f.decl, headEnv, { deviceEprHead: HEAD_CID }).epr, 'head');
  assert.equal(envelopeRow(f.decl, { ...headEnv, EPR_BIN: copy }, { deviceEprHead: HEAD_CID }).epr, 'head');
  assert.deepEqual(envelopeRow(f.decl, { ...headEnv, EPR_BIN: lane }, { deviceEprHead: HEAD_CID }).epr, id);
});

test('a file is hashed at most once per run, in memory: nothing is written to a shared directory', t => {
  const f = fixture(t);
  const file = join(f.root, 'blob');
  writeFileSync(file, 'one');
  const before = new Set(readdirSync(tmpdir()));
  const first = fileSha256(file);
  assert.equal(first, createHash('sha256').update('one').digest('hex'));
  assert.equal(fileSha256(file), first);
  writeFileSync(file, 'two, longer');
  assert.equal(fileSha256(file), createHash('sha256').update('two, longer').digest('hex'), 'a changed file is hashed again');
  assert.deepEqual([...new Set(readdirSync(tmpdir()))].filter(name => !before.has(name) && /gate-epr-identity/.test(name)), []);
  assert.equal(fileSha256.length, 1, 'no cache path is accepted');
});

test('the tests stage reuses the gate stage\'s tool directory and values; the gate\'s bookkeeping does not reach a test', t => {
  const f = fixture(t);
  const gate = treeEnvelope({ ...f.base, CARGO_TARGET_POOL_ROOT: '/pool', GATE_EVIDENCE_RECORD: 'off', GATE_LIVE_RUN: '/run/live.jsonl', GATE_COMMIT: 'abc', GATE_TASK: 'on' }, f.decl);
  assert.equal(gate.env[TREE_ENV_MARKER], gate.toolDir);
  assert.equal(gate.env.GATE_EVIDENCE_RECORD, 'off', 'a declared runner name reaches the launcher');
  for (const name of ['GATE_LIVE_RUN', 'GATE_COMMIT', 'GATE_TASK']) assert.equal(Object.hasOwn(gate.env, name), false, `${name} is no runner name`);
  assert.equal(gate.env.CARGO_TARGET_POOL_ROOT, '/pool');
  // What the launcher, just and pnpm add on the way, then the tests stage.
  // The recipe builds this tree's epr into the slot and hands it on as EPR_BIN.
  const built = join(f.root, 'slot-epr');
  writeFileSync(built, '#!/bin/sh\n', { mode: 0o755 });
  assert.equal(Object.hasOwn(gate.env, 'EPR_BIN'), false);
  const reached = { ...gate.env, EPR_BIN: built, CARGO_TARGET_DIR: '/slot', npm_lifecycle_event: 'test:tree', NODE_TEST_CONTEXT: 'child',
    PATH: `/work/node_modules/.bin:${gate.env.PATH}`, GATE_DEVICE_EPR_READS: '/run/reads' };
  const tests = treeEnvelope(reached, f.decl, { stage: 'tests' });
  assert.equal(tests.toolDir, gate.toolDir, 'one tool directory: the gate\'s');
  assert.equal(tests.env.PATH, gate.env.PATH);
  for (const name of ['GATE_EVIDENCE_RECORD', 'GATE_LIVE_RUN', 'GATE_COMMIT', TREE_ENV_MARKER, 'npm_lifecycle_event', 'NODE_TEST_CONTEXT', 'CARGO_TARGET_POOL_ROOT']) {
    assert.equal(Object.hasOwn(tests.env, name), false, `${name} does not reach a test`);
  }
  assert.equal(tests.env.CARGO_TARGET_DIR, '/slot');
  assert.equal(tests.env.GATE_DEVICE_EPR_READS, '/run/reads');
  assert.equal(tests.env.EPR_BIN, built, 'the tests run the epr the recipe built');
  // Building it again from its own output changes nothing.
  assert.deepEqual(treeEnvelope(tests.env, f.decl, { stage: 'tests' }).env, tests.env);
});

test('a refused envelope carries no refusal line inherited from its caller, and a malformed declaration refuses', t => {
  const f = fixture(t);
  const built = treeEnvelope({ ...f.base, [ENVELOPE_REFUSED_ENV]: 'stale' }, f.decl);
  assert.equal(Object.hasOwn(built.env, ENVELOPE_REFUSED_ENV), false);
  assert.match(treeEnvelope(f.base, { ...f.decl, pass: { HOME: 'raw' } }).refused, /malformed \(pass\.HOME is neither "presence" nor "unkeyed"\)/);
});

test('the named environment is still the one constructor\'s: nothing ambient reaches a test', () => {
  const env = namedEnv('/s', { execPath: '/opt/node/bin/node' });
  assert.deepEqual(Object.keys(env).sort(), ['GIT_CEILING_DIRECTORIES', 'GIT_CONFIG_NOSYSTEM', 'HOME', 'LANG', 'PATH', 'RUSTUP_AUTO_INSTALL', 'TMPDIR', 'TZ']);
  assert.equal(env.PATH, '/opt/node/bin:/usr/local/bin:/usr/bin:/bin');
});

test('the run\'s TMPDIR is its own, outside /tmp: a repository marker at /tmp cannot be seen from it', t => {
  const f = fixture(t);
  const { env, refused } = treeEnvelope(f.base, f.decl);
  assert.equal(refused, null);
  const temp = env.TMPDIR;
  assert.equal(dirname(dirname(temp)), realpathSync(RUN_TEMP_BASE));
  assert.ok(temp.length < 40, 'short enough for unix socket paths beneath it');
  // The run directory is this user's and 0755, so no other user can plant an entry beside tmp/ (1777).
  const top = dirname(temp);
  assert.equal(lstatSync(top).mode & 0o7777, 0o755);
  assert.equal(lstatSync(top).uid, process.getuid());
  assert.equal(lstatSync(temp).mode & 0o7777, 0o1777);
  // No directory from the run temp up to / is /tmp (or this process's temp), so a .git placed there
  // by any tool is not above it; and none above it holds a .git now.
  const above = [];
  for (let at = temp; ; at = dirname(at)) { above.push(at); if (at === dirname(at)) break; }
  for (const tmp of ['/tmp', realpathSync(tmpdir())]) assert.equal(above.includes(tmp), false, `${tmp} is not above ${temp}`);
  assert.equal(repositoryMarkerAbove(temp), null);
  // The child sees it as its temp directory, and it is not inside a repository there either.
  const child = spawnSync(process.execPath, ['-e', 'process.stdout.write(require("os").tmpdir())'], { env, encoding: 'utf8' });
  assert.equal(child.stdout, temp);
  // Not keyed: it is not in the key row.
  assert.doesNotMatch(JSON.stringify(envelopeRow(f.decl, env, { deviceEprHead: HEAD_CID })), new RegExp(temp));
  // The tests stage keeps the gate's, and a by-hand tests run gets one of its own, never the caller's.
  assert.equal(treeEnvelope(env, f.decl, { stage: 'tests' }).env.TMPDIR, temp);
  assert.equal(treeEnvelope({ ...f.base, TMPDIR: '/tmp' }, f.decl, { stage: 'tests' }).env.TMPDIR, temp);
});

test('a temp base with a repository marker above it is refused, never used', t => {
  // A stand-in for /tmp made a repository: <scratch>/tmp/.git, with the base beneath it.
  const scratch = realpathSync(mkdtempSync(join(RUN_TEMP_BASE, 'suite-env-marker-')));
  t.after(() => rmSync(scratch, { recursive: true, force: true }));
  mkdirSync(join(scratch, 'tmp', '.git'), { recursive: true });
  mkdirSync(join(scratch, 'tmp', 'base'));
  const f = fixture(t);
  const built = treeEnvelope(f.base, f.decl, { tempBase: join(scratch, 'tmp', 'base') });
  assert.equal(built.toolDir, null);
  assert.match(built.refused, new RegExp(`^${REFUSAL_PREFIX}: no private temporary directory under .*/tmp/base \\(.*/tmp/\\.git makes .* part of a repository\\) \\(make .* a writable directory outside every repository, then rerun: just gate orchestrator-tree\\)$`));
  assert.deepEqual(readdirSync(join(scratch, 'tmp', 'base')), [], 'nothing was created there');
});

function scratchBase(t) {
  // Under /var/tmp, with no repository above it: a stand-in base for run directories.
  const base = realpathSync(mkdtempSync(join(RUN_TEMP_BASE, 'suite-env-base-')));
  t.after(() => rmSync(base, { recursive: true, force: true }));
  return base;
}

test('the sweep removes only this user\'s run directories whose recorded owner process is gone', t => {
  const base = scratchBase(t);
  const dead = spawnSync(process.execPath, ['-e', 'process.stdout.write(String(process.pid))'], { encoding: 'utf8' });
  const deadPid = Number(dead.stdout);
  const tops = {
    'gt-live': { pid: process.pid, start: processStart(process.pid) },
    'gt-dead': { pid: deadPid, start: '1' },
    'gt-reused': { pid: process.pid, start: 'not-this-start' },
    'gt-unowned': null,
  };
  for (const [name, owner] of Object.entries(tops)) {
    mkdirSync(join(base, name, 'tmp'), { recursive: true });
    if (owner) writeFileSync(join(base, name, 'owner'), JSON.stringify(owner));
  }
  mkdirSync(join(base, 'not-a-run'));
  assert.ok(processStart(process.pid), 'this process has a start time');
  assert.equal(processStart(deadPid), null, 'the exited process is gone');
  sweepRunTops(base);
  assert.deepEqual(readdirSync(base).sort(), ['gt-live', 'gt-unowned', 'not-a-run'],
    'a live owner is kept, an owner file that cannot be read is kept, a dead or reused pid is swept');
});

test('the sweep deletes only on positive evidence: no /proc entry, or another start time; any other read error keeps it', t => {
  const base = scratchBase(t);
  const owners = { 'gt-enoent': 101, 'gt-eacces': 102, 'gt-other-start': 103, 'gt-same-start': 104, 'gt-garbled': 105, 'gt-eio': 106 };
  for (const [name, pid] of Object.entries(owners)) {
    mkdirSync(join(base, name, 'tmp'), { recursive: true });
    writeFileSync(join(base, name, 'owner'), JSON.stringify({ pid, start: '555' }));
  }
  const fail = code => { const error = new Error(code); error.code = code; throw error; };
  const stat = start => `${'x'} (a name) S ${Array.from({ length: 18 }, () => '0').join(' ')} ${start} 0 0`;
  const reads = {
    101: () => fail('ENOENT'), 102: () => fail('EACCES'), 103: () => stat('777'), 104: () => stat('555'),
    105: () => 'garbled', 106: () => fail('EIO'),
  };
  assert.deepEqual(processState(103, { read: reads[103] }), { start: '777' });
  sweepRunTops(base, { state: pid => processState(pid, { read: reads[pid] }) });
  assert.deepEqual(readdirSync(base).sort(), ['gt-eacces', 'gt-eio', 'gt-garbled', 'gt-same-start']);
});

test('a run directory is made with its owner recorded, and a handed one is checked again before it is reused', t => {
  const base = scratchBase(t);
  const f = fixture(t);
  const gate = treeEnvelope(f.base, f.decl, { tempBase: base });
  assert.equal(gate.refused, null);
  const top = dirname(gate.env.TMPDIR);
  assert.equal(dirname(top), base);
  assert.deepEqual(JSON.parse(readFileSync(join(top, 'owner'), 'utf8')), { pid: process.pid, start: processStart(process.pid) });
  assert.equal(dirname(gate.toolDir), top, 'the tool directory lives in the run directory, not in a shared temp');
  // Handed in as it was made: reused.
  const tests = treeEnvelope({ ...gate.env, TMPDIR: gate.env.TMPDIR }, f.decl, { stage: 'tests', tempBase: base });
  assert.equal(tests.env.TMPDIR, gate.env.TMPDIR);
  // A directory other users could plant in is not trusted: a fresh one is made.
  chmodSync(top, 0o777);
  const loose = treeEnvelope(gate.env, f.decl, { stage: 'tests', tempBase: base });
  assert.notEqual(loose.env.TMPDIR, gate.env.TMPDIR);
  chmodSync(top, 0o755);
  // A lookalike path under the base that this run did not make is not trusted either.
  mkdirSync(join(base, 'gt-planted', 'tmp'), { recursive: true });
  const planted = treeEnvelope({ ...gate.env, TMPDIR: join(base, 'gt-planted', 'tmp') }, f.decl, { stage: 'tests', tempBase: base });
  assert.notEqual(planted.env.TMPDIR, join(base, 'gt-planted', 'tmp'));
  // A .git planted inside tmp/ itself (1777) is seen when it is handed in.
  mkdirSync(join(top, 'tmp', '.git'));
  const inside = treeEnvelope(gate.env, f.decl, { stage: 'tests', tempBase: base });
  assert.notEqual(inside.env.TMPDIR, gate.env.TMPDIR);
  rmSync(join(top, 'tmp', '.git'), { recursive: true });
  // A repository marker that appears above it after creation is seen when it is handed in.
  mkdirSync(join(base, '.git'));
  const marked = treeEnvelope(gate.env, f.decl, { stage: 'tests', tempBase: base });
  assert.match(marked.refused, /no private temporary directory under .*\.git makes .* part of a repository/);
});

test('each declared tool enters the key by identity: a changed version moves it, an unreadable one gives no key', t => {
  const f = fixture(t);
  // A node directory holding none of the tools, so each resolves to the fixture's.
  const { env } = treeEnvelope(f.base, f.decl, { execPath: join(f.root, 'no-node', 'node') });
  const before = envelopeRow(f.decl, env, { deviceEprHead: HEAD_CID });
  assert.deepEqual(before.tools.just, { version: '1.0' }, 'the token alone');
  assert.deepEqual(Object.keys(before.tools), [...f.decl.tools].sort());
  // The same file, a new version: the row moves.
  writeFileSync(join(f.bin, 'just'), '#!/bin/sh\n[ "$1" = --version ] && echo \'just 1.1 (newer)\'\nexit 0\n', { mode: 0o755 });
  const after = envelopeRow(f.decl, env, { deviceEprHead: HEAD_CID });
  assert.deepEqual(after.tools.just, { version: '1.1' });
  assert.notDeepEqual(after, before);
  // A tool whose version cannot be read leaves the key unavailable, never a guess.
  writeFileSync(join(f.bin, 'cargo'), '#!/bin/sh\nexit 3\n#padding so the file differs in size\n', { mode: 0o755 });
  assert.throws(() => envelopeRow(f.decl, env, { deviceEprHead: HEAD_CID }), /cargo --version exited 3/);
});

test('only the version token is keyed: a path, a host and a date in the output key the same as none', t => {
  const f = fixture(t, { tools: ['just'] });
  const decl = { ...f.decl, versions: { just: '^just (\\d+\\.\\d+\\.\\d+)\\b' } };
  const say = text => writeFileSync(join(f.bin, 'just'), `#!/bin/sh\n[ "$1" = --version ] && printf '%s\\n' '${text}'\nexit 0\n${'#'.repeat(text.length)}\n`, { mode: 0o755 });
  const rowOf = () => {
    const built = treeEnvelope(f.base, decl, { execPath: join(f.root, 'no-node', 'node') });
    assert.equal(built.refused, null, built.refused);
    return envelopeRow(decl, built.env, { deviceEprHead: HEAD_CID });
  };
  say('just 1.58.0');
  const plain = rowOf();
  say('just 1.58.0 (built 2026-11-05T10:00:00Z on host-7.example.net from /var/tmp/gt-abc123/tools-x/just)');
  const noisy = rowOf();
  assert.deepEqual(noisy, plain);
  assert.deepEqual(plain.tools.just, { version: '1.58.0' });
  assert.doesNotMatch(JSON.stringify(noisy), /example|2026-11-05|\/var\/tmp/);
});

test('a version the declared pattern does not match is an unknown identity: the envelope refuses, nothing is keyed', t => {
  const f = fixture(t, { tools: ['just'] });
  writeFileSync(join(f.bin, 'just'), '#!/bin/sh\n[ "$1" = --version ] && echo "just, a command runner"\nexit 0\n', { mode: 0o755 });
  const decl = { ...f.decl, versions: { just: '^just (\\d+\\.\\d+\\.\\d+)\\b' } };
  const built = treeEnvelope(f.base, decl, { execPath: join(f.root, 'no-node', 'node') });
  assert.match(built.refused, new RegExp(`^${REFUSAL_PREFIX}: just --version printed no version its declared pattern matches as a plain token \\(install one`));
  // A pattern whose match is no plain token (here a whole path) is unknown too.
  const loose = treeEnvelope(f.base, { ...decl, versions: { just: '(\\S*/\\S*)' } }, { execPath: join(f.root, 'no-node', 'node') });
  writeFileSync(join(f.bin, 'just'), '#!/bin/sh\n[ "$1" = --version ] && echo "just /opt/just/1.0"\nexit 0\n# differs\n', { mode: 0o755 });
  const path = treeEnvelope(f.base, { ...decl, versions: { just: '(\\S*/\\S*)' } }, { execPath: join(f.root, 'no-node', 'node') });
  assert.ok(loose.refused);
  assert.match(path.refused, /no version its declared pattern matches as a plain token/);
  // No pattern at all, for a tool not from a store: unknown.
  const none = treeEnvelope(f.base, { ...decl, versions: {} }, { execPath: join(f.root, 'no-node', 'node') });
  assert.match(none.refused, /just is not from a bin store and declares no version pattern/);
  // The tests stage does not key, so it does not ask.
  assert.equal(treeEnvelope(f.base, { ...decl, versions: {} }, { stage: 'tests', execPath: join(f.root, 'no-node', 'node') }).refused, null);
});

test('a tool from a bin store is keyed by its release CID, directly or through the store\'s launcher, without running it', t => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'suite-env-store-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const cid = 'bafyreibritbritbritbritbritbritbritbrit';
  mkdirSync(join(root, 'brit', cid), { recursive: true });
  writeFileSync(join(root, 'brit', 'current.json'), JSON.stringify({ cid }));
  writeFileSync(join(root, 'brit', cid, 'brit'), '#!/bin/sh\nexit 9\n', { mode: 0o755 });
  mkdirSync(join(root, 'bin'));
  writeFileSync(join(root, 'bin', 'bin-launch'), '#!/bin/sh\nexit 9\n', { mode: 0o755 });
  const never = () => { throw new Error('a store tool is not run'); };
  assert.deepEqual(toolIdentity('brit', join(root, 'brit', cid, 'brit'), {}, { run: never }), { store: `brit/${cid}` });
  assert.deepEqual(toolIdentity('brit', join(root, 'bin', 'bin-launch'), {}, { run: never }), { store: `brit/${cid}` });
  assert.throws(() => toolIdentity('nothing-holds-me', join(root, 'bin', 'bin-launch'), {}, { run: never }), /no current release/);
});

test('a shim that finds its program by the dirname of $0 runs through the envelope from its own home', t => {
  const f = fixture(t, { tools: ['just', 'cargo', 'brit'] });
  // pnpm's global installer writes this shape: a sh shim that execs a sibling relative to its own path.
  mkdirSync(join(f.bin, 'real'));
  writeFileSync(join(f.bin, 'real', 'pnpm-exe'), '#!/bin/sh\necho "pnpm 10.30.3"\n', { mode: 0o755 });
  writeFileSync(join(f.bin, 'pnpm'), '#!/bin/sh\nbasedir=$(dirname "$0")\nexec "$basedir/real/pnpm-exe" "$@"\n', { mode: 0o755 });
  const decl = { ...f.decl, tools: [...f.decl.tools, 'pnpm'], versions: { ...f.decl.versions, pnpm: '(\\d+\\.\\d+\\.\\d+)' } };
  const { env, refused, toolDir } = treeEnvelope(f.base, decl);
  assert.equal(refused, null);
  const run = spawnSync('pnpm', ['--version'], { env, encoding: 'utf8' });
  assert.equal(run.status, 0, run.stderr);
  assert.equal(run.stdout, 'pnpm 10.30.3\n');
  assert.equal(lstatSync(join(toolDir, 'pnpm')).isSymbolicLink(), false, 'the tool directory holds a wrapper, not a link');
});

test('a multi-call program reached through a name link still sees that name', t => {
  const f = fixture(t, { tools: ['just', 'cargo', 'pnpm'] });
  writeFileSync(join(f.root, 'multicall'), '#!/bin/sh\n[ "$1" = --version ] && echo "multicall 2.0" && exit 0\necho "called as $(basename "$0")"\n', { mode: 0o755 });
  rmSync(join(f.bin, 'brit'), { force: true });
  symlinkSync(join(f.root, 'multicall'), join(f.bin, 'brit'));
  const decl = { ...f.decl, tools: [...f.decl.tools, 'brit'], versions: { ...f.decl.versions, brit: '(\\d+\\.\\d+)' } };
  const { env, refused } = treeEnvelope(f.base, decl);
  assert.equal(refused, null);
  assert.equal(spawnSync('brit', [], { env, encoding: 'utf8' }).stdout, 'called as brit\n');
});

test('the wrapper leaves the key unchanged: each tool is identified as the file it execs', t => {
  const f = fixture(t);
  const { env, refused, toolDir } = treeEnvelope(f.base, f.decl, { execPath: '/opt/node/bin/node' });
  assert.equal(refused, null);
  for (const name of f.decl.tools) assert.equal(resolveTool(name, toolDir).real, join(f.bin, name), name);
  const direct = { ...env, PATH: `${f.bin}:/usr/local/bin:/usr/bin:/bin` };
  assert.deepEqual(envelopeRow(f.decl, env, { deviceEprHead: HEAD_CID }).tools, envelopeRow(f.decl, direct, { deviceEprHead: HEAD_CID }).tools);
  assert.doesNotMatch(JSON.stringify(envelopeRow(f.decl, env, { deviceEprHead: HEAD_CID })), new RegExp(toolDir));
});

test('a declared tool is never shadowed by a same-named program in node\'s directory', t => {
  const f = fixture(t);
  const nodeDir = join(f.root, 'node-bin');
  mkdirSync(nodeDir);
  writeFileSync(join(nodeDir, 'node'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
  writeFileSync(join(nodeDir, 'just'), "#!/bin/sh\necho 'just 9.9'\n", { mode: 0o755 });
  const { env, refused, toolDir } = treeEnvelope(f.base, f.decl, { execPath: join(nodeDir, 'node') });
  assert.equal(refused, null);
  assert.equal(env.PATH.split(':')[0], toolDir, 'the tool directory comes first');
  assert.equal(resolveTool('just', env.PATH).real, join(f.bin, 'just'), 'the declared just, not the one beside node');
  assert.equal(spawnSync('just', ['--version'], { env, encoding: 'utf8' }).stdout, 'just 1.0\n');
  assert.equal(resolveTool('node', env.PATH).real, join(nodeDir, 'node'), 'node resolves, through its wrapper');
});

test('node enters as a wrapper: its directory is off PATH, so a program beside it is not found', t => {
  const f = fixture(t);
  const nodeDir = join(f.root, 'node-bin');
  mkdirSync(nodeDir);
  writeFileSync(join(nodeDir, 'node'), "#!/bin/sh\necho \"node $*\"\n", { mode: 0o755 });
  writeFileSync(join(nodeDir, 'beside-node-only'), '#!/bin/sh\necho beside\n', { mode: 0o755 });
  const { env, refused, toolDir } = treeEnvelope(f.base, f.decl, { execPath: join(nodeDir, 'node') });
  assert.equal(refused, null);
  assert.ok(!env.PATH.split(':').includes(nodeDir), `node's directory is not on PATH: ${env.PATH}`);
  assert.equal(resolveTool('beside-node-only', env.PATH), null, 'a program beside node is not reachable');
  const child = spawnSync('/bin/sh', ['-c', 'command -v beside-node-only || echo absent; command -v node; node -v'], { env, encoding: 'utf8' });
  assert.equal(child.stdout, `absent\n${join(toolDir, 'node')}\nnode -v\n`);
});

test('node in the tool directory leaves the key unchanged: the row has the same fields and tools', t => {
  const f = fixture(t);
  const { env, refused } = treeEnvelope(f.base, f.decl, { execPath: '/opt/node/bin/node' });
  assert.equal(refused, null);
  const row = envelopeRow(f.decl, env, { deviceEprHead: HEAD_CID });
  assert.deepEqual(Object.keys(row), ['node', 'tools', 'toolDirs', 'fixed', 'present', 'epr']);
  assert.equal(row.node, process.version);
  assert.deepEqual(Object.keys(row.tools).sort(), [...f.decl.tools].sort(), 'node is not a declared tool');
});

test('fixture tools keep feedback queues and notice markers outside the device state', t => {
  const f = fixture(t);
  const caller = { ...f.base, XDG_STATE_HOME: f.root, XDG_CACHE_HOME: f.root };
  const gate = treeEnvelope(caller, f.decl);
  const tests = treeEnvelope(gate.env, f.decl, { stage: 'tests' });
  for (const [key, name] of [['XDG_STATE_HOME', 'state'], ['XDG_CACHE_HOME', 'cache']]) {
    const path = join(dirname(gate.env.TMPDIR), name);
    assert.equal(gate.env[key], path);
    assert.equal(tests.env[key], path);
    assert.equal(lstatSync(path).mode & 0o777, 0o700);
    assert.notEqual(path, caller[key]);
  }
  const child = spawnSync(process.execPath, ['-e', `
    const fs = require('node:fs');
    const queue = process.env.XDG_STATE_HOME + '/brit/feedback-spool';
    fs.mkdirSync(queue, {recursive:true});
    fs.writeFileSync(queue + '/fixture.json', '{}');
  `], { env: tests.env });
  assert.equal(child.status, 0);
  assert.throws(() => lstatSync(join(f.root, 'brit/feedback-spool/fixture.json')), { code: 'ENOENT' });
});

// pnpm resolves the repository's pinned release from registry metadata in its cache before it prints a
// version. In a cache made for the run it asks the registry again every time, and one dropped request
// costs its 10 s first retry: the whole of the probe's limit. The stand-in asks by failing.
test('pnpm answers from the device\'s own cache, not the network; every other cache stays the run\'s', t => {
  const f = fixture(t, { tools: ['just', 'pnpm'] });
  const decl = { ...f.decl, versions: { ...f.decl.versions, pnpm: '^(\\d+\\.\\d+\\.\\d+)$' } };
  writeFileSync(join(f.bin, 'pnpm'), `#!/bin/sh
cache="\${pnpm_config_cache_dir:-\${XDG_CACHE_HOME:-$HOME/.cache}/pnpm}"
[ -f "$cache/metadata" ] || { echo "asked the registry" >&2; exit 1; }
cat "$cache/metadata"
`, { mode: 0o755 });
  const cacheOf = (name, version = '10.30.3') => {
    const dir = join(f.root, name, 'pnpm');
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'metadata'), `${version}\n`);
    return dir;
  };
  const device = cacheOf('device-cache');
  const gate = treeEnvelope({ ...f.base, XDG_CACHE_HOME: dirname(device) }, decl);
  assert.equal(gate.refused, null);
  assert.equal(gate.env.pnpm_config_cache_dir, device);
  assert.equal(gate.env.XDG_CACHE_HOME, join(dirname(gate.env.TMPDIR), 'cache'), 'the run\'s cache stays its own');
  // The tests stage, whose XDG_CACHE_HOME is the run's, keeps the device's.
  const tests = treeEnvelope(gate.env, decl, { stage: 'tests' });
  assert.equal(tests.env.pnpm_config_cache_dir, device);
  // The key names the version and never the directory: the same pnpm from another cache is the same row.
  const row = env => envelopeRow(decl, env, { deviceEprHead: HEAD_CID });
  assert.deepEqual(row(gate.env).tools.pnpm, { version: '10.30.3' });
  assert.doesNotMatch(JSON.stringify(row(gate.env)), /cache/);
  const home = cacheOf('home/.cache');
  const fromHome = treeEnvelope(f.base, decl);
  assert.equal(fromHome.env.pnpm_config_cache_dir, home, 'without XDG_CACHE_HOME, pnpm\'s own default');
  assert.deepEqual(row(fromHome.env), row(gate.env));
  // The caller's own environment setting wins, as it does in pnpm; a relative one names no directory of the device.
  const set = cacheOf('set');
  assert.equal(treeEnvelope({ ...f.base, XDG_CACHE_HOME: dirname(device), pnpm_config_cache_dir: set }, decl).env.pnpm_config_cache_dir, set);
  assert.equal(treeEnvelope({ ...f.base, XDG_CACHE_HOME: dirname(device), pnpm_config_cache_dir: 'rel' }, decl).env.pnpm_config_cache_dir, device);
  // A suite that declares no pnpm gets no such name.
  const without = { ...decl, tools: ['just'], versions: { just: decl.versions.just } };
  assert.equal(Object.hasOwn(treeEnvelope(f.base, without).env, 'pnpm_config_cache_dir'), false);
});

test('a pnpm that cannot answer, answers wrongly or is missing still refuses', t => {
  const f = fixture(t, { tools: ['just', 'pnpm'] });
  const decl = { ...f.decl, versions: { ...f.decl.versions, pnpm: '^(\\d+\\.\\d+\\.\\d+)$' } };
  const as = body => { writeFileSync(join(f.bin, 'pnpm'), `#!/bin/sh\n${body}\n`, { mode: 0o755 }); return treeEnvelope(f.base, decl).refused; };
  assert.match(as('echo "fetch failed" >&2; exit 1'), /pnpm --version exited 1 /);
  assert.match(as('echo "not a version"'), /pnpm --version printed no version its declared pattern matches/);
  rmSync(join(f.bin, 'pnpm'));
  assert.match(treeEnvelope({ ...f.base, PATH: f.bin }, decl, { execPath: join(f.bin, 'node') }).refused, /pnpm does not resolve on PATH/);
});

test('a --version that times out is told what it waited for, never to install another version', t => {
  const f = fixture(t, { tools: ['just', 'pnpm'] });
  const timesOut = slow => (bin, args, options) => (bin.endsWith(`/${slow}`)
    ? { error: Object.assign(new Error('timed out'), { code: 'ETIMEDOUT' }), status: null, stdout: '' } : spawnSync(bin, args, options));
  const cache = join(f.root, 'device-cache');
  const pnpm = treeEnvelope({ ...f.base, XDG_CACHE_HOME: cache }, f.decl, { run: timesOut('pnpm') }).refused;
  assert.match(pnpm, /pnpm --version did not run \(ETIMEDOUT\)/);
  assert.ok(pnpm.includes(`in its cache ${join(cache, 'pnpm')}, else from ${pnpmRegistry(f.base)};`), pnpm);
  assert.doesNotMatch(pnpm, /install|\n/);
  // Its own fixture: a tool's identity is read once per file and process.
  const g = fixture(t, { tools: ['just'] });
  const other = treeEnvelope(g.base, g.decl, { run: timesOut('just') }).refused;
  assert.match(other, /just --version did not run \(ETIMEDOUT\) \(it printed nothing in 30 s: run just --version by hand/);
  assert.doesNotMatch(other, /install|registry/);
  // Any other failure keeps its own cure.
  const wrong = treeEnvelope({ ...f.base, HOME: f.root }, { ...f.decl, versions: { ...f.decl.versions, pnpm: '^never$' } }).refused;
  assert.match(wrong, /printed no version .*install one whose --version/);
});

test('pnpmRegistry: the nearest .npmrc that names one, then HOME\'s, then npm\'s own, and never a credential', t => {
  const f = fixture(t);
  const inner = join(f.root, 'repo/a');
  mkdirSync(inner, { recursive: true });
  const env = { HOME: f.base.HOME };
  assert.equal(pnpmRegistry(env, inner), 'https://registry.npmjs.org/');
  writeFileSync(join(f.base.HOME, '.npmrc'), 'registry=https://home.example/npm/\n');
  assert.equal(pnpmRegistry(env, inner), 'https://home.example/npm/');
  writeFileSync(join(f.root, 'repo/.npmrc'), '# registry=https://commented.example/\n@scope:registry=https://scoped.example/\nregistry = "https://user:secret@repo.example:8443/npm/?token=secret"\n//repo.example/:_authToken=secret\n');
  assert.equal(pnpmRegistry(env, inner), 'https://repo.example:8443/npm/');
  writeFileSync(join(inner, '.npmrc'), 'registry=${SECRET}\n');
  assert.equal(pnpmRegistry(env, inner), 'the registry that .npmrc names');
});
