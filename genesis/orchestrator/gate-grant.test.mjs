// gate-grant.mjs: the lander's grant check reads `epr flow carry admit-verdict` and fails closed.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { deviceEpr } from './device-epr.mjs';
import {
  ADMIT_REASONS, CARRY_ADMIT_TIMEOUT_MS, UNREADABLE, admissionShadowLine, carryAdmitMode, enforcesOwn, enforcesSibling,
  ADMIT_SHADOW_BUDGET, clearAdmitShadowBudget, grantAdmission, predatesAdmitVerdict, refusalReason, shadowAdmission,
  shadowsOwn, shadowsSibling,
} from './gate-grant.mjs';

const DID = 'did:key:z6Mksibling0001';
const ask = { root: '/device', project: 'orchestrator', closure: 'k'.repeat(64), commit: 'c'.repeat(40), device: DID, epr: 'epr' };

const isAdmit = (bin, args) => bin === 'epr' && args[0] === 'flow' && args[1] === 'carry' && args[2] === 'admit-verdict';
// deviceRoot asks git for the common dir; a failed read keeps `root`, so the store is `/device`.
const notARepo = { status: 128, stdout: '', stderr: 'fatal: not a git repository\n' };

function spawnWith(reply) {
  const calls = [];
  const spawn = (bin, args, opts) => {
    calls.push({ bin, args, opts });
    if (bin === 'git') return notARepo;
    if (isAdmit(bin, args)) return typeof reply === 'function' ? reply(bin, args, opts) : reply;
    return { status: 127, stdout: '', stderr: `no reply for ${bin}` };
  };
  return { spawn, calls, admits: () => calls.filter(c => isAdmit(c.bin, c.args)) };
}

const answer = (admit, reason, extra = {}) => JSON.stringify({
  admit, reason, grant: null, clause: null, asOf: null, checks: [], ...extra,
}, null, 2);

test('GATE_CARRY_ADMIT defaults to shadow, and an unknown value is shadow too', () => {
  assert.equal(carryAdmitMode({}), 'shadow');
  assert.equal(carryAdmitMode({ GATE_CARRY_ADMIT: '' }), 'shadow');
  assert.equal(carryAdmitMode({ GATE_CARRY_ADMIT: 'enforce' }), 'shadow');
  assert.equal(carryAdmitMode({ GATE_CARRY_ADMIT: 'on' }), 'on');
  assert.equal(carryAdmitMode({ GATE_CARRY_ADMIT: ' off ' }), 'off');
  assert.equal(carryAdmitMode({ GATE_CARRY_ADMIT: 'shadow' }), 'shadow');
  assert.equal(carryAdmitMode({ GATE_CARRY_ADMIT: 'on-own' }), 'on-own');
  assert.equal(carryAdmitMode({ GATE_CARRY_ADMIT: 'on_own' }), 'shadow');
});

test('which value enforces, and which only prints, on each path', () => {
  const table = mode => [shadowsSibling(mode), enforcesSibling(mode), shadowsOwn(mode), enforcesOwn(mode)];
  //                                       sibling: print  enforce   own: print  enforce
  assert.deepEqual(table('off'), [false, false, false, false]);
  assert.deepEqual(table('shadow'), [true, false, true, false]);
  assert.deepEqual(table('on'), [false, true, true, false]);
  assert.deepEqual(table('on-own'), [false, true, false, true]);
});

test('a refusal is quoted only when it is a well-formed refusal', () => {
  assert.equal(refusalReason({ admit: false, reason: 'voided' }), 'voided');
  assert.equal(refusalReason({ admit: 'true', reason: 'granted' }), UNREADABLE);
  assert.equal(refusalReason({ admit: false, reason: 'granted' }), UNREADABLE);
  assert.equal(refusalReason({ admit: false, reason: 7 }), UNREADABLE);
  assert.equal(refusalReason({ admit: false }), UNREADABLE);
  assert.equal(refusalReason(null), UNREADABLE);
});

