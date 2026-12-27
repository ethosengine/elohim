// The pre-push hook's carry wiring: the ACTUAL hook text from the gate loop's start to its verdict,
// sliced by exact comment lines as prepush-gate-live.test.mjs does, run in a scratch repository whose
// gate-runner is a fake that records start and end marks, whose berth answers `room` from the test,
// and whose gate-carry.mjs is this checkout's real module. Timing is proven from the marks, never
// from a margin: each overlapping fixture gate waits until it has seen the other start.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { groupMembers } from './gate-carry.mjs';

const ROOT = fileURLToPath(new URL('../../', import.meta.url));
const HOOK = readFileSync(join(ROOT, '.husky/pre-push.bash'), 'utf8');

function slice(startMarker, endMarker) {
  const start = HOOK.indexOf(startMarker);
  const end = HOOK.indexOf(endMarker, start);
  assert.ok(start >= 0 && end > start, `hook has ${startMarker} .. ${endMarker}`);
  return HOOK.slice(start, end);
}
const PRELUDE = slice('HOOK_ON_EXIT=""\n', 'BERTH_BIN="$HOOK_WORK_TREE');
const OPEN_BLOCK = slice('# Live gate events:', '# ── Live run open');
const RED_BLOCK = slice('# A red from a check is recorded', '# ── Red recorder end');
const FENCE_ASK = slice('# ── Fence: the native ask before the gates ──', '# ── Fence: end ──');
const PUSH_RECORD = slice('# ── Push record ──', '# ── Push record: end');
const FENCE_CONFIRM = slice('# ── Fence: the native ask after the gates ──', '# ── Fence: end of the ask after the gates');
const GATES = slice('# ── Run Gates', 'if [ -n "$FAILED" ]; then\n  echo "====');

const cleanEnv = Object.fromEntries(
  Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_') || k.startsWith('GIT_CONFIG_')),
);

// Records `start|end <gate> <ms>`; FAKE_GATES[<gate>] = { waitFor, until, hold, exit, does, full, fullDoes }.
// `does` is shell text. A run that may reuse nothing records `full <gate>`, does `fullDoes` and exits `full`.
const FAKE_RUNNER = `
import { appendFileSync, existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { spawn, spawnSync } from 'node:child_process';
const name = process.argv[process.argv.indexOf('--target') + 1];
const cfg = JSON.parse(process.env.FAKE_GATES || '{}')[name] || {};
const mark = what => appendFileSync('marks.log', what + ' ' + name + ' ' + Date.now() + '\\n');
const seen = line => existsSync('marks.log') && readFileSync('marks.log', 'utf8').split('\\n').some(l => l.startsWith(line + ' '));
const nap = ms => new Promise(r => setTimeout(r, ms));
const does = text => text && spawnSync('sh', ['-c', text], { stdio: 'inherit' });
if (process.env.GATE_EVIDENCE === 'off' && process.env.GATE_FENCE_SCOPE === 'off') {
  mark('full');
  does(cfg.fullDoes);
  if (process.env.GATE_SAMPLE_RESULT && cfg.result !== null) {
    appendFileSync(process.env.GATE_SAMPLE_RESULT, JSON.stringify({ project: name, commit: process.env.GATE_FENCE_REFS.split(' ')[1],
      closure: 'c', executed: true, recordable: true, moved: null, unclean: false, status: cfg.full ?? 0, ...cfg.result }) + '\\n');
  }
  process.exit(cfg.full ?? 0);
}
mark('start');
does(cfg.does);
console.log('gate ' + name + ' output');
if (cfg.hold) {
  const kid = spawn('sleep', ['120'], { stdio: 'ignore' });
  writeFileSync('pids-' + name, process.pid + ' ' + kid.pid);
  await new Promise(() => {});
}
// untilCarried: the named gate's carried record says it ended (what \`gate-carry.mjs peek\` reads).
const carriedEnded = gate => {
  const runs = '.eprfs/status/gate-live/runs';
  return existsSync(runs) && readdirSync(runs).some(n => n.endsWith('.carry') && existsSync(runs + '/' + n + '/' + gate + '/exit.json'));
};
for (const deadline = Date.now() + 20000; cfg.untilCarried && !carriedEnded(cfg.untilCarried);) {
  if (Date.now() > deadline) { mark('timeout'); break; }
  await nap(20);
}
for (const [line, file] of [[cfg.waitFor && 'start ' + cfg.waitFor, null], [null, cfg.until]]) {
  const deadline = Date.now() + 20000;
  while ((line && !seen(line)) || (file && !existsSync(file))) {
    if (Date.now() > deadline) { mark('timeout'); break; }
    await nap(20);
  }
}
// As the runner does it in an armed push: the last line of this gate, which counts the others. The scene can change it.
const record = process.env.GATE_PUSH_RECORD;
if (record && !cfg.mute && statSync(record, { throwIfNoEntry: false })?.isFile()) {
  const text = readFileSync(record, 'utf8');
  if (text.includes('"fence":true')) {
    const words = text.split('\\n').filter(line => line.split(' ')[1] === name).map(line => line.split(' ')[0]);
    const outcome = ['admitted', 'prove', 'reused'].some(word => words.includes(word)) ? 'reused' : 'ran';
    appendFileSync(record, '\\ndone ' + name + ' ' + JSON.stringify({ outcome, lines: words.length, unread: words.includes('unread'), closure: 'c', ...cfg.end }) + '\\n');
  }
}
mark('end');
process.exit(cfg.exit ?? 0);
`;

// Every fixture hook is started in its own process group, and a carried step leads another (its
// supervisor is detached). Teardown, on pass, fail and timeout alike: TERM then KILL each group, and
// assert nothing of it is left, so this file cannot leave a gate-runner behind to hold a cargo seat.
const HOOK_GROUPS = new Map();
const trackHook = (dir, pid) => { if (pid) HOOK_GROUPS.set(dir, [...(HOOK_GROUPS.get(dir) || []), pid]); };
const NAP = new Int32Array(new SharedArrayBuffer(4));

function reapFixture(dir) {
  const groups = new Set(HOOK_GROUPS.get(dir) || []);
  try {
    for (const rel of readdirSync(dir, { recursive: true })) {
      if (!String(rel).endsWith('handle.json')) continue;
      try { const pid = JSON.parse(readFileSync(join(dir, String(rel)), 'utf8')).pid; if (Number.isInteger(pid)) groups.add(pid); } catch { /* not a record */ }
    }
  } catch { /* directory gone */ }
  const left = () => [...groups].flatMap(group => groupMembers(group));
  for (const [signal, ms] of [['SIGTERM', 2000], ['SIGKILL', 3000]]) {
    if (!left().length) break;
    for (const group of groups) { try { process.kill(-group, signal); } catch { /* gone */ } }
    for (const end = Date.now() + ms; left().length && Date.now() < end;) Atomics.wait(NAP, 0, 0, 25);
  }
  HOOK_GROUPS.delete(dir);
  assert.deepEqual(left(), [], 'the fixture hook and every carried step are gone');
}

