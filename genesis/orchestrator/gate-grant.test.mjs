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
  assert.equal(CARRY_ADMIT_TIMEOUT_MS, 10_000);
  assert.equal(call.opts.cwd, '/device');
  for (const reason of ['own-device', 'steward-device']) {
    assert.equal(grantAdmission({ ...ask, spawn: spawnWith({ status: 0, stdout: answer(true, reason) }).spawn }).admit, true, reason);
  }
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
  assert.match(timeout.detail, /timeout after 10 s/);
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

test('the admit shadow has its own per-process budget: 1 s per ask, 2 s in total, then one skipped line, no asks, and a not-asked line per later reuse', () => {
  assert.deepEqual(ADMIT_SHADOW_BUDGET, { totalMs: 2000, callMs: 1000 });
  clearAdmitShadowBudget();
  const lines = [];
  const seen = [];
  const c = clocked(1500);
  const one = () => shadowAdmission({ project: 'p', env: {}, write: l => lines.push(l), now: c.now, ask: c.ask(refusal, seen) });
  assert.equal(one(), refusal);
  assert.equal(one(), refusal);
  assert.equal(one(), null);
  assert.equal(one(), null);
  assert.deepEqual(seen, [1000, 500], 'each ask is bounded by the per-call bound and what is left');
  assert.deepEqual(lines, [
    '[gate] p admit (shadow): refuse no-carrier-record [1500 ms]\n',
    '[gate] p admit (shadow): refuse no-carrier-record [1500 ms]\n',
    '[gate] p admit (shadow): skipped for budget (2000 ms admit budget spent); no further admit asks\n',
    '[gate] p admit (shadow): not asked (admit budget spent earlier in this gate process)\n',
  ]);
  clearAdmitShadowBudget();
  const small = [];
  const s = clocked(10);
  shadowAdmission({ project: 'p', own: true, env: { GATE_CARRY_ADMIT_BUDGET_MS: '15', GATE_CARRY_ADMIT_CALL_MS: '50' }, write: () => {}, now: s.now, ask: s.ask(refusal, small) });
  shadowAdmission({ project: 'p', own: true, env: { GATE_CARRY_ADMIT_BUDGET_MS: '15', GATE_CARRY_ADMIT_CALL_MS: '50' }, write: () => {}, now: s.now, ask: s.ask(refusal, small) });
  assert.deepEqual(small, [15, 5], 'the env names override both bounds');
  clearAdmitShadowBudget();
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

// X2b, the lander: a controlled signed carrier record for schema-dna, replayed through the normal
// reuse path (decideReuse -> reusableHit -> admitGreen -> grantAdmission -> execRootRefusal). The
// fixture borrows this device's object store and submodule stores (read only) under a throwaway
// repository whose own origin/dev is the pinned execution root E, so every git read is real.
import { readFileSync as x2bRead, mkdtempSync as x2bTmp, mkdirSync as x2bMkdir, rmSync as x2bRm, symlinkSync as x2bLink, writeFileSync as x2bWrite } from 'node:fs';
import { spawnSync as x2bSpawn } from 'node:child_process';
import { tmpdir as x2bTmpdir } from 'node:os';
import { dirname as x2bDirname, join as x2bJoin, resolve as x2bResolve } from 'node:path';
import { deviceRoot as x2bDeviceRoot } from './gate-evidence.mjs';
import { decideReuse as x2bDecideReuse } from './gate-runner.mjs';
import { rawCid as x2bRawCid } from './scripts/brit-attest.mjs';

const X2B_BASE = '077e8500a5c126cce817b5ffdd217a3411d3fd4f';
const X2B_CHECKOUT = x2bResolve(import.meta.dirname, '../..');
// A pre-push hook exports GIT_DIR and friends; every git call here names its own repository.
const X2B_BASE_ENV = Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith('GIT_')));
const x2bClean = (bin, args, opts = {}) => x2bSpawn(bin, args, { ...opts, env: opts.env ?? X2B_BASE_ENV });
const X2B_SOURCE = x2bDeviceRoot(X2B_CHECKOUT, x2bClean);
const X2B_CHECKER = 'elohim/sdk/schemas/scripts/check-dna.mjs';
const X2B_ENV = { ...X2B_BASE_ENV, GIT_AUTHOR_NAME: 'x2b', GIT_AUTHOR_EMAIL: 'x2b@fixture', GIT_COMMITTER_NAME: 'x2b',
  GIT_COMMITTER_EMAIL: 'x2b@fixture', GIT_AUTHOR_DATE: '2026-12-03T10:00:00Z', GIT_COMMITTER_DATE: '2026-12-03T10:00:00Z' };