test('an admitting answer with exit 0 admits, asked with the sibling device, project, closure and commit', () => {
  const f = spawnWith({ status: 0, stdout: answer(true, 'steward-device', { asOf: '2026-11-28T10:00:00Z' }) });
  const result = grantAdmission({ ...ask, spawn: f.spawn });
  assert.equal(result.admit, true);
  assert.equal(result.reason, 'steward-device');
  const [call] = f.admits();
  assert.deepEqual(call.args, [
    'flow', 'carry', 'admit-verdict', '--project', ask.project, '--closure', ask.closure, '--commit', ask.commit,
    '--device', DID, '--json', '--root', '/device',
  ]);
  assert.equal(call.opts.timeout, CARRY_ADMIT_TIMEOUT_MS);
  assert.equal(CARRY_ADMIT_TIMEOUT_MS, 20_000);
  assert.equal(call.opts.cwd, '/device');
  for (const reason of ['own-device', 'steward-device']) {
    assert.equal(grantAdmission({ ...ask, spawn: spawnWith({ status: 0, stdout: answer(true, reason) }).spawn }).admit, true, reason);
  }
});

test('a named carry claim is passed on, and only then', () => {
  const f = spawnWith({ status: 0, stdout: answer(true, 'steward-device') });
  grantAdmission({ ...ask, carry: 'bafyclaim', spawn: f.spawn });
  grantAdmission({ ...ask, spawn: f.spawn });
  const [named, plain] = f.admits().map(call => call.args);
  assert.deepEqual(named.slice(named.indexOf('--device')), ['--device', DID, '--carry', 'bafyclaim', '--json', '--root', '/device']);
  assert.ok(!plain.includes('--carry'));
});

test('own asks with --own and never --device', () => {
  const f = spawnWith({ status: 0, stdout: answer(true, 'own-device', { asOf: '2026-11-28T10:00:00Z' }) });
  const result = grantAdmission({ ...ask, device: null, own: true, spawn: f.spawn });
  assert.equal(result.admit, true);
  const [call] = f.admits();
  assert.ok(call.args.includes('--own'));
  assert.ok(!call.args.includes('--device'));
});

test('each decided refusal (exit 1) refuses with the reason the command gave', () => {
  for (const reason of [
    'no-verdict', 'unknown-device', 'no-carrier-record', 'candidate-machinery', 'carrier-stopped',
    'carrier-exit-nonzero', 'grant-revoked', 'voided', 'outside-window', 'carried-without-grant',
  ]) {
    const f = spawnWith({ status: 1, stdout: answer(false, reason, { checks: ['the check that failed'] }) });
    const result = grantAdmission({ ...ask, spawn: f.spawn });
    assert.equal(result.admit, false, reason);
    assert.equal(result.reason, reason);
    assert.equal(result.detail, 'the check that failed');
  }
});

test('every unreadable answer fails closed as admission-unreadable, and nothing throws', () => {
  const cases = {
    'exit 2 (usage error or unreadable flow log)': { status: 2, stdout: '', stderr: 'epr flow: invalid arguments\n' },
    'legacy grant with no lander check': { status: 0, stdout: answer(true, 'granted') },
    'ordinary reason conceals a grant': { status: 0, stdout: answer(true, 'own-device', { grant: 'grant' }) },
    'ordinary reason conceals a clause': { status: 0, stdout: answer(true, 'steward-device', { clause: 'clause' }) },
    'ordinary reason conceals a carrier record': { status: 0, stdout: answer(true, 'steward-device', { execRoot: {} }) },
    'another exit status': { status: 101, stdout: answer(true, 'granted') },
    'a spawn error': { status: null, error: Object.assign(new Error('spawn epr ENOENT'), { code: 'ENOENT' }) },
    'the 10 s timeout': { status: null, signal: 'SIGTERM', error: Object.assign(new Error('spawnSync epr ETIMEDOUT'), { code: 'ETIMEDOUT' }) },
    'a signal': { status: null, signal: 'SIGKILL' },
    'no result at all': undefined,
    'unparsable output': { status: 0, stdout: 'admitted: granted\n' },
    'empty output': { status: 1, stdout: '' },
    'a JSON array': { status: 0, stdout: '[]' },
    'JSON null': { status: 1, stdout: 'null' },
    'no admit field': { status: 0, stdout: JSON.stringify({ reason: 'granted' }) },
    'a non-boolean admit': { status: 0, stdout: JSON.stringify({ admit: 'true', reason: 'granted' }) },
    'no reason': { status: 0, stdout: JSON.stringify({ admit: true }) },
    'admit true beside exit 1': { status: 1, stdout: answer(true, 'granted') },
    'admit false beside exit 0': { status: 0, stdout: answer(false, 'voided') },
    'admit true with a refusing reason': { status: 0, stdout: answer(true, 'no-carrier-record') },
  };
  for (const [name, reply] of Object.entries(cases)) {
    const result = grantAdmission({ ...ask, spawn: spawnWith(reply).spawn });
    assert.equal(result.admit, false, name);
    assert.equal(result.reason, UNREADABLE, name);
    assert.equal(typeof result.detail, 'string', name);
    assert.ok(result.detail.length > 0, name);
  }
  const thrown = grantAdmission({ ...ask, spawn: () => { throw new Error('boom'); } });
  assert.deepEqual([thrown.admit, thrown.reason], [false, UNREADABLE]);
  assert.match(thrown.detail, /boom/);
  const timeout = grantAdmission({ ...ask, spawn: spawnWith({ status: null, error: { code: 'ETIMEDOUT' } }).spawn });
  assert.match(timeout.detail, /timeout after 20 s/);
});