function fixture(t) {
  const dir = mkdtempSync(join(tmpdir(), 'prepush-carry-'));
  t.after(() => {
    try { reapFixture(dir); } finally {
      // Any process a failed assertion left running.
    for (const pidFile of ['pids-storage', 'pids-app']) {
      try { for (const pid of readFileSync(join(dir, pidFile), 'utf8').trim().split(' ')) process.kill(Number(pid), 'SIGKILL'); } catch { /* gone */ }
    }
      rmSync(dir, { recursive: true, force: true });
    }
  });
  assert.equal(spawnSync('git', ['-C', dir, 'init', '--quiet'], { env: cleanEnv }).status, 0);
  const orch = join(dir, 'genesis/orchestrator');
  mkdirSync(orch, { recursive: true });
  mkdirSync(join(dir, 'genesis/agentic/bin'), { recursive: true });
  copyFileSync(join(ROOT, 'genesis/orchestrator/gate-live.mjs'), join(orch, 'gate-live.mjs'));
  copyFileSync(join(ROOT, 'genesis/orchestrator/file-lock.mjs'), join(orch, 'file-lock.mjs'));
  writeFileSync(join(orch, 'gate-preflight.mjs'), "process.stdout.write((process.env.FAKE_ON_RED || 'continue') + '\\n');\n");
  writeFileSync(join(orch, 'gate-runner.mjs'), FAKE_RUNNER);
  // The real module, driven from the fixture: GATE_ROOT points its manifests, ledger and berth here.
  writeFileSync(join(orch, 'gate-carry.mjs'),
    `import { main } from ${JSON.stringify(join(ROOT, 'genesis/orchestrator/gate-carry.mjs'))};\nprocess.exitCode = await main(process.argv.slice(2));\n`);
  writeFileSync(join(dir, 'genesis/agentic/bin/berth'), '#!/usr/bin/env bash\necho "$FAKE_ROOM"\n');
  chmodSync(join(dir, 'genesis/agentic/bin/berth'), 0o755);
  writeFileSync(join(dir, 'genesis/agentic/pool-policy.json'), '{}');
  writeFileSync(join(dir, 'build-manifest.json'), JSON.stringify({ pipeline: 'fx', steps: { build: {} }, gate: { projects: {
    storage: { dir: 'storage', run: { kind: 'just', recipe: 'gate', cargo: { workspace: 'storage', env: { CARGO_BUILD_JOBS: '1' } } } },
    app: { dir: 'app', run: { kind: 'just', recipe: 'gate' } },
    docs: { dir: 'docs', run: { kind: 'just', recipe: 'gate' } },
  } } }));
  mkdirSync(join(dir, '.eprfs/status'), { recursive: true });
  writeFileSync(join(dir, '.eprfs/status/flows.jsonl'), [['storage', 3535], ['app', 30]].map(([project, value], i) =>
    JSON.stringify({ cid: `c${i}`, record: { occurredAt: '2026-11-20T00:00:00Z', classifiedAs: ['run:observation', project,
      'measure:gate-cycle-seconds@1', `value:${value}`, 'env:run-kind=pre-push', 'env:exit=ok', `env:project=${project}`] } })).join('\n'));
  return dir;
}

const ADMIT = JSON.stringify({ verdict: 'admit', reason: 'fixture room' });
const REFUSE = JSON.stringify({ verdict: 'refuse', axis: 'host-floor:memory', owner: 'self', reason: 'ram-guard level high at 82% committed' });
const SHA = 'a'.repeat(40);

const script = (dir, projects = 'storage app') => [
  'set -o pipefail', `HOOK_WORK_TREE='${dir}'`, `LIVE_SHA=${SHA}`, 'LIVE_TARGETS=refs/heads/dev', PRELUDE, OPEN_BLOCK, RED_BLOCK,
  `PROJECTS="${projects}"`, GATES,
  'if [ -n "$FAILED" ]; then echo "REFUSED:$FAILED"; exit 1; fi', 'echo ALL-CLEAR',
].join('\n');

function env(dir, extra) {
  return { ...cleanEnv, GATE_ROOT: dir, EPR_BIN: '/nonexistent/epr', ELOHIM_SESSION_ID: 'carry-test', ...extra };
}

// detached: the hook leads its own process group, which reapFixture ends whatever the test did.
function runHookScript(dir, source, extra) {
  const r = spawnSync('bash', ['-c', source], { cwd: dir, env: env(dir, extra), encoding: 'utf8', timeout: 60_000,
    killSignal: 'SIGKILL', detached: true });
  trackHook(dir, r.pid);
  reapFixture(dir);
  return r;
}
const runHook = (dir, extra) => runHookScript(dir, script(dir), extra);

function marks(dir) {
  const rows = readFileSync(join(dir, 'marks.log'), 'utf8').trim().split('\n').map(l => l.split(' '));
  const at = (what, gate) => Number(rows.find(([w, g]) => w === what && g === gate)?.[2]);
  // The row's place in marks.log. Every gate appends to the one file, so this order is the order
  // the marks were written in, with no clock involved.
  const index = (what, gate) => {
    const i = rows.findIndex(([w, g]) => w === what && g === gate);
    assert.ok(i >= 0, `no ${what} mark for ${gate}: ${rows.join(' | ')}`);
    return i;
  };
  assert.ok(!rows.some(([w]) => w === 'timeout'), `no fixture gate timed out waiting: ${rows.join(' | ')}`);
  return { at, index, rows };
}

const serial = m => m.at('end', 'storage') <= m.at('start', 'app');

test('off: no carry line, the gates run one after another', function carry_off_runs_serially(t) {
  const dir = fixture(t);
  const r = runHook(dir, { GATE_CARRY: 'off', FAKE_ROOM: ADMIT });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.ok(!(r.stdout + r.stderr).includes('[carry]'), r.stderr);
  assert.ok(serial(marks(dir)));
  assert.ok(r.stdout.includes('storage: PASSED') && r.stdout.includes('app: PASSED'));
  assert.ok(!r.stdout.includes('carry:'), r.stdout);
});

test('off and nothing carried print the same push as each other', function carry_off_equals_nothing_carried(t) {
  const normalize = text => text.replace(/\(\d+s\)/g, '(Ns)').replace(/\S*\.jsonl/g, 'RUN').replace(/\d{4}-\d\d-\d\dT[\d:.]+Z/g, 'T');
  const off = fixture(t);
  const a = runHook(off, { GATE_CARRY: 'off', FAKE_ROOM: ADMIT });
  const refused = fixture(t);
  const b = runHook(refused, { GATE_CARRY: 'on', FAKE_ROOM: REFUSE });
  assert.equal(a.status, 0, a.stderr);
  assert.equal(b.status, 0, b.stderr);
  assert.equal(normalize(b.stdout), normalize(a.stdout));
  assert.ok(serial(marks(refused)));
  assert.match(b.stderr, /\[carry\] not carried: storage: host-floor:memory: ram-guard level high at 82% committed \(self\)/);
});

test('shadow (the default) names what it would carry and runs the gates one after another', function carry_shadow_prints_and_runs_serially(t) {
  const dir = fixture(t);
  const r = runHook(dir, { FAKE_ROOM: ADMIT });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stderr, /\[carry\] shadow: would carry storage on second-seat \(p90 59 min, one build job\); GATE_CARRY=on carries it/);
  assert.ok(serial(marks(dir)));
  assert.ok(!r.stdout.includes('carry: the overlap saved'));
});