function x2bGit(cwd, args, { input, env = X2B_ENV } = {}) {
  const r = x2bSpawn('git', args, { cwd, env, encoding: 'utf8', input, maxBuffer: 1 << 28 });
  if (r.status !== 0) throw new Error(`git ${args.join(' ')}: ${r.stderr}`);
  return r.stdout.trim();
}
const x2bSkip = (() => {
  const r = x2bSpawn('git', ['cat-file', '-e', `${X2B_BASE}^{commit}`], { cwd: X2B_SOURCE, env: X2B_BASE_ENV });
  if (r.status !== 0) return `pinned base ${X2B_BASE.slice(0, 9)} is not in this device's object store`;
  if (x2bSpawn('just', ['--version']).status !== 0) return 'just is not installed';
  return false;
})();

function x2bLander(t, { modules = true } = {}) {
  const root = x2bTmp(x2bJoin(x2bTmpdir(), 'x2b-lander-'));
  t.after(() => x2bRm(root, { recursive: true, force: true }));
  x2bGit(root, ['init', '-q', '-b', 'dev']);
  const common = x2bGit(X2B_SOURCE, ['rev-parse', '--path-format=absolute', '--git-common-dir']);
  x2bWrite(x2bJoin(root, '.git/objects/info/alternates'), x2bJoin(common, 'objects') + '\n');
  if (modules) {
    for (const line of x2bGit(root, ['ls-tree', '-r', X2B_BASE]).split('\n')) {
      const [meta, path] = line.split('\t');
      if (!meta?.startsWith('160000')) continue;
      x2bMkdir(x2bDirname(x2bJoin(root, path)), { recursive: true });
      x2bLink(x2bJoin(X2B_SOURCE, path), x2bJoin(root, path));
    }
  }
  // E is the pinned base with this checkout's own bootstrap machinery written over it: the lander
  // trusts the declaration it runs, so its dev must hold those bytes (as it will once landed).
  const declared = 'genesis/orchestrator/gate-bootstrap-inventory.json';
  const files = {};
  const inventory = JSON.parse(x2bRead(x2bJoin(X2B_CHECKOUT, declared), 'utf8'));
  const pinned = ['programs', 'data'].flatMap(key => Object.keys(inventory[key] || {}));
  for (const path of [declared, ...pinned]) {
    let text;
    try { text = x2bRead(x2bJoin(X2B_CHECKOUT, path), 'utf8'); } catch { continue; }
    const r = x2bSpawn('git', ['show', `${X2B_BASE}:${path}`], { cwd: root, env: X2B_BASE_ENV, encoding: 'utf8', maxBuffer: 1 << 28 });
    if (r.status !== 0 || r.stdout !== text) files[path] = text;
  }
  const e = Object.keys(files).length ? x2bCommit(root, X2B_BASE, files, 'the lander\'s own machinery') : X2B_BASE;
  x2bGit(root, ['update-ref', 'refs/remotes/origin/dev', e]);
  x2bGit(root, ['update-ref', 'refs/heads/dev', e]);
  return { root, e };
}

/** A commit on `parent` with `files` ({ path: text }) written over its tree, without a checkout. */
function x2bCommit(root, parent, files, message) {
  const env = { ...X2B_ENV, GIT_INDEX_FILE: x2bJoin(root, '.git', 'x2b-index') };
  x2bGit(root, ['read-tree', parent], { env });
  for (const [path, text] of Object.entries(files)) {
    const oid = x2bGit(root, ['hash-object', '-w', '--stdin'], { input: text, env });
    x2bGit(root, ['update-index', '--add', '--cacheinfo', `100644,${oid},${path}`], { env });
  }
  const tree = x2bGit(root, ['write-tree'], { env });
  return x2bGit(root, ['commit-tree', tree, '-p', parent, '-m', message], { env });
}

/** One landing's reuse decision for a sibling's carried schema-dna green on `verdict`, executed at `execRoot`. */
function x2bLand(root, { verdict, execRoot }) {
  const closure = 'x2b-schema-dna-closure';
  const device = 'did:key:z6MkX2bFixtureCarrierDevice';
  const manifest = JSON.parse(x2bGit(root, ['show', `${X2B_BASE}:elohim/holochain/dna/build-manifest.json`]));
  const project = { name: 'schema-dna', ...manifest.gate.projects['schema-dna'] };
  const record = {
    admit: false, reason: 'exec-root-unverified', checks: [],
    execRoot: { execRootCommit: execRoot, commit: verdict, project: 'schema-dna', closure, device },
    grant: x2bRawCid('x2b grant'), clause: x2bRawCid('x2b clause'), asOf: '2026-12-03T10:00:00Z',
  };
  const asked = [];
  const spawn = (bin, args, opts) => {
    if (args[0] === 'peer' && args[1] === 'verdicts') {
      return { status: 0, stdout: JSON.stringify([{ device, project: 'schema-dna', closure, commit: verdict, success: true }]) };
    }
    if (args[0] === 'flow' && args[1] === 'carry' && args[2] === 'admit-verdict') {
      asked.push(args);
      return { status: 1, stdout: JSON.stringify(record), stderr: '' };
    }
    return x2bClean(bin, args, opts);
  };
  let admission = null;
  const decision = x2bDecideReuse(project, { key: closure, project: 'schema-dna', rows: [], unverifiable: [], dirty: false },
    { mode: 'reuse', enabled: true, selfId: 'x2b-lander-self', selectorCheck: () => ({ ok: true }) },
    {
      root, env: { ...process.env, GATE_CARRY_ADMIT: 'on' }, spawn, carryAdmit: 'on',
      admitSibling: row => (admission = grantAdmission({
        root, project: 'schema-dna', closure, commit: row.commit, device: row.device, env: process.env, epr: 'fixture-epr', spawn,
      })),
    });
  return { decision, admission };
}

