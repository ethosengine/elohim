// Device acts run the device's head epr; session acts keep the session's pin (device-epr.mjs).
//
// A fake bin store holds an old release (the session's pin) and a newer head, each a stub that
// appends "<which> <args>" to one log, and a PATH launcher that answers `bin resolve` with the
// pin and execs the pin for everything else, as bin-launch does for a pinned session.
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { syncBuiltinESMExports } from 'node:module';
import fs, { chmodSync, chownSync, copyFileSync, renameSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

import {
  DEVICE_EPR_READS_ENV, deviceEpr, deviceEprResolution, deviceHead, resetDeviceEprCache, resolveDeviceEpr, storeOf, toolWrapper, wrappedTool,
} from './device-epr.mjs';
import { emitGateVerdict, siblingVerdicts } from './gate-evidence.mjs';
import { postMisses } from './handover-record.mjs';
import { appendGateReadings, eprObservation, eprObservationRed } from './gate-runner.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const SHA = 'a'.repeat(40);
const TREE = 'b'.repeat(40);
const BASE = 'c'.repeat(40);
const OLD = 'bafyold';
const HEAD = 'bafyhead';
const NEWER = 'bafynewer';

function script(path, body) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, `#!/bin/sh\n${body}\n`);
  chmodSync(path, 0o755);
}

/** `{ env, log(), head, pin, newer, root }`; `sessionSays` is what the launcher's `bin resolve` prints. */
function fixture(t, { current = HEAD, sessionSays = 'pin', launcher = true } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'device-epr-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const log = join(root, 'ran.log');
  const store = join(root, 'store');
  const release = (cid, which, ingestedAt) => {
    const path = join(store, 'epr', cid, 'epr');
    script(path, [
      'if [ "$1 $2 $3" = "flow note --help" ]; then',
      '  echo "Usage: epr flow note [OPTIONS] --dated-by <COMMIT>"',
      '  exit 0',
      'fi',
      `echo "${which} $*" >> "${log}"`,
      'case "$*" in',
      '  "peer leases"*) echo \'{"standing":"device","device":"did:key:zFixture"}\' ;;',
      '  "peer verdicts"*) echo "[]" ;;',
      '  *--misses*) echo "{}" ;;',
      '  "flow intend"*) echo \'{"intent":"bafyintent"}\' ;;',
      'esac',
      'exit 0',
    ].join('\n'));
    if (ingestedAt) writeFileSync(join(dirname(path), 'record.json'), JSON.stringify({ cid, ingestedAt }));
    return path;
  };
  const pin = release(OLD, 'pin', '2026-11-02T00:00:00Z');
  const head = release(HEAD, 'head', '2026-11-25T00:00:00Z');
  const newer = release(NEWER, 'newer', '2026-11-26T00:00:00Z');
  if (current) writeFileSync(join(store, 'epr', 'current.json'), JSON.stringify({ cid: current }));
  const bin = join(root, 'bin');
  mkdirSync(bin, { recursive: true });
  const said = { pin: [pin, OLD], newer: [newer, NEWER], head: [head, HEAD] }[sessionSays];
  if (launcher) {
    script(join(bin, 'epr'), [
      'if [ "$1 $2" = "bin resolve" ]; then',
      `  echo "launcher $*" >> "${log}"`,
      said ? `  echo '{"path":"${said[0]}","cid":"${said[1]}","source":"session-pin"}'; exit 0` : '  exit 1',
      'fi',
      `exec "${said ? said[0] : pin}" "$@"`,
    ].join('\n'));
  }
  // `timeout -k 1 5 <cmd...>` without needing coreutils on the fixture PATH.
  script(join(bin, 'timeout-stub'), 'shift 3; exec "$@"');
  const env = { PATH: `${bin}:/usr/bin:/bin`, HOME: root, BIN_STORE: store, TIMEOUT_BIN: join(bin, 'timeout-stub') };
  return {
    root, env, head, pin, newer, store,
    log: () => (existsSync(log) ? readFileSync(log, 'utf8').split('\n').filter(Boolean) : []),
  };
}