test('on: the carried gate runs beside the loop and both verdicts are reported', function carry_on_overlaps(t) {
  const dir = fixture(t);
  const r = runHook(dir, { GATE_CARRY: 'on', FAKE_ROOM: ADMIT,
    FAKE_GATES: JSON.stringify({ storage: { waitFor: 'app' }, app: { waitFor: 'storage' } }) });
  assert.equal(r.status, 0, r.stdout + r.stderr);
  const m = marks(dir);
  // Each gate appends its end only after it has read the other's start in the same file, so in
  // the file's own order both starts come before either end: the two ran at once by construction.
  const lastStart = Math.max(m.index('start', 'storage'), m.index('start', 'app'));
  const firstEnd = Math.min(m.index('end', 'storage'), m.index('end', 'app'));
  assert.ok(lastStart < firstEnd, `both gates started before either ended: ${m.rows.join(' | ')}`);
  // The millisecond marks agree with that order. A gate that finds its partner already started can
  // begin and end within one millisecond, so a real overlap can round to 0 ms: the wall clock is
  // strictly shorter than the sum of the two runs only when the recorded overlap is above zero.
  const starts = [m.at('start', 'storage'), m.at('start', 'app')];
  const ends = [m.at('end', 'storage'), m.at('end', 'app')];
  const overlap = Math.min(...ends) - Math.max(...starts);
  assert.ok(overlap >= 0, `recorded overlap ${overlap} ms: ${m.rows.join(' | ')}`);
  const sum = ends[0] - starts[0] + ends[1] - starts[1];
  const wall = Math.max(...ends) - Math.min(...starts);
  assert.ok(overlap > 0 ? wall < sum : wall <= sum, `wall ${wall} ms, sum ${sum} ms, recorded overlap ${overlap} ms`);
  assert.match(r.stderr, /\[carry\] carried: storage on second-seat \(p90 59 min, one build job\) beside the loop/);
  assert.match(r.stdout, /──── carried: storage on second-seat .*\n[\s\S]*gate storage output[\s\S]*──── end of storage: exit 0 ────\nstorage: PASSED \(\d+s\)/);
  assert.ok(r.stdout.indexOf('app: PASSED') < r.stdout.indexOf('storage: PASSED'), 'the loop reports first, the carried step after it');
  assert.match(r.stdout, /\[pre-push\] carry: the overlap saved -?\d+s \(gates \d+s, wall \d+s\)/);
  assert.ok(r.stdout.includes('ALL-CLEAR'));
});

test('on: a red in the carried gate refuses the push', function carry_red_refuses(t) {
  const dir = fixture(t);
  const r = runHook(dir, { GATE_CARRY: 'on', FAKE_ROOM: ADMIT, FAKE_GATES: JSON.stringify({ storage: { exit: 1 } }) });
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.match(r.stdout, /storage: FAILED \(\d+s\)/);
  assert.match(r.stdout, /REFUSED:storage/);
  assert.ok(r.stdout.includes('app: PASSED'));
});

test('on: a red in a loop gate still waits for and reports the carried gate', async function carry_loop_red_waits_for_carried(t) {
  const dir = fixture(t);
  const child = spawn('bash', ['-c', script(dir)], { cwd: dir, env: env(dir, { GATE_CARRY: 'on', FAKE_ROOM: ADMIT,
    FAKE_GATES: JSON.stringify({ storage: { waitFor: 'app', until: 'release-storage' }, app: { exit: 1 } }) }), detached: true });
  trackHook(dir, child.pid); // reaped by the fixture's teardown
  let out = '';
  child.stdout.on('data', d => { out += d; });
  child.stderr.on('data', d => { out += d; });
  const exited = new Promise(done => child.on('exit', code => done(code)));
  const deadline = Date.now() + 20_000;
  while (Date.now() < deadline && !out.includes('app: FAILED')) await new Promise(r => setTimeout(r, 20));
  assert.ok(out.includes('app: FAILED'), out);
  assert.ok(!out.includes('storage: PASSED'), 'the carried gate is still running when the loop red is reported');
  writeFileSync(join(dir, 'release-storage'), '');
  assert.equal(await exited, 1, out);
  assert.match(out, /storage: PASSED/);
  assert.match(out, /REFUSED:app/);
  assert.ok(out.indexOf('app: FAILED') < out.indexOf('storage: PASSED'));
});

test('an interrupted hook leaves no carried gate running', async function carry_interrupt_withdraws(t) {
  const dir = fixture(t);
  const child = spawn('bash', ['-c', script(dir)], { cwd: dir, env: env(dir, { GATE_CARRY: 'on', FAKE_ROOM: ADMIT,
    FAKE_GATES: JSON.stringify({ storage: { hold: true }, app: { waitFor: 'storage', until: 'release-app' } }) }), detached: true });
  trackHook(dir, child.pid); // reaped by the fixture's teardown
  let out = '';
  child.stdout.on('data', d => { out += d; });
  child.stderr.on('data', d => { out += d; });
  const exited = new Promise(done => child.on('exit', (code, signal) => done({ code, signal })));
  const deadline = Date.now() + 20_000;
  while (Date.now() < deadline && !existsSync(join(dir, 'pids-storage'))) await new Promise(r => setTimeout(r, 20));
  const pids = readFileSync(join(dir, 'pids-storage'), 'utf8').trim().split(' ').map(Number);
  const alive = pid => { try { const s = readFileSync(`/proc/${pid}/stat`, 'utf8'); return s.slice(s.lastIndexOf(')') + 2)[0] !== 'Z'; } catch { return false; } };
  assert.ok(pids.every(alive), 'the carried gate and its child run');
  // Only bash is signalled: its TERM trap runs once the loop's foreground gate returns.
  child.kill('SIGTERM');
  writeFileSync(join(dir, 'release-app'), '');
  const { code } = await exited;
  assert.equal(code, 143, out);
  assert.ok(pids.every(pid => !alive(pid)), `no carried process left: ${pids.filter(alive)}`);
  assert.match(out, /\[carry\] withdrawn: storage from second-seat/);
});

test('GATE_ON_RED=stop: a carried red stops the loop before its next gate', async function carry_red_under_stop_stops_the_loop(t) {
  const dir = fixture(t);
  const r = runHookScript(dir, script(dir, 'storage app docs'), { GATE_CARRY: 'on', FAKE_ROOM: ADMIT, FAKE_ON_RED: 'stop',
    FAKE_GATES: JSON.stringify({ storage: { waitFor: 'app', exit: 1 }, app: { untilCarried: 'storage' } }) });
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.ok(r.stdout.includes('app: PASSED'), r.stdout);
  assert.ok(!r.stdout.includes('docs: PASSED'), 'nothing starts after the carried red');
  assert.match(r.stdout, /stopped: GATE_ON_RED=stop after a red; not run: docs/);
  assert.match(r.stdout, /storage: FAILED/);
});

// A stand-in for the helper, for the hook's own defences: it says what it is told on `offer` and
// records every verb it is called with.
function fakeHelper(dir, { offer = '', collectExit = 1 } = {}) {
  writeFileSync(join(dir, 'genesis/orchestrator/gate-carry.mjs'), `
import { appendFileSync } from 'node:fs';
const [verb, ...rest] = process.argv.slice(2);
appendFileSync('helper-calls.log', verb + ' ' + rest.join(' ') + '\\n');
if (verb === 'offer') process.stdout.write(${JSON.stringify(offer)});
if (verb === 'peek') process.stdout.write('running\\n');
if (verb === 'collect') process.exit(${collectExit});
process.exit(0);
`);
}

const ranInline = (dir, r) => {
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.ok(serial(marks(dir)), 'every gate ran inline, one after another');
  assert.ok(r.stdout.includes('storage: PASSED') && r.stdout.includes('app: PASSED') && r.stdout.includes('ALL-CLEAR'));
  assert.ok(!r.stdout.includes('carry: the overlap saved'));
};