test('X2b (1): a carried schema-dna verdict whose E is in the lander\'s dev history and whose machinery matches is ADMITTED', { skip: x2bSkip }, t => {
  const { root, e: X2B_E } = x2bLander(t);
  const verdict = x2bCommit(root, X2B_E, { 'genesis/docs/x2b-fixture-note.md': 'an ordinary candidate edit\n' }, 'candidate');
  const { decision, admission } = x2bLand(root, { verdict, execRoot: X2B_E });
  assert.equal(admission.admit, true, admission.detail);
  assert.equal(admission.reason, 'exec-root');
  assert.equal(decision.reuse, true, decision.why);
  assert.equal(decision.independence, 'sibling');
  assert.equal(decision.row.commit, verdict);
});

test('X2b (2): a carried verdict whose covered machinery changed from E is refused, naming the file', { skip: x2bSkip }, t => {
  const { root, e: X2B_E } = x2bLander(t);
  const checker = x2bGit(root, ['show', `${X2B_E}:${X2B_CHECKER}`]);
  const verdict = x2bCommit(root, X2B_E, { [X2B_CHECKER]: checker + '\n// the carrier ran a different checker\n' }, 'changed machinery');
  const { decision, admission } = x2bLand(root, { verdict, execRoot: X2B_E });
  assert.equal(admission.admit, false);
  assert.equal(admission.reason, 'exec-root-unverified');
  assert.ok(admission.detail.includes(X2B_CHECKER), admission.detail);
  assert.deepEqual(decision, { reuse: false, why: 'sibling green not admitted (exec-root-unverified)' });
});

test('X2b (3): unreadable or unresolved machinery is refused', { skip: x2bSkip }, async t => {
  await t.test('a submodule pin the lander cannot read', t2 => {
    const { root, e: X2B_E } = x2bLander(t2, { modules: false });
    const verdict = x2bCommit(root, X2B_E, { 'genesis/docs/x2b-fixture-note.md': 'ordinary\n' }, 'candidate');
    const { decision, admission } = x2bLand(root, { verdict, execRoot: X2B_E });
    assert.equal(admission.admit, false);
    assert.match(admission.detail, /execution-root check unavailable: pinned manifests unreadable/);
    assert.equal(decision.reuse, false);
  });
  await t.test('an E whose checker makes a lookup no reader can resolve', t2 => {
    const { root, e: X2B_E } = x2bLander(t2);
    const checker = x2bGit(root, ['show', `${X2B_E}:${X2B_CHECKER}`]);
    const unresolved = x2bCommit(root, X2B_E, { [X2B_CHECKER]: checker + '\nawait import(process.env.X2B_EXTRA);\n' }, 'dynamic lookup on dev');
    x2bGit(root, ['update-ref', 'refs/remotes/origin/dev', unresolved]);
    const verdict = x2bCommit(root, unresolved, { 'genesis/docs/x2b-fixture-note.md': 'ordinary\n' }, 'candidate');
    const { decision, admission } = x2bLand(root, { verdict, execRoot: unresolved });
    assert.equal(admission.admit, false);
    assert.match(admission.detail, /execution-root coverage incomplete/);
    assert.equal(decision.reuse, false);
  });
});

test('X2b (4): an E outside the lander\'s own dev history is refused', { skip: x2bSkip }, t => {
  const { root, e: X2B_E } = x2bLander(t);
  const carrierOnly = x2bCommit(root, X2B_E, { 'genesis/docs/x2b-carrier-dev.md': 'the carrier fetched a dev the lander never saw\n' }, 'carrier-side dev');
  const verdict = x2bCommit(root, carrierOnly, { 'genesis/docs/x2b-fixture-note.md': 'ordinary\n' }, 'candidate');
  const { decision, admission } = x2bLand(root, { verdict, execRoot: carrierOnly });
  assert.equal(admission.admit, false);
  assert.match(admission.detail, /outside or unreadable in the lander’s origin\/dev history/);
  assert.deepEqual(decision, { reuse: false, why: 'sibling green not admitted (exec-root-unverified)' });
});