/** The acts spawn without an env of their own; give them the fixture's. git is answered here. */
function spawnIn(fx) {
  return (command, args, options = {}) => {
    if (command === 'git') {
      if (args.includes('--git-common-dir')) return { status: 0, stdout: `${fx.root}/.git\n` };
      if (args[0] === 'show') return { status: 0, stdout: `fix: a thing\n\nChange-Id: I${'d'.repeat(40)}\n` };
      if (args[0] === 'rev-parse' && String(args.at(-1)).endsWith('^{tree}')) return { status: 0, stdout: `${TREE}\n` };
      if (args[0] === 'rev-parse') return { status: 0, stdout: `${SHA}\n` };
      return { status: 1, stdout: '', stderr: `unexpected git ${args.join(' ')}` };
    }
    return spawnSync(command, args, { ...options, env: fx.env });
  };
}

const project = { name: 'orchestrator' };
const record = { head: SHA, destinations: ['refs/heads/self/fixture'], verdicts: [] };
const handOver = (fx, extra = {}) => postMisses(record, ['orchestrator'], {
  root: fx.root, env: fx.env, spawn: spawnIn(fx), now: () => new Date(0), err: line => (extra.lines || []).push(line),
  lookup: () => ({ closure: 'f'.repeat(16), green: false }), p90: () => 60,
  classify: () => ({ base: BASE, class: 'low' }),
});
const emit = fx => emitGateVerdict(project, 'closure', {
  success: true, seconds: 1, commit: SHA, put: {}, root: fx.root, env: fx.env, spawn: spawnIn(fx),
});
const ran = (fx, which, text) => fx.log().filter(line => line.startsWith(`${which} `) && line.includes(text));

test('a hand-over raises its intent and posts its misses through the head, not the pin', t => {
  resetDeviceEprCache();
  const fx = fixture(t);
  const [line, crossing, ...rest] = handOver(fx).split('\n');
  assert.match(line, /^hand-over: posted 1 misses on intent bafyintent: orchestrator$/);
  // The crossing read is a device act too; the fixture's epr prints no status, which is one line.
  assert.match(crossing, /^\[pre-push\] hand-over: posted locally; `epr peer status` could not be read within 5 s /);
  assert.deepEqual(rest, []);
  assert.equal(ran(fx, 'head', 'peer status').length, 1);
  assert.equal(ran(fx, 'pin', 'peer status').length, 0);
  assert.equal(ran(fx, 'head', 'flow intend --change').length, 1);
  assert.equal(ran(fx, 'head', 'flow intend --misses bafyintent').length, 1);
  assert.equal(ran(fx, 'pin', 'flow intend').length, 0);
});

test('a verdict emit and the sibling verdict read run the head', t => {
  resetDeviceEprCache();
  const fx = fixture(t);
  assert.equal(emit(fx), true);
  assert.deepEqual(siblingVerdicts(project, 'closure', { root: fx.root, env: fx.env, spawn: spawnIn(fx) }), { candidates: [] });
  assert.equal(ran(fx, 'head', 'peer leases').length, 1);
  assert.equal(ran(fx, 'head', 'flow note --kind observation --measure gate-verdict@1').length, 1);
  assert.equal(ran(fx, 'head', 'peer verdicts').length, 1);
  assert.deepEqual(fx.log().filter(line => line.startsWith('pin ')), []);
});

test('a reading append is a session act and runs the pin, beside a device act on the head', t => {
  resetDeviceEprCache();
  const fx = fixture(t);
  assert.equal(emit(fx), true);
  appendGateReadings([{ run_id: 'run-1', step: 's' }], { root: fx.root, env: fx.env, spawn: spawnIn(fx), warn: () => {}, write: () => {} });
  assert.equal(ran(fx, 'pin', 'flow reading append').length, 1);
  assert.equal(ran(fx, 'pin', 'flow report reading').length, 1);
  assert.deepEqual(ran(fx, 'head', 'reading'), []);
});