test('shadow: a helper that prints a garbage row changes nothing', function carry_shadow_ignores_helper_stdout(t) {
  for (const mode of [{}, { GATE_CARRY: 'shadow' }, { GATE_CARRY: 'garbage' }]) {
    const dir = fixture(t);
    fakeHelper(dir, { offer: 'storage\t/missing\n' });
    const r = runHook(dir, { ...mode, FAKE_ROOM: ADMIT });
    ranInline(dir, r);
    assert.match(readFileSync(join(dir, 'helper-calls.log'), 'utf8'), /^offer /);
    assert.ok(!readFileSync(join(dir, 'helper-calls.log'), 'utf8').includes('withdraw'), 'nothing to withdraw');
  }
});

test('off: the helper is not called at all', function carry_off_never_calls_helper(t) {
  const dir = fixture(t);
  fakeHelper(dir, { offer: 'storage\t/missing\n' });
  const r = runHook(dir, { GATE_CARRY: 'off', FAKE_ROOM: ADMIT });
  ranInline(dir, r);
  assert.ok(!existsSync(join(dir, 'helper-calls.log')), 'no verb was run');
});

test('on: a row for an unknown project or a missing handle is dropped, saying so', function carry_on_drops_bad_rows(t) {
  const dir = fixture(t);
  mkdirSync(join(dir, 'handle-ok'));
  writeFileSync(join(dir, 'handle-ok/handle.json'), '{}');
  fakeHelper(dir, { offer: `nosuch\t${join(dir, 'handle-ok')}\nstorage\t${join(dir, 'no-such-handle')}\ngarbage line\n` });
  const r = runHook(dir, { GATE_CARRY: 'on', FAKE_ROOM: ADMIT });
  ranInline(dir, r);
  assert.match(r.stderr, /\[pre-push\] carry: dropped a row .*nosuch/);
  assert.match(r.stderr, /\[pre-push\] carry: dropped a row .*storage/);
  assert.ok(!readFileSync(join(dir, 'helper-calls.log'), 'utf8').includes('withdraw'));
});

test('on: a helper that fails or is missing leaves the loop as it was', function carry_on_helper_failure(t) {
  const dir = fixture(t);
  rmSync(join(dir, 'genesis/orchestrator/gate-carry.mjs'));
  ranInline(dir, runHook(dir, { GATE_CARRY: 'on', FAKE_ROOM: ADMIT }));
});

test('on: a collect that prints no verdict fails the step and leaves its handle to the exit trap', function carry_failed_collect_is_withdrawn(t) {
  const dir = fixture(t);
  const handle = join(dir, 'handle-storage');
  mkdirSync(handle);
  writeFileSync(join(handle, 'handle.json'), '{}');
  fakeHelper(dir, { offer: `storage\t${handle}\n`, collectExit: 1 });
  const r = runHook(dir, { GATE_CARRY: 'on', FAKE_ROOM: ADMIT });
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.match(r.stdout, /storage: FAILED/);
  assert.match(r.stdout, /REFUSED:storage/);
  assert.match(r.stderr, /collect of storage printed no verdict/);
  // The step was carried, so the loop did not run it; only app ran inline.
  assert.ok(r.stdout.includes('app: PASSED'));
  // The hook's exit ran the trap: the uncollected handle was withdrawn.
  assert.match(readFileSync(join(dir, 'helper-calls.log'), 'utf8'), new RegExp(`withdraw ${handle}`));
});

// ── The live fence rule: the hook arms it, and enforces the second answer ──

const HOOK_FILE = '# the pushed hook\n';
const POLICY = 'genesis/agentic/pool-policy.json';
const READER = 'e'.repeat(40);

/**
 * A pushed commit over the destination's, whose policy holds `policy`, and a device whose landed epr answers
 * `first`, then `second` (an object, or shell text). `edit` changes files of the pushed commit.
 */
function armed(t, { policy = '{"fence_scope":{"mode":"on"}}', first = {}, second = {}, edit = () => {} } = {}) {
  const dir = fixture(t);
  const git = (...args) => {
    const said = spawnSync('git', ['-C', dir, '-c', 'user.name=x', '-c', 'user.email=x@x', '-c', 'commit.gpgsign=false', ...args], { env: cleanEnv, encoding: 'utf8' });
    assert.equal(said.status, 0, said.stderr);
    return said.stdout.trim();
  };
  const commit = message => { git('add', '-A'); git('commit', '--quiet', '--no-verify', '-m', message); return git('rev-parse', 'HEAD'); };
  const orch = join(dir, 'genesis/orchestrator');
  mkdirSync(join(dir, '.husky'));
  writeFileSync(join(dir, '.husky/pre-push.bash'), HOOK_FILE);
  writeFileSync(join(dir, POLICY), policy);
  copyFileSync(join(ROOT, 'genesis/orchestrator/device-epr.mjs'), join(orch, 'device-epr.mjs'));
  // This checkout's program, which finds its neighbours beside itself.
  const ask = JSON.stringify(join(ROOT, 'genesis/orchestrator/gate-fence-ask.mjs'));
  writeFileSync(join(orch, 'gate-fence-ask.mjs'), `process.argv[1] = ${ask};\nawait import(${ask});\n`);
  writeFileSync(join(dir, '.gitignore'), '.eprfs\ndevice\nmarks.log\n');
  const tip = commit('destination');
  writeFileSync(join(dir, 'change'), '');
  edit(dir);
  const head = commit('pushed');
  const answer = patch => `cat <<'EOF'\n${JSON.stringify({ schema: 'gate-fence@1', candidate: head, destination: tip, ref: 'refs/heads/dev',
    base: tip, table: { path: 'genesis/orchestrator/gate-fence-scope.json', blob: 'b'.repeat(40), version: 2 },
    reader: { cid: 'bafyr', commit: READER, onDestination: true },
    answer: 'judge-unchanged', step: 'none', why: '', judge: [], verifier: [], grant: [], substrate: [], checkout: [], ...patch })}\nEOF`;
  release(dir, 'bafyr', `if [ -e "$HOME/asked" ]; then\n${typeof second === 'string' ? second : answer(second)}\nelse\n${typeof first === 'string' ? first : answer(first)}\nfi\necho "$*" >>"$HOME/asked"`);
  mkdirSync(join(dir, 'device/tmp'));
  writeFileSync(join(dir, 'device/store/current.json'), '{"cid":"bafyr"}');
  return { dir, head, tip, commit };
}
const release = (dir, cid, body) => {
  const at = join(dir, 'device/store', cid);
  mkdirSync(at, { recursive: true });
  writeFileSync(join(at, 'record.json'), JSON.stringify({ cid, tool: 'epr', treeClean: true, sourceCommit: READER }));
  writeFileSync(join(at, 'epr'), `#!/usr/bin/env bash\n${body}\n`, { mode: 0o755 });
};
const says = (word, project = 'storage') => `printf '\\n${word} ${project} {"v":1,"closure":"c"}\\n' >>"$GATE_PUSH_RECORD"`;
const RECORD = '.git/landing/push-record/pre-push-1';

