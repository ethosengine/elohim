// X2b, the lander (commitment bafyreifrpnz4vtwfxncalprbzj35e6yvh4azgwmua2jpm2lrbyztmxy33y).
// gate-reads: device-epr-head (the F3 tests run this device's head epr; a gate running this file keys it)
// Rule for authors (finding 6, ruled 2026-12-06): the F3 tests assert this tree's JS with this
// device's head epr. A Rust rule they read lands first; the JS assertion of it lands after the
// devices' heads follow that epr, or every device on an older head goes red, rightly.
import { after as x2bAfter, test } from 'node:test';
import assert from 'node:assert/strict';
import { CARRY_ADMIT_TIMEOUT_MS, grantAdmission } from './gate-grant.mjs';
// The functional admission tests ask whether an admission is RIGHT, so they pass their own generous
// bound (grantAdmission's timeout, which is execRootRefusal's deadline) and never race real git work
// under parallel load. One test below exercises the production budget itself.
const X2B_ADMIT_TIMEOUT_MS = 60_000;
// A controlled signed carrier record for schema-dna, replayed through the normal
// reuse path (decideReuse -> reusableHit -> admitGreen -> grantAdmission -> execRootRefusal). The
// fixture borrows this device's object store and submodule stores (read only) under a throwaway
// repository whose own origin/dev is the pinned execution root E, so every git read is real.
import { cpSync as x2bCopy, readFileSync as x2bRead, mkdtempSync as x2bTmp, mkdirSync as x2bMkdir, rmSync as x2bRm, symlinkSync as x2bLink, writeFileSync as x2bWrite } from 'node:fs';
import { spawnSync as x2bSpawn } from 'node:child_process';
import { tmpdir as x2bTmpdir } from 'node:os';
import { dirname as x2bDirname, join as x2bJoin, resolve as x2bResolve } from 'node:path';
import { moduleStore } from './suite-inventory.mjs';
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

// Each lander is built once per run and copied for every test that asks for it: the build reads only
// this checkout and pinned commits, so it answers the same each time. A test owns the copy it changes.
const x2bBuilt = new Map();
const x2bTemplates = [];
x2bAfter(() => { for (const root of x2bTemplates) x2bRm(root, { recursive: true, force: true }); });

function x2bLander(t, { modules = true, extra = [] } = {}) {
  const key = JSON.stringify([modules, extra]);
  if (!x2bBuilt.has(key)) x2bBuilt.set(key, x2bBuildLander({ modules, extra }));
  const built = x2bBuilt.get(key);
  const root = x2bTmp(x2bJoin(x2bTmpdir(), 'x2b-lander-'));
  t.after(() => x2bRm(root, { recursive: true, force: true }));
  // The module stores are links to this device's own; they are copied as the links they are.
  x2bCopy(built.root, root, { recursive: true, verbatimSymlinks: true });
  return { root, e: built.e };
}

