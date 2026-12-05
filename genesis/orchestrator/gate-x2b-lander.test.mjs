// X2b, the lander (commitment bafyreifrpnz4vtwfxncalprbzj35e6yvh4azgwmua2jpm2lrbyztmxy33y).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { grantAdmission } from './gate-grant.mjs';
// A controlled signed carrier record for schema-dna, replayed through the normal
// reuse path (decideReuse -> reusableHit -> admitGreen -> grantAdmission -> execRootRefusal). The
// fixture borrows this device's object store and submodule stores (read only) under a throwaway
// repository whose own origin/dev is the pinned execution root E, so every git read is real.
import { readFileSync as x2bRead, mkdtempSync as x2bTmp, mkdirSync as x2bMkdir, rmSync as x2bRm, symlinkSync as x2bLink, writeFileSync as x2bWrite } from 'node:fs';
import { spawnSync as x2bSpawn } from 'node:child_process';
import { tmpdir as x2bTmpdir } from 'node:os';
import { dirname as x2bDirname, join as x2bJoin, resolve as x2bResolve } from 'node:path';
import { deviceRoot as x2bDeviceRoot } from './gate-evidence.mjs';
import { decideReuse as x2bDecideReuse } from './gate-runner.mjs';
import { SIBLING_REUSE_GOVERNANCE_PATHS as X2B_GOVERNANCE } from './gate-governance-paths.mjs';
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
// Not a skip: the orchestrator-tree half reads only the exit status, so a skip would sit under a
// green gate. A device without the pinned base or a working just fails, naming what is missing.
const x2bMissing = (() => {
  const r = x2bSpawn('git', ['cat-file', '-e', `${X2B_BASE}^{commit}`], { cwd: X2B_SOURCE, env: X2B_BASE_ENV });
  if (r.status !== 0) return `pinned base ${X2B_BASE.slice(0, 9)} is not in this device's object store (fetch origin dev)`;
  if (x2bSpawn('just', ['--version']).status !== 0) return 'just is not installed';
  return null;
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
  // The reader is compared with the trusted reader too, so a commit that changes it needs it in E.
  const reader = 'genesis/orchestrator/gate-bootstrap-inventory.mjs';
  const files = {};
  const inventory = JSON.parse(x2bRead(x2bJoin(X2B_CHECKOUT, declared), 'utf8'));
  const pinned = ['programs', 'data'].flatMap(key => Object.keys(inventory[key] || {}));
  // Every literal governance path is a bootstrap input the inventory requires in E's tree, so one
  // this checkout adds (a gate script a recipe now runs) is part of the lander's machinery too.
  const governed = X2B_GOVERNANCE.filter(path => !path.includes('*'));
  for (const path of [...new Set([declared, reader, ...pinned, ...governed])]) {
    let text;
    try { text = x2bRead(x2bJoin(X2B_CHECKOUT, path), 'utf8'); } catch { continue; }
    const r = x2bSpawn('git', ['show', `${X2B_BASE}:${path}`], { cwd: root, env: X2B_BASE_ENV, encoding: 'utf8', maxBuffer: 1 << 28 });
    // The audit compares mode as well as bytes, so an overlaid program keeps its declared mode.
    if (r.status !== 0 || r.stdout !== text) files[path] = { text, mode: inventory.programs?.[path]?.mode ?? inventory.data?.[path]?.mode ?? '100644' };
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
  for (const [path, file] of Object.entries(files)) {
    const { text, mode = '100644' } = typeof file === 'string' ? { text: file } : file;
    const oid = x2bGit(root, ['hash-object', '-w', '--stdin'], { input: text, env });
    x2bGit(root, ['update-index', '--add', '--cacheinfo', `${mode},${oid},${path}`], { env });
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

test('X2b (1): a carried schema-dna verdict whose E is in the lander\'s dev history and whose machinery matches is ADMITTED', t => {
  assert.equal(x2bMissing, null, x2bMissing);
  const { root, e: X2B_E } = x2bLander(t);
  const verdict = x2bCommit(root, X2B_E, { 'genesis/docs/x2b-fixture-note.md': 'an ordinary candidate edit\n' }, 'candidate');
  const { decision, admission } = x2bLand(root, { verdict, execRoot: X2B_E });
  assert.equal(admission.admit, true, admission.detail);
  assert.equal(admission.reason, 'exec-root');
  assert.equal(decision.reuse, true, decision.why);
  assert.equal(decision.independence, 'sibling');
  assert.equal(decision.row.commit, verdict);
});

test('X2b (2): a carried verdict whose covered machinery changed from E is refused, naming the file', t => {
  assert.equal(x2bMissing, null, x2bMissing);
  const { root, e: X2B_E } = x2bLander(t);
  const checker = x2bGit(root, ['show', `${X2B_E}:${X2B_CHECKER}`]);
  const verdict = x2bCommit(root, X2B_E, { [X2B_CHECKER]: checker + '\n// the carrier ran a different checker\n' }, 'changed machinery');
  const { decision, admission } = x2bLand(root, { verdict, execRoot: X2B_E });
  assert.equal(admission.admit, false);
  assert.equal(admission.reason, 'exec-root-unverified');
  assert.ok(admission.detail.includes(X2B_CHECKER), admission.detail);
  assert.deepEqual(decision, { reuse: false, why: 'sibling green not admitted (exec-root-unverified)' });
});

test('X2b (3): unreadable or unresolved machinery is refused', async t => {
  assert.equal(x2bMissing, null, x2bMissing);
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

test('X2b (4): an E outside the lander\'s own dev history is refused', t => {
  assert.equal(x2bMissing, null, x2bMissing);
  const { root, e: X2B_E } = x2bLander(t);
  const carrierOnly = x2bCommit(root, X2B_E, { 'genesis/docs/x2b-carrier-dev.md': 'the carrier fetched a dev the lander never saw\n' }, 'carrier-side dev');
  const verdict = x2bCommit(root, carrierOnly, { 'genesis/docs/x2b-fixture-note.md': 'ordinary\n' }, 'candidate');
  const { decision, admission } = x2bLand(root, { verdict, execRoot: carrierOnly });
  assert.equal(admission.admit, false);
  assert.match(admission.detail, /outside or unreadable in the lander’s origin\/dev history/);
  assert.deepEqual(decision, { reuse: false, why: 'sibling green not admitted (exec-root-unverified)' });
});

// ---------------------------------------------------------------- F3: the staged carried verdict
// A carried gate-runner stages what it would record; the carrier publishes it with E's gate-runner
// only after its end check (held-tool-watch settle_carried_stage, gate-runner --publish-carried).
// Every test here runs the real gate-runner (runProject) on the gate's side, the real watcher on
// the carrier's side and the real gate-runner CLI for the publication, with the evidence and flow
// stores replaced by logging programs, and asks the lander's decideReuse what it can reuse.
import { chmodSync as f3Chmod, existsSync as f3Exists, mkdirSync as f3Mkdir, readFileSync as f3Read, writeFileSync as f3Write } from 'node:fs';
import { spawnSync as f3Spawn } from 'node:child_process';
import { join as f3Join } from 'node:path';
import { carriedNotRunFact, decideReuse as f3DecideReuse, runProject as f3RunProject, slotWaitResult as f3SlotWait, writeCarryStage } from './gate-runner.mjs';
import { gateEvidence as f3Evidence } from './gate-evidence.mjs';

const F3_WATCHER = x2bJoin(X2B_CHECKOUT, 'genesis/agentic/bin/held-tool-watch');
const F3_HEAD = x2bSpawn('git', ['rev-parse', 'HEAD'], { cwd: X2B_CHECKOUT, env: X2B_BASE_ENV, encoding: 'utf8' }).stdout.trim();
const F3_STORE_LOG = `
const { appendFileSync } = require('node:fs');
const log = process.env.F3_LOG_DIR;
const args = process.argv.slice(2);
`;

function f3Fixture(t) {
  const fx = x2bTmp(x2bJoin(x2bTmpdir(), 'f3-carry-'));
  t.after(() => x2bRm(fx, { recursive: true, force: true }));
  for (const dir of ['bin', 'log', 'stage', 'store/epr/current', 'repo/fixture']) f3Mkdir(f3Join(fx, dir), { recursive: true });
  f3Chmod(f3Join(fx, 'stage'), 0o700);
  // brit-build-ref: `put` appends its argv and prints an id; `find` has no rows; `get` has no note.
  f3Write(f3Join(fx, 'bin/brit-build-ref.cjs'), `${F3_STORE_LOG}
if (args.includes('put')) { appendFileSync(log + '/puts.jsonl', JSON.stringify(args) + '\\n'); console.log('bafkreif3fixtureput'); process.exit(0); }
if (args.includes('find')) { console.log('[]'); process.exit(0); }
process.exit(1);
`);
  f3Write(f3Join(fx, 'bin/brit-build-ref'), `#!/bin/sh\nexec "${process.execPath}" "${f3Join(fx, 'bin/brit-build-ref.cjs')}" "$@"\n`, { mode: 0o755 });
  // The device head epr (EPR_STORE): device standing, a note help that knows --dated-by, and notes appended.
  f3Write(f3Join(fx, 'bin/epr.cjs'), `${F3_STORE_LOG}
if (args[0] === 'peer' && args[1] === 'leases') { console.log(JSON.stringify({ standing: 'device' })); process.exit(0); }
if (args[0] === 'flow' && args[1] === 'note' && args.includes('--help')) { console.log('--dated-by <sha>'); process.exit(0); }
if (args[0] === 'flow' && args[1] === 'note') { appendFileSync(log + '/notes.jsonl', JSON.stringify(args) + '\\n'); console.log('{}'); process.exit(0); }
process.exit(1);
`);
  f3Write(f3Join(fx, 'store/epr/current/epr'), `#!/bin/sh\nexec "${process.execPath}" "${f3Join(fx, 'bin/epr.cjs')}" "$@"\n`, { mode: 0o755 });
  f3Write(f3Join(fx, 'repo/build-manifest.json'), JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
  f3Write(f3Join(fx, 'repo/fixture/justfile'), 'gate:\n    true\n');
  f3Write(f3Join(fx, 'bin/brit'), '', { mode: 0o755 });
  const env = {
    PATH: process.env.PATH, HOME: fx, F3_LOG_DIR: f3Join(fx, 'log'), EPR_STORE: f3Join(fx, 'store/epr'),
    BRIT_BIN: f3Join(fx, 'bin/brit'), BRIT_BUILD_REF_BIN: f3Join(fx, 'bin/brit-build-ref'),
    GATE_TASK: 'off', GATE_EVIDENCE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off', GATE_READ_SHADOW: 'off',
    GATE_GRADE: 'off', GATE_READING: 'off', GATE_RECIPE_SELECT: 'off',
  };
  return { fx, env, stage: f3Join(fx, 'stage', 'verdict.json'), puts: () => f3Lines(fx, 'puts.jsonl'), notes: () => f3Lines(fx, 'notes.jsonl') };
}

const f3Lines = (fx, name) => (f3Exists(f3Join(fx, 'log', name)) ? f3Read(f3Join(fx, 'log', name), 'utf8') : '').split('\n').filter(Boolean).map(JSON.parse);

/** The gate's repository, brit and recipe answers; `recipeExit` is the recipe's exit status. */
function f3GateSpawn(f, { recipeExit = 0, calls = [], clock = null } = {}) {
  return (command, args) => {
    calls.push({ command, args });
    const ok = stdout => ({ status: 0, stdout, stderr: '' });
    if (command === f.env.BRIT_BIN && args[1] === 'fingerprint') return ok(JSON.stringify({ fingerprints: [{ step: 'build', fingerprint: 'f3-fixed' }] }));
    if (command === f.env.BRIT_BUILD_REF_BIN && args[3] === 'find') return ok('[]');
    if (command === f.env.BRIT_BUILD_REF_BIN && args[3] === 'get') return { status: 1, stdout: '', stderr: 'no note' };
    if (command === f.env.BRIT_BUILD_REF_BIN && args[3] === 'put') return ok('bafkreif3fixtureput\n');
    if (command === 'git' && args[0] === 'rev-parse' && args.includes('--verify')) return ok(`${F3_HEAD}\n`);
    if (command === 'git' && args[0] === 'rev-parse') return ok('blob1\n');
    if (command === 'git' && args[0] === 'show') return ok(JSON.stringify({ steps: { build: { inputs: { sources: ['fixture/**'] } } } }));
    if (command === 'git' && args[0] === 'merge-base') return ok(`${'b'.repeat(40)}\n`);
    if (command === 'rustc') return ok('rustc fixture');
    if (command === 'bash') {
      if (clock) clock.ns += 5_000_000_000n;
      return { status: recipeExit, stdout: '', stderr: '' };
    }
    return ok('');
  };
}

const F3_GATE_PROJECT = {
  name: 'schema-dna', dir: 'fixture', manifestPath: 'build-manifest.json', steps: ['build'], run: { kind: 'just', recipe: 'gate' },
};

/** The real runProject as a carried gate (or not), staging to the fixture's stage path. */
function f3Gate(f, { carried = true, recipeExit = 0, calls = [] } = {}) {
  let output = '';
  const clock = { ns: 0n };
  const status = f3RunProject(F3_GATE_PROJECT, false, false, {
    clock: () => clock.ns,
    root: f3Join(f.fx, 'repo'),
    env: { ...f.env, ...(carried ? { GATE_RUN_KIND: 'carried' } : {}) },
    spawn: f3GateSpawn(f, { recipeExit, calls, clock }), tap: false, inputsPolicy: { cls: { britArgs: [] } },
    write: text => { output += text; }, warn: text => { output += text; }, readingCollector: [],
    carryStage: carried ? f.stage : null,
  });
  return { status, output, calls };
}

/** The closure the carrier computes itself (the lander's own read of the same commit). */
const f3Closure = f => f3Evidence(F3_GATE_PROJECT, {
  env: f.env, root: f3Join(f.fx, 'repo'), commit: F3_HEAD, cargoEnv: {}, spawn: f3GateSpawn(f), warn: () => {},
  inputs: { cls: { britArgs: [] } },
}).key;

/** The real watcher's settle_carried_stage, with the real gate-runner CLI as its publisher. */
function f3Settle(f, { closure, code, endChanged = null, commit = F3_HEAD, project = 'schema-dna' }) {
  const program = 'import json, runpy, sys\nW = runpy.run_path(sys.argv[1])\na = json.loads(sys.argv[2])\n'
    + 'print(json.dumps(W["settle_carried_stage"](a["trusted"], a["stage"], a["project"], a["commit"], a["closure"], a["code"], a["end"], a["env"])))';
  const r = f3Spawn('python3', ['-I', '-c', program, F3_WATCHER, JSON.stringify({
    trusted: X2B_CHECKOUT, stage: f.stage, project, commit, closure, code, end: endChanged, env: f.env,
  })], { encoding: 'utf8', env: f.env, maxBuffer: 1 << 24 });
  assert.equal(r.status, 0, r.stderr);
  const [kind, detail] = JSON.parse(r.stdout.trim().split('\n').pop());
  return { kind, detail };
}

/** The lander's decision for this closure, its sibling verdicts read from the notes the fixture's epr took. */
function f3Land(f, closure, carryAdmit) {
  const spawn = (command, args, opts) => {
    if (args[0] === 'peer' && args[1] === 'verdicts') {
      const rows = f.notes().map(note => Object.fromEntries(note.flatMap((arg, i) => (arg === '--env' ? [note[i + 1].split(/=(.*)/s).slice(0, 2)] : []))))
        .map(slots => ({ device: 'did:key:z6MkF3Carrier', project: slots.project, closure: slots.closure, commit: slots.commit, success: slots.success === 'true' }));
      return { status: 0, stdout: JSON.stringify(rows), stderr: '' };
    }
    return f3GateSpawn(f)(command, args, opts);
  };
  const evidence = f3Evidence(F3_GATE_PROJECT, {
    env: f.env, root: f3Join(f.fx, 'repo'), commit: F3_HEAD, cargoEnv: {}, spawn, warn: () => {}, inputs: { cls: { britArgs: [] } },
  });
  assert.equal(evidence.key, closure);
  return f3DecideReuse(F3_GATE_PROJECT, evidence,
    { mode: 'reuse', enabled: true, selfId: 'f3-lander-self', selectorCheck: () => ({ ok: true }) },
    { root: f3Join(f.fx, 'repo'), env: { ...f.env, GATE_CARRY_ADMIT: carryAdmit }, spawn, carryAdmit,
      admitSibling: () => ({ admit: true, reason: 'exec-root' }), admitOwn: () => ({ admit: true, reason: 'exec-root' }) });
}

const F3_MODES = ['shadow', 'on', 'on-own'];

test('F3 (control): a carried green whose end check passed is published once, as the record, and the lander can reuse it', t => {
  const f = f3Fixture(t);
  const gate = f3Gate(f);
  assert.equal(gate.status, 0, gate.output);
  assert.equal(gate.calls.filter(c => c.command === f.env.BRIT_BUILD_REF_BIN && c.args[3] === 'put').length, 0, 'a carried run puts nothing itself');
  assert.match(gate.output, /staged for the carrier, published only after its end check/);
  const closure = f3Closure(f);
  for (const mode of F3_MODES) assert.equal(f3Land(f, closure, mode).reuse, false, `nothing is reusable before publication (${mode})`);
  const settled = f3Settle(f, { closure, code: 0 });
  assert.equal(settled.kind, 'published', settled.detail);
  const [put] = f.puts();
  assert.equal(f.puts().length, 1);
  assert.equal(put[put.indexOf('--inputs-hash') + 1], closure);
  assert.equal(put[put.indexOf('--success') + 1], 'true');
  assert.equal(put[put.indexOf('--commit') + 1], F3_HEAD);
  assert.equal(f.notes().length, 1);
  const decision = f3Land(f, closure, 'shadow');
  assert.equal(decision.reuse, true, decision.why);
  assert.equal(decision.independence, 'sibling');
});

test('F3 (1): a carried green whose end check failed publishes nothing, and the lander finds nothing under shadow, on and on-own', t => {
  const f = f3Fixture(t);
  assert.equal(f3Gate(f).status, 0);
  const closure = f3Closure(f);
  const settled = f3Settle(f, { closure, code: 0, endChanged: 'trusted checkout: machinery differs: genesis/orchestrator/gate-runner.mjs' });
  assert.equal(settled.kind, 'withheld', settled.detail);
  assert.deepEqual([f.puts(), f.notes()], [[], []]);
  for (const mode of F3_MODES) {
    const decision = f3Land(f, closure, mode);
    assert.equal(decision.reuse, false, mode);
    assert.doesNotMatch(decision.why, /not admitted/, `no green was there to admit (${mode})`);
  }
});

test('F3 (2): a carried red is published whatever its end check said', async t => {
  for (const endChanged of [null, 'trusted checkout: machinery differs: x']) {
    await t.test(endChanged ? 'end check failed' : 'end check passed', t2 => {
      const f = f3Fixture(t2);
      assert.equal(f3Gate(f, { recipeExit: 1 }).status, 1);
      const closure = f3Closure(f);
      const settled = f3Settle(f, { closure, code: 1, endChanged });
      assert.equal(settled.kind, 'published', settled.detail);
      const [put] = f.puts();
      assert.equal(put[put.indexOf('--success') + 1], 'false');
      for (const mode of F3_MODES) assert.equal(f3Land(f, closure, mode).reuse, false);
    });
  }
});

test('F3 (3): a carrier killed between the gate\'s exit and its end check leaves no reusable green', t => {
  const f = f3Fixture(t);
  assert.equal(f3Gate(f).status, 0);
  assert.ok(f3Exists(f.stage), 'the gate staged its green');
  // The carrier is gone: nothing reads the stage, nothing publishes it.
  const closure = f3Closure(f);
  assert.deepEqual([f.puts(), f.notes()], [[], []]);
  for (const mode of F3_MODES) assert.equal(f3Land(f, closure, mode).reuse, false, mode);
});

test('F3 (4): a forged stage naming another commit, closure or project, or not a private regular file, is refused', async t => {
  const forgeries = {
    'another commit': (f, closure) => writeCarryStage(f.stage, { outcome: 'verdict', project: 'schema-dna', commit: 'f'.repeat(40), closure, success: true, seconds: 1 }),
    'another closure': f => writeCarryStage(f.stage, { outcome: 'verdict', project: 'schema-dna', commit: F3_HEAD, closure: 'e'.repeat(64), success: true, seconds: 1 }),
    'another project': (f, closure) => writeCarryStage(f.stage, { outcome: 'verdict', project: 'eprfs', commit: F3_HEAD, closure, success: true, seconds: 1 }),
    'a symlink': (f, closure) => {
      const elsewhere = f3Join(f.fx, 'elsewhere.json');
      f3Write(elsewhere, JSON.stringify({ v: 1, outcome: 'verdict', project: 'schema-dna', commit: F3_HEAD, closure, success: true, seconds: 1 }));
      x2bLink(elsewhere, f.stage);
    },
    'a stage directory others may enter': (f, closure) => {
      writeCarryStage(f.stage, { outcome: 'verdict', project: 'schema-dna', commit: F3_HEAD, closure, success: true, seconds: 1 });
      f3Chmod(f3Join(f.fx, 'stage'), 0o755);
    },
  };
  for (const [name, forge] of Object.entries(forgeries)) {
    await t.test(name, t2 => {
      const f = f3Fixture(t2);
      const closure = f3Closure(f);
      forge(f, closure);
      const settled = f3Settle(f, { closure, code: 0 });
      assert.equal(settled.kind, 'decline', settled.detail);
      assert.deepEqual([f.puts(), f.notes()], [[], []]);
      assert.equal(f3Settle(f, { closure, code: 1 }).kind, 'veto');
    });
  }
  await t.test('the publisher binds the stage to the carrier\'s values on its own', t2 => {
    const f = f3Fixture(t2);
    assert.equal(f3Gate(f).status, 0);
    const r = f3Spawn(process.execPath, [x2bJoin(X2B_CHECKOUT, 'genesis/orchestrator/gate-runner.mjs'), '--publish-carried', f.stage,
      '--root', X2B_CHECKOUT, '--project', 'schema-dna', '--commit', F3_HEAD, '--closure', 'e'.repeat(64), '--exit', '0'],
    { encoding: 'utf8', env: f.env });
    assert.equal(r.status, 2, r.stdout + r.stderr);
    assert.match(r.stdout, /carried stage refused \(the stage names another project, commit or closure than the carrier computed\)/);
    assert.deepEqual(f.puts(), []);
  });
});

test('F3 (5): an uncarried run records exactly as before, and the published carried record is the same record', t => {
  const f = f3Fixture(t);
  const calls = [];
  const plain = f3Gate(f, { carried: false, calls });
  assert.equal(plain.status, 0, plain.output);
  assert.ok(!f3Exists(f.stage), 'an uncarried run stages nothing');
  const puts = calls.filter(c => c.command === f.env.BRIT_BUILD_REF_BIN && c.args[3] === 'put').map(c => c.args);
  assert.equal(puts.length, 1, 'an uncarried run puts its own record');
  const g = f3Fixture(t);
  assert.equal(f3Gate(g).status, 0);
  assert.equal(f3Settle(g, { closure: f3Closure(g), code: 0 }).kind, 'published');
  const [published] = g.puts();
  const fields = args => Object.fromEntries(['--step', '--output-json', '--inputs-hash', '--success', '--duration-ms', '--commit']
    .map(flag => [flag, args[args.indexOf(flag) + 1]]));
  assert.deepEqual(fields(published), fields(puts[0]));
  assert.equal(fields(published)['--duration-ms'], '5000', 'the gate\'s own seconds, not the publication\'s');
});

// ---------------------------------------------------------------- F3: a carried not-run
// Only the machinery's own facts make an exit 73 a not-run: the tap's fd-3 slotBusy, or a
// `blocked` line run-local-gate.sh wrote before its `started` line. These run the real
// run-local-gate.sh and the real reader; the recipe is a just recipe in a scratch directory.
function f3LocalGate(t, recipe, { path = process.env.PATH } = {}) {
  const fx = x2bTmp(x2bJoin(x2bTmpdir(), 'f3-local-gate-'));
  t.after(() => x2bRm(fx, { recursive: true, force: true }));
  f3Mkdir(f3Join(fx, 'repo/fixture'), { recursive: true });
  f3Write(f3Join(fx, 'repo/fixture/justfile'), `gate:\n    ${recipe}\n`);
  const slot = f3Join(fx, 'result.tsv');
  f3Write(slot, '');
  const r = f3Spawn('bash', [x2bJoin(X2B_CHECKOUT, 'genesis/orchestrator/run-local-gate.sh'), f3Join(fx, 'repo'), 'schema-dna',
    'fixture', 'just', 'gate', '', '', 'dev', '__inherit__', slot, ''], {
    encoding: 'utf8', cwd: f3Join(fx, 'repo'), env: { PATH: path, HOME: fx, F3_SLOT: slot, GATE_SLOT_WAIT_RESULT: slot },
  });
  return { status: r.status, out: r.stdout + r.stderr, slot, fx, wait: f3SlotWait(slot) };
}

test('F3 not-run (1): a recipe that appends a `blocked` line to the slot-wait file and exits 73 is no not-run; the veto stands', t => {
  // The recipe writes where dev handed it the path (GATE_SLOT_WAIT_RESULT) and, that gone, where it is.
  const local = f3LocalGate(t, 'printf \'blocked\\tforged by the recipe\\n\' >> "${GATE_SLOT_WAIT_RESULT:-$F3_SLOT}"; echo "seen=${GATE_SLOT_WAIT_RESULT:-unset}"; exit 73');
  assert.equal(local.status, 73, local.out);
  assert.match(local.out, /seen=unset/, 'the recipe is not handed the slot-wait path');
  assert.equal(local.wait.blocked, 'forged by the recipe');
  assert.equal(local.wait.recipeStarted, true);
  assert.equal(local.wait.blockedBeforeStart, undefined);
  assert.equal(carriedNotRunFact(null, local.wait), null);
  // gate-runner stages nothing for it, so the carrier sees exit 73 and no stage: a veto.
  const f = f3Fixture(t);
  assert.equal(f3Settle(f, { closure: f3Closure(f), code: 73 }).kind, 'veto');
});

test('F3 not-run (2): run-local-gate\'s own block before the recipe is a not-run the carrier declines without a veto', t => {
  const local = f3LocalGate(t, 'true', { path: '/usr/bin:/bin' });
  assert.equal(local.status, 73, local.out);
  assert.match(local.out, /just is not on PATH/);
  assert.equal(local.wait.recipeStarted, undefined);
  const fact = carriedNotRunFact(null, local.wait);
  assert.equal(fact, 'environment: just is not on PATH');
  assert.equal(carriedNotRunFact({ slotBusy: true }, { measured: false }), 'slot-held');
  const f = f3Fixture(t);
  const closure = f3Closure(f);
  assert.equal(writeCarryStage(f.stage, { outcome: 'not-run', reason: fact, project: 'schema-dna', commit: F3_HEAD, closure }), null);
  const settled = f3Settle(f, { closure, code: 73 });
  assert.deepEqual(settled, { kind: 'not-run', detail: 'environment: just is not on PATH' });
  assert.deepEqual([f.puts(), f.notes()], [[], []]);
});

test('F3 not-run (3): the tap hands its child neither the slot-wait path nor its fd-3 summary', t => {
  const fx = x2bTmp(x2bJoin(x2bTmpdir(), 'f3-tap-'));
  t.after(() => x2bRm(fx, { recursive: true, force: true }));
  const r = f3Spawn(process.execPath, [x2bJoin(X2B_CHECKOUT, 'genesis/orchestrator/gate-tap.mjs'), '--project', 'f3', '--dir', '.', '--',
    'bash', '-c', 'echo "slot=${GATE_SLOT_WAIT_RESULT:-unset}"; if [ -e /proc/self/fd/3 ]; then echo fd3=open; else echo fd3=closed; fi'],
  { encoding: 'utf8', cwd: fx, stdio: ['ignore', 'pipe', 'pipe', 'pipe'],
    env: { ...X2B_BASE_ENV, GATE_LIVE_RUN: '', GATE_SLOT_WAIT_RESULT: f3Join(fx, 'result.tsv') } });
  assert.match(r.stdout, /slot=unset/, r.stdout + r.stderr);
  assert.match(r.stdout, /fd3=closed/);
});