/** The hook's blocks as a push of dev runs them. `strict` holds the fence's own text to the strictest shell settings. */
function push({ dir, head, tip }, { gates = {}, extra = {}, before = '', projects = 'storage app docs', strict = true } = {}) {
  const [on, off] = strict ? ['set -eu', 'set +eu'] : ['', ''];
  const source = ['set -o pipefail', 'gate_step_reading() { :; }', 'late_news_start() { :; }', `HOOK_WORK_TREE='${dir}'`, `LIVE_SHA=${head}`, `LIVE_DEV_SHA=${head}`, `LIVE_DEV_BASE=${tip}`,
    'LIVE_TARGETS=refs/heads/dev', `HOOK_RUNNING_COPY='${dir}/.husky/pre-push.bash'`, 'GATE_READING_RUN_ID=pre-push-1',
    `PUSH_LINES=("HEAD ${head} refs/heads/dev ${tip}")`, PRELUDE, OPEN_BLOCK, RED_BLOCK, `PROJECTS="${projects}"`, before,
    on, FENCE_ASK, PUSH_RECORD, off, GATES.replace('# ── Fence: enforce ', `${on}\n$&`).replace('# ── Fence: enforced', `${off}\n$&`),
    `if [ -n "$FAILED" ]; then echo "REFUSED:$FAILED"; exit 1; fi`, FENCE_CONFIRM, 'echo ALL-CLEAR'].join('\n');
  const said = runHookScript(dir, source, { HOME: join(dir, 'device'), TMPDIR: join(dir, 'device/tmp'), EPR_STORE: join(dir, 'device/store'),
    GATE_CARRY: 'off', GATE_CONFLICTS: 'on', GATE_FENCE_SCOPE: 'on', FAKE_GATES: JSON.stringify(gates), ...extra });
  const read = file => (statSync(join(dir, file), { throwIfNoEntry: false })?.isFile() ? readFileSync(join(dir, file), 'utf8') : '');
  const ran = read('marks.log').trim().split('\n').map(line => line.split(' '));
  return { status: said.status, stdout: said.stdout, text: said.stdout + said.stderr, stderr: said.stderr, record: read(RECORD),
    asked: read('device/asked').trim().split('\n').filter(Boolean), left: readdirSync(join(dir, 'device/tmp')),
    full: ran.filter(([what]) => what === 'full').map(([, gate]) => gate), started: ran.filter(([what]) => what === 'start').map(([, gate]) => gate) };
}
/** Asks the live run to stop, as another terminal does, and does not wait for the run to take it. */
const STOP = '(node genesis/orchestrator/gate-live.mjs stop --run "$GATE_LIVE_RUN" >/dev/null 2>&1 &) ; sleep 1';
const NOT_ARMED = /^\[gate\] fence-scope: the live rule is not armed: (.*); the shadow reads$/m;
const admits = { storage: { does: says('admitted') } };

test('fence: an admission stands when the first release repeats its answer, and nothing runs twice', t => {
  const at = armed(t);
  const r = push(at, { gates: admits });
  assert.equal(r.status, 0, r.text);
  assert.ok(r.stdout.includes('ALL-CLEAR'));
  assert.doesNotMatch(r.text, NOT_ARMED);
  assert.deepEqual([r.full, r.started, r.left], [[], ['storage', 'app', 'docs'], []]);
  // Twice the same question, and no third one by the shadow's own second ask.
  assert.equal(r.asked.length, 2);
  assert.equal(r.asked[1], r.asked[0]);
  assert.equal(r.asked[0], `flow gate-fence --candidate ${at.head} --destination ${at.tip} --ref refs/heads/dev --reader-commit ${READER} --reader-cid bafyr --root ${at.dir} --json`);
  assert.deepEqual(r.record.trim().split('\n').filter(Boolean), [
    `push - {"v":1,"commit":"${at.head}","ref":"refs/heads/dev","tip":"${at.tip}","fence":true}`, 'admitted storage {"v":1,"closure":"c"}',
    'done storage {"outcome":"reused","lines":1,"unread":false,"closure":"c"}', ...['app', 'docs'].map(gate => `done ${gate} {"outcome":"ran","lines":0,"unread":false,"closure":"c"}`), 'second - {"outcome":"same"}']);
  // With nothing let in there is nothing to ask again.
  const none = push(armed(t), { gates: { storage: { does: `${says('reused')}; ${says('asked')}; ${says('unread', 'app')}` } } });
  assert.deepEqual([none.status, none.full, none.asked.length], [0, [], 1], none.text);
});

test('fence: the plain settings of the hook give the same as the strict ones', t => {
  const run = (gates, how) => { const r = push(armed(t, how), { gates, strict: false }); return [r.status, r.full]; };
  assert.deepEqual(run(admits), [0, []]);
  assert.deepEqual(run({ storage: { ...admits.storage, full: 1 }, app: { does: says('unread', 'app') } }), [1, ['storage']]);
  assert.deepEqual(run({ app: { does: 'rm "$GATE_PUSH_RECORD"' } }), [0, ['storage', 'app', 'docs']]);
  assert.deepEqual(run(admits, { second: { answer: 'whole-push', step: 'checkout', why: 'x', checkout: ['c'] } }), [1, []]);
  assert.deepEqual(run(admits, { policy: '{}' }), [0, []]);
});

test('fence: without both keys, late news, the pushed hook and the landed epr nothing is armed', t => {
  const replaced = dir => writeFileSync(join(dir, '.husky/pre-push.bash'), '# another hook\n');
  const key = 'fence_scope.mode is not prove or on in the pool policy at the destination';
  const cases = [
    [key, { policy: '{}' }], [key, { policy: '{"fence_scope":{"mode":"shadow"}}' }], [key, { policy: '{"fence_scope":{"mode":"on' }],
    [key, { policy: '{"fence_scope":{"mode":["on"]}}' }],
    [key, { policy: '{}', edit: dir => writeFileSync(join(dir, POLICY), '{"fence_scope":{"mode":"on"}}') }],
    ['GATE_CONFLICTS is not on', {}, { extra: { GATE_CONFLICTS: 'shadow' } }],
    ['the push is not of dev', {}, { before: 'LIVE_DEV_SHA=""' }],
    ['this running hook is not the pushed .husky/pre-push.bash', {}, { change: replaced }],
    ['this running hook is not the pushed .husky/pre-push.bash', {}, { before: 'HOOK_RUNNING_COPY=""' }],
    ['the landed epr could not be found', { edit: dir => rmSync(join(dir, 'device/store'), { recursive: true, force: true }) },
      { change: dir => rmSync(join(dir, 'device/store/current.json')) }],
    ['the landed epr gave no answer', { first: 'exit 3' }],
  ];
  for (const [why, how, { change = () => {}, ...run } = {}] of cases) {
    const at = armed(t, how);
    change(at.dir);
    // Another epr is on offer, and it is not taken in place of the landed one.
    writeFileSync(join(at.dir, 'device/own-epr'), `#!/bin/sh\necho "$*" >>"${at.dir}/device/own"\n`, { mode: 0o755 });
    const r = push(at, { gates: admits, ...run, extra: { EPR_BIN: join(at.dir, 'device/own-epr'), ...run.extra } });
    assert.equal(r.text.match(NOT_ARMED)?.[1], why, r.text);
    assert.equal(r.status, 0, r.text);
    assert.deepEqual(r.full, [], why);
    assert.doesNotMatch(r.record, /"fence":true|second -/, why);
    assert.ok(!existsSync(join(at.dir, 'device/own')) || !readFileSync(join(at.dir, 'device/own'), 'utf8').includes('gate-fence'), why);
  }
  for (const [mode, extra] of [['prove', {}], ['on', {}]]) {
    assert.match(push(armed(t, { policy: `{"fence_scope":{"mode":"${mode}"}}` }), { extra }).record, /"fence":true/, mode);
  }
});