test('the session-act call sites still name the session epr and import no resolver', () => {
  const runner = readFileSync(join(HERE, 'gate-runner.mjs'), 'utf8');
  const uses = text => text.split("env.EPR_BIN || 'epr'").length - 1;
  // reading append, reading report, the cycle observation; and the attested pin-check observation.
  assert.equal(uses(runner), 3);
  assert.equal(uses(readFileSync(join(HERE, 'gate-attest.mjs'), 'utf8')), 1);
  assert.equal(runner.split('deviceEpr(').length - 1, 1);
  const live = readFileSync(join(HERE, 'gate-live.mjs'), 'utf8');
  assert.ok(!live.includes('device-epr'), 'gate-live resolves session identity and is left alone');
  for (const file of ['gate-evidence.mjs', 'handover-record.mjs', 'gate-runner.mjs', 'gate-preflight.mjs']) {
    assert.ok(!/function\s+(deviceHead|resolveDeviceEpr)\b/.test(readFileSync(join(HERE, file), 'utf8')), `${file} holds no second resolver`);
  }
});

const promote = (fx, cid) => writeFileSync(join(fx.store, 'epr', 'current.json'), JSON.stringify({ cid }));

test('ruling: EPR_BIN is not consulted: /bin/true, an older release and a later one all leave the head in use', t => {
  resetDeviceEprCache();
  const fx = fixture(t);
  for (const candidate of ['/bin/true', fx.pin, fx.newer]) {
    const lines = [];
    const resolution = deviceEprResolution({ env: { ...fx.env, EPR_BIN: candidate }, warn: line => lines.push(line) });
    assert.deepEqual(resolution, { command: fx.head, source: 'head', why: null }, candidate);
    assert.deepEqual(lines, []);
  }
  fx.env.EPR_BIN = fx.pin;
  assert.equal(emit(fx), true);
  assert.equal(ran(fx, 'head', 'flow note').length, 1);
  assert.deepEqual(fx.log().filter(line => line.startsWith('pin ')), []);
  // The CLI the shell and Python call sites run prints the head, whatever EPR_BIN names.
  const cli = spawnSync(process.execPath, [join(HERE, 'device-epr.mjs')], { env: { ...fx.env, EPR_BIN: '/bin/true' }, encoding: 'utf8' });
  assert.deepEqual([cli.status, cli.stdout, cli.stderr], [0, `${fx.head}\n`, '']);
});

test('ruling: no downgrade judgment: a re-ingested older head is used though the session epr is newer, and the session is never asked', t => {
  resetDeviceEprCache();
  // The device rolled back to OLD and re-ingested it, so its record is dated after the session's.
  const fx = fixture(t, { current: OLD, sessionSays: 'newer' });
  writeFileSync(join(fx.store, 'epr', OLD, 'record.json'), JSON.stringify({ cid: OLD, ingestedAt: '2026-11-27T00:00:00Z' }));
  assert.equal(deviceEpr({ env: fx.env }), fx.pin);
  assert.equal(emit(fx), true);
  // The OLD release's stub logs as "pin": it is the head here, and it ran the crossing.
  assert.equal(ran(fx, 'pin', 'flow note').length, 1);
  assert.deepEqual(fx.log().filter(line => line.startsWith('newer ') || line.startsWith('launcher ')), []);
  // And the other direction: the same store with the record dated before the session's.
  writeFileSync(join(fx.store, 'epr', OLD, 'record.json'), JSON.stringify({ cid: OLD, ingestedAt: '2026-11-01T00:00:00Z' }));
  assert.equal(deviceEpr({ env: fx.env }), fx.pin);
});

