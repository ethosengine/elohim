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