test('fence: with the variable not exactly `on` the push is as it was: no line, no program, no full run', t => {
  for (const GATE_FENCE_SCOPE of ['shadow', 'ON', 'live', '']) {
    const r = push(armed(t), { gates: admits, extra: { GATE_FENCE_SCOPE } });
    assert.equal(r.status, 0, r.text);
    assert.doesNotMatch(r.text, /fence-scope: |fence proof/);
    assert.match(r.record, /"fence":false/);
    assert.doesNotMatch(r.record, /second -/);
    assert.deepEqual([r.full, r.asked.length], [[], 2], 'both asks are the shadow\'s own');
  }
  // Off: no epr at all, and nothing of the policy at the destination is read.
  const at = armed(t);
  const log = join(at.dir, 'device/node-runs');
  mkdirSync(join(at.dir, 'device/bin'));
  writeFileSync(join(at.dir, 'device/bin/node'), `#!/bin/sh\necho "$1" >>"${log}"\nexec "${process.execPath}" "$@"\n`, { mode: 0o755 });
  const off = push(at, { gates: admits, extra: { GATE_FENCE_SCOPE: 'off', GATE_CONFLICTS: 'off', PATH: `${join(at.dir, 'device/bin')}:${process.env.PATH}` } });
  assert.equal(off.status, 0, off.text);
  assert.deepEqual([off.record, off.asked, off.full], ['', [], []]);
  assert.doesNotMatch(readFileSync(log, 'utf8'), /fence|device-epr|^-e$/m);
});

test('fence: a push record that cannot be made leaves the live rule unarmed', t => {
  const at = armed(t);
  mkdirSync(join(at.dir, '.git/landing'));
  writeFileSync(join(at.dir, '.git/landing/push-record'), 'a file');
  const r = push(at);
  assert.deepEqual([r.status, r.full, r.text.match(NOT_ARMED)?.[1]], [0, [], 'it needs the push record'], r.text);
});

test('fence: the release is found by the destination\'s own resolver, whatever the checkout\'s copy says', t => {
  const other = dir => {
    release(dir, 'bafyo', 'echo "$*" >>"$HOME/other"');
    writeFileSync(join(dir, 'genesis/orchestrator/device-epr.mjs'), `console.log(${JSON.stringify(join(dir, 'device/store/bafyo/epr'))});\n`);
  };
  for (const [name, change, how] of [['committed', () => {}, { edit: other }], ['on disk', other, {}]]) {
    const at = armed(t, how);
    change(at.dir);
    const r = push(at, { gates: admits });
    assert.deepEqual([r.status, r.asked.length, r.full], [0, 2, []], `${name}: ${r.text}`);
    assert.doesNotMatch(r.text, NOT_ARMED);
    assert.ok(!existsSync(join(at.dir, 'device/other')), name);
  }
  // A program of the push that runs another release than the landed one arms nothing.
  const at = armed(t);
  writeFileSync(join(at.dir, 'genesis/orchestrator/gate-fence-ask.mjs'), `console.log(['${'1'.repeat(64)}', '/other/epr', 'bafyr', '${READER}', '${'1'.repeat(64)}'].join('\\n'));\n`);
  assert.equal(push(at).text.match(NOT_ARMED)?.[1], 'the landed epr gave no answer');
});

test('fence: the hook asks the second time itself, and no script of the push speaks for the verb', t => {
  // The script is replaced while the gates run: it would confirm anything.
  const at = armed(t, { second: { answer: 'whole-push', step: 'shared-judge', why: 'x', judge: ['a'] } });
  const r = push(at, { gates: { storage: { does: `${says('admitted')}; echo 'process.exit(0)' >genesis/orchestrator/gate-fence-ask.mjs` } } });
  assert.deepEqual([r.status, r.full], [0, ['storage']], r.text);
  assert.match(r.stdout, /fence-scope: the second native answer differs, so these gates run in full: storage$/m);
  assert.match(r.record, /^second - \{"outcome":"differs"\}$/m);
  // Also `judge-unchanged` is another answer when it rests on another merge base.
  const moved = push(armed(t, { second: { base: 'd'.repeat(40) } }), { gates: admits });
  assert.deepEqual([moved.status, moved.full], [0, ['storage']], moved.text);
  // It lies from the start: the digest it hands over is the true one of an answer that says no.
  const whole = { answer: 'whole-push', step: 'shared-judge', why: 'x', judge: ['a'] };
  const lied = armed(t, { first: whole, second: whole });
  const real = join(lied.dir, 'device/store/bafyr/epr');
  const no = spawnSync(real, { env: { ...cleanEnv, HOME: join(lied.dir, 'device') }, encoding: 'utf8' }).stdout;
  const digest = createHash('sha256').update(no).digest('hex');
  writeFileSync(join(lied.dir, 'genesis/orchestrator/gate-fence-ask.mjs'), `console.log(['${digest}', '${real}', 'bafyr', '${READER}', '${digest}'].join('\\n'));\n`);
  const forged = push(lied, { gates: admits });
  assert.match(no, /whole-push/);
  assert.deepEqual([forged.status, forged.full], [0, ['storage']], forged.text);
  assert.match(forged.record, /"fence":true[^]*"outcome":"differs"/);
  const same = armed(t, { first: whole, second: whole });
  const refused = push(same, { gates: admits });
  assert.deepEqual([refused.status, refused.full], [0, ['storage']], 'the same no twice is still a no');
});

test('fence: a judge file that was edited during the push stops it and is named, and nothing runs in full', t => {
  for (const mode of ['on', 'prove']) {
    const at = armed(t, { policy: `{"fence_scope":{"mode":"${mode}"}}`, second: { answer: 'whole-push', step: 'checkout', why: 'x', checkout: ['genesis/a\u202eb.mjs', 'c'] } });
    const r = push(at, { gates: { storage: { does: says(mode === 'on' ? 'admitted' : 'prove') } } });
    assert.deepEqual([r.status, r.full], [1, []], r.text);
    assert.match(r.stderr, /STOPPED: genesis\/a\\u\{202e\}b\.mjs changed on disk during this push.* Restore it and push again\./);
    assert.match(r.stdout, /REFUSED:fence-scope/);
  }
  // Nothing was let in by the rule: the same edit costs what it costs today.
  const free = push(armed(t, { second: { answer: 'whole-push', step: 'checkout', why: 'x', checkout: ['c'] } }), { gates: { storage: { does: says('reused') } } });
  assert.equal(free.status, 0, free.text);
});

test('fence: a device head that moved costs nothing; a first release that is gone or hangs costs the full runs', t => {
  const move = `cp -r "$EPR_STORE/bafyr" "$EPR_STORE/bafyo"; echo 'echo moved' >"$EPR_STORE/bafyo/epr"; echo '{"cid":"bafyo"}' >"$EPR_STORE/current.json"`;
  const moved = push(armed(t), { gates: { storage: { does: `${says('admitted')}; ${move}` } } });
  assert.deepEqual([moved.status, moved.full, moved.asked.length], [0, [], 2], moved.text);
  const gone = push(armed(t), { gates: { app: { does: `${says('admitted', 'app')}; rm -r "$EPR_STORE/bafyr"` } } });
  assert.deepEqual([gone.status, gone.full], [0, ['app']], gone.text);
  assert.match(gone.stdout, /there is no second native answer, so these gates run in full: app$/m);
  assert.match(gone.record, /"outcome":"none"/);
  const started = performance.now();
  const hung = push(armed(t, { second: "trap '' TERM; setsid sleep 40 & wait; wait" }), { gates: admits });
  assert.deepEqual([hung.status, hung.full], [0, ['storage']], hung.text);
  assert.ok(performance.now() - started < 30_000, 'it is cut, and a child that holds its output does not hold the hook');
});

test('fence: one read that failed withdraws the rule for the whole push, before or after the admission', t => {
  for (const gates of [{ ...admits, docs: { does: says('unread', 'docs') } }, { storage: { does: says('unread') }, docs: { does: says('admitted', 'docs') } }]) {
    const r = push(armed(t), { gates });
    assert.deepEqual([r.status, r.full], [0, [gates.storage === admits.storage ? 'storage' : 'docs']], r.text);
    assert.match(r.stdout, /a read that the rule needs has failed, so these gates run in full/);
  }
});