test('a malformed question refuses without spawning', () => {
  for (const bad of [
    { device: null, own: false }, { device: DID, own: true }, { project: '' }, { closure: undefined }, { commit: '  ' },
  ]) {
    const f = spawnWith({ status: 0, stdout: answer(true, 'granted') });
    const result = grantAdmission({ ...ask, ...bad, spawn: f.spawn });
    assert.deepEqual([result.admit, result.reason], [false, UNREADABLE], JSON.stringify(bad));
    assert.equal(f.calls.length, 0, JSON.stringify(bad));
  }
});

test('the epr asked is the device epr the verdict crossing uses, at the device served checkout', () => {
  const env = {};
  const calls = [];
  const spawn = (bin, args, opts) => {
    calls.push({ bin, args, opts });
    if (bin === 'git') return { status: 0, stdout: '/main/.git\n' };
    return { status: 1, stdout: answer(false, 'no-verdict') };
  };
  const result = grantAdmission({ ...ask, root: '/main/.worktrees/w', epr: null, env, spawn });
  assert.equal(result.reason, 'no-verdict');
  const asked = calls.at(-1);
  assert.equal(asked.bin, deviceEpr({ env }));
  assert.equal(asked.args.at(-1), '/main', 'the flow store asked is the main checkout the daemon crosses from');
  assert.equal(asked.opts.cwd, '/main');
});

test('the shadow line says what on would have decided', () => {
  assert.equal(admissionShadowLine('orchestrator', { admit: true, reason: 'granted', detail: '' }),
    '[gate] orchestrator admit (shadow): admit granted');
  assert.equal(admissionShadowLine('orchestrator', { admit: false, reason: 'no-carrier-record', detail: 'a carrier record names it' }),
    '[gate] orchestrator admit (shadow): refuse no-carrier-record (a carrier record names it)');
  assert.equal(admissionShadowLine('orchestrator', null), '[gate] orchestrator admit (shadow): refuse admission-unreadable');
  assert.equal(admissionShadowLine('orchestrator', { admit: false, reason: 'no-carrier-record', detail: '' }, { own: true }),
    '[gate] orchestrator admit (shadow, own): refuse no-carrier-record');
  assert.equal(admissionShadowLine('orchestrator', { admit: 'true', reason: 'granted' }),
    '[gate] orchestrator admit (shadow): refuse admission-unreadable');
});

test('an epr that predates admit-verdict is told apart from a usage error of one that has it', () => {
  const old = { status: 2, stdout: '', stderr: 'epr flow: invalid arguments: usage: epr flow carry verify-grant <commitment-cid> [--json] [--root DIR]\n' };
  assert.equal(predatesAdmitVerdict(old), true);
  assert.equal(predatesAdmitVerdict({ status: 2, stderr: 'unknown flow subcommand `carry`\n' }), true);
  assert.equal(predatesAdmitVerdict({ status: 2, stderr: "error: unrecognized subcommand 'admit'\n" }), true);
  assert.equal(predatesAdmitVerdict({ status: 2, stderr: 'admit-verdict needs --commit\nusage: epr flow carry admit-verdict --project P\n' }), false);
  assert.equal(predatesAdmitVerdict({ status: 2, stderr: 'flow log unreadable\n' }), false);
  assert.equal(predatesAdmitVerdict({ status: 1, stderr: 'usage: epr flow carry verify-grant' }), false);
  // grantAdmission flags it, and still fails closed.
  const result = grantAdmission({ ...ask, spawn: spawnWith(old).spawn });
  assert.deepEqual([result.admit, result.reason, result.unavailable], [false, UNREADABLE, true]);
  assert.equal(grantAdmission({ ...ask, spawn: spawnWith({ status: 2, stderr: 'flow log unreadable' }).spawn }).unavailable, undefined);
});