test('containment: a head that resolves outside the bin store, or is no regular executable file, is an unreadable head', t => {
  const fx = fixture(t);
  const outside = join(fx.root, 'outside', 'epr');
  script(outside, 'exit 0');
  const refused = (cid, make) => {
    mkdirSync(join(fx.store, 'epr', cid), { recursive: true });
    make(join(fx.store, 'epr', cid, 'epr'));
    promote(fx, cid);
    const resolution = resolveDeviceEpr({ env: fx.env });
    assert.deepEqual([resolution.command, resolution.source], ['epr', 'path'], cid);
    assert.throws(() => deviceHead({ env: fx.env }));
    return resolution.why;
  };
  assert.match(refused('bafylinkout', path => symlinkSync(outside, path)), /resolves outside the bin store/);
  assert.match(refused('bafylinktrue', path => symlinkSync('/bin/true', path)), /resolves outside the bin store/);
  assert.match(refused('bafydir', path => mkdirSync(path)), /is not a regular file/);
  refused('bafynoexec', path => writeFileSync(path, '#!/bin/sh\n', { mode: 0o644 }));
  refused('bafyabsent', () => {});
  // A cid that climbs out of the store is no cid.
  writeFileSync(join(fx.store, 'epr', 'current.json'), JSON.stringify({ cid: '../../outside' }));
  assert.match(resolveDeviceEpr({ env: fx.env }).why, /invalid head/);
  // A symlink that stays inside the store is the store's own business and is followed.
  mkdirSync(join(fx.store, 'epr', 'bafyalias'), { recursive: true });
  symlinkSync(fx.head, join(fx.store, 'epr', 'bafyalias', 'epr'));
  promote(fx, 'bafyalias');
  assert.deepEqual(resolveDeviceEpr({ env: fx.env }), { command: fx.head, source: 'head', why: null });
  // With no current.json the `current` symlink names the head, under the same containment.
  rmSync(join(fx.store, 'epr', 'current.json'));
  symlinkSync(join(fx.store, 'epr', NEWER), join(fx.store, 'epr', 'current'));
  assert.equal(resolveDeviceEpr({ env: fx.env }).command, fx.newer);
  rmSync(join(fx.store, 'epr', 'current'));
  symlinkSync(dirname(outside), join(fx.store, 'epr', 'current'));
  assert.equal(resolveDeviceEpr({ env: fx.env }).source, 'path');
});