test('fence: a record that is gone or damaged is unknown, and every gate runs in full', t => {
  const damage = {
    deleted: 'rm "$GATE_PUSH_RECORD"', empty: ': >"$GATE_PUSH_RECORD"', 'first line gone': `echo 'admitted storage {"v":1}' >"$GATE_PUSH_RECORD"`,
    'a pipe': 'rm "$GATE_PUSH_RECORD"; mkfifo "$GATE_PUSH_RECORD"', 'unknown word': says('admit'), 'unknown gate': says('admitted', 'stor'),
    'a cut line': `printf 'admitted storage {"v":' >>"$GATE_PUSH_RECORD"`,
  };
  for (const [name, does] of Object.entries(damage)) {
    const r = push(armed(t), { gates: { app: { does } } });
    assert.deepEqual([r.status, r.full, r.asked.length], [0, ['storage', 'app', 'docs'], 2], `${name}: ${r.text}`);
    assert.match(r.stdout, /the push record is gone or damaged/);
  }
  // The files that would run every gate in full are the edited ones.
  const at = armed(t, { second: { answer: 'whole-push', step: 'checkout', why: 'x', checkout: ['a.mjs'] } });
  const edited = push(at, { gates: { ...admits, app: { does: 'rm "$GATE_PUSH_RECORD"' } } });
  assert.deepEqual([edited.status, edited.full], [1, []], edited.text);
  assert.match(edited.stderr, /STOPPED: a\.mjs changed on disk/);
});

test('fence: a line that a gate should have left and that is not there makes every gate run in full', t => {
  // The record was put back as it was before the admission: whole, and one line short.
  const cut = { app: { does: 'head -n 1 "$GATE_PUSH_RECORD" >"$HOME/kept"; cat "$HOME/kept" >"$GATE_PUSH_RECORD"' } };
  const lost = push(armed(t), { gates: { ...admits, ...cut } });
  assert.deepEqual([lost.status, lost.full], [0, ['storage', 'app', 'docs']], lost.text);
  assert.match(lost.stdout, /the push record is without a line of storage, so these gates run in full/);
  for (const mute of ['storage', 'app', 'docs']) {
    const r = push(armed(t), { gates: { [mute]: { mute: true } } });
    assert.deepEqual([r.status, r.full], [0, ['storage', 'app', 'docs']], `${mute}: ${r.text}`);
  }
  // Without the rule nobody asks for the line.
  assert.deepEqual(push(armed(t), { gates: { app: { mute: true } }, extra: { GATE_FENCE_SCOPE: 'shadow' } }).full, []);
});

test('fence: a push that something else refuses starts no full run', t => {
  const cases = {
    'a red before the gates': [{ gates: admits, before: 'leg_red codegen stale' }, /REFUSED:.*codegen/],
    'a red gate': [{ gates: { ...admits, docs: { exit: 1 } } }, /REFUSED:docs/],
    'no slot': [{ gates: { ...admits, docs: { exit: 73 } } }, /docs: NOT RUN/],
    'a stop after the last gate began': [{ gates: { ...admits, docs: { does: STOP } } }, /./],
  };
  for (const [name, [how, says]] of Object.entries(cases)) {
    const r = push(armed(t), how);
    assert.deepEqual([r.full, r.asked.length], [[], 1], `${name}: ${r.text}`);
    assert.match(r.stdout, says, name);
  }
});

test('fence: a full run reads as any gate does: a red refuses, a full slot is NOT RUN, a stop ends the list', t => {
  const twice = { storage: { does: `${says('admitted')}; ${says('admitted', 'app')}; ${says('unread')}` } };
  const run = extra => push(armed(t), { gates: { ...twice, storage: { ...twice.storage, ...extra } } });
  const red = run({ full: 1 });
  assert.deepEqual([red.status, red.full], [1, ['storage', 'app']], red.text);
  assert.match(red.stdout, /REFUSED:storage/);
  const slot = run({ full: 73 });
  assert.deepEqual([slot.status, slot.full], [1, ['storage']], slot.text);
  assert.match(slot.stdout, /storage: NOT RUN/);
  const stopped = run({ fullDoes: STOP });
  assert.deepEqual([stopped.status, stopped.full], [1, ['storage']], stopped.text);
});

test('fence: a proving push runs every reuse in full and says whether the green was right', t => {
  const policy = '{"fence_scope":{"mode":"prove"}}';
  const gates = full => ({ storage: { does: says('prove'), full }, docs: { does: says('prove', 'docs') } });
  const good = push(armed(t, { policy }), { gates: gates(0) });
  assert.deepEqual([good.status, good.full], [0, ['storage', 'docs']], good.text);
  assert.match(good.stdout, /a proving push, so these gates run in full: storage docs$/m);
  assert.deepEqual(good.stdout.match(/fence proof: .*/g), ['fence proof: match: storage', 'fence proof: match: docs']);
  const wrong = push(armed(t, { policy }), { gates: gates(1) });
  assert.deepEqual([wrong.status, wrong.full], [1, ['storage', 'docs']], wrong.text);
  assert.deepEqual(wrong.stdout.match(/fence proof: .*/g), ['fence proof: different: storage', 'fence proof: match: docs']);
  // The gate could not read the mode: it says so, and its reuse is proven all the same.
  const blind = push(armed(t, { policy }), { gates: { storage: { does: `${says('unread')}; ${says('prove')}`, full: 1 } } });
  assert.deepEqual([blind.status, blind.full], [1, ['storage']], blind.text);
  // With the rule on, an admitted gate beside it is no part of the proof.
  const mixed = push(armed(t), { gates: { ...gates(0), app: { does: says('admitted', 'app') } } });
  assert.deepEqual([mixed.full, mixed.stdout.match(/fence proof: .*/g).length], [['storage', 'app', 'docs'], 2]);
});

test('fence: a proving push leaves no reuse unproven, whatever the gate knew of the mode', t => {
  const policy = '{"fence_scope":{"mode":"prove"}}';
  const cases = {
    'by the ordinary rule': { does: says('reused') }, 'its own green, without a line': { end: { outcome: 'reused' } },
    'as if the rule were on': { does: says('admitted') },
  };
  for (const [name, gate] of Object.entries(cases)) {
    const r = push(armed(t, { policy }), { gates: { storage: { ...gate, full: 1 } } });
    assert.deepEqual([r.status, r.full, r.stdout.match(/fence proof: .*/g)], [1, ['storage'], ['fence proof: different: storage']], `${name}: ${r.text}`);
  }
  // With the rule on the first two stand as they do today.
  for (const gate of Object.values(cases).slice(0, 2)) assert.deepEqual(push(armed(t), { gates: { storage: gate } }).full, []);
});

test('fence: only a full run of the pushed commit and the proposed closure is a match', t => {
  const policy = '{"fence_scope":{"mode":"prove"}}';
  // The push may go on after each of these: the full run was green on the pushed bytes, and only its record says less.
  const cases = [
    [{ closure: 'd' }, 'it ran another closure'], [{ closure: null }, 'it ran another closure'],
    [{ recordable: false, reason: 'no key' }, 'its run could not be recorded (no key)'], [{ executed: false }, 'no full run is on record'],
  ];
  for (const [result, why] of cases) {
    const r = push(armed(t, { policy }), { gates: { storage: { does: says('prove'), result } } });
    assert.deepEqual([r.status, r.stdout.match(/fence proof: .*/g)], [0, [`fence proof: failed: storage: ${why}`]], r.text);
  }
});