// A clock the test moves: each ask takes `step` ms.
function clocked(step) {
  let t = 0;
  return { now: () => t, ask: (answer, seen) => timeout => { seen.push(timeout); t += step; return answer; } };
}
const refusal = { admit: false, reason: 'no-carrier-record', detail: '' };

test('the admit shadow has its own per-process budget: own asks get 1 s per ask, 2 s in total, then one skipped line, no asks, and a not-asked line per later reuse', () => {
  assert.deepEqual(ADMIT_SHADOW_BUDGET, { totalMs: 2000, callMs: 1000, siblingCallMs: 12_000 });
  clearAdmitShadowBudget();
  const lines = [];
  const seen = [];
  const c = clocked(1500);
  const one = () => shadowAdmission({ project: 'p', own: true, env: {}, write: l => lines.push(l), now: c.now, ask: c.ask(refusal, seen) });
  assert.equal(one(), refusal);
  assert.equal(one(), refusal);
  assert.equal(one(), null);
  assert.equal(one(), null);
  assert.deepEqual(seen, [1000, 500], 'each ask is bounded by the per-call bound and what is left');
  assert.deepEqual(lines, [
    '[gate] p admit (shadow, own): refuse no-carrier-record [1500 ms]\n',
    '[gate] p admit (shadow, own): refuse no-carrier-record [1500 ms]\n',
    '[gate] p admit (shadow, own): skipped for budget (2000 ms admit budget spent); no further admit asks\n',
    '[gate] p admit (shadow, own): not asked (admit budget spent earlier in this gate process)\n',
  ]);
  clearAdmitShadowBudget();
  const small = [];
  const s = clocked(10);
  shadowAdmission({ project: 'p', own: true, env: { GATE_CARRY_ADMIT_BUDGET_MS: '15', GATE_CARRY_ADMIT_CALL_MS: '50' }, write: () => {}, now: s.now, ask: s.ask(refusal, small) });
  shadowAdmission({ project: 'p', own: true, env: { GATE_CARRY_ADMIT_BUDGET_MS: '15', GATE_CARRY_ADMIT_CALL_MS: '50' }, write: () => {}, now: s.now, ask: s.ask(refusal, small) });
  assert.deepEqual(small, [15, 5], 'the env names override both bounds');
  clearAdmitShadowBudget();
});

// Measured 2026-12-05: a carried sibling verdict took 5634 and 7783 ms through grantAdmission; at
// the old 1 s bound the shadow could only print `admission-unreadable (timeout after 1 s)`.
const carried = { admit: true, reason: 'exec-root', detail: 'execution root matches' };

test('the first sibling ask in a gate process gets the long bound, outside the own total, and own asks keep 1 s per ask and 2 s in total', () => {
  clearAdmitShadowBudget();
  const lines = [];
  const seen = [];
  let t = 0;
  const now = () => t;
  const taking = (ms, answer) => timeout => { seen.push(timeout); t += ms; return answer; };
  const sib = (ms, answer) => shadowAdmission({ project: 'p', env: {}, write: l => lines.push(l), now, ask: taking(ms, answer) });
  const own = (ms, answer) => shadowAdmission({ project: 'p', own: true, env: {}, write: l => lines.push(l), now, ask: taking(ms, answer) });
  assert.equal(sib(7783, carried), carried, 'a carried verdict is read, not timed out');
  // Rule: the long sibling ask is not charged to the own total, so own asks behave as they did.
  assert.equal(own(1500, refusal), refusal);
  // A second sibling ask in the process draws on the own budget like an own ask.
  assert.equal(sib(1500, refusal), refusal);
  assert.equal(own(10, refusal), null);
  assert.equal(sib(10, refusal), null);
  assert.deepEqual(seen, [12_000, 1000, 500], 'sibling 12 s, then own 1 s, then what is left of the 2 s total');
  assert.deepEqual(lines, [
    '[gate] p admit (shadow): admit exec-root (execution root matches) [7783 ms]\n',
    '[gate] p admit (shadow, own): refuse no-carrier-record [1500 ms]\n',
    '[gate] p admit (shadow): refuse no-carrier-record [1500 ms]\n',
    '[gate] p admit (shadow, own): skipped for budget (2000 ms admit budget spent); no further admit asks\n',
    '[gate] p admit (shadow): not asked (admit budget spent earlier in this gate process)\n',
  ], 'the stop line prints once, every later reuse says it was not asked');
  clearAdmitShadowBudget();
});