test('an unreadable head falls back with one line, and the acts answer as before', t => {
  resetDeviceEprCache();
  const good = fixture(t);
  const withHead = { verdict: emit(good), line: handOver(good) };

  resetDeviceEprCache();
  const fx = fixture(t, { current: null });
  assert.throws(() => deviceHead({ env: fx.env }));
  const lines = [];
  const warn = line => lines.push(line);
  const resolution = deviceEprResolution({ env: fx.env, warn });
  assert.deepEqual([resolution.command, resolution.source], ['epr', 'path']);
  deviceEprResolution({ env: fx.env, warn });
  assert.equal(lines.length, 1, 'the line is printed once per process');
  assert.match(lines[0], /^\[device-epr\] this device's head epr could not be read \(.*\); device acts use the PATH launcher \(the session pin applies\)$/);
  // Same answers as with a head: nothing is failed for this reason alone.
  assert.deepEqual({ verdict: emit(fx), line: handOver(fx) }, withHead);
  assert.equal(ran(fx, 'pin', 'flow note').length, 1);
  assert.equal(ran(fx, 'pin', 'flow intend --misses').length, 1);
  assert.deepEqual(fx.log().filter(line => line.startsWith('head ')), []);
  // The CLI exits 0 and prints nothing, so a shell caller keeps its own resolution.
  const cli = spawnSync(process.execPath, [join(HERE, 'device-epr.mjs')], { env: fx.env, encoding: 'utf8' });
  assert.deepEqual([cli.status, cli.stdout], [0, '']);
  assert.equal(cli.stderr.trim().split('\n').length, 1);
  // The fallback is the expression the call sites used before, EPR_BIN included, and says so.
  const before = resolveDeviceEpr({ env: { ...fx.env, EPR_BIN: fx.pin } });
  assert.equal(before.command, fx.pin);
  assert.match(before.why, /device acts use EPR_BIN=/);
});

test('a head promoted mid-process is used by the next device act', t => {
  resetDeviceEprCache();
  const fx = fixture(t);
  assert.equal(emit(fx), true);
  assert.equal(ran(fx, 'head', 'flow note').length, 1);
  promote(fx, NEWER);
  assert.equal(deviceEpr({ env: fx.env }), fx.newer);
  assert.equal(emit(fx), true);
  assert.equal(ran(fx, 'newer', 'flow note').length, 1);
  assert.equal(ran(fx, 'head', 'flow note').length, 1, 'the previous head ran nothing more');
  // Same bytes under a new name: the pointer, not the file, is what moved.
  mkdirSync(join(fx.store, 'epr', 'bafycopy'), { recursive: true });
  copyFileSync(fx.newer, join(fx.store, 'epr', 'bafycopy', 'epr'));
  promote(fx, 'bafycopy');
  assert.equal(deviceEpr({ env: fx.env }), join(fx.store, 'epr', 'bafycopy', 'epr'));
});

test('cost: a resolution runs no subprocess and many of them stay cheap', t => {
  const fx = fixture(t);
  const started = process.hrtime.bigint();
  for (let i = 0; i < 200; i += 1) assert.equal(deviceEpr({ env: fx.env }), fx.head);
  const each = Number(process.hrtime.bigint() - started) / 1e6 / 200;
  assert.ok(each < 20, `${each.toFixed(2)} ms per resolution`);
  assert.deepEqual(fx.log(), [], 'no launcher and no release was executed to resolve');
});

test('a verdict crossing the bound killed says so, and that the append is unconfirmed', t => {
  resetDeviceEprCache();
  const fx = fixture(t);
  const lines = [];
  const killed = (command, args, options) => (args.includes('gate-verdict@1')
    ? { status: null, signal: 'SIGTERM', error: Object.assign(new Error('spawnSync epr ETIMEDOUT'), { code: 'ETIMEDOUT' }), stdout: '', stderr: '' }
    : spawnIn(fx)(command, args, options));
  assert.equal(emitGateVerdict(project, 'closure', {
    success: true, seconds: 1, commit: SHA, put: {}, root: fx.root, env: fx.env, spawn: killed, warn: line => lines.push(line),
  }), false);
  assert.deepEqual(lines, ['[gate] orchestrator verdict crossing: not emitted (killed by the 5 s bound (SIGTERM); the append is unconfirmed)\n']);
});

// The store is found beside the launcher a shell would run, wherever it was installed. Every test
// above sets BIN_STORE, so this lookup had no test: on 2026-11-25 a device whose launcher is
// ~/.cargo/bin/epr was read as having no head, and its hand-over's misses were dropped.
function launcherStore(t) {
  const root = mkdtempSync(join(tmpdir(), 'device-epr-launcher-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const binStore = join(root, 'share/elohim/bin-store');
  script(join(binStore, 'bin/bin-launch'), 'exit 0');
  script(join(binStore, 'epr', HEAD, 'epr'), 'exit 0');
  writeFileSync(join(binStore, 'epr/current.json'), JSON.stringify({ cid: HEAD }));
  return { root, binStore, head: join(binStore, 'epr', HEAD, 'epr') };
}

test('launcher: the store is found beside an epr launcher on PATH that is not at ~/.local/bin', t => {
  const fx = launcherStore(t);
  mkdirSync(join(fx.root, '.cargo/bin'), { recursive: true });
  symlinkSync(join(fx.binStore, 'bin/bin-launch'), join(fx.root, '.cargo/bin/epr'));
  const env = { PATH: `${join(fx.root, 'empty')}:${join(fx.root, '.cargo/bin')}:/usr/bin`, HOME: fx.root };
  assert.equal(deviceHead({ env }).path, fx.head);
  assert.equal(resolveDeviceEpr({ env }).source, 'head');
});

test('launcher: an epr on PATH that is not a bin-store launcher is passed over for ~/.local/bin/epr', t => {
  const fx = launcherStore(t);
  script(join(fx.root, 'plain/epr'), 'exit 0');
  mkdirSync(join(fx.root, '.local/bin'), { recursive: true });
  symlinkSync(join(fx.binStore, 'bin/bin-launch'), join(fx.root, '.local/bin/epr'));
  const env = { PATH: `${join(fx.root, 'plain')}:/usr/bin`, HOME: fx.root };
  assert.equal(deviceHead({ env }).path, fx.head);
});

test('launcher: no launcher anywhere is an unreadable head, said in one line, and falls back', t => {
  const fx = launcherStore(t);
  script(join(fx.root, 'plain/epr'), 'exit 0');
  const env = { PATH: `${join(fx.root, 'plain')}:/usr/bin`, HOME: fx.root };
  assert.throws(() => deviceHead({ env }), /no epr launcher/);
  const r = resolveDeviceEpr({ env });
  assert.equal(r.source, 'path');
  assert.equal(r.command, 'epr');
  assert.match(r.why, /no epr launcher/);
});

test('a head read with the gate runner\'s record variable in its env appends one line; any other env records nothing', t => {
  // Finding 6 (third ruling, 2026-12-06): the gate runner observes reads of the device head.
  const { mkdtempSync, readFileSync, rmSync, existsSync } = process.getBuiltinModule('node:fs');
  const { tmpdir } = process.getBuiltinModule('node:os');
  const dir = mkdtempSync(join(tmpdir(), 'epr-reads-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const record = join(dir, 'reads.jsonl');
  const missing = { BIN_STORE: join(dir, 'no-store') };
  assert.throws(() => deviceHead({ env: missing }));
  assert.equal(existsSync(record), false, 'an env without the variable records nothing');
  assert.throws(() => deviceHead({ env: { ...missing, [DEVICE_EPR_READS_ENV]: record } }));
  resolveDeviceEpr({ env: { ...missing, [DEVICE_EPR_READS_ENV]: record } });
  const lines = readFileSync(record, 'utf8').trim().split('\n').map(line => JSON.parse(line));
  assert.equal(lines.length, 2, 'an unreadable head is still a read; one line per resolution');
  assert.deepEqual(Object.keys(lines[0]).sort(), ['argv1', 'cwd', 'store']);
  assert.equal(lines[0].cwd, process.cwd());
  assert.equal(lines[0].store, join(dir, 'no-store', 'epr'), 'the line names the store the read resolves');
  // Fail closed (fourth round): a read that cannot be recorded throws, through either entry point.
  const unwritable = { ...missing, [DEVICE_EPR_READS_ENV]: join(dir, 'no-such-dir', 'reads.jsonl') };
  assert.throws(() => deviceHead({ env: unwritable }), /ENOENT/);
  assert.throws(() => resolveDeviceEpr({ env: unwritable }), /ENOENT/, 'never a quiet fallback to EPR_BIN');
});

// Four gaps the sixth review left (P3).

test('BIN_STORE alone locates the store: no EPR_STORE, no launcher on PATH or at ~/.local/bin', t => {
  const fx = fixture(t, { launcher: false });
  const env = { PATH: join(fx.root, 'empty'), HOME: join(fx.root, 'no-home'), BIN_STORE: fx.store };
  assert.equal(deviceHead({ env }).path, fx.head);
  assert.deepEqual(resolveDeviceEpr({ env }), { command: fx.head, source: 'head', why: null });
  // EPR_STORE outranks it; with BIN_STORE gone the missing launcher is the reason the head is unreadable.
  const other = launcherStore(t);
  assert.equal(deviceHead({ env: { ...env, EPR_STORE: join(other.binStore, 'epr') } }).path, other.head);
  const { BIN_STORE: _gone, ...bare } = env;
  assert.throws(() => deviceHead({ env: bare }), /no epr launcher/);
});

test('an alias inside the store that is retargeted is followed on the next resolution, and the record names the real store', t => {
  resetDeviceEprCache();
  const fx = fixture(t);
  const alias = join(fx.store, 'epr', 'bafyalias', 'epr');
  mkdirSync(dirname(alias), { recursive: true });
  symlinkSync(fx.head, alias);
  promote(fx, 'bafyalias');
  assert.equal(resolveDeviceEpr({ env: fx.env }).command, fx.head);
  rmSync(alias);
  symlinkSync(fx.newer, alias);
  assert.equal(resolveDeviceEpr({ env: fx.env }).command, fx.newer, 'no resolution is cached');
  assert.equal(deviceHead({ env: fx.env }).cid, NEWER, 'the cid is the real release, not the alias');
  // Retargeted out of the store, the same alias is refused.
  const outside = join(fx.root, 'outside', 'epr');
  script(outside, 'exit 0');
  rmSync(alias);
  symlinkSync(outside, alias);
  assert.match(resolveDeviceEpr({ env: fx.env }).why, /resolves outside the bin store/);
});

test('an observed read of a readable head appends its typed line, through the module and the CLI', t => {
  const fx = fixture(t);
  const record = join(fx.root, 'reads.jsonl');
  const env = { ...fx.env, [DEVICE_EPR_READS_ENV]: record };
  assert.equal(deviceHead({ env }).path, fx.head);
  const cli = spawnSync(process.execPath, [join(HERE, 'device-epr.mjs')], { env, cwd: fx.root, encoding: 'utf8' });
  assert.deepEqual([cli.status, cli.stdout.trim()], [0, fx.head]);
  const lines = readFileSync(record, 'utf8').trim().split('\n').map(line => JSON.parse(line));
  const real = realpathSync(join(fx.store, 'epr'));
  assert.deepEqual(lines, [
    { argv1: process.argv[1] || null, cwd: process.cwd(), store: real },
    { argv1: join(HERE, 'device-epr.mjs'), cwd: realpathSync(fx.root), store: real },
  ]);
  // The runner reads exactly these lines back and counts them as reads of its own store.
  const observed = eprObservation({ env: fx.env });
  writeFileSync(observed.path, readFileSync(record));
  assert.deepEqual(observed.collect(), { reads: lines, own: real });
});

test('integration: the eprfs scripts\' source readers are unobserved; without their `env -u` exemption the gate is red', t => {
  const fx = fixture(t);
  const repo = dirname(dirname(HERE));
  for (const name of ['gate-eprfs.sh', 'eprfs-ingest.sh']) {
    const text = readFileSync(join(HERE, name), 'utf8');
    const body = text.slice(text.indexOf('source_reader() {'));
    const fn = body.slice(0, body.indexOf('\n}\n') + 3);
    const exempt = 'env -u GATE_DEVICE_EPR_READS node ';
    assert.equal(fn.split(exempt).length, 2, `${name}: one exempted device-epr call`);
    const run = source => {
      const observed = eprObservation({ env: fx.env });
      const sh = join(fx.root, `${name}.reader.sh`);
      writeFileSync(sh, `set -u\nrepo=${JSON.stringify(repo)}\n${source}\nsource_reader\n`);
      const ran = spawnSync('bash', [sh], { env: { ...fx.env, PATH: `${dirname(process.execPath)}:${fx.env.PATH}`, [DEVICE_EPR_READS_ENV]: observed.path }, encoding: 'utf8' });
      assert.equal(ran.status, 0, ran.stderr);
      assert.equal(ran.stdout.trim(), fx.head, `${name}: the reader is the device head`);
      return eprObservationRed({ name: 'eprfs' }, observed.collect(), { material: JSON.stringify({}) });
    };
    assert.equal(run(fn), null, `${name}: as shipped, the read is a device act and not observed`);
    assert.match(run(fn.replace(exempt, 'node ')), /read this device's head epr .*without declaring it/, `${name}: exemption removed`);
  }
});

test('the device store is found through the tree envelope\'s epr wrapper, with no HOME to fall back on', t => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'device-epr-wrapper-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  // <root>/store/bin/bin-launch is the launcher; <root>/bin/epr links to it, as on a device.
  mkdirSync(join(root, 'store', 'bin'), { recursive: true });
  writeFileSync(join(root, 'store', 'bin', 'bin-launch'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
  mkdirSync(join(root, 'bin'));
  symlinkSync(join(root, 'store', 'bin', 'bin-launch'), join(root, 'bin', 'epr'));
  // The envelope's tool directory: a wrapper that execs that epr, not a link to it.
  mkdirSync(join(root, 'tools'), { mode: 0o700 });
  writeFileSync(join(root, 'tools', 'epr'), toolWrapper(join(root, 'bin', 'epr')), { mode: 0o755 });
  assert.equal(storeOf({ PATH: join(root, 'tools') }), join(root, 'store', 'epr'));
  assert.equal(storeOf({ PATH: join(root, 'tools') }), storeOf({ PATH: join(root, 'bin') }));
});

// A wrapper-shaped file is followed only when the envelope wrote it (wrappedTool). Each case puts a
// decoy first on PATH that names another store's launcher; the device's own launcher comes after it.
function decoyFixture(t) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'device-epr-decoy-')));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const store of ['store', 'other']) {
    mkdirSync(join(root, store, 'bin'), { recursive: true });
    writeFileSync(join(root, store, 'bin', 'bin-launch'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
  }
  mkdirSync(join(root, 'bin'));
  symlinkSync(join(root, 'store', 'bin', 'bin-launch'), join(root, 'bin', 'epr'));
  mkdirSync(join(root, 'decoy'), { mode: 0o755 });
  chmodSync(join(root, 'decoy'), 0o755);
  const decoy = join(root, 'decoy', 'epr');
  writeFileSync(decoy, toolWrapper(join(root, 'other', 'bin', 'bin-launch')), { mode: 0o755 });
  chmodSync(decoy, 0o755);
  const env = { PATH: `${join(root, 'decoy')}:${join(root, 'bin')}` };
  return { root, decoy, env, own: join(root, 'store', 'epr'), other: join(root, 'other', 'epr') };
}

test('a wrapper the envelope could have written moves the store: the control for the decoy cases', t => {
  const f = decoyFixture(t);
  assert.equal(storeOf(f.env), f.other);
});

test('a non-executable wrapper-shaped epr first on PATH is ignored', t => {
  const f = decoyFixture(t);
  chmodSync(f.decoy, 0o644);
  assert.equal(storeOf(f.env), f.own);
});

test('a wrapper-shaped epr in a group- or other-writable directory is ignored', t => {
  const f = decoyFixture(t);
  chmodSync(join(f.root, 'decoy'), 0o775);
  assert.equal(storeOf(f.env), f.own);
  chmodSync(join(f.root, 'decoy'), 0o757);
  assert.equal(storeOf(f.env), f.own);
});

test('a wrapper-shaped epr owned by another uid is ignored', t => {
  const f = decoyFixture(t);
  assert.equal(storeOf(f.env), f.other);
  const foreign = process.getuid() === 65534 ? 65533 : 65534;
  try {
    chownSync(f.decoy, foreign, fs.statSync(f.decoy).gid);
  } catch (error) {
    if (error.code !== 'EPERM' && error.code !== 'EACCES') throw error;
    // Unprivileged hosts cannot assign another owner. Vary just the uid on the
    // decoy's open descriptor and verify that this exact descriptor was checked.
    const target = fs.statSync(f.decoy);
    const original = fs.fstatSync;
    let checked = false;
    const mock = t.mock.method(fs, 'fstatSync', (...args) => {
      const stat = original(...args);
      if (stat.dev === target.dev && stat.ino === target.ino) {
        stat.uid = foreign;
        checked = true;
      }
      return stat;
    });
    syncBuiltinESMExports();
    try {
      assert.equal(storeOf(f.env), f.own);
      assert.ok(checked);
    } finally {
      mock.mock.restore();
      syncBuiltinESMExports();
    }
    return;
  }
  assert.equal(storeOf(f.env), f.own);
});

test('a wrapper outside the named tool directory is ignored; the envelope\'s own wrapper still resolves with HOME moved', t => {
  const f = decoyFixture(t);
  assert.equal(storeOf({ ...f.env, GATE_TREE_ENV: join(f.root, 'elsewhere') }), f.own);
  assert.equal(storeOf({ ...f.env, GATE_TREE_ENV: join(f.root, 'decoy'), HOME: join(f.root, 'moved-home') }), f.other);
});

test('a wrapper is checked and read on one descriptor: a path swapped after the open is not what is read', t => {
  const f = decoyFixture(t);
  // The file checked is a plain, non-executable text file; after the open, a wrapper-shaped file is
  // renamed over the same path. The descriptor still holds the first inode, so nothing is unwrapped.
  const path = join(f.root, 'decoy', 'epr');
  writeFileSync(path, 'not a wrapper\n', { mode: 0o644 });
  chmodSync(path, 0o644);
  const swap = join(f.root, 'decoy', 'swap');
  writeFileSync(swap, toolWrapper(join(f.root, 'other', 'bin', 'bin-launch')), { mode: 0o755 });
  chmodSync(swap, 0o755);
  let swapped = false;
  const result = wrappedTool(path, { afterOpen: p => { renameSync(swap, p); swapped = true; } });
  assert.equal(swapped, true, 'the swap ran between the open and the read');
  assert.equal(result, null);
  // The same path, opened afresh, now is a wrapper: the guard was the descriptor, not the content.
  assert.equal(wrappedTool(path), join(f.root, 'other', 'bin', 'bin-launch'));
});

test('a link named like a wrapper is refused at the open', t => {
  const f = decoyFixture(t);
  const link = join(f.root, 'decoy', 'linked');
  symlinkSync(f.decoy, link);
  assert.equal(wrappedTool(link), null);
  assert.equal(wrappedTool(f.decoy), join(f.root, 'other', 'bin', 'bin-launch'));
});