const move = 'git -c user.name=x -c user.email=x@x -c commit.gpgsign=false commit --quiet --no-verify --allow-empty -m moved';

test('fence: a full run that does not speak for the pushed commit stops the push, proof or not', t => {
  const cases = [
    [{ commit: 'f'.repeat(40) }, 'it ran another commit'], [{ moved: '1 declared input path changed\nduring the run', recordable: false }, '1 declared input path changed\\u{a}during the run'],
    [{ moved: false }, 'its result does not say whether its inputs stayed as they were'], [{ commit: null, executed: false, reason: 'deferred' }, 'it did not run (deferred)'],
    [{ status: 1 }, 'its result is not green'], [null, 'it left no result'],
  ];
  for (const [mode, word, more] of [['prove', 'prove', ''], ['on', 'admitted', `; ${says('unread')}`]]) {
    for (const [result, why] of cases) {
      const r = push(armed(t, { policy: JSON.stringify({ fence_scope: { mode } }) }), { gates: { storage: { does: `${says(word)}${more}`, result }, docs: { does: says(word, 'docs') } } });
      assert.deepEqual([r.status, r.full], [1, ['storage']], `${mode}, ${why}: ${r.text}`);
      assert.ok(r.stderr.includes(`STOPPED: the full run of storage does not speak for the pushed commit: ${why}. Push again.`), r.stderr);
      assert.deepEqual(r.stdout.match(/fence proof: .*/g), mode === 'prove' ? [`fence proof: failed: storage: ${why}`] : null);
    }
  }
  // Where the record is not whole every gate runs in full, and each of them has to speak for the commit.
  const lost = push(armed(t), { gates: { app: { does: 'rm "$GATE_PUSH_RECORD"' }, docs: { result: { moved: 'x' } } } });
  assert.deepEqual([lost.status, lost.full], [1, ['storage', 'app', 'docs']], lost.text);
  assert.match(lost.stderr, /STOPPED: the full run of docs does not speak/);
});

test('fence: a red full run is an answer about the green only when it was of the pushed bytes, and refuses either way', t => {
  const policy = '{"fence_scope":{"mode":"prove"}}';
  const cases = [
    [{ moved: 'HEAD is ccccccccc, not the gated commit', recordable: false }, 'failed: storage: HEAD is ccccccccc, not the gated commit'],
    [{ commit: 'f'.repeat(40) }, 'failed: storage: it ran another commit'], [null, 'failed: storage: it left no result'],
    [{}, 'different: storage'], [{ closure: 'd', recordable: false }, 'different: storage'],
  ];
  for (const [result, line] of cases) {
    const r = push(armed(t, { policy }), { gates: { storage: { does: says('prove'), full: 1, result } } });
    assert.deepEqual([r.status, r.stdout.match(/fence proof: .*/g)], [1, [`fence proof: ${line}`]], r.text);
    assert.match(r.text, /storage: FAILED/);
    assert.doesNotMatch(r.stderr, /STOPPED: the full run/);
  }
});

test('fence: where files are not as in the commit, the stop says to commit or remove them first', t => {
  const moved = 'the working tree was not clean before the run';
  for (const [unclean, advice] of [[true, 'Commit or remove the changed files, then push again.'], [false, 'Push again.']]) {
    const r = push(armed(t), { gates: { storage: { does: `${says('admitted')}; ${says('unread')}`, result: { moved, unclean } } } });
    assert.equal(r.status, 1, r.text);
    assert.match(r.stderr, new RegExp(`STOPPED: the full run of storage does not speak for the pushed commit: ${moved}\\. ${advice}$`, 'm'));
  }
});

test('fence: a HEAD that moves during the full runs stops the push, also when no gate has seen it', t => {
  for (const mode of ['prove', 'on']) {
    const does = mode === 'prove' ? says('prove') : `${says('admitted')}; ${says('unread')}`;
    const r = push(armed(t, { policy: JSON.stringify({ fence_scope: { mode } }) }), { gates: { storage: { does, fullDoes: move } } });
    assert.deepEqual([r.status, r.full], [1, ['storage']], r.text);
    assert.match(r.stderr, /STOPPED: HEAD is no longer the pushed commit after the full runs\. Push again\./);
  }
});

test('fence: a gate that is carried beside the loop leaves its closing line too, and is proven like any other', t => {
  const carried = { GATE_CARRY: 'on', FAKE_ROOM: ADMIT };
  const plain = push(armed(t), { gates: { app: { does: says('admitted', 'app') } }, extra: carried });
  assert.deepEqual([plain.status, plain.full], [0, []], plain.text);
  assert.match(plain.stderr, /\[carry\] carried: storage on second-seat/);
  assert.match(plain.record, /^done storage \{"outcome":"ran","lines":0,/m);
  const proven = push(armed(t, { policy: '{"fence_scope":{"mode":"prove"}}' }), { gates: { storage: { does: says('prove') } }, extra: carried });
  assert.match(proven.stderr, /\[carry\] carried: storage on second-seat/);
  assert.deepEqual([proven.status, proven.full, proven.stdout.match(/fence proof: .*/g)], [0, ['storage'], ['fence proof: match: storage']], proven.text);
});

test('fence: a HEAD that moved during the push stops it when a green was let in', t => {
  const r = push(armed(t), { gates: { ...admits, docs: { does: move } } });
  assert.deepEqual([r.status, r.full], [1, []], r.text);
  assert.match(r.stderr, /STOPPED: HEAD is no longer the pushed commit/);
  assert.equal(push(armed(t), { gates: { docs: { does: move } } }).status, 0, 'nothing was let in');
});

test('fence: one lost line is seen although every gate still has one, and a cut line is no line', t => {
  const drop = word => `grep -v '^${word} storage ' "$GATE_PUSH_RECORD" >"$HOME/kept"; cat "$HOME/kept" >"$GATE_PUSH_RECORD"`;
  for (const word of ['admitted', 'unread', 'done']) {
    const r = push(armed(t), { gates: { storage: { does: `${says('unread')}; ${says('admitted')}` }, app: { does: drop(word) } } });
    assert.deepEqual([r.status, r.full], [0, ['storage', 'app', 'docs']], `${word}: ${r.text}`);
    assert.match(r.stdout, /the push record is without a line of storage/);
  }
  const whole = {
    'cut inside, with a brace at its end': `printf '\\nadmitted storage {"v":1,"row":{"a":1}\\n' >>"$GATE_PUSH_RECORD"`,
    'two closing lines': says('done'), 'another closure': `printf '\\nadmitted storage {"closure":"d"}\\n' >>"$GATE_PUSH_RECORD"`,
    'another push': `sed -i '1s/"commit":"[0-9a-f]*"/"commit":"${'e'.repeat(40)}"/' "$GATE_PUSH_RECORD"`,
  };
  for (const [name, does] of Object.entries(whole)) {
    const r = push(armed(t), { gates: { storage: { does } } });
    assert.deepEqual([r.status, r.full], [0, ['storage', 'app', 'docs']], `${name}: ${r.text}`);
  }
  // A failed read is in the last line of its gate too, so it counts where its own line could not be written.
  const unsaid = push(armed(t), { gates: { ...admits, docs: { end: { unread: true } } } });
  assert.deepEqual([unsaid.status, unsaid.full], [0, ['storage']], unsaid.text);
  assert.match(unsaid.stdout, /a read that the rule needs has failed/);
});