test('the long sibling ask runs even when own asks have spent the own total, and never past the 20 s ceiling', () => {
  clearAdmitShadowBudget();
  const lines = [];
  const seen = [];
  const c = clocked(1500);
  shadowAdmission({ project: 'p', own: true, env: {}, write: l => lines.push(l), now: c.now, ask: c.ask(refusal, seen) });
  shadowAdmission({ project: 'p', own: true, env: {}, write: l => lines.push(l), now: c.now, ask: c.ask(refusal, seen) });
  assert.equal(shadowAdmission({ project: 'p', env: {}, write: l => lines.push(l), now: c.now, ask: c.ask(carried, seen) }), carried);
  assert.deepEqual(seen, [1000, 500, 12_000]);
  assert.equal(lines.filter(l => /skipped for budget/.test(l)).length, 0);
  clearAdmitShadowBudget();
  const ceiling = [];
  const k = clocked(5);
  shadowAdmission({ project: 'p', env: { GATE_CARRY_ADMIT_CALL_MS: '60000' }, write: () => {}, now: k.now, ask: k.ask(refusal, ceiling) });
  assert.deepEqual(ceiling, [CARRY_ADMIT_TIMEOUT_MS]);
  clearAdmitShadowBudget();
});

test('explicit env values win for sibling asks too: a set per-ask bound replaces 12 s, and a set total bounds and is charged by the sibling ask', () => {
  const run = (env, step, n = 1) => {
    clearAdmitShadowBudget();
    const seen = [];
    const lines = [];
    const c = clocked(step);
    for (let i = 0; i < n; i += 1) shadowAdmission({ project: 'p', env, write: l => lines.push(l), now: c.now, ask: c.ask(refusal, seen) });
    clearAdmitShadowBudget();
    return { seen, lines };
  };
  assert.deepEqual(run({ GATE_CARRY_ADMIT_CALL_MS: '50' }, 10).seen, [50], 'a set per-ask bound wins');
  assert.deepEqual(run({ GATE_CARRY_ADMIT_BUDGET_MS: '15' }, 10, 2).seen, [15, 5], 'a set total bounds and is charged by the sibling ask');
  const spent = run({ GATE_CARRY_ADMIT_BUDGET_MS: '0' }, 10);
  assert.deepEqual(spent.seen, [], 'a set zero total asks nothing');
  assert.deepEqual(spent.lines, ['[gate] p admit (shadow): skipped for budget (0 ms admit budget spent); no further admit asks\n']);
});

test('an epr that predates the command prints one unavailable line, asks nothing more, and each later reuse says it was not asked', () => {
  clearAdmitShadowBudget();
  const lines = [];
  const seen = [];
  const c = clocked(4);
  const old = { admit: false, reason: UNREADABLE, detail: 'exit 2', unavailable: true };
  shadowAdmission({ project: 'p', env: {}, write: l => lines.push(l), now: c.now, ask: c.ask(old, seen) });
  shadowAdmission({ project: 'p', own: true, env: {}, write: l => lines.push(l), now: c.now, ask: c.ask(old, seen) });
  assert.equal(seen.length, 1);
  assert.deepEqual(lines, [
    '[gate] p admit (shadow): unavailable (epr predates admit-verdict) [4 ms]; no further admit asks\n',
    '[gate] p admit (shadow, own): not asked (epr predates admit-verdict, found earlier in this gate process)\n',
  ], 'the second reuse in the process is not silent');
  clearAdmitShadowBudget();
});

test('the admit shadow never throws', () => {
  clearAdmitShadowBudget();
  const lines = [];
  assert.equal(shadowAdmission({ project: 'p', env: {}, write: l => lines.push(l), ask: () => { throw new Error('boom'); } }), null);
  assert.match(lines[0], /admit \(shadow\): dropped \(boom\)/);
  clearAdmitShadowBudget();
});