function x2bBuildLander({ modules, extra }) {
  const root = x2bTmp(x2bJoin(x2bTmpdir(), 'x2b-lander-'));
  x2bTemplates.push(root);
  x2bGit(root, ['init', '-q', '-b', 'dev']);
  const common = x2bGit(X2B_SOURCE, ['rev-parse', '--path-format=absolute', '--git-common-dir']);
  x2bWrite(x2bJoin(root, '.git/objects/info/alternates'), x2bJoin(common, 'objects') + '\n');
  if (modules) {
    for (const line of x2bGit(root, ['ls-tree', '-r', X2B_BASE]).split('\n')) {
      const [meta, path] = line.split('\t');
      if (!meta?.startsWith('160000')) continue;
      const store = moduleStore(X2B_CHECKOUT, path, meta.split(' ')[2], X2B_BASE_ENV);
      if (!store) continue; // Optional modules can be absent. A required unreadable pin still refuses admission.
      const target = x2bJoin(root, '.git/modules', path);
      x2bMkdir(x2bDirname(target), { recursive: true });
      x2bLink(x2bGit(store, ['rev-parse', '--absolute-git-dir']), target);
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
  for (const path of [...new Set([declared, reader, ...pinned, ...governed, ...extra])]) {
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

/** One landing's reuse decision for a sibling's carried schema-dna green on `verdict`, executed at
 * `execRoot`. `timeout: null` asks under the production budget; `observe` sees every spawn first. */
function x2bLand(root, { verdict, execRoot, timeout = X2B_ADMIT_TIMEOUT_MS, observe = null }) {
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
    observe?.(bin, args, opts);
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
        ...(timeout === null ? {} : { timeout }),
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

test('X2b budget: an execution-root check that outruns the production admission budget fails closed and writes nothing', t => {
  assert.equal(x2bMissing, null, x2bMissing);
  assert.equal(CARRY_ADMIT_TIMEOUT_MS, 20_000);
  const { root, e: X2B_E } = x2bLander(t);
  // The verdict would be ADMITTED with time to spare (X2b (1)); only the budget differs.
  const verdict = x2bCommit(root, X2B_E, { 'genesis/docs/x2b-fixture-note.md': 'an ordinary candidate edit\n' }, 'candidate');
  const refs = () => x2bGit(root, ['for-each-ref', '--format=%(refname) %(objectname)']);
  const before = refs();
  // A controlled clock: frozen while grantAdmission sets its deadline and epr answers, then the
  // first read of the execution-root check spends the whole budget (a stub that exceeds it).
  let now = 1_000;
  t.mock.method(performance, 'now', () => now);
  let answered = false;
  const checks = [];
  const { decision, admission } = x2bLand(root, {
    verdict, execRoot: X2B_E, timeout: null,
    observe: (bin, args, opts) => {
      if (args[0] === 'flow' && args[2] === 'admit-verdict') { answered = true; return; }
      if (!answered) return;
      checks.push({ args: [bin, ...args], timeout: opts?.timeout, killSignal: opts?.killSignal });
      if (checks.length === 1) now += CARRY_ADMIT_TIMEOUT_MS + 1;
    },
  });
  // The first read ran under the whole production budget, killed hard at its end ...
  assert.equal(checks[0]?.timeout, CARRY_ADMIT_TIMEOUT_MS, JSON.stringify(checks));
  assert.equal(checks[0].killSignal, 'SIGKILL');
  // ... and once it was spent, no further child started.
  assert.equal(checks.length, 1, JSON.stringify(checks.map(c => c.args.join(' '))));
  assert.equal(admission.admit, false);
  assert.equal(admission.reason, 'exec-root-unverified');
  assert.equal(admission.detail, 'execution-root check unavailable: execution-root check timed out');
  assert.deepEqual(decision, { reuse: false, why: 'sibling green not admitted (exec-root-unverified)' });
  // No partial state: the lander's refs are untouched (the admission path is read-only).
  assert.equal(refs(), before);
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

// F3 finding 5 (item 1 review): a real cargo gate's expectation through the verdict consumer. E is
// the pinned base with this checkout's machinery, its root justfile and the eprfs manifest written
// over it; the lander's own execRootRefusal reads eprfs's recipe contract at E and at the verdict.
function x2bLandEprfs(root, { verdict, execRoot }) {
  const closure = 'x2b-eprfs-closure';
  const device = 'did:key:z6MkX2bFixtureCarrierDevice';
  const manifest = JSON.parse(x2bGit(root, ['show', `${execRoot}:elohim/eprfs/build-manifest.json`]));
  const project = { name: 'eprfs', ...manifest.gate.projects.eprfs };
  const record = {
    admit: false, reason: 'exec-root-unverified', checks: [],
    execRoot: { execRootCommit: execRoot, commit: verdict, project: 'eprfs', closure, device },
    grant: x2bRawCid('x2b grant'), clause: x2bRawCid('x2b clause'), asOf: '2026-12-03T10:00:00Z',
  };
  const spawn = (bin, args, opts) => {
    if (args[0] === 'peer' && args[1] === 'verdicts') {
      return { status: 0, stdout: JSON.stringify([{ device, project: 'eprfs', closure, commit: verdict, success: true }]) };
    }
    if (args[0] === 'flow' && args[1] === 'carry' && args[2] === 'admit-verdict') {
      return { status: 1, stdout: JSON.stringify(record), stderr: '' };
    }
    return x2bClean(bin, args, opts);
  };
  let admission = null;
  const decision = x2bDecideReuse(project, { key: closure, project: 'eprfs', rows: [], unverifiable: [], dirty: false },
    { mode: 'reuse', enabled: true, selfId: 'x2b-lander-self', selectorCheck: () => ({ ok: true }) },
    {
      root, env: { ...process.env, GATE_CARRY_ADMIT: 'on' }, spawn, carryAdmit: 'on',
      admitSibling: row => (admission = grantAdmission({
        root, project: 'eprfs', closure, commit: row.commit, device: row.device, env: process.env, epr: 'fixture-epr', spawn,
        timeout: X2B_ADMIT_TIMEOUT_MS,
      })),
    });
  return { decision, admission };
}

test('F3 finding 5: a carried eprfs verdict whose E is on dev and whose contract machinery matches is ADMITTED and reused', t => {
  assert.equal(x2bMissing, null, x2bMissing);
  const { root, e: X2B_E } = x2bLander(t, { extra: ['justfile', 'elohim/eprfs/build-manifest.json'] });
  const verdict = x2bCommit(root, X2B_E, { 'elohim/eprfs/epr-cli/src/x2b_fixture.rs': '// candidate source\n' }, 'candidate source');
  const { decision, admission } = x2bLandEprfs(root, { verdict, execRoot: X2B_E });
  assert.equal(admission.admit, true, admission.detail);
  assert.equal(admission.reason, 'exec-root');
  assert.equal(decision.reuse, true, decision.why);
  assert.equal(decision.independence, 'sibling');
});

test('F3 finding 5: a carried eprfs verdict whose contract script or cargo lookup differs from E is refused', t => {
  assert.equal(x2bMissing, null, x2bMissing);
  const { root, e: X2B_E } = x2bLander(t, { extra: ['justfile', 'elohim/eprfs/build-manifest.json'] });
  const script = 'genesis/orchestrator/gate-eprfs.sh';
  const changed = x2bCommit(root, X2B_E, { [script]: x2bGit(root, ['show', `${X2B_E}:${script}`]) + '\n# changed\n' }, 'changed script');
  const one = x2bLandEprfs(root, { verdict: changed, execRoot: X2B_E });
  assert.equal(one.admission.admit, false);
  assert.ok(one.admission.detail.includes(script), one.admission.detail);
  assert.equal(one.decision.reuse, false);
  const shadow = x2bCommit(root, X2B_E, { 'elohim/eprfs/.cargo/config.toml': '[build]\nrustc-wrapper = "x"\n' }, 'cargo shadow');
  const two = x2bLandEprfs(root, { verdict: shadow, execRoot: X2B_E });
  assert.equal(two.admission.admit, false);
  // The fence names it first: the committed shadow is a path the eprfs inventory observes.
  assert.match(two.admission.detail, /elohim\/eprfs\/\.cargo\/config\.toml/);
  assert.equal(two.decision.reuse, false);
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
const F3_SIGNER = 'f3'.repeat(32);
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
  // brit-build-ref, the publisher's evidence store: \`put\` appends its argv and keeps the note at
  // (step, commit), stamped now and signed by F3_SIGNER; \`get\` prints the note held there;
  // \`find\` prints the rows for an inputs hash; \`signer\` names F3_SIGNER.
  f3Write(f3Join(fx, 'bin/brit-build-ref.cjs'), `${F3_STORE_LOG}
const { existsSync, readFileSync, writeFileSync } = require('node:fs');
const at = flag => args[args.indexOf(flag) + 1];
const notesFile = log + '/build-notes.json';
const notes = existsSync(notesFile) ? JSON.parse(readFileSync(notesFile, 'utf8')) : {};
if (args.includes('signer')) { console.log(JSON.stringify({ agentId: '${F3_SIGNER}' })); process.exit(0); }
if (args.includes('put')) {
  appendFileSync(log + '/puts.jsonl', JSON.stringify(args) + '\\n');
  notes[at('--step') + ' ' + at('--commit')] = {
    epoch: Number(process.env.BRIT_BUILD_EPOCH), scheme: 0, key: [1], sig: [2], commit: at('--commit'), stepName: at('--step'),
    inputsHash: at('--inputs-hash'), success: at('--success') === 'true',
    builtAt: new Date().toISOString(), agentId: '${F3_SIGNER}', durationMs: Number(at('--duration-ms')) };
  writeFileSync(notesFile, JSON.stringify(notes));
  console.log('bafkreif3fixtureput'); process.exit(0);
}
if (args.includes('get')) { const node = notes[at('--step') + ' ' + at('--commit')]; if (node) console.log(JSON.stringify(node)); process.exit(0); }
if (args.includes('find')) {
  console.log(JSON.stringify(Object.entries(notes).filter(([k, n]) => k.split(' ')[0] === at('--step') && n.inputsHash === at('--inputs-hash'))
    .map(([k, attestation]) => ({ commit: k.split(' ')[1], attestation }))));
  process.exit(0);
}
process.exit(1);
`);
  f3Write(f3Join(fx, 'bin/brit-build-ref'), `#!/bin/sh\nexec "${process.execPath}" "${f3Join(fx, 'bin/brit-build-ref.cjs')}" "$@"\n`, { mode: 0o755 });
  // The device head epr (EPR_STORE): device standing, a note help that knows --dated-by, and notes appended.
  f3Write(f3Join(fx, 'bin/epr.cjs'), `${F3_STORE_LOG}
if (args[0] === 'peer' && args[1] === 'leases') { console.log(JSON.stringify({ standing: process.env.F3_STANDING || 'device' })); process.exit(0); }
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

/** The gate's repository, brit and recipe answers; `recipeExit` is the recipe's exit status, `dirtyAfter` the dirt the checkout shows once it ran. */
function f3GateSpawn(f, { recipeExit = 0, calls = [], clock = null, dirtyAfter = '' } = {}) {
  let ran = false;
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
    if (command === 'git' && args[0] === 'status') return ok(ran ? dirtyAfter : '');
    if (command === 'bash') {
      ran = true;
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
function f3Gate(f, { carried = true, recipeExit = 0, calls = [], dirtyAfter = '' } = {}) {
  let output = '';
  const clock = { ns: 0n };
  const status = f3RunProject(F3_GATE_PROJECT, false, false, {
    clock: () => clock.ns,
    root: f3Join(f.fx, 'repo'),
    env: { ...f.env, ...(carried ? { GATE_RUN_KIND: 'carried' } : {}) },
    spawn: f3GateSpawn(f, { recipeExit, calls, clock, dirtyAfter }), tap: false, inputsPolicy: { cls: { britArgs: [] } },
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
function f3Settle(f, { closure, code, endChanged = null, commit = F3_HEAD, project = 'schema-dna', trusted = X2B_CHECKOUT,
  candidate = X2B_CHECKOUT, env = f.env }) {
  const program = 'import json, runpy, sys\nW = runpy.run_path(sys.argv[1])\na = json.loads(sys.argv[2])\n'
    + 'print(json.dumps(W["settle_carried_stage"](a["trusted"], a["candidate"], a["stage"], a["project"], a["commit"], a["closure"], a["code"], a["end"], a["env"])))';
  const r = f3Spawn('python3', ['-I', '-c', program, F3_WATCHER, JSON.stringify({
    trusted, candidate, stage: f.stage, project, commit, closure, code, end: endChanged, env,
  })], { encoding: 'utf8', env, maxBuffer: 1 << 24 });
  assert.equal(r.status, 0, r.stderr);
  const [kind, detail] = JSON.parse(r.stdout.trim().split('\n').pop());
  return { kind, detail };
}

/** The lander's decision for this closure, its sibling verdicts read from the notes the fixture's epr took. */
/** `own`: the lander's own evidence rows for this closure (its brit-build-ref \`find\`). */
function f3Land(f, closure, carryAdmit, { own = [] } = {}) {
  const spawn = (command, args, opts) => {
    if (command === f.env.BRIT_BUILD_REF_BIN && args[3] === 'find') return { status: 0, stdout: JSON.stringify(own), stderr: '' };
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

/** The signed build note a crossing verdict carries, decoded, or null. */
function f3Note(note) {
  const slot = note.find(arg => typeof arg === 'string' && arg.startsWith('buildNote='));
  return slot ? JSON.parse(Buffer.from(slot.slice('buildNote='.length), 'base64url').toString('utf8')) : null;
}

test('F3: a carried run whose tree changed under it, or whose stage does not say, crosses without its signed note', t => {
  for (const change of [stage => { stage.changed = '1 declared input path changed during the run, first fixture/x'; }, stage => { delete stage.changed; }]) {
    const f = f3Fixture(t);
    assert.equal(f3Gate(f).status, 0);
    const stage = JSON.parse(f3Read(f.stage, 'utf8'));
    assert.equal(stage.changed, null, 'the run staged its own check');
    change(stage);
    f3Write(f.stage, JSON.stringify(stage));
    const settled = f3Settle(f, { closure: f3Closure(f), code: 0 });
    assert.equal(settled.kind, 'published', settled.detail);
    assert.equal(f.notes().length, 1, 'the plain verdict still crosses');
    assert.equal(f3Note(f.notes()[0]), null);
  }
});

test('F3: a carried run sees its own inputs change under it, and stages the reason that withholds the note', t => {
  const f = f3Fixture(t);
  assert.equal(f3Gate(f, { dirtyAfter: ' M fixture/x\n' }).status, 0);
  assert.equal(JSON.parse(f3Read(f.stage, 'utf8')).changed, '1 declared input path changed during the run, first fixture/x');
  const settled = f3Settle(f, { closure: f3Closure(f), code: 0 });
  assert.equal(settled.kind, 'published', settled.detail);
  assert.equal(f.notes().length, 1, 'the plain verdict still crosses');
  assert.equal(f3Note(f.notes()[0]), null);
});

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
  assert.equal(f3Note(f.notes()[0])?.body.inputsHash, closure, 'a carried verdict crosses its own signed note');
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
      '--root', X2B_CHECKOUT, '--candidate', X2B_CHECKOUT, '--project', 'schema-dna', '--commit', F3_HEAD, '--closure', 'e'.repeat(64), '--exit', '0'],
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

// ---------------------------------------------------------------- F3: the staged-verdict review
// Findings 1 to 4 of receipts/f3-staged-verdict-review.md, through the production paths: the real
// watcher's settle_carried_stage and carrier-record writer, the real publisher CLI, the real
// native source check, the device's head epr for the carry claim, the record and admission, and
// the lander's decideReuse.
import { cpSync as f3Copy, readdirSync as f3List, rmSync as f3Rm, statSync as f3Stat } from 'node:fs';
import { nativeGateKey as f3NativeKey } from './gate-source-state.mjs';
import { loadGateRegistry as f3Registry } from './pipeline-registry.mjs';
import { deviceHead as f3DeviceHead } from './device-epr.mjs';

const F3_TOOLCHAIN = '1.100.0';
// The native source state reads the eprfs closure through cargo, so a gate's environment carries
// the device's cargo and rustup homes (and HOME); without them it reads the whole tree as dirty.
const F3_DEVICE_ENV = Object.fromEntries(['HOME', 'CARGO_HOME', 'RUSTUP_HOME']
  .filter(name => X2B_BASE_ENV[name]).map(name => [name, X2B_BASE_ENV[name]]));
const F3_COMMON = x2bGit(X2B_CHECKOUT, ['rev-parse', '--path-format=absolute', '--git-common-dir'], { env: X2B_BASE_ENV });

/** This device's head epr; not a skip: a device without one fails, naming why. */
function f3HeadEpr() {
  try {
    return f3DeviceHead({ env: X2B_BASE_ENV });
  } catch (error) {
    assert.fail(`this device's head epr could not be read (${error.message}); the review tests run the real one`);
  }
}

/**
 * A test of this tree's code with this device's head epr. Those two are the pair that runs, so the
 * gates running this file key the head epr's CID (gate-evidence deviceEprRow, finding 6, ruled
 * 2026-12-06), and a failure names the epr it ran and the cure.
 */
function f3EprTest(name, body) {
  test(name, async t => {
    let head = null;
    // The cure names what ran. A subtest's failure resolves its await, so it is named in the subtest.
    const cure = error => {
      let commit = 'unknown';
      try { commit = JSON.parse(x2bRead(f3Join(head.store, 'current.json'), 'utf8')).commit || commit; } catch { /* named unknown */ }
      error.message += head
        ? `\n  device head epr ${head.cid} was built at ${commit}; if that predates the rule asserted here, `
          + 'follow epr from a clean worktree at dev and run this gate again'
        : '\n  the device head epr did not resolve; follow epr from a clean worktree at dev and run this gate again';
      return error;
    };
    const named = new Proxy(t, {
      get(target, key) {
        if (key !== 'test') { const v = Reflect.get(target, key, target); return typeof v === 'function' ? v.bind(target) : v; }
        return (subName, ...rest) => {
          const fn = rest.pop();
          return target.test(subName, ...rest, async (...args) => { try { return await fn(...args); } catch (error) { throw cure(error); } });
        };
      },
    });
    try {
      head = f3HeadEpr();
      await body(named, head);
    } catch (error) {
      throw cure(error);
    }
  });
}

/**
 * E, the trusted checkout: a scratch repository that reads this device's objects (read only, by
 * alternates) and holds a copy of this checkout's orchestrator (the bytes under test) and the
 * eprfs manifest, so E's own gate-runner runs from E. Its HEAD is not the carried commit, so a
 * check that read E's tested source would fail.
 */
function f3ExecRoot(fx, files = {}) {
  const e = f3Join(fx, 'exec-root');
  f3Mkdir(e, { recursive: true });
  x2bGit(e, ['init', '-q']);
  f3Write(f3Join(e, '.git/objects/info/alternates'), `${f3Join(F3_COMMON, 'objects')}\n`);
  for (const [path, text] of Object.entries(files)) {
    f3Mkdir(x2bDirname(f3Join(e, path)), { recursive: true });
    f3Write(f3Join(e, path), text);
  }
  f3Write(f3Join(e, 'README.md'), 'exec root\n');
  x2bGit(e, ['add', '-A']);
  x2bGit(e, ['commit', '-q', '-m', 'exec root']);
  f3Copy(f3Join(X2B_CHECKOUT, 'genesis/orchestrator'), f3Join(e, 'genesis/orchestrator'), { recursive: true, verbatimSymlinks: true });
  // The checkout's top-level files (the orchestrator reads some at load), and its packages, which
  // node resolves from E's own node_modules.
  for (const name of f3List(X2B_CHECKOUT)) {
    if (name !== '.git' && f3Stat(f3Join(X2B_CHECKOUT, name)).isFile()) f3Copy(f3Join(X2B_CHECKOUT, name), f3Join(e, name));
  }
  x2bLink(f3Join(X2B_CHECKOUT, 'node_modules'), f3Join(e, 'node_modules'));
  f3Mkdir(f3Join(e, 'elohim/eprfs'), { recursive: true });
  f3Copy(f3Join(X2B_CHECKOUT, 'elohim/eprfs/build-manifest.json'), f3Join(e, 'elohim/eprfs/build-manifest.json'));
  assert.notEqual(x2bGit(e, ['rev-parse', 'HEAD']), F3_HEAD);
  return e;
}

/** The stage a carried eprfs gate in C writes: its native key read from C at the carried commit. */
function f3NativeStage(f, env, closure, success) {
  const project = f3Registry(X2B_CHECKOUT).get('eprfs');
  const nativeKey = f3NativeKey(project, {
    root: X2B_CHECKOUT, env, toolchain: F3_TOOLCHAIN, commit: F3_HEAD,
  });
  assert.ok(nativeKey, 'the eprfs closure is clean at this checkout\'s HEAD (commit or stash closure edits first)');
  assert.equal(writeCarryStage(f.stage, {
    outcome: 'verdict', project: 'eprfs', commit: F3_HEAD, closure, success, seconds: 5, cost: null, jobs: '1',
    dirty: false, nativeKey, cargoEnv: { RUSTUP_TOOLCHAIN: F3_TOOLCHAIN, CARGO_BUILD_JOBS: '1' }, endedAt: new Date().toISOString(),
  }), null);
}

const f3Fields = put => ({ success: put[put.indexOf('--success') + 1], inputs: put[put.indexOf('--inputs-hash') + 1] });
const f3Slots = note => Object.fromEntries(note.flatMap((arg, i) => (arg === '--env' ? [note[i + 1].split(/=(.*)/s).slice(0, 2)] : [])));

f3EprTest('F3 review (1): a native gate carried in C, with E elsewhere, publishes from E\'s program and checks C\'s tested source', async (t, head) => {
  for (const success of [true, false]) {
    await t.test(success ? 'green' : 'red', t2 => {
      const f = f3Fixture(t2);
      const e = f3ExecRoot(f.fx);
      const env = { ...f.env, ...F3_DEVICE_ENV, EPR_BIN: head.path };
      const closure = 'c3'.repeat(32);
      f3NativeStage(f, env, closure, success);
      // The check reads the checkout it is named: E's HEAD is not the carried commit, so naming E
      // as the tested source (the behaviour the review found) records nothing.
      const wrong = f3Spawn(process.execPath, [f3Join(e, 'genesis/orchestrator/gate-runner.mjs'), '--publish-carried', f.stage,
        '--root', e, '--candidate', e, '--project', 'eprfs', '--commit', F3_HEAD, '--closure', closure, '--exit', success ? '0' : '1'],
      { encoding: 'utf8', env, cwd: e });
      assert.equal(wrong.status, 1, wrong.stdout + wrong.stderr);
      assert.match(wrong.stdout, /not recorded \(source closure dirty, changed, or unavailable after gate\)/);
      assert.deepEqual([f.puts(), f.notes()], [[], []]);
      // The watcher names C, its worktree, as the candidate: the same stage is published.
      const settled = f3Settle(f, { closure, code: success ? 0 : 1, project: 'eprfs', trusted: e, candidate: X2B_CHECKOUT, env });
      assert.equal(settled.kind, 'published', settled.detail);
      const [put] = f.puts();
      assert.equal(f.puts().length, 1);
      assert.deepEqual(f3Fields(put), { success: String(success), inputs: closure });
      assert.equal(put[put.indexOf('--repo') + 1], e, 'the evidence store is E\'s');
      assert.equal(f3Slots(f.notes()[0]).success, String(success));
    });
  }
});

test('a carried verdict keeps its execution id on publication and replay', t => {
  const f = f3Fixture(t);
  const closure = f3Closure(f);
  const runs = [];
  for (const code of [1, 0, 1]) {
    if (runs.length) f3Rm(f.stage);
    assert.equal(f3Gate(f, { recipeExit: code }).status, code);
    const { runId } = JSON.parse(f3Read(f.stage, 'utf8'));
    assert.match(runId, /^[a-f0-9]{32}$/);
    runs.push(runId);
    const settled = f3Settle(f, { closure, code });
    assert.equal(settled.kind, 'published', settled.detail);
    assert.equal(f3Slots(f.notes().at(-1)).runId, runId);
  }
  assert.equal(new Set(runs).size, 3);
  assert.equal(f3Settle(f, { closure, code: 1 }).kind, 'published');
  assert.deepEqual(f.notes().map(note => f3Slots(note).runId), [...runs, runs[2]]);
});

test('F3 review (2): a carried red over this device\'s earlier green still crosses as a red, and no lander reuses either', t => {
  const f = f3Fixture(t);
  assert.equal(f3Gate(f).status, 0);
  const closure = f3Closure(f);
  assert.equal(f3Settle(f, { closure, code: 0 }).kind, 'published');
  f3Rm(f.stage);
  assert.equal(f3Gate(f, { recipeExit: 1 }).status, 1);
  const settled = f3Settle(f, { closure, code: 1 });
  assert.equal(settled.kind, 'published', settled.detail);
  assert.match(settled.detail, /the store kept an earlier green for closure .*this carried red crossed as a red verdict/);
  assert.equal(f.puts().length, 1, 'the store keeps its green (ordinary semantics, unchanged)');
  assert.deepEqual(f.notes().map(note => f3Slots(note).success), ['true', 'false']);
  assert.deepEqual(f.notes().map(note => f3Note(note)?.body.success ?? null), [true, null], 'the red never carries the kept green\'s note');
  for (const mode of F3_MODES) assert.deepEqual(f3Land(f, closure, mode), { reuse: false, why: 'sibling verdict is red' }, mode);
});

test('F3 review (2): a carried red the store did not keep and that cannot cross is no success', t => {
  const f = f3Fixture(t);
  assert.equal(f3Gate(f).status, 0);
  const closure = f3Closure(f);
  assert.equal(f3Settle(f, { closure, code: 0 }).kind, 'published');
  f3Rm(f.stage);
  assert.equal(f3Gate(f, { recipeExit: 1 }).status, 1);
  const settled = f3Settle(f, { closure, code: 1, env: { ...f.env, F3_STANDING: 'none' } });
  assert.equal(settled.kind, 'unpublished', settled.detail);
  assert.match(settled.detail, /the carried red did not cross; it is unpublished/);
});

test('F3 review (2): a carried green after a carried red: the green is recorded and the red still refuses reuse', t => {
  const f = f3Fixture(t);
  assert.equal(f3Gate(f, { recipeExit: 1 }).status, 1);
  const closure = f3Closure(f);
  assert.equal(f3Settle(f, { closure, code: 1 }).kind, 'published');
  f3Rm(f.stage);
  assert.equal(f3Gate(f).status, 0);
  assert.equal(f3Settle(f, { closure, code: 0 }).kind, 'published');
  assert.deepEqual(f.puts().map(put => f3Fields(put).success), ['false', 'true']);
  assert.deepEqual(f.notes().map(note => f3Slots(note).success), ['false', 'true']);
  for (const mode of F3_MODES) assert.deepEqual(f3Land(f, closure, mode), { reuse: false, why: 'sibling verdict is red' }, mode);
});

test('F3 review (4): the lander\'s own evidence beside a published carried verdict', async t => {
  const own = (closure, success) => [{
    commit: F3_HEAD,
    attestation: { epoch: 3, scheme: 0, key: [1], sig: [2], commit: F3_HEAD, inputsHash: closure, success, agentId: 'f3-lander-self', builtAt: '2026-12-04T10:00:00Z',
      outputCid: [0x12, 0x20, ...Array(32).fill(7)] },
  }];
  await t.test('an own green and a carried red: the red refuses', t2 => {
    const f = f3Fixture(t2);
    assert.equal(f3Gate(f, { recipeExit: 1 }).status, 1);
    const closure = f3Closure(f);
    assert.equal(f3Settle(f, { closure, code: 1 }).kind, 'published');
    for (const mode of F3_MODES) {
      assert.deepEqual(f3Land(f, closure, mode, { own: own(closure, true) }), { reuse: false, why: 'sibling verdict is red' }, mode);
    }
  });
  await t.test('an own red and a carried green: the own red refuses', t2 => {
    const f = f3Fixture(t2);
    assert.equal(f3Gate(f).status, 0);
    const closure = f3Closure(f);
    assert.equal(f3Settle(f, { closure, code: 0 }).kind, 'published');
    for (const mode of F3_MODES) {
      assert.deepEqual(f3Land(f, closure, mode, { own: own(closure, false) }), { reuse: false, why: 'local attestation is red' }, mode);
    }
  });
  await t.test('an own green and a carried green: the lander reuses its own', t2 => {
    const f = f3Fixture(t2);
    assert.equal(f3Gate(f).status, 0);
    const closure = f3Closure(f);
    assert.equal(f3Settle(f, { closure, code: 0 }).kind, 'published');
    for (const mode of F3_MODES) {
      const decision = f3Land(f, closure, mode, { own: own(closure, true) });
      assert.equal(decision.reuse, true, `${mode}: ${decision.why}`);
      assert.equal(decision.independence, undefined, 'its own row, not the sibling\'s');
    }
  });
});

// The covenant suite's brit contract stand-in (elohim/eprfs/epr-cli/tests/flow_carry_admit.rs
// BRIT_STUB), with a build-note store for the publisher beside it, and its berth stand-in.
const F3_BRIT_STUB = `#!/usr/bin/env python3
import base64, datetime, hashlib, json, os, sys

args = sys.argv[1:]
if args and args[0] == "--repo":
    args = args[2:]
agent_id = os.environ.get("COVENANT_STUB_AGENT_ID", "11" * 32)
if args == ["signer", "--json"]:
    print(json.dumps({"agentId": agent_id}))
    sys.exit(0)
if args and args[0] == "build":
    opts, k = {}, 2
    while k < len(args):
        opts[args[k][2:]] = args[k + 1]
        k += 2
    path = os.path.join(os.environ["COVENANT_STUB_STORE"], "build.json")
    try:
        notes = json.load(open(path))
    except FileNotFoundError:
        notes = {}
    if args[1] == "put":
        now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%fZ")
        notes[opts["step"] + " " + opts["commit"]] = {
            "epoch": int(os.environ["BRIT_BUILD_EPOCH"]), "commit": opts["commit"],
            "scheme": 0, "key": [1], "sig": [2],
            "inputsHash": opts["inputs-hash"], "success": opts["success"] == "true", "builtAt": now,
            "agentId": agent_id, "durationMs": int(opts["duration-ms"])}
        os.makedirs(os.path.dirname(path), exist_ok=True)
        json.dump(notes, open(path, "w"))
        print(json.dumps({"attestationId": "bafyf3put" + str(len(notes)), "agentId": agent_id}))
    elif args[1] == "get":
        node = notes.get(opts["step"] + " " + opts["commit"])
        if node:
            print(json.dumps(node))
    else:
        sys.exit(2)
    sys.exit(0)
assert args[0] == "covenant", args
verb, rest = args[1], args[2:]
opts, k = {}, 0
while k < len(rest):
    if rest[k] == "--output-json":
        opts["output-json"] = True
        k += 1
    else:
        opts[rest[k][2:]] = rest[k + 1]
        k += 2
store = os.environ["COVENANT_STUB_STORE"]
os.makedirs(store, exist_ok=True)

def path(session):
    return os.path.join(store, session + ".json")

def load(session):
    try:
        return json.load(open(path(session)))
    except FileNotFoundError:
        return []

if verb == "put":
    rows = load(opts["session"])
    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f+00:00")
    clause = {
        "kind": opts["kind"], "session": opts["session"], "party": opts["party"],
        "quote": opts["quote"], "payload": json.loads(opts.get("payload-json", "{}")),
        "validFrom": now, "validUntil": opts.get("valid-until"), "supersedes": None,
        "agentId": agent_id, "signature": "00",
    }
    digest = hashlib.sha256((json.dumps(clause, sort_keys=True) + str(len(rows))).encode()).digest()
    cid = "b" + base64.b32encode(bytes([1, 0x55, 0x12, 0x20]) + digest).decode().lower().rstrip("=")
    rows.append({"cid": cid, "clause": clause})
    json.dump(rows, open(path(opts["session"]), "w"))
    print(json.dumps({"cid": cid, "clause": clause}) if opts.get("output-json") else cid)
elif verb == "list":
    if "kind" in opts:
        rows = []
        for name in os.listdir(store):
            if not name.endswith(".json") or name == "build.json":
                continue
            rows.extend(row for row in load(name[:-5]) if row["clause"]["kind"] == opts["kind"])
        print(json.dumps(rows))
    else:
        print(json.dumps(load(opts["session"])))
elif verb == "show":
    for name in os.listdir(store):
        if name == "build.json":
            continue
        for row in json.load(open(os.path.join(store, name))):
            if row["cid"] == opts["cid"]:
                print(json.dumps(row))
                sys.exit(0)
    print("no covenant clause with cid " + opts["cid"], file=sys.stderr)
    sys.exit(1)
else:
    sys.exit(2)
`;
const F3_BERTH_STUB = `#!/usr/bin/env python3
# status-json@1
import json, sys

if sys.argv[1:] == ["--version"]:
    print("berth stand-in")
    sys.exit(0)
assert sys.argv[1:] == ["status", "--json"], sys.argv
print(json.dumps({"moorings": [{
    "session": "covenant-session", "runtime": "claude-code", "model": "fixture",
    "task": "grant fixture", "writes": [], "seenS": 0,
}], "siblings": [], "devices": [], "unavailable": []}))
`;

/**
 * A scratch device: E holds this repository's collective and measures, the device key, a grant
 * recorded by the steward this device stands for, and a carry claim on a posted miss, all written
 * by this device's head epr. Returns what the carrier needs.
 */
function f3Device(t, epr) {
  const fx = x2bTmp(x2bJoin(x2bTmpdir(), 'f3-device-'));
  t.after(() => x2bRm(fx, { recursive: true, force: true }));
  const e = f3ExecRoot(fx, {
    '.epr-meta/repository.yaml': 'version: 1\nagent: repo:ethosengine/elohim\n',
    '.epr-meta/collective.json': f3Read(f3Join(X2B_CHECKOUT, '.epr-meta/collective.json'), 'utf8'),
    '.eprfs/status/affiliations.jsonl': f3Read(f3Join(X2B_CHECKOUT, '.eprfs/status/affiliations.jsonl'), 'utf8'),
    '.claude/epr-meta/measures.yaml': f3Read(f3Join(X2B_CHECKOUT, '.claude/epr-meta/measures.yaml'), 'utf8'),
  });
  for (const [name, text] of [['brit-build-ref', F3_BRIT_STUB], ['berth', F3_BERTH_STUB]]) {
    f3Mkdir(f3Join(fx, 'tools'), { recursive: true });
    f3Write(f3Join(fx, 'tools', name), text, { mode: 0o755 });
  }
  f3Mkdir(f3Join(fx, 'stage'), { mode: 0o700 });
  // The device's head epr, as a bin store the publisher resolves: the real binary for every call
  // but the standing read, which says this scratch device stands (a peer household is not built
  // here). The verdict it then writes is the real \`epr flow note\` that emitGateVerdict builds.
  f3Mkdir(f3Join(fx, 'bin-store/epr/current'), { recursive: true });
  f3Write(f3Join(fx, 'bin-store/epr/current/epr'), `#!/bin/sh
if [ "$1" = peer ] && [ "$2" = leases ]; then echo '{"standing":"device"}'; exit 0; fi
exec "${epr.path}" "$@"
`, { mode: 0o755 });
  const config = f3Join(fx, 'config');
  const env = {
    PATH: X2B_BASE_ENV.PATH, ...F3_DEVICE_ENV, EPR_STORE: f3Join(fx, 'bin-store/epr'), EPR_BIN: epr.path,
    BRIT_BUILD_REF_BIN: f3Join(fx, 'tools/brit-build-ref'), COVENANT_STUB_STORE: f3Join(fx, 'tools/store'),
    BERTH_BIN: f3Join(fx, 'tools/berth'), XDG_CONFIG_HOME: config, XDG_CACHE_HOME: f3Join(fx, 'cache'),
    ELOHIM_DEVICE_KEY_FILE: f3Join(config, 'elohim/device/ed25519.seed'),
    GATE_TASK: 'off', GATE_GRADE: 'off', GATE_READING: 'off',
  };
  const run = args => {
    const r = f3Spawn(epr.path, args, { cwd: e, env, encoding: 'utf8' });
    assert.equal(r.status, 0, `epr ${args.slice(0, 3).join(' ')}: ${r.stdout}${r.stderr}`);
    try { return JSON.parse(r.stdout); } catch { return r.stdout; }
  };
  const session = 'covenant-session';
  run(['actor', 'claim', '--as', 'human:matthew', '--session', session, '--root', e]);
  run(['covenant', 'record', '--repo', e, '--session', session, '--kind', 'affirmsStewardOfRecord',
    '--party', 'human:matthew', '--quote', 'yes, I stand', '--json']);
  const grant = run(['covenant', 'record', '--repo', e, '--session', session, '--kind', 'grantsCarry', '--party', 'human:matthew',
    '--quote', 'carry my self branches', '--valid-until', new Date(Date.now() + 3_600_000).toISOString().replace(/\.\d{3}Z$/, 'Z'),
    '--project', 'eprfs', '--ref', 'self/*', '--json']);
  const device = grant.clause.payload.runner;
  f3Mkdir(f3Join(config, 'elohim/device/sessions'), { recursive: true });
  f3Write(f3Join(config, `elohim/device/sessions/${session}.json`), JSON.stringify({
    generation: 1, predecessor: null,
    identity: { runtime: 'claude-code', session, ownerPid: null, ownerStartTime: null, source: 'runtimeAncestor' },
    ownerPidNamespace: null, ownerBootId: null, device, steward: 'human:matthew', model: 'fixture', repository: e,
    berthStore: null, openedAt: new Date().toISOString(), closedAt: null, covenantSeal: null, witness: null,
    ownerHolder: null, releaseReceipt: null, retirement: null,
  }));
  f3Write(f3Join(config, 'elohim/device/sessions/.lock'), '');
  run(['actor', 'witness', '--subject', 'human:matthew', '--as', 'agent:orchestrator@claude-opus-5-5', '--session', 's1',
    '--basis', 'operator of this stewarded device; present in this session', '--json', '--root', e]);
  run(['actor', 'current', '--device', '--json', '--root', e]); // the first verified read pins the roster root
  return { fx, e, env, run, grant: grant.commitment, device, stage: f3Join(fx, 'stage', 'verdict.json') };
}

// The device can opt into peer-first source material. Both ends of a carried stage
// must evaluate the same fixture-selected mode, even when the host exports another.
function checkCarrierRecord(t, epr, peerFirst) {
  const d = f3Device(t, epr);
  if (peerFirst) d.env.EPR_FOLLOW_SIBLING = '1';
  const closure = 'c4'.repeat(32);
  const execRoot = x2bGit(d.e, ['rev-parse', 'HEAD']);
  const tree = x2bGit(X2B_CHECKOUT, ['rev-parse', `${F3_HEAD}^{tree}`], { env: X2B_BASE_ENV });
  const intent = d.run(['flow', 'intend', '--change', `I${F3_HEAD}`, '--tree', tree, '--base', execRoot, '--class', 'low',
    '--closure', `eprfs=${closure}`, '--root', d.e, '--json']).intent;
  const miss = d.run(['flow', 'intend', '--misses', intent, '--commit', F3_HEAD, '--ref', 'refs/heads/self/f3',
    '--miss', `eprfs=${closure}`, '--wait-until', String(Math.floor(Date.now() / 1000) + 3600), '--root', d.e, '--json']).event;
  const claim = d.run(['flow', 'intend', '--carry', intent, '--project', 'eprfs', '--closure', closure, '--miss', miss,
    '--valid-for', '900', '--grant', d.grant, '--exec-root', execRoot, '--json', '--root', d.e]).commitment;
  f3NativeStage(d, d.env, closure, true);
  // The carrier's own order (held-tool-watch _carried_gate): the gate's exit, the settlement, then
  // the record, stamped with the settlement's end.
  const program = `import json, runpy, sys, time
W = runpy.run_path(sys.argv[1])
a = json.loads(sys.argv[2])
gate_exit = W["_carrier_exit_time"]()
time.sleep(1.1)
settled = W["settle_carried_stage"](a["e"], a["c"], a["stage"], "eprfs", a["commit"], a["closure"], 0, None, a["env"],
                                    carry=a["claim"], grant=a["grant"])
settled_at = W["_carrier_exit_time"]()
args = (a["epr"], a["e"], a["claim"], "eprfs", a["closure"], a["commit"], 0)
early = W["_write_carrier_record"](*args, gate_exit, None, W["run_command"], a["execRoot"], grant=a["grant"], trusted_root=a["e"])
late = W["_write_carrier_record"](*args, settled_at, None, W["run_command"], a["execRoot"], grant=a["grant"], trusted_root=a["e"])
att = W["_carrier_attestation"](a["e"], "eprfs", a["commit"], W["run_command"])
print(json.dumps({"settled": settled, "gateExit": gate_exit, "settledAt": settled_at, "early": early, "late": late, "builtAt": att and att["builtAt"]}))`;
  const r = f3Spawn('python3', ['-I', '-c', program, F3_WATCHER, JSON.stringify({
    e: d.e, c: X2B_CHECKOUT, stage: d.stage, commit: F3_HEAD, closure, env: d.env, epr: epr.path, claim, grant: d.grant, execRoot,
  })], { encoding: 'utf8', env: d.env, cwd: d.e, maxBuffer: 1 << 24 });
  assert.equal(r.status, 0, r.stderr);
  const out = JSON.parse(r.stdout.trim().split('\n').pop());
  assert.deepEqual(out.settled[0], 'published', out.settled[1]);
  // The published attestation is dated after the gate's exit: a record stamped with that exit is
  // refused by the writer (the time contract the review found broken) ...
  assert.match(String(out.early), /builtAt is later than exitedAt/);
  // ... and one stamped with the settlement's end is written, and admission reads it.
  assert.equal(out.late, null);
  const answer = f3Spawn(epr.path, ['flow', 'carry', 'admit-verdict', '--project', 'eprfs', '--closure', closure, '--commit', F3_HEAD,
    '--own', '--json', '--root', d.e], { cwd: d.e, env: d.env, encoding: 'utf8' });
  const admitted = JSON.parse(answer.stdout);
  // Every native check passed: what is left is the execution root, which the lander verifies
  // against its own history (gate-grant.mjs execRootRefusal), judged as of the settlement's end.
  assert.equal(admitted.reason, 'exec-root-unverified', answer.stdout);
  assert.deepEqual(admitted.checks, [], answer.stdout);
  assert.equal(admitted.execRoot.execRootCommit, execRoot);
  // The verdict named its carry claim and grant, and admission held it to that claim's record.
  assert.equal(admitted.grant, d.grant, answer.stdout);
  assert.equal(Date.parse(admitted.asOf), Date.parse(out.settledAt), 'judged as of the settlement\'s end');
  assert.ok(Date.parse(out.settledAt) > Date.parse(out.gateExit));
  // The lander's own reading of that answer (gate-grant.mjs): E, this scratch commit, is in no
  // origin/dev history here, so the green is not admitted, for that reason and no other.
  const lander = grantAdmission({ root: d.e, project: 'eprfs', closure, commit: F3_HEAD, own: true, env: d.env, epr: epr.path,
    timeout: X2B_ADMIT_TIMEOUT_MS,
    spawn: (command, args, options) => f3Spawn(command, args, { ...options, env: d.env }) });
  assert.equal(lander.admit, false);
  assert.equal(lander.reason, 'exec-root-unverified', lander.detail);
  assert.match(lander.detail, /origin\/dev/);

  // Note (a), uniqueness in the settlement window: a second same-signer verdict for this closure
  // and commit, observed in the same second, that states no carry claim. It is refused beside
  // this claim's record (the unnamed-verdict binding; ruled 2026-12-06, kept refused). A verdict
  // naming another claim is refused too; that case is pinned alone in flow_carry_admit.rs
  // (a_verdict_naming_another_carry_claim_is_refused_by_the_claim_check_alone), since here this
  // refusal would mask it (Codex on B).
  const observedAt = new Date(out.builtAt).toISOString().replace(/\.\d{3}Z$/, 'Z');
  d.run(['flow', 'note', '--kind', 'observation', '--measure', 'gate-verdict@1', '--subject', '.',
    '--value', '1', '--reason', 'verdict', '--dated-by', F3_HEAD, '--env', 'project=eprfs', '--env', `closure=${closure}`,
    '--env', `commit=${F3_HEAD}`, '--env', 'success=true', '--env', 'seconds=1', '--env', `observedAt=${observedAt}`,
    '--root', d.e, '--json']);
  const unclaimed = JSON.parse(f3Spawn(epr.path, ['flow', 'carry', 'admit-verdict', '--project', 'eprfs', '--closure', closure,
    '--commit', F3_HEAD, '--own', '--json', '--root', d.e], { cwd: d.e, env: d.env, encoding: 'utf8' }).stdout);
  assert.equal(unclaimed.reason, 'carrier-record-mismatch', JSON.stringify(unclaimed));
  assert.ok(unclaimed.checks.some(check => /carry claim/.test(check)), JSON.stringify(unclaimed));
}

for (const peerFirst of [false, true]) {
  const mode = peerFirst ? 'peer-first' : 'default';
  f3EprTest(`F3 review (3, 4): the carrier record states the settlement's end, which the real writer and admission accept (${mode})`,
    (t, epr) => checkCarrierRecord(t, epr, peerFirst));
}
