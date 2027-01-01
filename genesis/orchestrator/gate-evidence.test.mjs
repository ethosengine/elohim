/**
 * Gate evidence by input closure — the gate asks "has THIS closure been built?" before it
 * pays the recipe, and records its own verdict after. Reuse is opt-in: local self-signed first,
 * then an admitted sibling verdict under the D5 fences.
 *
 * Run:
 *   node --test genesis/orchestrator/gate-evidence.test.mjs
 */
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, mkdirSync, writeFileSync, chmodSync, rmSync, readFileSync, existsSync, symlinkSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { dirname } from 'node:path';
import { fileURLToPath } from 'node:url';
import { steeringFiles } from './gate-evidence.mjs';
import {
  BUILD_EPOCH_ENV, BUILD_NOTE_EPOCHS, SIGNED_COMMIT_FIELD, WRITER_BUILD_EPOCH, britWriterEnv, newerNoteThan, noteEpoch,
  noteSignature, readBuildNote,
} from './scripts/brit-attest.mjs';
import { FENCE_SCOPE_TABLE, readDestinationFenceScope } from './gate-fence-scope.mjs';
import { closureOfDump } from './gate-recipe-key.mjs';
import { nativeGateState } from './gate-source-state.mjs';
import { COST_FIELDS, recordCycle } from './gate-cycle.mjs';
import { architectureLedgerPath, corpusCounts, corpusReceipt } from './gate-runner.mjs';
import {
  COMPILER_GATE_INPUTS,
  attestationStep,
  attestedOutputParses,
  buildNoteSlot,
  carryExecutionEnv,
  changedDuringRun,
  computedBinding,
  ownDerivation,
  emitGateUse,
  typedCandidate,
  heldDerivation,
  closureKey,
  describeEvidence,
  deviceRoot,
  dirtyPaths,
  GATE_EXHAUST,
  answeredReds,
  emitGateVerdict,
  findEvidence,
  gateEvidence,
  gateKeyMaterial,
  gateReuseWithheldReason,
  noKeyLine,
  isHabitAtom,
  isSiblingGovernancePath,
  manifestBlob,
  patternDigest,
  projectTree,
  readDirectories,
  readPathOid,
  recordEvidence,
  reusableHit,
  resolveBin,
  selfAgentId,
  siblingGovernanceChange,
  clearSiblingGovernanceCache,
  clearMisplacedSaid,
  SIBLING_READ_MAX_BUFFER,
  siblingVerdicts,
  signerIdentity,
  stepFingerprints,
  deviceEprRow,
} from './gate-evidence.mjs';
import { DEVICE_EPR_MARKER } from './gate-input-audit.mjs';

/**
 * A bin store with a fake epr head under `root`, for tests that run device acts (finding 6, 2026-12-06):
 * a test in the named suite gives device acts a fixture store, so no read of this device's head happens.
 */
function fixtureBinStore(root) {
  const store = join(root, 'fixture-bin-store');
  const cid = 'bafyreifixturehead';
  mkdirSync(join(store, 'epr', cid), { recursive: true });
  writeFileSync(join(store, 'epr', cid, 'epr'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
  writeFileSync(join(store, 'epr', 'current.json'), JSON.stringify({ cid }));
  return store;
}
import { clearAdmitShadowBudget } from './gate-grant.mjs';

const project = {
  name: 'elohim-storage',
  dir: 'elohim/elohim-storage',
  pipeline: 'elohim-edge',
  steps: ['cargo-build-storage'],
  manifestPath: 'elohim/holochain/build-manifest.json',
  run: { kind: 'just', recipe: 'gate', cargo: { workspace: 'elohim', profile: 'dev', rustflags: '--cfg getrandom_backend="custom"' } },
};

/** A spawn double keyed by the first argv tokens; records every call. */
function fakeSpawn(table) {
  const calls = [];
  const spawn = (bin, args, opts) => {
    calls.push({ bin, args, opts });
    for (const [match, reply] of table) {
      if (match(bin, args)) return typeof reply === 'function' ? reply(bin, args) : reply;
    }
    // The device-epr reader scan (finding 6) finds no reader unless a table says otherwise.
    if (bin === 'git' && args[0] === 'grep' && args.includes(DEVICE_EPR_MARKER)) return { status: 1, stdout: '', stderr: '' };
    // No replaced commits unless a table says otherwise.
    if (bin === 'git' && args[0] === 'for-each-ref') return { status: 0, stdout: '', stderr: '' };
    return { status: 127, stdout: '', stderr: `no reply for ${bin} ${args.join(' ')}` };
  };
  return { spawn, calls };
}

const fingerprintReply = (fp) => (_bin, args) => ({
  status: 0,
  stdout: JSON.stringify({ manifest: args[2], commit: args[6], fingerprints: [{ pipeline: 'elohim-edge', step: args[4], fingerprint: fp, input_count: 3 }] }),
  stderr: '',
});
const isFingerprint = (bin, args) => bin.endsWith('brit') && args[0] === 'build' && args[1] === 'fingerprint';
const isRevParse = (bin, args) => bin === 'git' && args[0] === 'rev-parse';
const isStatus = (bin, args) => bin === 'git' && args[0] === 'status';
const isFind = (bin, args) => bin.endsWith('brit-build-ref') && args[2] === 'build' && args[3] === 'find';
const isPut = (bin, args) => bin.endsWith('brit-build-ref') && args[2] === 'build' && args[3] === 'put';
const isGet = (bin, args) => bin.endsWith('brit-build-ref') && args[2] === 'build' && args[3] === 'get';
const isSigner = (bin, args) => bin.endsWith('brit-build-ref') && args[2] === 'signer' && args[3] === '--json';
const isPeerVerdicts = (bin, args) => bin === 'epr' && args[0] === 'peer' && args[1] === 'verdicts';
const isMergeBase = (bin, args) => bin === 'git' && args[0] === 'merge-base';
const isAdmitVerdict = (bin, args) => bin === 'epr' && args[0] === 'flow' && args[1] === 'carry' && args[2] === 'admit-verdict';
const getMiss = (_bin, args) => ({ status: 0, stdout: '', stderr: `no build ref found for step=${args[5]} commit=${args[7]}\n` });
const sources = ['elohim/elohim-storage/src/**', '.claude/data/**', 'elohim/brit'];
const isShow = (bin, args) => bin === 'git' && args[0] === 'show';
const isTree = (bin, args) => bin === 'git' && args[0] === 'ls-tree';
const closureReplies = [
  [isRevParse, { status: 0, stdout: 'blob1\n', stderr: '' }],
  [isShow, { status: 0, stdout: JSON.stringify({ steps: { 'cargo-build-storage': { inputs: { sources } } } }), stderr: '' }],
  [isTree, { status: 0, stdout: '', stderr: '' }],
];
const closureMaterial = { compilerTools: COMPILER_GATE_INPUTS.map(path => ({ path, oid: 'blob1' })), recipeFile: 'blob1', runner: 'blob1', dirTree: 'blob1', cargoConfig: 'blob1', gitlinks: [], reads: { scope: 'tree', oid: 'blob1' } };

test('the attestation step is the gate project, not a manifest step', () => {
  assert.equal(attestationStep(project), 'gate:elohim-storage');
});

test('the closure key includes fingerprints, manifest blob, recipe and env', () => {
  const base = { project, fingerprints: [{ step: 'cargo-build-storage', fingerprint: 'bafy-a' }], manifestBlob: 'blob1', cargoEnv: { RUSTUP_TOOLCHAIN: '1.96.1', CARGO_BUILD_JOBS: '1' } };
  const k1 = closureKey(base);
  assert.match(k1, /^[0-9a-f]{64}$/);
  // Same closure on another commit / branch / checkout: same key (nothing about them is in the material).
  assert.equal(closureKey({ ...base }), k1);
  // Env order does not matter; env VALUE does.
  assert.equal(closureKey({ ...base, cargoEnv: { CARGO_BUILD_JOBS: '1', RUSTUP_TOOLCHAIN: '1.96.1' } }), k1);
  assert.notEqual(closureKey({ ...base, cargoEnv: { RUSTUP_TOOLCHAIN: '1.99.0', CARGO_BUILD_JOBS: '1' } }), k1);
  assert.notEqual(closureKey({ ...base, fingerprints: [{ step: 'cargo-build-storage', fingerprint: 'bafy-b' }] }), k1);
  assert.notEqual(closureKey({ ...base, manifestBlob: 'blob2' }), k1);
  assert.notEqual(closureKey({ ...base, project: { ...project, run: { ...project.run, recipe: 'gate-fast' } } }), k1);
});

test('step fingerprints come from brit per declared step; gate-only projects are reported, not guessed', () => {
  const { spawn, calls } = fakeSpawn([[isFingerprint, fingerprintReply('bafy-a')]]);
  const fp = stepFingerprints(project, 'abc123', { britBin: '/x/brit', root: '/repo', spawn });
  assert.deepEqual(fp, { fingerprints: [{ step: 'cargo-build-storage', fingerprint: 'bafy-a' }] });
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0].args.slice(0, 2), ['build', 'fingerprint']);
  assert.equal(calls[0].args[2], '/repo/elohim/holochain/build-manifest.json');
  assert.deepEqual(calls[0].args.slice(3), ['--step', 'cargo-build-storage', '--commit', 'abc123']);

  const gateOnly = { ...project, name: 'elohim-error', steps: [], inputs: { sources: ['elohim/elohim-error/**'] } };
  assert.deepEqual(stepFingerprints(gateOnly, 'abc123', { britBin: '/x/brit', root: '/repo', spawn }), { error: 'gate-only inputs, no step fingerprint' });

  const failing = fakeSpawn([[isFingerprint, { status: 1, stdout: '', stderr: 'could not resolve commit' }]]);
  assert.match(stepFingerprints(project, 'nope', { britBin: '/x/brit', root: '/repo', env: {}, spawn: failing.spawn }).error, /fingerprint of cargo-build-storage failed: could not resolve commit/);
});

test('a withheld project reports its policy reason and a missing policy row keeps the current wording', t => {
  const root = mkdtempSync(join(tmpdir(), 'gate-evidence-withheld-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, 'genesis/agentic'), { recursive: true });
  const reason = 'the key cannot see the moving integration baseline';
  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({
    gate_reuse: { projects: [], withheld: { [project.name]: reason } },
  }));

  assert.equal(gateReuseWithheldReason(project, root), reason);
  assert.equal(noKeyLine('gate-only inputs, no step fingerprint', project, root),
    `unavailable (gate-only inputs, no step fingerprint); not recorded — ${reason}`);
  // Being withheld from reuse never stops a gate computing its key: the reason joins only the
  // no-key line, so a withheld gate with brit unavailable still says why it has no key.
  assert.match(gateEvidence(project, { root, env: { PATH: '' }, commit: 'abc123' }).line, /^unavailable \(brit/);

  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({
    gate_reuse: { projects: [], withheld: {} },
  }));
  assert.equal(gateReuseWithheldReason(project, root), null);
  assert.equal(gateEvidence(project, { root, env: { PATH: '' }, commit: 'abc123' }).line,
    'unavailable (brit not on BRIT_BIN/BRIT_BUILD_REF_BIN or PATH)');
});

test('describeEvidence prefers the newest green, names signer, age and commit, and calls a miss a miss', () => {
  const now = Date.parse('2026-10-14T12:00:00Z');
  assert.equal(describeEvidence([], now), 'miss');
  const rows = [
    { commit: 'aaaaaaaaa1', attestation: { success: false, agentId: 'did:key:zRED', builtAt: '2026-10-14T11:00:00Z' } },
    { commit: 'bbbbbbbbb2', attestation: { success: true, agentId: 'did:key:zGREEN1', builtAt: '2026-10-13T12:00:00Z' } },
    { commit: 'ccccccccc3', attestation: { success: true, agentId: 'did:key:zGREEN2', builtAt: '2026-10-14T09:00:00Z' } },
  ];
  assert.equal(describeEvidence(rows, now), 'hit green (signer did:key:zGRE, 3h ago, commit ccccccccc, 3 attestations)');
  assert.equal(describeEvidence([rows[0]], now), 'hit red (signer did:key:zRED, 60m ago, commit aaaaaaaaa)');
});

test('gateEvidence resolves the closure, asks brit-build-ref once with the key, and reports the hit', () => {
  const dir = mkdtempSync(join(tmpdir(), 'gate-evidence-'));
  try {
    for (const name of ['brit', 'brit-build-ref']) {
      writeFileSync(join(dir, name), '#!/bin/sh\nexit 0\n');
      chmodSync(join(dir, name), 0o755);
    }
    const env = { BRIT_BIN: join(dir, 'brit'), BRIT_BUILD_REF_BIN: join(dir, 'brit-build-ref'), PATH: '' };
    const now = Date.parse('2026-10-14T12:00:00Z');
    const { spawn, calls } = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      ...closureReplies,
      [isStatus, { status: 0, stdout: '', stderr: '' }],
      [isFind, (_bin, args) => {
        const key = args[args.indexOf('--inputs-hash') + 1];
        return { status: 0, stdout: JSON.stringify([{ commit: 'ffffffff1', attestation: { success: true, agentId: 'did:key:zSIGNER', builtAt: '2026-10-14T11:30:00Z', inputsHash: key } }]), stderr: '' };
      }],
    ]);
    const cargoEnv = { RUSTUP_TOOLCHAIN: '1.96.1' };
    const result = gateEvidence(project, { env, root: '/repo', commit: 'abc123', cargoEnv, spawn, now });
    const expectedKey = closureKey({ project, fingerprints: [{ step: 'cargo-build-storage', fingerprint: 'bafy-a' }], manifestBlob: 'blob1', cargoEnv, ...closureMaterial });
    assert.equal(result.key, expectedKey);
    assert.equal(result.line, 'hit green (signer did:key:zSIG, 30m ago, commit ffffffff1); closure scope tree (unknown reads)');
    assert.equal(result.dirty, false);
    const status = calls.find(c => isStatus(c.bin, c.args));
    assert.deepEqual(status.args, ['status', '--porcelain', '--untracked-files=normal', '--', ...COMPILER_GATE_INPUTS, 'genesis/orchestrator/run-local-gate.sh', 'elohim/elohim-storage', 'elohim/holochain/build-manifest.json', 'elohim/elohim-storage/src/', '.claude/data/', 'elohim/brit', 'elohim/elohim-storage/justfile', '.',
      ...GATE_EXHAUST.map(path => `:(top,glob,exclude)${path}`)]);
    const find = calls.filter(c => isFind(c.bin, c.args));
    assert.equal(find.length, 1, 'one lookup per project');
    assert.deepEqual(find[0].args, ['--repo', '/repo', 'build', 'find', '--step', 'gate:elohim-storage', '--inputs-hash', expectedKey]);
    const rev = calls.find(c => isRevParse(c.bin, c.args));
    assert.deepEqual(rev.args, ['rev-parse', 'abc123:elohim/holochain/build-manifest.json']);

    // Nothing recorded yet: a miss is a miss and the key is still returned for the put after the run.
    const missing = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      ...closureReplies,
      [isStatus, { status: 0, stdout: '', stderr: '' }],
      [isFind, { status: 0, stdout: '[]', stderr: '' }],
    ]);
    const miss = gateEvidence(project, { env, root: '/repo', commit: 'abc123', cargoEnv, spawn: missing.spawn, now });
    assert.equal(miss.line, 'miss; closure scope tree (unknown reads)');
    assert.equal(miss.key, expectedKey);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('the real read variant computes the exact key gateEvidence uses', () => {
  const env = { BRIT_BIN: process.execPath, BRIT_BUILD_REF_BIN: process.execPath, PATH: '' };
  const { spawn } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-real')],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '', stderr: '' }],
    [isFind, { status: 0, stdout: '[]', stderr: '' }],
  ]);
  const options = { env, root: '/repo', commit: 'abc123', cargoEnv: { RUSTUP_TOOLCHAIN: '1.96.1' }, spawn };
  const real = gateKeyMaterial(project, { ...options, variant: {} });
  const evidence = gateEvidence(project, options);
  assert.equal(real.key, evidence.key);
  assert.equal(real.material, evidence.material);
});

test('carry-only native evaluation ignores candidate Cargo/rustup config and preserves the honest key', t => {
  const root = mkdtempSync(join(tmpdir(), 'gate-evidence-carry-'));
  const fence = mkdtempSync(join(tmpdir(), 'gate-evidence-fence-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  t.after(() => rmSync(fence, { recursive: true, force: true }));
  for (const dir of ['elohim/eprfs/src', 'genesis/orchestrator', 'genesis/agentic', '.cargo']) {
    mkdirSync(join(root, dir), { recursive: true });
  }
  const nativeProject = {
    name: 'eprfs', dir: 'elohim/eprfs', manifestPath: 'elohim/eprfs/build-manifest.json',
    steps: ['cargo-build'],
    run: { kind: 'just', recipe: 'gate', cargo: { workspace: 'elohim/eprfs' } },
  };
  const manifest = JSON.stringify({
    steps: { 'cargo-build': { inputs: { sources: ['elohim/eprfs/**'] } } },
  });
  writeFileSync(join(root, nativeProject.manifestPath), manifest);
  writeFileSync(join(root, 'elohim/eprfs/Cargo.toml'),
    '[package]\nname="fixture"\nversion="0.1.0"\nedition="2021"\n');
  writeFileSync(join(root, 'elohim/eprfs/src/lib.rs'), 'pub fn fixture() {}\n');
  writeFileSync(join(root, 'elohim/eprfs/justfile'), 'gate:\n  true\n');
  writeFileSync(join(root, 'genesis/orchestrator/run-local-gate.sh'), '#!/bin/sh\n');
  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), '{}\n');
  const marker = join(root, 'candidate-rustc-wrapper-ran');
  const wrapper = join(root, 'marker-wrapper');
  writeFileSync(wrapper, `#!/bin/sh\nprintf ran > ${JSON.stringify(marker)}\nexec rustc "$@"\n`);
  chmodSync(wrapper, 0o755);
  const evaluator = join(root, 'fake-epr');
  const fixtureBin = join(root, 'bin');
  const fixtureCargoMarker = join(root, 'fixture-cargo-ran');
  mkdirSync(fixtureBin);
  writeFileSync(join(fixtureBin, 'cargo'), `#!/bin/sh\nprintf ran > ${JSON.stringify(fixtureCargoMarker)}\n`);
  chmodSync(join(fixtureBin, 'cargo'), 0o755);
  const sourceState = JSON.stringify({
    head: 'blob1', clean: true, status: '', closure: [{ path: 'elohim/eprfs', tree: 'blob1' }],
    closureCid: `bafkr4i${'a'.repeat(52)}`,
  });
  writeFileSync(evaluator, `#!/bin/sh\ncargo metadata --format-version 1 --offline --manifest-path ${JSON.stringify(join(root, 'elohim/eprfs/Cargo.toml'))} >/dev/null || exit $?\nprintf %s ${JSON.stringify(sourceState)}\n`);
  chmodSync(evaluator, 0o755);
  for (const name of ['brit', 'brit-build-ref']) {
    writeFileSync(join(root, name), '#!/bin/sh\nexit 0\n');
    chmodSync(join(root, name), 0o755);
  }
  const toolchain = process.env.RUSTUP_TOOLCHAIN || '1.100.0';
  const cargoHome = process.env.CARGO_HOME || join(process.env.HOME, '.cargo');
  const env = {
    EPR_BIN: evaluator, BRIT_BIN: join(root, 'brit'), BRIT_BUILD_REF_BIN: join(root, 'brit-build-ref'),
    PATH: fixtureBin, RUSTUP_TOOLCHAIN: toolchain, CARGO_HOME: cargoHome, RUSTFLAGS: '',
  };
  const cargoEnv = { RUSTUP_TOOLCHAIN: toolchain };
  const simulated = fakeSpawn([
    [isFingerprint, fingerprintReply('native-fixture')],
    [isRevParse, { status: 0, stdout: 'blob1\n', stderr: '' }],
    [isShow, { status: 0, stdout: manifest, stderr: '' }],
    [isTree, { status: 0, stdout: '', stderr: '' }],
    [isStatus, { status: 0, stdout: '', stderr: '' }],
    [isFind, { status: 0, stdout: '[]', stderr: '' }],
  ]);
  const spawn = (bin, args, options) => (bin === evaluator || bin === 'rustc'
    ? spawnSync(bin, args, options)
    : simulated.spawn(bin, args, options));
  // The same clean checkout and a valid byte CID can also describe
  // the native evaluator's whole-repository fallback on a cold registry.
  const fallback = JSON.stringify({ ...JSON.parse(sourceState), closure: [{ path: '.', tree: 'blob1' }] });
  const miss = gateEvidence(nativeProject, { env, root, commit: 'HEAD', cargoEnv,
    spawn(bin) {
      assert.equal(bin, evaluator, 'no dependency fetch, fingerprint or verdict lookup');
      return { status: 0, stdout: fallback };
    },
  });
  assert.equal(miss.key, undefined);
  assert.match(miss.line, /offline native resolution fell back/);
  assert.ok(miss.line.includes('slot="$(worktree_slot_path "$(detect_family "$PWD")" elohim/eprfs dev "$PWD")"'));
  assert.ok(miss.line.includes(`RUSTUP_TOOLCHAIN=${toolchain} RUSTFLAGS="" cargo fetch --locked --manifest-path elohim/eprfs/Cargo.toml`));
  const honest = gateEvidence(nativeProject, { env, root, commit: 'HEAD', cargoEnv, spawn });
  assert.match(honest.key, /^[0-9a-f]{64}$/, honest.line);
  assert.equal(existsSync(fixtureCargoMarker), true, 'the evaluator used the fixture cargo');

  writeFileSync(join(root, '.cargo/config.toml'),
    `[build]\nrustc-wrapper = ${JSON.stringify(wrapper)}\n`);
  writeFileSync(join(root, 'rust-toolchain.toml'), '[toolchain]\nchannel = "bogus-candidate-toolchain"\n');
  const executionEnv = carryExecutionEnv({
    ...env,
    RUSTC: wrapper,
    RUSTC_WRAPPER: wrapper,
    RUSTC_WORKSPACE_WRAPPER: wrapper,
    CARGO_BUILD_RUSTC: wrapper,
    CARGO_BUILD_RUSTC_WRAPPER: wrapper,
    CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER: wrapper,
  }, cargoEnv, cargoHome);
  const fenced = gateEvidence(nativeProject, {
    env, root, commit: 'HEAD', cargoEnv, spawn, execution: { cwd: fence, env: executionEnv },
  });
  assert.match(fenced.key, /^[0-9a-f]{64}$/, fenced.line);
  assert.equal(fenced.key, honest.key, 'the fence changes no cargo-derived key data for an honest candidate');
  assert.equal(existsSync(marker), false, 'candidate rustc-wrapper never executes');
  for (const key of ['RUSTC', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER', 'CARGO_BUILD_RUSTC',
    'CARGO_BUILD_RUSTC_WRAPPER', 'CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER']) {
    assert.equal(Object.hasOwn(executionEnv, key), false, `${key} is cleared`);
  }
});

test('carry execution keeps a process-pinned toolchain when the project has no cargo env', () => {
  const executionEnv = carryExecutionEnv({
    RUSTUP_TOOLCHAIN: '1.100.0',
    RUSTC: '/candidate/rustc',
  }, undefined, '/device/cargo');
  assert.equal(executionEnv.RUSTUP_TOOLCHAIN, '1.100.0');
  assert.equal(executionEnv.CARGO_HOME, '/device/cargo');
  assert.equal(Object.hasOwn(executionEnv, 'RUSTC'), false);
});

test('a dirty working tree under the project is named on the line and blocks the record', () => {
  const dir = mkdtempSync(join(tmpdir(), 'gate-evidence-'));
  try {
    for (const name of ['brit', 'brit-build-ref']) {
      writeFileSync(join(dir, name), '#!/bin/sh\nexit 0\n');
      chmodSync(join(dir, name), 0o755);
    }
    const env = { BRIT_BIN: join(dir, 'brit'), BRIT_BUILD_REF_BIN: join(dir, 'brit-build-ref'), PATH: '' };
    const { spawn, calls } = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      ...closureReplies,
      [isStatus, { status: 0, stdout: ' M elohim/elohim-storage/src/lib.rs\n?? elohim/elohim-storage/src/new.rs\n', stderr: '' }],
      [isFind, { status: 0, stdout: '[]', stderr: '' }],
      [isPut, { status: 0, stdout: 'bafy…', stderr: '' }],
    ]);
    const result = gateEvidence(project, { env, root: '/repo', commit: 'abc123', cargoEnv: {}, spawn, now: Date.now() });
    assert.equal(result.dirty, true);
    assert.match(result.line, /^miss; closure scope tree \(unknown reads\); working tree dirty under elohim\/elohim-storage \(2 paths\): the evidence names the commit, not these bytes, and nothing will be recorded$/);
    const put = recordEvidence(project, result.key, { success: true, seconds: 10, commit: 'abc123', buildRefBin: env.BRIT_BUILD_REF_BIN, root: '/repo', dirty: result.dirty, spawn });
    assert.equal(put.status, 1);
    assert.match(put.stderr, /working tree dirty/);
    assert.equal(calls.filter(c => isPut(c.bin, c.args)).length, 0, 'no attestation is written for bytes that are not the commit\'s');
    assert.equal(dirtyPaths(project, { root: '/repo', env: {}, spawn: () => ({ status: 128, stdout: '', stderr: 'fatal' }) }), null);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('a pushed commit that is not checked out can be inspected but never recorded', () => {
  const dir = mkdtempSync(join(tmpdir(), 'gate-evidence-'));
  try {
    for (const name of ['brit', 'brit-build-ref']) {
      writeFileSync(join(dir, name), '#!/bin/sh\nexit 0\n');
      chmodSync(join(dir, name), 0o755);
    }
    const env = {
      BRIT_BIN: join(dir, 'brit'),
      BRIT_BUILD_REF_BIN: join(dir, 'brit-build-ref'),
      GATE_EVIDENCE_RECORD: '0',
      PATH: '',
    };
    const { spawn } = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      ...closureReplies,
      [isStatus, { status: 0, stdout: '', stderr: '' }],
      [isFind, { status: 0, stdout: '[]', stderr: '' }],
      [isPut, { status: 0, stdout: 'must-not-land', stderr: '' }],
    ]);

    const result = gateEvidence(project, {
      env, root: '/repo', commit: 'pushed-not-head', cargoEnv: {}, spawn,
    });
    assert.equal(result.dirty, true);
    assert.match(result.line, /pushed commit is not checked out, nothing will be recorded/);
    const put = recordEvidence(project, result.key, {
      success: true,
      seconds: 1,
      commit: 'pushed-not-head',
      buildRefBin: env.BRIT_BUILD_REF_BIN,
      root: '/repo',
      dirty: result.dirty,
      spawn,
    });
    assert.notEqual(put.status, 0);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('pre-push disables evidence recording when the pushed SHA differs from HEAD', () => {
  const hook = readFileSync(new URL('../../.husky/pre-push.bash', import.meta.url), 'utf8');
  assert.match(hook, /if \[ -n "\$GATE_COMMIT" \] && \[ "\$GATE_COMMIT" != "\$CHECKED_OUT_HEAD" \]; then/);
  assert.match(hook, /export GATE_EVIDENCE_RECORD=0/);
  assert.match(hook, /gate evidence will not be recorded: pushed SHA/);
});

test('gateEvidence is fail-open: no brit, an attested project, or a refused read all read as unavailable', () => {
  const env = { PATH: '', BRIT_BIN: '', BRIT_BUILD_REF_BIN: '' };
  assert.match(gateEvidence(project, { env, root: '/repo', commit: 'abc' }).line, /^unavailable \(brit not on/);
  assert.equal(gateEvidence({ ...project, run: { kind: 'attested' } }, { env, root: '/repo', commit: 'abc' }).line, 'unavailable (attested project, no local recipe)');
  assert.equal(resolveBin('brit', ['BRIT_BIN'], { BRIT_BIN: '/definitely/not/here', PATH: '' }), null);
});

test('recordEvidence puts the verdict against the closure with the manifest file and a stored verdict, red included', () => {
  let gets = 0;
  const recorded = {
    inputsHash: 'k'.repeat(64), success: false, builtAt: '2026-11-25T05:15:42.987Z',
  };
  const { spawn, calls } = fakeSpawn([
    [isPut, { status: 0, stdout: 'bafyrei…\n', stderr: '' }],
    [isGet, () => gets++ === 0 ? { status: 0, stdout: '', stderr: 'no build ref found\n' }
      : { status: 0, stdout: `${JSON.stringify(recorded)}\n`, stderr: '' }],
  ]);
  const r = recordEvidence(project, 'k'.repeat(64), { success: false, seconds: 1875.4, commit: 'abc123', buildRefBin: '/x/brit-build-ref', root: '/repo', jobs: 1, dirty: false, spawn, warn: () => {} });
  assert.equal(r.status, 0);
  assert.equal(r.builtAt, recorded.builtAt, 'the run carries the signed evidence time');
  assert.ok(isGet(calls[0].bin, calls[0].args), 'the note is read before it is written');
  assert.deepEqual(calls[0].args, ['--repo', '/repo', 'build', 'get', '--step', 'gate:elohim-storage', '--commit', 'abc123']);
  const args = calls.find(c => isPut(c.bin, c.args)).args;
  assert.deepEqual(args.slice(0, 6), ['--repo', '/repo', 'build', 'put', '--step', 'gate:elohim-storage']);
  assert.equal(args[args.indexOf('--manifest-path') + 1], '/repo/elohim/holochain/build-manifest.json');
  assert.deepEqual(JSON.parse(args[args.indexOf('--output-json') + 1]), { exit: 1, seconds: 1875, jobs: 1 });
  assert.equal(args[args.indexOf('--inputs-hash') + 1], 'k'.repeat(64));
  assert.equal(args[args.indexOf('--success') + 1], 'false');
  assert.equal(args[args.indexOf('--duration-ms') + 1], '1875400');
  assert.equal(args[args.indexOf('--commit') + 1], 'abc123');
  assert.equal(calls.filter(c => isGet(c.bin, c.args)).length, 2, 'the signed run record is read back after put');
  assert.equal(findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', env: {}, spawn: () => ({ status: 0, stdout: 'nope', stderr: '' }) }).error, 'build find: not JSON');
});

const UNVERIFIABLE_SHA = 'deadbeefdeadbeefdeadbeefdeadbeefdeadbeef';
const UNVERIFIABLE_REASON = 'signature does not verify against agentId "ab"';
const BUILD_REF = 'refs/notes/brit/build/gate%3Aelohim-storage';

test('a note brit reports unverifiable is absent to findEvidence, and named once with its ref and reason', () => {
  const warnings = [];
  const warn = line => warnings.push(line);
  // find: the verified rows on stdout, one `unverifiable:` line per refused note on stderr, exit 0.
  const { spawn } = fakeSpawn([[isFind, { status: 0, stdout: `[${JSON.stringify(greenRow)}]\n`, stderr: `unverifiable: ${UNVERIFIABLE_SHA} ${UNVERIFIABLE_REASON}\n` }]]);
  const found = findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn, warn });
  assert.deepEqual(found.rows, [greenRow], 'only the rows brit verified are evidence');
  assert.deepEqual(found.unverifiable, [{ commit: UNVERIFIABLE_SHA, reason: UNVERIFIABLE_REASON }]);
  assert.deepEqual(warnings, [`[gate] elohim-storage evidence: unverifiable note on ${BUILD_REF} at ${UNVERIFIABLE_SHA}: ${UNVERIFIABLE_REASON}; it vetoes reuse until replaced or removed\n`]);
  // A git failure is still an error, never an empty hit.
  const failed = fakeSpawn([[isFind, { status: 1, stdout: '', stderr: `Error: git command failed: git notes --ref ${BUILD_REF} list: fatal: not a notes commit\n` }]]);
  assert.equal(findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn: failed.spawn, warn }).error,
    `build find failed: Error: git command failed: git notes --ref ${BUILD_REF} list: fatal: not a notes commit`);
  assert.equal(warnings.length, 1);
});

const epochRow = (commit, epoch) => ({ commit, attestation: { ...legacyGreen.attestation, epoch, scheme: 0, key: [237, 1, 109], sig: [146, 50, 191] } });

test('epoch-1 rows are read unchanged: no epoch key, hex signature, no held', () => {
  const warnings = [];
  const { spawn } = fakeSpawn([[isFind, { status: 0, stdout: `[${JSON.stringify(legacyGreen)}]\n`, stderr: '' }]]);
  const found = findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn, warn: l => warnings.push(l) });
  assert.deepEqual(found.rows, [legacyGreen]);
  assert.deepEqual(found.held, []);
  assert.deepEqual(warnings, []);
  assert.deepEqual(noteEpoch(legacyGreen.attestation), { epoch: 1 });
  assert.deepEqual(noteEpoch({ epoch: 1 }), { epoch: 1 });
});

test('an epoch-2 row is admitted, with sig/key/scheme carried and no signature', () => {
  const row = epochRow('a'.repeat(40), 2);
  const { spawn } = fakeSpawn([[isFind, { status: 0, stdout: `[${JSON.stringify(row)}]\n`, stderr: '' }]]);
  const found = findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn, warn: () => {} });
  assert.equal(found.rows.length, 1);
  assert.deepEqual(found.held, []);
  assert.equal(found.rows[0].attestation.signature, undefined);
  assert.deepEqual(noteEpoch(found.rows[0].attestation), { epoch: 2, scheme: 0, key: [237, 1, 109], sig: [146, 50, 191] });
  assert.equal(noteSignature(found.rows[0].attestation), 'brit@2/0/ed016d/9232bf');
  assert.equal(noteSignature(legacyGreen.attestation), legacyGreen.attestation.signature ?? '');
});

test('an unknown epoch is held: reported once, never a row, never a veto-by-unverifiable', () => {
  const warnings = [];
  const future = epochRow('b'.repeat(40), 4);
  const stderr = `held: ${'c'.repeat(40)} note epoch 9 is not implemented by this reader\n`;
  const { spawn } = fakeSpawn([[isFind, { status: 0, stdout: `[${JSON.stringify(legacyGreen)},${JSON.stringify(future)}]\n`, stderr }]]);
  const found = findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn, warn: l => warnings.push(l) });
  assert.deepEqual(found.rows, [legacyGreen], 'a held epoch is never a row');
  assert.deepEqual(found.held, [
    { commit: 'c'.repeat(40), reason: 'note epoch 9 is not implemented by this reader' },
    { commit: 'b'.repeat(40), reason: 'note epoch 4 is not implemented by this reader' },
  ]);
  assert.deepEqual(found.unverifiable, []);
  assert.equal(warnings.length, 2);
  assert.match(warnings[0], /held note on refs\/notes\/brit\/build\/gate%3Aelohim-storage at c+: note epoch 9/);
  assert.deepEqual(noteEpoch({ epoch: 'x' }), { held: 'note epoch "x" is not implemented by this reader' });
  assert.deepEqual(noteEpoch({ epoch: 2 }), { held: 'epoch 2 row lacks scheme, key or sig' });
});

// brit.build@3 (brit 0.3.16): the @2 envelope whose signed body carries the full commit id, named
// SIGNED_COMMIT_FIELD (one constant, confirmed from the brit lane's row JSON).
const at3Row = (commit, signed = commit) => ({
  commit, attestation: { ...epochRow(commit, 3).attestation, [SIGNED_COMMIT_FIELD]: signed },
});

test('the accepted build-note epochs are one list: 1, 2 and 3', () => {
  assert.deepEqual(BUILD_NOTE_EPOCHS, [1, 2, 3]);
  assert.ok(Object.isFrozen(BUILD_NOTE_EPOCHS));
});

test('an epoch-3 row is admitted with its signed commit, and reads as a brit@3 signature', () => {
  const sha = 'd'.repeat(40);
  const row = at3Row(sha);
  const warnings = [];
  const { spawn } = fakeSpawn([[isFind, { status: 0, stdout: `[${JSON.stringify(row)}]\n`, stderr: '' }]]);
  const found = findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn, warn: l => warnings.push(l) });
  assert.deepEqual(found.rows, [JSON.parse(JSON.stringify(row))]);
  assert.deepEqual(found.held, []);
  assert.deepEqual(found.unverifiable, []);
  assert.deepEqual(warnings, []);
  assert.deepEqual(noteEpoch(row.attestation), { epoch: 3, scheme: 0, key: [237, 1, 109], sig: [146, 50, 191], commit: sha });
  assert.equal(noteSignature(row.attestation), 'brit@3/0/ed016d/9232bf');
  // A sha-256 repository's 64-hex commit id is a full id too.
  assert.equal(noteEpoch(at3Row('e'.repeat(64)).attestation).epoch, 3);
});

test('an epoch-3 row without its signed commit, scheme, key or sig is held, never a row', () => {
  const sha = 'd'.repeat(40);
  const { [SIGNED_COMMIT_FIELD]: _drop, ...noCommit } = at3Row(sha).attestation;
  assert.deepEqual(noteEpoch(noCommit), { held: `epoch 3 row lacks its signed full commit id (${SIGNED_COMMIT_FIELD})` });
  assert.deepEqual(noteEpoch({ ...noCommit, [SIGNED_COMMIT_FIELD]: 'abc' }), { held: `epoch 3 row lacks its signed full commit id (${SIGNED_COMMIT_FIELD})` });
  assert.deepEqual(noteEpoch({ ...at3Row(sha).attestation, sig: [] }), { held: 'epoch 3 row lacks scheme, key or sig' });
  const { spawn } = fakeSpawn([[isFind, { status: 0, stdout: `[${JSON.stringify({ commit: sha, attestation: noCommit })}]\n`, stderr: '' }]]);
  const found = findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn, warn: () => {} });
  assert.deepEqual(found.rows, []);
  assert.equal(found.held.length, 1);
});

test('a misplaced epoch-3 note (brit\'s misplaced-attestation line, or a row signed for another commit) is a miss, named once, and never a veto', () => {
  const on = 'd'.repeat(40);
  const signedFor = 'f'.repeat(40);
  const copied = '1'.repeat(40);
  clearMisplacedSaid();
  const warnings = [];
  // brit 0.3.16 omits the copy from the rows and names it on stderr; a row the reader is handed
  // whose signed commit is not its own is treated the same.
  const stderr = `misplaced-attestation: ${copied} signed commit ${on}\n`;
  const { spawn } = fakeSpawn([[isFind, { status: 0, stdout: `[${JSON.stringify(at3Row(on, signedFor))},${JSON.stringify(greenRow)}]\n`, stderr }]]);
  const found = findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn, warn: l => warnings.push(l) });
  assert.deepEqual(found.rows, [greenRow]);
  assert.deepEqual(found.unverifiable, [], 'a moved note is not unverifiable');
  assert.deepEqual(found.misplaced, [{ commit: copied, signed: on }, { commit: on, signed: signedFor }]);
  assert.deepEqual(warnings, [
    `[gate] elohim-storage evidence: misplaced note on ${BUILD_REF} at ${copied}: signed for commit ${on}; read and not counted (a moved note does not veto)\n`,
    `[gate] elohim-storage evidence: misplaced note on ${BUILD_REF} at ${on}: signed for commit ${signedFor}; read and not counted (a moved note does not veto)\n`,
  ]);
  // reusableHit: the own green still stands; nothing vetoes the step.
  const decision = reusableHit({ ...found, key: 'k', dirty: false, project: project.name }, { ...reuseContext, selectorCheck: () => ({ ok: true }) });
  assert.equal(decision.reuse, true);
  // The gate reads the closure again (before reuse, for the grade): the same notes are not named twice.
  const again = findEvidence(project, 'k', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn, warn: l => warnings.push(l) });
  assert.equal(again.misplaced.length, 2, 'still a miss, still counted');
  assert.equal(warnings.length, 2, 'named once per gate process');
  clearMisplacedSaid();
});

test('readBuildNote reads an epoch-3 note as verified, and a misplaced one as misplaced', () => {
  const sha = 'd'.repeat(40);
  const node = at3Row(sha).attestation;
  const get = reply => fakeSpawn([[isGet, reply]]).spawn;
  assert.equal(readBuildNote('gate:x', sha, { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn: get({ status: 0, stdout: JSON.stringify(node), stderr: '' }) }).state, 'verified');
  const other = readBuildNote('gate:x', 'f'.repeat(40), { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn: get({ status: 0, stdout: JSON.stringify(node), stderr: '' }) });
  assert.deepEqual(other, { state: 'misplaced', commit: 'f'.repeat(40), signed: sha });
  // HEAD (or a short sha) is not compared: brit's own verified read already did.
  assert.equal(readBuildNote('gate:x', 'HEAD', { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn: get({ status: 0, stdout: JSON.stringify(node), stderr: '' }) }).state, 'verified');
  // brit 0.3.16's own answer for a moved note: no node, EXIT 0, the miss line and the new word.
  const moved = `no build ref found for step=gate:x commit=${'1'.repeat(40)}\nmisplaced-attestation: ${'1'.repeat(40)} signed commit ${sha}\n`;
  assert.deepEqual(readBuildNote('gate:x', '1'.repeat(40), { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn: get({ status: 0, stdout: '', stderr: moved }) }),
    { state: 'misplaced', commit: '1'.repeat(40), signed: sha });
  // An older brit (0.3.1 to 0.3.15) prints `held:` for @3: held, a miss, never unverifiable.
  assert.deepEqual(readBuildNote('gate:x', sha, { buildRefBin: '/x/brit-build-ref', root: '/repo', spawn: get({ status: 0, stdout: '', stderr: `held: ${sha} note epoch 3 is not implemented by this reader\n` }) }),
    { state: 'held', commit: sha, reason: 'note epoch 3 is not implemented by this reader' });
});

test('the writer epoch is one constant, set to 3, exported as BRIT_BUILD_EPOCH over whatever the shell set', () => {
  assert.equal(WRITER_BUILD_EPOCH, 3);
  assert.ok(BUILD_NOTE_EPOCHS.includes(WRITER_BUILD_EPOCH));
  assert.equal(BUILD_EPOCH_ENV, 'BRIT_BUILD_EPOCH');
  assert.deepEqual(britWriterEnv({ PATH: '/bin' }), { PATH: '/bin', BRIT_BUILD_EPOCH: '3' });
  assert.deepEqual(britWriterEnv({ PATH: '/bin', BRIT_BUILD_EPOCH: '2' }), { PATH: '/bin', BRIT_BUILD_EPOCH: '3' }, 'the repository decides, not a shell');
  // The hold is not a pool-policy key (which would re-key every gate that reads that file).
  const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
  assert.equal(Object.hasOwn(JSON.parse(readFileSync(join(ROOT, 'genesis/agentic/pool-policy.json'), 'utf8')), 'brit_build_epoch'), false);
});

test('recordEvidence never writes over a note naming a newer epoch or an unknown scheme, and writes over any other held note as before', () => {
  const sha = 'd'.repeat(40);
  const put = [isPut, { status: 0, stdout: 'bafyrecorded\n', stderr: '' }];
  const record = (getReply, extra = {}) => {
    const warnings = [];
    const fake = fakeSpawn([[isGet, getReply], [isRevParse, { status: 0, stdout: `${sha}\n`, stderr: '' }], put]);
    const r = recordEvidence(project, 'closure-2', { success: true, seconds: 1, commit: sha, buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: fake.spawn, warn: l => warnings.push(l), ...extra });
    return { r, puts: fake.calls.filter(c => isPut(c.bin, c.args)), warnings };
  };
  const held = reason => ({ status: 0, stdout: '', stderr: `no build ref found for step=gate:elohim-storage commit=${sha}\nheld: ${sha} ${reason}\n` });
  // (a) An older brit's `held:` for @4 names an epoch above the writer's: not written over.
  let { r, puts } = record(held('note epoch 4 is not implemented by this reader'));
  assert.equal(puts.length, 0);
  assert.equal(r.status, 1);
  assert.equal(r.refused, 'newer note');
  assert.equal(r.stderr, `${BUILD_REF} at ${sha} holds a brit.build@4 note this reader does not implement, newer than this writer's brit.build@3; this run's green verdict is unrecorded, not written over it`);
  // (b) A note under a signature scheme this reader cannot check is not ours to replace.
  ({ r, puts } = record(held('signature scheme 7 is not implemented by this reader')));
  assert.equal(puts.length, 0);
  assert.equal(r.stderr, `${BUILD_REF} at ${sha} holds a note under signature scheme 7, which this reader cannot check; this run's green verdict is unrecorded, not written over it`);
  // An epoch that names no newer one (epoch 0 is lower), or a malformed view this reader holds:
  // written over, with dev's line.
  let warnings;
  for (const getReply of [held('note epoch 0 is not implemented by this reader'), { status: 0, stdout: JSON.stringify({ ...epochRow(sha, 2).attestation, sig: [] }), stderr: '' }]) {
    ({ r, puts, warnings } = record(getReply));
    assert.equal(r.status, 0);
    assert.equal(puts.length, 1);
    assert.match(warnings[0], /holds a note this reader does not implement \((note epoch 0 is not implemented by this reader|epoch 2 row lacks scheme, key or sig)\); writing anyway/);
  }
  // A fresh run can replace a verified @3 for another closure or a misplaced @3.
  ({ r, puts } = record({ status: 0, stdout: JSON.stringify({ ...at3Row(sha).attestation, inputsHash: 'closure-1' }), stderr: '' }, { success: false }));
  assert.equal(puts.length, 1);
  assert.equal(r.status, 0);
  ({ r, puts } = record({ status: 0, stdout: '', stderr: `misplaced-attestation: ${sha} signed commit ${'f'.repeat(40)}\n` }));
  assert.equal(puts.length, 1);
  assert.equal(r.status, 0);
  // An @2 note is replaced as before, and the put carries the held writer epoch.
  ({ r, puts } = record({ status: 0, stdout: JSON.stringify({ ...epochRow(sha, 2).attestation, inputsHash: 'closure-1' }), stderr: '' }));
  assert.equal(r.status, 0);
  assert.equal(puts.length, 1);
  assert.equal(puts[0].opts.env[BUILD_EPOCH_ENV], '3');
  // newerNoteThan, the one rule both writers use, at other writer epochs.
  assert.match(newerNoteThan({ state: 'verified', node: at3Row(sha).attestation }, 2), /brit[.]build@3/);
  assert.match(newerNoteThan({ state: 'misplaced', commit: sha, signed: 'f'.repeat(40) }, 2), /misplaced/);
  assert.equal(newerNoteThan({ state: 'absent' }), null);
  assert.equal(newerNoteThan({ state: 'misplaced', commit: sha, signed: 'f'.repeat(40) }, 3), null, 'a writer at 3 replaces a misplaced @3, as brit does');
  assert.equal(newerNoteThan({ state: 'held', reason: 'note epoch 3 is not implemented by this reader' }, 3), null);
  assert.match(newerNoteThan({ state: 'held', reason: 'note epoch 4 is not implemented by this reader' }, 3), /brit\.build@4/);
  assert.equal(newerNoteThan({ state: 'held', reason: 'note epoch 30 is not implemented by this reader, and more' }), null, 'one anchored spelling');
  assert.equal(newerNoteThan({ state: 'verified', node: at3Row(sha).attestation }, 3), null);
  assert.equal(newerNoteThan({ state: 'verified', node: legacyGreen.attestation }), null);
});

test('brit 0.3.16 refusing to replace a newer note (exit 3, or "refusing to replace") is "a newer note stands", not a failed put', () => {
  const line = `brit build put: refusing to replace a brit.build@3 note on ${'d'.repeat(40)} with brit.build@2; the existing note is newer`;
  const put = (status, stderr) => {
    const fake = fakeSpawn([[isGet, getMiss], [isPut, { status, stdout: '', stderr }]]);
    return recordEvidence(project, 'k', { success: true, seconds: 1, commit: 'abc', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: fake.spawn, warn: () => {} });
  };
  for (const [status, stderr, said] of [[3, `${line}\n`, line], [1, `Error: ${line}\n`, line], [3, 'something else\n', 'something else']]) {
    const r = put(status, stderr);
    assert.equal(r.status, 1, 'nothing was recorded, so no verdict is emitted from this put');
    assert.equal(r.refused, 'newer note');
    assert.equal(r.stderr, `a newer note stands (${said}); this run's green verdict is unrecorded, not written over it`);
  }
  // Exit 1 without the phrase is still an ordinary failure.
  assert.equal(put(1, 'boom\n').refused, undefined);
});

test('gateEvidence counts unverifiable notes on its line as a reuse veto and still reports the miss', t => {
  const { root, env } = evidenceFixture(t);
  const warnings = [];
  const { spawn } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: '[]\n', stderr: `unverifiable: ${UNVERIFIABLE_SHA} ${UNVERIFIABLE_REASON}\nunverifiable: ${'a'.repeat(40)} does not decode: unknown field \`trusted\`\n` }],
  ]);
  const result = gateEvidence(project, { root, env, commit: 'abc', spawn, warn: line => warnings.push(line) });
  assert.deepEqual(result.rows, []);
  assert.equal(result.unverifiable.length, 2);
  assert.match(result.line, /^miss; closure scope tree \(unknown reads\); 2 unverifiable notes \(reuse vetoed\)$/);
  assert.equal(warnings.length, 2);
  assert.match(warnings[1], /does not decode: unknown field `trusted`/);
});

test('recordEvidence reads the note first: an unverifiable or foreign note is named, then replaced', () => {
  const warnings = [];
  const warn = line => warnings.push(line);
  const put = [isPut, { status: 0, stdout: 'bafyrecorded\n', stderr: '' }];
  const unverifiable = fakeSpawn([[isGet, { status: 0, stdout: '', stderr: `no build ref found for step=gate:elohim-storage commit=abc\nunverifiable: ${UNVERIFIABLE_SHA} ${UNVERIFIABLE_REASON}\n` }], put]);
  let r = recordEvidence(project, 'closure-2', { success: true, seconds: 1, commit: 'abc', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: unverifiable.spawn, warn });
  assert.equal(r.status, 0);
  assert.deepEqual(unverifiable.calls.map(c => c.args[3]), ['get', 'put', 'get']);
  assert.deepEqual(warnings, [`[gate] elohim-storage evidence: unverifiable note on ${BUILD_REF} at ${UNVERIFIABLE_SHA}: ${UNVERIFIABLE_REASON}; replacing it\n`]);

  warnings.length = 0;
  const node = { agentId: 'ab'.repeat(32), inputsHash: 'closure-1', success: true, stepName: 'gate:elohim-storage', builtAt: '2026-10-24T12:00:00Z', manifestCid: [1, 85, 18, 32], outputCid: [1, 85, 18, 32], signature: '', hardwareProfile: '{}', buildDurationMs: 1 };
  const foreign = fakeSpawn([[isGet, { status: 0, stdout: JSON.stringify(node, null, 2) + '\n', stderr: '' }], put]);
  r = recordEvidence(project, 'closure-2', { success: true, seconds: 1, commit: 'abc', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: foreign.spawn, warn });
  assert.equal(r.status, 0);
  assert.deepEqual(warnings, [`[gate] elohim-storage evidence: ${BUILD_REF} at abc holds closure closure-1 (green, signer abababababab); replacing it with closure closure-2\n`]);

  // Under `just gate` the caller's rev is HEAD: the warn names the sha git resolves it to.
  warnings.length = 0;
  const RESOLVED = '9'.repeat(40);
  const isVerify = (bin, args) => isRevParse(bin, args) && args[1] === '--verify' && args[3] === 'HEAD^{commit}';
  const head = fakeSpawn([[isGet, { status: 0, stdout: JSON.stringify(node, null, 2) + '\n', stderr: '' }], [isVerify, { status: 0, stdout: `${RESOLVED}\n`, stderr: '' }], put]);
  r = recordEvidence(project, 'closure-2', { success: true, seconds: 1, commit: 'HEAD', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: head.spawn, warn });
  assert.equal(r.status, 0);
  assert.deepEqual(warnings, [`[gate] elohim-storage evidence: ${BUILD_REF} at ${RESOLVED} holds closure closure-1 (green, signer abababababab); replacing it with closure closure-2\n`]);
  assert.equal(head.calls.filter(c => isPut(c.bin, c.args))[0].args.at(-1), 'HEAD', 'the put still names the caller\'s rev; only the warn is resolved');
  // A rev git cannot resolve is named as given rather than dropped.
  warnings.length = 0;
  const unresolved = fakeSpawn([[isGet, { status: 0, stdout: JSON.stringify(node, null, 2) + '\n', stderr: '' }], [isVerify, { status: 128, stdout: '', stderr: 'fatal: Needed a single revision\n' }], put]);
  recordEvidence(project, 'closure-2', { success: true, seconds: 1, commit: 'HEAD', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: unresolved.spawn, warn });
  assert.match(warnings[0], new RegExp(`${BUILD_REF} at HEAD holds closure closure-1`));

  warnings.length = 0;
  const unreadable = fakeSpawn([[isGet, { status: 1, stdout: '', stderr: `Error: git command failed: git notes --ref ${BUILD_REF} list: fatal: boom\n` }], put]);
  r = recordEvidence(project, 'closure-2', { success: true, seconds: 1, commit: 'abc', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: unreadable.spawn, warn });
  assert.equal(r.status, 0, 'a failed read never blocks the write');
  assert.match(warnings[0], /could not be read \(Error: git command failed: git notes --ref .* list: fatal: boom\); writing anyway/);

  warnings.length = 0;
  const same = fakeSpawn([[isGet, { status: 0, stdout: JSON.stringify({ ...node, inputsHash: 'closure-2' }) + '\n', stderr: '' }], put]);
  r = recordEvidence(project, 'closure-2', { success: true, seconds: 1, commit: 'abc', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: same.spawn, warn });
  assert.equal(r.status, 0);
  assert.deepEqual(warnings, [], 'the same closure and verdict is refreshed silently (a new builtAt is the run\'s own information)');
});

test('recordEvidence names REFUSED concurrent update and refusing-to-write as expected refusals, one line each', () => {
  const concurrent = `Error: REFUSED concurrent update: ref=${BUILD_REF} expected=${'0'.repeat(40)} observed=${'1'.repeat(40)} attempts=3\n`;
  let fake = fakeSpawn([[isGet, getMiss], [isPut, { status: 1, stdout: '', stderr: concurrent }]]);
  let r = recordEvidence(project, 'k', { success: true, seconds: 1, commit: 'abc', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: fake.spawn, warn: () => {} });
  assert.equal(r.status, 1, 'nothing was recorded, so no verdict is emitted from this put');
  assert.equal(r.refused, 'concurrent update');
  assert.equal(r.stderr, `expected refusal (concurrent update), not a failure: REFUSED concurrent update: ref=${BUILD_REF} expected=${'0'.repeat(40)} observed=${'1'.repeat(40)} attempts=3`);

  fake = fakeSpawn([[isGet, getMiss], [isPut, { status: 1, stdout: '', stderr: `Error: refusing to write ${BUILD_REF}: signature does not verify: invalid signature hex\n` }]]);
  r = recordEvidence(project, 'k', { success: true, seconds: 1, commit: 'abc', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: fake.spawn, warn: () => {} });
  assert.equal(r.refused, 'would not verify');
  assert.equal(r.stderr, `expected refusal (would not verify), not a failure: refusing to write ${BUILD_REF}: signature does not verify: invalid signature hex`);

  fake = fakeSpawn([[isGet, getMiss], [isPut, { status: 101, stdout: '', stderr: 'boom\n' }]]);
  r = recordEvidence(project, 'k', { success: true, seconds: 1, commit: 'abc', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: fake.spawn, warn: () => {} });
  assert.equal(r.refused, undefined);
  assert.equal(r.stderr, 'boom\n', 'any other failure passes through unchanged');
});

test('a run names the reds it was asked to answer, and anything else is refused', () => {
  const one = `did:key:z6MkOne/bafyrei${'a'.repeat(52)}`;
  const two = `did:key:z6MkTwo/bafyrei${'b'.repeat(52)}`;
  assert.deepEqual(answeredReds(undefined), []);
  assert.deepEqual(answeredReds(''), []);
  assert.deepEqual(answeredReds(` ${two}, ${one},${two}`), [one, two]);
  for (const wrong of ['latest', one.split('/')[1], 'did:key:z6MkOne/', `${one} --force`, `${one},x`]) {
    assert.equal(answeredReds(wrong), null, wrong);
  }
});

test('native Produce crosses the exact signed result bytes and a refusal cannot become a legacy verdict', t => {
  const run = mkdtempSync(join(tmpdir(), 'gate-produce-'));
  t.after(() => rmSync(run, { recursive: true, force: true }));
  mkdirSync(join(run, 'output'));
  const bytes = Buffer.from('{"full":true}\n');
  writeFileSync(join(run, 'output/result.json'), bytes);
  const record = { output: 'tree' };
  const env = { BIN_STORE: fixtureBinStore(run) };
  const sha = 'f'.repeat(40);
  for (const [status, answers] of [[0, []], [2, []], [0, ['did:key:z6MkOne/bafyred']]]) {
    const fake = fakeSpawn([
      [(_, args) => args[0] === 'peer', { status: 0, stdout: '{"standing":"device"}' }],
      [(bin, args) => bin === 'git' && args.includes('rev-parse'), { status: 0, stdout: sha }],
      [(_, args) => args[1] === 'gate-produce', { status, stdout: status ? '' : 'event', stderr: status ? 'invalid witness' : '' }],
    ]);
    assert.equal(emitGateVerdict({ name: 'orchestrator' }, 'closure', {
      success: true, seconds: 1, commit: sha, put: { stdout: 'attestation' },
      root: run, env, spawn: fake.spawn, warn() {}, native: { run, record }, answers,
    }), status === 0);
    const receipt = fake.calls.find(c => c.args[1] === 'gate-produce');
    assert.deepEqual(JSON.parse(receipt.opts.input), {
      commit: sha, closure: 'closure', attestationId: 'attestation', record, resultBytes: bytes.toString('base64'),
      ...(answers.length ? { answers } : {}),
    });
    assert.ok(!fake.calls.some(c => c.args[1] === 'note'));
  }
});

test('a completed brit record emits a commit-dated verdict with a separate observed time and failures stay advisory', () => {
  const capabilityCache = new Map();
  const isLeases = (bin, args) => bin === 'epr' && args[0] === 'peer' && args[1] === 'leases';
  const isHelp = (bin, args) => bin === 'epr' && args[0] === 'flow' && args[1] === 'note' && args.includes('--help');
  const isNote = (bin, args) => bin === 'epr' && args[0] === 'flow' && args[1] === 'note' && !args.includes('--help');
  const isRevParse = (bin, args) => bin === 'git' && args.includes('rev-parse');
  const sha = 'abc0000000000000000000000000000000000000';
  const newHelp = { status: 0, stdout: 'usage: epr flow note ... [--dated-by <commit-oid>] ...\n' };
  const landed = fakeSpawn([
    [isLeases, { status: 0, stdout: '{"standing":"device"}' }],
    [isRevParse, { status: 0, stdout: `${sha}\n` }],
    [isHelp, newHelp],
    [isNote, { status: 0, stdout: '' }],
  ]);
  assert.equal(emitGateVerdict(project, 'closure', {
    success: false, seconds: 12.6, commit: 'abc',
    put: { stdout: '{"attestationId":"bafyatt","agentId":"agent"}', builtAt: '2026-11-25T05:15:42.987Z' },
    root: '/repo', env: {}, spawn: landed.spawn, capabilityCache,
  }), true);
  const note = landed.calls.find(call => isNote(call.bin, call.args));
  assert.ok(note);
  for (const slot of [
    'project=elohim-storage', 'closure=closure', `commit=${sha}`, 'success=false', 'seconds=13',
    'observedAt=2026-11-25T05:15:42Z', 'attestationId=bafyatt', 'agentId=agent',
  ]) assert.ok(note.args.includes(slot), slot);
  assert.equal(note.args[note.args.indexOf('--dated-by') + 1], sha);

  // An epr older than --dated-by does not refuse the flag (its structured arm ignores flags it
  // does not know), so it is asked first: one whose note help does not name the flag gets the
  // exact legacy form (no --dated-by, no observedAt), which readers show as observed unknown.
  const legacyNote = (bin, args) => isNote(bin, args) && !args.includes('--dated-by');
  const skewed = fakeSpawn([
    [isLeases, { status: 0, stdout: '{"standing":"device"}' }],
    [isRevParse, { status: 0, stdout: `${sha}\n` }],
    [isHelp, { status: 0, stdout: 'usage: epr flow note ... [--measures PATH] ...\n' }],
    [legacyNote, { status: 0, stdout: '' }],
  ]);
  const skewWarnings = [];
  assert.equal(emitGateVerdict(project, 'closure', {
    success: true, seconds: 3, commit: 'abc', put: {}, root: '/repo', env: {}, spawn: skewed.spawn,
    warn: line => skewWarnings.push(line), capabilityCache: new Map(),
  }), true);
  const legacy = skewed.calls.filter(call => legacyNote(call.bin, call.args));
  assert.equal(legacy.length, 1, 'the legacy form is written once');
  assert.ok(!skewed.calls.some(call => isNote(call.bin, call.args) && call.args.includes('--dated-by')),
    'an epr that does not know --dated-by is never handed it');
  assert.ok(!legacy[0].args.some(arg => arg.startsWith('observedAt=')), 'no observed time over a HEAD date');
  assert.ok(legacy[0].args.includes(`commit=${sha}`));
  assert.match(skewWarnings.join(''), /predates --dated-by; written in the legacy form/);

  const noRecordedTime = fakeSpawn([
    [isLeases, { status: 0, stdout: '{"standing":"device"}' }],
    [isRevParse, { status: 0, stdout: `${sha}\n` }],
    [isHelp, newHelp],
    [isNote, { status: 0, stdout: '' }],
  ]);
  assert.equal(emitGateVerdict(project, 'closure', {
    success: true, seconds: 3, commit: 'abc', put: {}, root: '/repo', env: {}, spawn: noRecordedTime.spawn,
    capabilityCache: new Map(),
  }), true);
  const undatedObservation = noRecordedTime.calls.find(call => isNote(call.bin, call.args));
  assert.ok(undatedObservation.args.includes('--dated-by'));
  assert.ok(!undatedObservation.args.some(arg => arg.startsWith('observedAt=')),
    'an unavailable evidence time is unknown, never the emit clock');

  const skipped = fakeSpawn([[isLeases, { status: 0, stdout: '{"standing":"not_a_device"}' }]]);
  const warnings = [];
  assert.equal(emitGateVerdict(project, 'closure', {
    success: true, seconds: 1, commit: 'abc', put: {}, root: '/repo', env: {}, spawn: skipped.spawn,
    warn: line => warnings.push(line), capabilityCache: new Map(),
  }), true);
  assert.equal(skipped.calls.filter(call => call.bin === 'epr').length, 1);
  assert.deepEqual(warnings, []);

  // `HEAD` crosses as the sha it named here; a commit that does not resolve is not emitted.
  const unresolved = fakeSpawn([
    [isLeases, { status: 0, stdout: '{"standing":"device"}' }],
    [isRevParse, { status: 128, stdout: '' }],
  ]);
  assert.equal(emitGateVerdict(project, 'closure', {
    success: true, seconds: 1, commit: 'HEAD', put: {}, root: '/repo', env: {}, spawn: unresolved.spawn,
    warn: line => warnings.push(line), capabilityCache: new Map(),
  }), false);
  assert.ok(!unresolved.calls.some(call => isNote(call.bin, call.args)));
  assert.match(warnings.pop(), /commit HEAD does not resolve/);

  const failed = fakeSpawn([
    [isLeases, { status: 0, stdout: '{"standing":"device"}' }],
    [isRevParse, { status: 0, stdout: `${sha}\n` }],
    [isHelp, newHelp],
    [isNote, { status: 2, stdout: '', stderr: 'refused\n' }],
  ]);
  assert.equal(emitGateVerdict(project, 'closure', {
    success: true, seconds: 1, commit: 'abc', put: {}, root: '/repo', env: {}, spawn: failed.spawn,
    warn: line => warnings.push(line), capabilityCache: new Map(),
  }), false);
  assert.equal(warnings.length, 1);
  assert.match(warnings[0], /not emitted \(refused\)/);
});

test('re-emitting one recorded run probes each EPR binary once and produces byte-identical note arguments', () => {
  const isLeases = (_bin, args) => args[0] === 'peer' && args[1] === 'leases';
  const isHelp = (_bin, args) => args[0] === 'flow' && args[1] === 'note' && args.includes('--help');
  const isNote = (_bin, args) => args[0] === 'flow' && args[1] === 'note' && !args.includes('--help');
  const sha = 'abc0000000000000000000000000000000000000';
  const run = { stdout: 'bafyatt', builtAt: '2026-11-25T05:15:42.987Z' };
  const fake = fakeSpawn([
    [isLeases, { status: 0, stdout: '{"standing":"device"}' }],
    [isRevParse, { status: 0, stdout: `${sha}\n` }],
    [isHelp, { status: 0, stdout: 'usage: epr flow note [--dated-by <commit>]\n' }],
    [isNote, { status: 0, stdout: '' }],
  ]);
  const emit = () => emitGateVerdict(project, 'closure', {
    success: true, seconds: 3, commit: 'abc', put: run, root: '/repo',
    env: { EPR_BIN: '/cache/epr-one' }, spawn: fake.spawn,
  });
  assert.equal(emit(), true);
  assert.equal(emit(), true);
  const notes = fake.calls.filter(call => isNote(call.bin, call.args));
  assert.equal(notes.length, 2);
  assert.deepEqual(notes[0].args, notes[1].args);
  assert.equal(fake.calls.filter(call => call.bin === '/cache/epr-one' && isHelp(call.bin, call.args)).length, 1,
    'two emissions in one process share one capability probe');

  assert.equal(emitGateVerdict(project, 'closure', {
    success: true, seconds: 3, commit: 'abc', put: run, root: '/repo',
    env: { EPR_BIN: '/cache/epr-two' }, spawn: fake.spawn,
  }), true);
  assert.equal(fake.calls.filter(call => call.bin === '/cache/epr-two' && isHelp(call.bin, call.args)).length, 1,
    'a different EPR_BIN has its own capability probe');
});

test('a red waits a minute for the flow log, where a green gives up after five seconds', () => {
  for (const [success, bound] of [[true, 5_000], [false, 60_000]]) {
    const fake = fakeSpawn([
      [(_bin, args) => args[1] === 'leases', { status: 0, stdout: '{"standing":"device"}' }],
      [isRevParse, { status: 0, stdout: `${'a'.repeat(40)}\n` }],
      [(_bin, args) => args.includes('--help'), { status: 0, stdout: '--dated-by' }],
      [(_bin, args) => args[1] === 'note', { status: null, signal: 'SIGTERM', stdout: '' }],
    ]);
    const said = [];
    assert.equal(emitGateVerdict(project, 'closure', {
      success, seconds: 1, commit: 'abc', put: { builtAt: '2026-11-25T05:15:42Z' }, root: '/repo', env: {},
      spawn: fake.spawn, warn: line => said.push(line), capabilityCache: new Map(),
    }), false);
    const asked = fake.calls.filter(call => ['leases', 'note'].includes(call.args[1]) && !call.args.includes('--help'));
    assert.deepEqual(asked.map(call => call.opts.timeout), [bound, bound]);
    assert.match(said.join(''), new RegExp(`killed by the ${bound / 1000} s bound`));
  }
});

for (const [name, helpReply] of [
  ['timeout', () => { const error = new Error('timed out'); error.code = 'ETIMEDOUT'; throw error; }],
  ['empty output', { status: 0, stdout: '', stderr: '' }],
]) test(`a failed --dated-by probe retries once and emits timelessly after ${name}`, () => {
  const isLeases = (bin, args) => bin === 'epr' && args[0] === 'peer' && args[1] === 'leases';
  const isHelp = (bin, args) => bin === 'epr' && args[0] === 'flow' && args[1] === 'note' && args.includes('--help');
  const isNote = (bin, args) => bin === 'epr' && args[0] === 'flow' && args[1] === 'note' && !args.includes('--help');
  const fake = fakeSpawn([
    [isLeases, { status: 0, stdout: '{"standing":"device"}' }],
    [isRevParse, { status: 0, stdout: `${'a'.repeat(40)}\n` }],
    [isHelp, helpReply],
    [isNote, { status: 0, stdout: '' }],
  ]);
  const warnings = [];
  assert.equal(emitGateVerdict(project, 'closure', {
    success: true, seconds: 1, commit: 'abc',
    put: { builtAt: '2026-11-25T05:15:42Z' }, root: '/repo', env: {}, spawn: fake.spawn,
    warn: line => warnings.push(line), capabilityCache: new Map(),
  }), true);
  assert.equal(fake.calls.filter(call => isHelp(call.bin, call.args)).length, 2);
  const note = fake.calls.find(call => isNote(call.bin, call.args));
  assert.ok(!note.args.includes('--dated-by'));
  assert.ok(!note.args.some(arg => arg.startsWith('observedAt=')));
  assert.match(warnings.join(''), /capability probe failed twice; written without --dated-by or observedAt/);
});

test('a linked worktree emits and reads verdicts at the main checkout the daemon crosses', () => {
  // G1 (landing 37): a push from .worktrees/<name> wrote its verdict into that worktree's own
  // flow store, which the peer daemon (`epr peer serve --root <main checkout>`) never crosses.
  const isCommonDir = (bin, args) => bin === 'git' && args.includes('--git-common-dir');
  const isCommit = (bin, args) => bin === 'git' && args.includes('--verify');
  const isEpr = bin => bin === 'epr';
  const sha = 'abc0000000000000000000000000000000000000';
  const worktree = '/main/.worktrees/push';
  const linked = fakeSpawn([
    [isCommonDir, { status: 0, stdout: '/main/.git\n' }],
    [isCommit, { status: 0, stdout: `${sha}\n` }],
    [(bin, args) => isEpr(bin) && args[1] === 'leases', { status: 0, stdout: '{"standing":"device"}' }],
    [(bin, args) => isEpr(bin) && args[1] === 'note' && args.includes('--help'),
      { status: 0, stdout: 'usage: epr flow note ... [--dated-by <commit-oid>]\n' }],
    [(bin, args) => isEpr(bin) && args[1] === 'note', { status: 0, stdout: '' }],
    [(bin, args) => isEpr(bin) && args[1] === 'verdicts', { status: 0, stdout: '[]' }],
  ]);
  assert.equal(deviceRoot(worktree, linked.spawn), '/main');
  assert.equal(emitGateVerdict(project, 'closure', {
    success: true, seconds: 1, commit: 'HEAD', put: {}, root: worktree, env: {}, spawn: linked.spawn,
    capabilityCache: new Map(),
  }), true);
  assert.deepEqual(siblingVerdicts(project, 'closure', { root: worktree, env: {}, spawn: linked.spawn }), { candidates: [] });
  const epr = linked.calls.filter(call => isEpr(call.bin));
  // leases, the --dated-by capability probe (note --help), the note itself, then the read.
  assert.deepEqual(epr.map(call => call.args[1]), ['leases', 'note', 'note', 'verdicts']);
  for (const call of epr) {
    assert.equal(call.args[call.args.indexOf('--root') + 1], '/main', call.args.join(' '));
    assert.equal(call.opts.cwd, '/main');
  }
  // The commit that crosses is still resolved in the pushing worktree, where HEAD is.
  assert.equal(linked.calls.find(call => isCommit(call.bin, call.args)).opts.cwd, worktree);
  assert.ok(epr[2].args.includes(`commit=${sha}`));

  // A submodule, a bare repository or no answer keeps the root it was given.
  for (const [stdout, status] of [['/main/.git/modules/brit\n', 0], ['/srv/repo.git\n', 0], ['', 128], ['.git\n', 0]]) {
    const other = fakeSpawn([[isCommonDir, { status, stdout }]]);
    assert.equal(deviceRoot(worktree, other.spawn), worktree, stdout);
  }
});

function siblingReadSpawn(replies) {
  const calls = [];
  const spawn = (bin, args, opts) => {
    if (bin === 'git') return { status: 128, stdout: '', stderr: '' };
    calls.push({ bin, args, opts });
    const reply = replies[calls.length - 1];
    return typeof reply === 'function' ? reply() : reply;
  };
  return { calls, spawn };
}

const timedOut = signal => ({
  status: null,
  signal,
  stdout: '',
  stderr: '',
  error: Object.assign(new Error('spawnSync epr ETIMEDOUT'), { code: 'ETIMEDOUT' }),
});

test('siblingVerdicts retries one timeout with a longer bound and keeps the first reason', () => {
  const read = siblingReadSpawn([
    timedOut('SIGTERM'),
    { status: 0, stdout: '[{"device":"sibling-a"}]', stderr: '' },
  ]);
  assert.deepEqual(siblingVerdicts(project, 'closure', {
    root: '/repo', env: { GATE_SIBLING_READ_TIMEOUT_MS: '1000' }, spawn: read.spawn,
  }), {
    candidates: [{ source: 'sibling', device: 'sibling-a' }],
    retried: true,
    firstAttempt: 'sibling read failed: timeout after 1 s',
  });
  assert.deepEqual(read.calls.map(call => call.opts.timeout), [1_000, 4_000]);
});

test('siblingVerdicts reports both timeout bounds after its one retry', () => {
  const read = siblingReadSpawn([
    timedOut('SIGKILL'),
    timedOut('SIGTERM'),
  ]);
  const result = siblingVerdicts(project, 'closure', {
    root: '/repo', env: { GATE_SIBLING_READ_TIMEOUT_MS: '8000' }, spawn: read.spawn,
  });
  assert.deepEqual(result.candidates, []);
  assert.equal(result.error.kind, 'timeout');
  assert.match(result.error.detail, /30 s/);
  assert.match(result.why, /8 s.*30 s/);
  assert.deepEqual(read.calls.map(call => call.opts.timeout), [8_000, 30_000]);
});

test('siblingVerdicts reports a non-zero exit and does not retry it', () => {
  const read = siblingReadSpawn([{ status: 23, stdout: '', stderr: 'peer unavailable\nlater detail\n' }]);
  assert.deepEqual(siblingVerdicts(project, 'closure', { root: '/repo', env: {}, spawn: read.spawn }), {
    candidates: [],
    error: { kind: 'exit', detail: 'exit 23: peer unavailable' },
    why: 'sibling read failed: exit 23: peer unavailable',
  });
  assert.equal(read.calls.length, 1);
});

test('siblingVerdicts treats a signal kill without ETIMEDOUT as an exit and does not retry it', () => {
  const read = siblingReadSpawn([{ status: null, signal: 'SIGKILL', stdout: '', stderr: '' }]);
  assert.deepEqual(siblingVerdicts(project, 'closure', { root: '/repo', env: {}, spawn: read.spawn }), {
    candidates: [],
    error: { kind: 'exit', detail: 'killed by SIGKILL' },
    why: 'sibling read failed: killed by SIGKILL',
  });
  assert.equal(read.calls.length, 1);
});

test('siblingVerdicts reports invalid JSON and non-array JSON as parse failures', () => {
  for (const [stdout, detail] of [['{', /.+/], ['{}', /not an array/]]) {
    const read = siblingReadSpawn([{ status: 0, stdout, stderr: '' }]);
    const result = siblingVerdicts(project, 'closure', { root: '/repo', env: {}, spawn: read.spawn });
    assert.deepEqual(result.candidates, []);
    assert.equal(result.error.kind, 'parse');
    assert.match(result.error.detail, detail);
    assert.equal(read.calls.length, 1);
  }
});

test('siblingVerdicts reports a thrown spawn error', () => {
  const read = siblingReadSpawn([() => { throw new Error('epr could not spawn\nsecond line'); }]);
  assert.deepEqual(siblingVerdicts(project, 'closure', { root: '/repo', env: {}, spawn: read.spawn }), {
    candidates: [],
    error: { kind: 'spawn', detail: 'epr could not spawn' },
    why: 'sibling read failed: epr could not spawn',
  });
  assert.equal(read.calls.length, 1);
});

test('siblingVerdicts keeps the successful first-read object unchanged', () => {
  const read = siblingReadSpawn([{ status: 0, stdout: '[{"device":"sibling-a"}]', stderr: '' }]);
  assert.deepEqual(siblingVerdicts(project, 'closure', { root: '/repo', env: {}, spawn: read.spawn }), {
    candidates: [{ source: 'sibling', device: 'sibling-a' }],
  });
  assert.equal(read.calls.length, 1);
  assert.equal(read.calls[0].opts.timeout, 5_000);
});

const seed = '9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60';
const publicKey = 'd75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a';

function evidenceFixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'gate-evidence-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  for (const name of ['brit', 'brit-build-ref']) {
    writeFileSync(join(root, name), '#!/bin/sh\nexit 0\n');
    chmodSync(join(root, name), 0o755);
  }
  return {
    root,
    env: { BRIT_BIN: join(root, 'brit'), BRIT_BUILD_REF_BIN: join(root, 'brit-build-ref'), PATH: '' },
  };
}

// Model committed Rust source separately from the checkout: no source files are
// written in this fixture, so evidence must use the requested commit's bytes.
function readEvidenceFixture(t, {
  gateProject = project,
  text = `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/data.json"));
include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/absent.json"));
include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/schemas/", $name));`,
  declared = sources,
} = {}) {
  const { root, env } = evidenceFixture(t);
  const files = {
    [`${project.dir}/Cargo.toml`]: '[package]',
    [`${project.dir}/src/lib.rs`]: text,
  };
  return ({ commit = 'abc', tree = 'tree1', oids = {}, status = '', unreadable = false } = {}) => {
    const { spawn, calls } = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      [(bin, args) => isRevParse(bin, args) && args[1].endsWith('^{tree}'), { status: tree ? 0 : 128, stdout: tree || '' }],
      [(bin, args) => isRevParse(bin, args) && (args[1].includes(':fixtures/') || Object.hasOwn(oids, args[1].split(':')[1])), (_bin, args) => {
        const path = args[1].slice(args[1].indexOf(':') + 1);
        const oid = Object.hasOwn(oids, path) ? oids[path] : path === 'fixtures/absent.json' ? null : `oid:${path}`;
        return { status: oid ? 0 : 128, stdout: oid || '' };
      }],
      [(bin, args) => isTree(bin, args) && args.includes('--name-only'), { status: 0, stdout: Object.keys(files).join('\0') + '\0' }],
      [isShow, (_bin, args) => {
        const path = args[1].slice(args[1].indexOf(':') + 1);
        if (path === project.manifestPath) return { status: 0, stdout: JSON.stringify({ steps: { 'cargo-build-storage': { inputs: { sources: declared } } } }) };
        return !unreadable && Object.hasOwn(files, path) ? { status: 0, stdout: files[path] } : { status: 128, stdout: '' };
      }],
      ...closureReplies,
      [isStatus, { status: 0, stdout: status }],
      [isFind, { status: 0, stdout: '[]' }],
    ]);
    return { result: gateEvidence(gateProject, { root, env, commit, spawn }), calls };
  };
}

test('paths scope hashes sorted file and directory OIDs at the commit, retaining absent paths', t => {
  const inspect = readEvidenceFixture(t);
  const { result, calls } = inspect();
  assert.equal(result.line, 'miss; closure scope paths (3 reads)');
  const reads = { scope: 'paths', oids: [
    { path: 'fixtures/absent.json', oid: null },
    { path: 'fixtures/data.json', oid: 'oid:fixtures/data.json' },
    { path: 'fixtures/schemas', oid: 'oid:fixtures/schemas' },
  ] };
  assert.equal(result.key, closureKey({
    project, fingerprints: [{ step: 'cargo-build-storage', fingerprint: 'bafy-a' }],
    manifestBlob: 'blob1', ...closureMaterial, reads,
  }));
  for (const { path } of reads.oids) {
    assert.ok(calls.some(c => isRevParse(c.bin, c.args) && c.args[1] === `abc:${path}`));
  }
  assert.ok(calls.some(c => isShow(c.bin, c.args) && c.args[1] === `abc:${project.dir}/src/lib.rs`));
  assert.notEqual(inspect({ commit: 'changed-read', tree: 'tree2', oids: { 'fixtures/data.json': 'changed' } }).result.key, result.key);
  assert.notEqual(inspect({ commit: 'new-file', tree: 'tree3', oids: { 'fixtures/absent.json': 'appeared' } }).result.key, result.key);
  assert.notEqual(inspect({ commit: 'changed-dir', tree: 'tree4', oids: { 'fixtures/schemas': 'changed-tree' } }).result.key, result.key);
  assert.equal(inspect({ commit: 'unrelated-file', tree: 'tree5' }).result.key, result.key,
    'unrelated repository changes do not widen a resolved read closure');
});

test('tree scope changes the key when any repository file changes', t => {
  const inspect = readEvidenceFixture(t, { text: 'include_str!(unknown!());' });
  const first = inspect();
  assert.equal(first.result.line, 'miss; closure scope tree (unresolved reads)');
  assert.notEqual(inspect({ commit: 'changed-file', tree: 'tree2' }).result.key, first.result.key);
  assert.equal(inspect({ commit: 'same-bytes', tree: 'tree1' }).result.key, first.result.key);
});

test('equal trees under different commits share a closure key', async function equal_trees_share_a_closure_key(t) {
  const root = mkdtempSync(join(tmpdir(), 'gate-evidence-eq-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const cleanEnv = { ...process.env };
  for (const key of [
    'GIT_DIR',
    'GIT_WORK_TREE',
    'GIT_INDEX_FILE',
    'GIT_PREFIX',
    'GIT_COMMON_DIR',
    'GATE_COMMIT',
  ]) delete cleanEnv[key];
  Object.assign(cleanEnv, {
    GIT_CEILING_DIRECTORIES: dirname(root),
    GIT_CONFIG_NOSYSTEM: '1',
    GIT_CONFIG_GLOBAL: '/dev/null',
    HOME: root,
    GIT_AUTHOR_NAME: 'Test Author',
    GIT_AUTHOR_EMAIL: 'author@example.test',
    GIT_COMMITTER_NAME: 'Test Committer',
    GIT_COMMITTER_EMAIL: 'committer@example.test',
    GIT_AUTHOR_DATE: '2026-10-31T12:00:00Z',
    GIT_COMMITTER_DATE: '2026-10-31T12:00:00Z',
  });
  const git = (...args) => spawnSync('git', args, { cwd: root, env: cleanEnv, encoding: 'utf8' });
  assert.equal(git('init').status, 0);
  mkdirSync(join(root, 'fixture', 'src'), { recursive: true });
  mkdirSync(join(root, 'genesis', 'orchestrator'), { recursive: true });
  writeFileSync(join(root, 'fixture', 'build-manifest.json'), JSON.stringify({
    steps: { s: { inputs: { sources: ['fixture/src/**'] } } },
  }));
  writeFileSync(join(root, 'fixture', 'justfile'), 'gate:\n  true\n');
  writeFileSync(join(root, 'genesis', 'orchestrator', 'run-local-gate.sh'), '#!/bin/sh\n');
  writeFileSync(join(root, 'fixture', 'Cargo.toml'), '[package]\nname="fixture"\nversion="0.1.0"\n');
  writeFileSync(join(root, 'fixture', 'src', 'lib.rs'),
    'const X: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data.json"));\n');
  writeFileSync(join(root, 'data.json'), '{"v":1}\n');
  git('add', '.');
  assert.equal(git('commit', '-m', 'R').status, 0);
  writeFileSync(join(root, 'fixture', 'note'), 'A\n');
  git('add', '.');
  assert.equal(git('commit', '-m', 'A').status, 0);
  const a = git('rev-parse', 'HEAD').stdout.trim();
  const aTree = git('rev-parse', 'HEAD^{tree}').stdout.trim();
  const b = git('commit-tree', aTree, '-p', a, '-m', 'other').stdout.trim();
  writeFileSync(join(root, 'data.json'), '{"v":2}\n');
  git('add', '.');
  assert.equal(git('commit', '-m', 'C').status, 0);
  const c = git('rev-parse', 'HEAD').stdout.trim();

  const brit = join(root, 'brit');
  const buildRef = join(root, 'brit-build-ref');
  writeFileSync(brit,
    `#!/bin/sh\nprintf '{"fingerprints":[{"step":"%s","fingerprint":"%s"}]}' "$5" "$(git -C '${root}' rev-parse "$7^{tree}")"\n`);
  writeFileSync(buildRef, '#!/bin/sh\nprintf "[]"\n');
  chmodSync(brit, 0o755);
  chmodSync(buildRef, 0o755);
  const env = {
    ...cleanEnv,
    BRIT_BIN: brit,
    BRIT_BUILD_REF_BIN: buildRef,
    PATH: cleanEnv.PATH || '',
  };
  const isoSpawn = (cmd, args, opts) => spawnSync(cmd, args, {
    ...opts,
    env: { ...cleanEnv, ...(opts?.env || {}) },
  });
  const projects = [
    {
      name: 'fixture-tree',
      dir: 'fixture',
      manifestPath: 'fixture/build-manifest.json',
      steps: ['s'],
      run: { kind: 'just', recipe: 'gate' },
    },
    {
      name: 'fixture-paths',
      dir: 'fixture',
      manifestPath: 'fixture/build-manifest.json',
      steps: ['s'],
      run: { kind: 'just', recipe: 'gate', cargo: { workspace: 'fixture' } },
    },
  ];
  for (const gateProject of projects) {
    const at = commit => gateEvidence(gateProject, { root, commit, env, spawn: isoSpawn });
    const resultA = at(a);
    const resultB = at(b);
    const resultC = at(c);
    assert.equal(resultA.key, resultB.key);
    assert.equal(resultA.material, resultB.material);
    assert.ok(!resultA.material.includes(a));
    assert.ok(!resultA.material.includes(b));
    if (gateProject.run.cargo) assert.match(resultA.line, /closure scope paths \(1 reads\)/);
    assert.notEqual(resultC.key, resultA.key);
  }
});

// Backlog steward-device-arrival-open-items row 7, through the real closure functions on a real
// repository: two gate projects share one cargo step; the live-corpus test file's reads carry a
// `gate-reads(fixture-live)` scope. A documentation commit keeps the workspace key (evidence hit)
// and moves the live-corpus key; a Rust source commit moves the workspace key.
test('a scoped live-corpus read re-keys only its own project; a Rust change still re-keys the workspace', t => {
  const root = mkdtempSync(join(tmpdir(), 'gate-evidence-live-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const cleanEnv = { ...process.env };
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'GIT_COMMON_DIR', 'GATE_COMMIT']) delete cleanEnv[key];
  Object.assign(cleanEnv, {
    GIT_CEILING_DIRECTORIES: dirname(root),
    GIT_CONFIG_NOSYSTEM: '1',
    GIT_CONFIG_GLOBAL: '/dev/null',
    HOME: root,
    GIT_AUTHOR_NAME: 'Test Author',
    GIT_AUTHOR_EMAIL: 'author@example.test',
    GIT_COMMITTER_NAME: 'Test Committer',
    GIT_COMMITTER_EMAIL: 'committer@example.test',
    GIT_AUTHOR_DATE: '2026-11-17T12:00:00Z',
    GIT_COMMITTER_DATE: '2026-11-17T12:00:00Z',
  });
  const git = (...args) => spawnSync('git', args, { cwd: root, env: cleanEnv, encoding: 'utf8' });
  const commit = message => {
    git('add', '.');
    assert.equal(git('commit', '-m', message).status, 0);
    return git('rev-parse', 'HEAD').stdout.trim();
  };
  assert.equal(git('init').status, 0);
  for (const dir of ['ws/tests', 'ws/src', 'genesis/orchestrator', 'docs']) mkdirSync(join(root, dir), { recursive: true });
  writeFileSync(join(root, 'ws', 'build-manifest.json'), JSON.stringify({
    steps: { s: { inputs: { sources: ['ws/**'] } } },
  }));
  writeFileSync(join(root, 'justfile'), 'gate:\n  true\nlive:\n  true\n');
  writeFileSync(join(root, 'genesis', 'orchestrator', 'run-local-gate.sh'), '#!/bin/sh\n');
  writeFileSync(join(root, 'ws', 'Cargo.toml'), '[package]\nname="ws"\nversion="0.1.0"\n');
  writeFileSync(join(root, 'ws', 'src', 'lib.rs'), 'pub fn one() -> u8 { 1 }\n');
  writeFileSync(join(root, 'ws', 'tests', 'fixture.rs'),
    'const X: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../data.json"));\n');
  writeFileSync(join(root, 'ws', 'tests', 'live.rs'), `fn repo_root() -> PathBuf {
    // gate-reads(fixture-live): docs
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p
}
`);
  writeFileSync(join(root, 'data.json'), '{"v":1}\n');
  writeFileSync(join(root, 'docs', 'a.md'), '# a\n');
  const base = commit('base');
  writeFileSync(join(root, 'docs', 'scratch.md'), '# a documentation edit\n');
  const docs = commit('docs');
  writeFileSync(join(root, 'ws', 'src', 'lib.rs'), 'pub fn one() -> u8 { 2 }\n');
  const rust = commit('rust');

  const brit = join(root, 'brit');
  const buildRef = join(root, 'brit-build-ref');
  // The step fingerprint follows the step's own sources (ws/**), as brit's does.
  writeFileSync(brit,
    `#!/bin/sh\nprintf '{"fingerprints":[{"step":"%s","fingerprint":"%s"}]}' "$5" "$(git -C '${root}' rev-parse "$7:ws")"\n`);
  writeFileSync(buildRef, '#!/bin/sh\nprintf "[]"\n');
  chmodSync(brit, 0o755);
  chmodSync(buildRef, 0o755);
  const env = { ...cleanEnv, BRIT_BIN: brit, BRIT_BUILD_REF_BIN: buildRef, PATH: cleanEnv.PATH || '' };
  const isoSpawn = (cmd, args, opts) => spawnSync(cmd, args, { ...opts, env: { ...cleanEnv, ...(opts?.env || {}) } });
  const gateProject = (name, recipe) => ({
    name, dir: 'ws', manifestPath: 'ws/build-manifest.json', steps: ['s'],
    run: { kind: 'root-just', recipe, cargo: { workspace: 'ws' } },
  });
  const workspace = gateProject('fixture-ws', 'gate');
  const live = gateProject('fixture-live', 'live');
  const at = (gp, rev) => gateEvidence(gp, { root, commit: rev, env, spawn: isoSpawn });

  const ws = [base, docs, rust].map(rev => at(workspace, rev));
  const lv = [base, docs, rust].map(rev => at(live, rev));
  assert.match(ws[0].line, /closure scope paths \(1 reads\)/, 'the workspace keys on data.json alone');
  assert.match(lv[0].line, /closure scope paths \(2 reads\)/, 'the live project keys on data.json and docs');
  assert.equal(ws[1].key, ws[0].key, 'a documentation commit keeps the workspace closure: its evidence still hits');
  assert.notEqual(lv[1].key, lv[0].key, 'a documentation commit re-keys the live-corpus project');
  assert.notEqual(ws[2].key, ws[1].key, 'a Rust source change still re-keys the workspace');
  assert.notEqual(lv[2].key, lv[1].key, 'a Rust source change re-keys the live-corpus project too');
});

test('non-Rust projects and Cargo steps without covered Rust files get unknown tree scope', t => {
  for (const options of [
    { gateProject: { ...project, run: { kind: 'root-just', recipe: 'gate' } } },
    { declared: ['package.json'] },
  ]) {
    const { result, calls } = readEvidenceFixture(t, options)();
    assert.equal(result.line, 'miss; closure scope tree (unknown reads)');
    assert.ok(!calls.some(c => isShow(c.bin, c.args) && c.args[1].endsWith('.rs')));
    if (options.gateProject) assert.ok(!calls.some(c => isTree(c.bin, c.args) && c.args.includes('--name-only')));
  }
});

test('an unreadable Rust source falls back to tree scope and a missing tree refuses evidence', t => {
  const inspect = readEvidenceFixture(t);
  assert.equal(inspect({ unreadable: true }).result.line, 'miss; closure scope tree (unknown reads)');
  const { result, calls } = inspect({ tree: null });
  assert.equal(result.line, 'unavailable (read tree absent at abc)');
  assert.equal(result.key, undefined);
  assert.ok(!calls.some(c => isFind(c.bin, c.args)));
});

test('D5: one unverifiable note under the step vetoes reuse even beside a green of our own', () => {
  const vetoed = { commit: 'deadbeefcafe', reason: 'signature does not verify against agentId "aa"' };
  const decided = reusableHit({ rows: [greenRow], dirty: false, unverifiable: [vetoed] }, { ...reuseContext, selectorCheck: unexpectedSelector });
  assert.equal(decided.reuse, false);
  assert.match(decided.why, /^unverifiable note under this step at deadbeefc: signature does not verify/);
  assert.match(decided.why, /vetoes/);
});

test('dirtyPaths checks read files, directories and absent paths, or the whole tree except exhaust', t => {
  const resolved = readEvidenceFixture(t)({ status: ' M fixtures/data.json\n' });
  assert.equal(resolved.result.dirty, true);
  const paths = resolved.calls.find(c => isStatus(c.bin, c.args)).args;
  for (const path of ['fixtures/absent.json', 'fixtures/data.json', 'fixtures/schemas']) assert.ok(paths.includes(path));
  assert.ok(!paths.includes('.'));
  const tree = readEvidenceFixture(t, { text: 'include_str!(unknown!());', declared: [`${project.dir}/src/**`] })({
    status: ' M .claude/data/failure-taxonomy.json\n',
  });
  assert.equal(tree.result.dirty, true);
  assert.ok(tree.calls.find(c => isStatus(c.bin, c.args)).args.includes('.'));
  assert.equal(reusableHit({ ...tree.result, rows: [greenRow] }, reuseContext).reuse, false);
});

test('read scans are cached per project and commit, and moving refs invalidate the cache', t => {
  const inspect = readEvidenceFixture(t);
  const first = inspect({ commit: 'HEAD' });
  assert.match(first.result.line, /scope paths/);
  const cached = inspect({ commit: 'HEAD' });
  assert.equal(cached.result.key, first.result.key);
  assert.ok(!cached.calls.some(c => isTree(c.bin, c.args) && c.args.includes('--name-only')));
  const moved = inspect({ commit: 'HEAD', tree: 'tree2' });
  assert.ok(moved.calls.some(c => isShow(c.bin, c.args) && c.args[1].endsWith('/src/lib.rs')));
  const otherCommit = inspect({ commit: 'other', tree: 'tree2' });
  assert.ok(otherCommit.calls.some(c => isShow(c.bin, c.args) && c.args[1].endsWith('/src/lib.rs')));
});

test('selfAgentId derives the RFC 8032 public key from the common-dir seed', t => {
  const { root } = evidenceFixture(t);
  mkdirSync(join(root, 'common/brit'), { recursive: true });
  writeFileSync(join(root, 'common/brit/agent-key'), Buffer.from(seed, 'hex'));
  for (const common of ['common', join(root, 'common')]) {
    const { spawn, calls } = fakeSpawn([[isRevParse, { status: 0, stdout: `${common}\n` }]]);
    assert.equal(selfAgentId(root, spawn, { env: { PATH: '' } }), publicKey);
    assert.deepEqual(calls[0].args, ['rev-parse', '--git-common-dir']);
    assert.equal(calls[0].opts.cwd, root);
  }
});

test('selfAgentId returns null for missing or wrong-length keys and refused git reads', t => {
  const { root } = evidenceFixture(t);
  const { spawn } = fakeSpawn([[isRevParse, { status: 0, stdout: '.git\n' }]]);
  const noBrit = { env: { PATH: '' } };
  assert.equal(selfAgentId(root, spawn, noBrit), null);
  mkdirSync(join(root, '.git/brit'), { recursive: true });
  for (const length of [0, 31, 33, 64]) {
    writeFileSync(join(root, '.git/brit/agent-key'), Buffer.alloc(length));
    assert.equal(selfAgentId(root, spawn, noBrit), null);
  }
  assert.equal(selfAgentId(root, () => { throw new Error('unreadable'); }, noBrit), null);
});

test('selfAgentId asks brit-build-ref signer --json first and reads the seed only when brit predates the verb', t => {
  const { root, env } = evidenceFixture(t);
  mkdirSync(join(root, '.git/brit'), { recursive: true });
  writeFileSync(join(root, '.git/brit/agent-key'), Buffer.from(seed, 'hex'));
  const other = 'ab'.repeat(32);
  const cases = [
    // brit knows the verb: its answer is the answer, even against a seed file that disagrees.
    [{ status: 0, stdout: `{"agentId":"${other}"}\n`, stderr: '' }, other, 'signer', 'brit names the key'],
    [{ status: 0, stdout: '{"agentId":null}\n', stderr: '' }, null, 'signer', 'brit says no key exists'],
    [{ status: 1, stdout: '', stderr: 'Error: cannot load the repository signer key\n\nCaused by:\n    0: seed has 31 bytes\n' }, null, 'signer', 'brit cannot load the key'],
    [{ status: 0, stdout: 'garbage\n', stderr: '' }, null, 'signer', 'brit printed something else'],
    // the pinned brit (76ba95d8a0): clap usage error, exit 2 → the seed read, as before the pin move.
    [OLD_BRIT_SIGNER, publicKey, 'agent-key', 'old brit falls back to the seed'],
    [{ status: 2, stdout: '', stderr: "error: unexpected argument '--json'\n" }, null, 'signer', 'another usage error is not the fallback'],
  ];
  for (const [reply, expected, via, why] of cases) {
    const { spawn, calls } = fakeSpawn([
      [isSigner, reply],
      [(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }],
    ]);
    assert.equal(selfAgentId(root, spawn, { env }), expected, why);
    assert.deepEqual(calls[0].args, ['--repo', root, 'signer', '--json']);
    assert.equal(calls[0].bin, env.BRIT_BUILD_REF_BIN);
    assert.equal(calls[0].opts.env, env, 'the signer is asked under the caller\'s env, as the rest of the gate is');
    // signerIdentity is the owner of the rule; selfAgentId is its agentId, and `via` names who answered.
    const { spawn: again, calls: onlyOnce } = fakeSpawn([[isSigner, reply], [(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }]]);
    assert.deepEqual(signerIdentity(root, again, { env }), { agentId: expected, via }, why);
    assert.equal(onlyOnce.filter(c => isSigner(c.bin, c.args)).length, 1, 'signer --json is asked exactly once per identity read');
  }
  // An explicit buildRefBin is the one asked, whatever env names.
  const { spawn: explicit, calls: explicitCalls } = fakeSpawn([[isSigner, { status: 0, stdout: `{"agentId":"${other}"}\n`, stderr: '' }]]);
  assert.equal(selfAgentId(root, explicit, { env, buildRefBin: '/elsewhere/brit-build-ref' }), other);
  assert.equal(explicitCalls[0].bin, '/elsewhere/brit-build-ref');
  // No brit-build-ref resolvable at all: the seed read stands (nothing else can answer).
  const { spawn: bare } = fakeSpawn([[(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }]]);
  assert.equal(selfAgentId(root, bare, { env: { PATH: '' } }), publicKey);
  assert.deepEqual(signerIdentity(root, bare, { env: { PATH: '' } }), { agentId: publicKey, via: 'agent-key' });
});

test('selfAgentId runs the real signer streams through the pinned and the new brit doubles', t => {
  const { root } = evidenceFixture(t);
  // The seed fallback asks git for the common dir with the real spawn: this root must be a repository.
  assert.equal(spawnSync('git', ['init', '-q', '.'], { cwd: root }).status, 0);
  mkdirSync(join(root, '.git/brit'), { recursive: true });
  writeFileSync(join(root, '.git/brit/agent-key'), Buffer.from(seed, 'hex'));
  const stubDir = mkdtempSync(join(tmpdir(), 'brit-signer-stub-'));
  t.after(() => rmSync(stubDir, { recursive: true, force: true }));
  const bin = join(stubDir, 'brit-build-ref');
  const install = body => { writeFileSync(bin, `#!/bin/sh\n${body}\n`); chmodSync(bin, 0o755); };
  const env = { BRIT_BUILD_REF_BIN: bin, PATH: '' };
  const otherKey = 'cd'.repeat(32);
  install(`[ "$3 $4" = "signer --json" ] || exit 9\nprintf '{"agentId":"%s"}\\n' ${otherKey}`);
  assert.equal(selfAgentId(root, undefined, { env }), otherKey);
  install(`printf "error: unrecognized subcommand 'signer'\\n\\nUsage: brit-build-ref [OPTIONS] <COMMAND>\\n\\nFor more information, try '--help'.\\n" >&2\nexit 2`);
  assert.equal(selfAgentId(root, undefined, { env }), publicKey);
  install("echo '{\"agentId\":null}'");
  assert.equal(selfAgentId(root, undefined, { env }), null);
});

// A CIDv1 (dag-cbor 0x71, sha2-256 0x12, 32 bytes): the attested output a row must carry to be reused.
const OUTPUT_CID = [1, 0x71, 0x12, 0x20, ...Array(32).fill(7)];
const legacyGreen = { commit: `aaaaaaaaa1${'0'.repeat(30)}`, attestation: { success: true, agentId: publicKey, builtAt: '2026-10-24T12:00:00Z', outputCid: OUTPUT_CID } };
const greenRow = at3Row(legacyGreen.commit);
// brit at 7e4a83115e: `signer --json` names the repository key; the pinned 76ba95d8a0 has no such subcommand.
const signerReply = [isSigner, { status: 0, stdout: `{"agentId":"${publicKey}"}\n`, stderr: '' }];
const OLD_BRIT_SIGNER = { status: 2, stdout: '', stderr: "error: unrecognized subcommand 'signer'\n\nUsage: brit-build-ref [OPTIONS] <COMMAND>\n\nFor more information, try '--help'.\n" };
const cleanEvidence = { rows: [greenRow], key: 'closure', dirty: false };
const reuseContext = { selfId: publicKey, enabled: true, mode: 'reuse', selectorCheck: () => ({ ok: true }) };
const unexpectedSelector = () => { throw new Error('selector must not be consulted'); };
const siblingGreen = {
  source: 'sibling', device: 'did:key:z6Mksibling0001', project: project.name, closure: 'closure',
  commit: `51b11d951${'0'.repeat(31)}`, success: true, seconds: 12, at: '2026-10-24T12:00:00Z', headSeq: 7,
};

test('reusableHit refuses report mode before all other checks', () => {
  assert.deepEqual(reusableHit({}, { mode: 'report', enabled: false, selfId: null, selectorCheck: unexpectedSelector }), { reuse: false, why: 'report-only' });
});

test('reusableHit refuses a project not enabled before checking the workspace key', () => {
  assert.deepEqual(reusableHit({}, { ...reuseContext, enabled: false, selfId: null, selectorCheck: unexpectedSelector }), { reuse: false, why: 'project not enabled for reuse' });
});

test('reusableHit refuses a missing workspace key before checking rows', () => {
  assert.deepEqual(reusableHit({}, { ...reuseContext, selfId: null, selectorCheck: unexpectedSelector }), { reuse: false, why: 'no workspace key' });
});

test('reusableHit refuses the newest red even when an older attestation is green', function reuse_never_overrules_a_newer_red() {
  const newer = { commit: 'bbbbbbbbb2', attestation: { success: false, agentId: 'other', builtAt: '2026-10-24T13:00:00Z' } };
  for (const rows of [[greenRow, newer], [newer, greenRow]]) {
    assert.deepEqual(reusableHit({ rows, dirty: true }, { ...reuseContext, selectorCheck: unexpectedSelector }), { reuse: false, why: 'newest attestation is red' });
  }
});

test('reusableHit names a closure with no attestation as a miss, not as red', () => {
  assert.deepEqual(reusableHit({ rows: [], dirty: false }, { ...reuseContext, selectorCheck: unexpectedSelector }), { reuse: false, why: 'no attestation for this closure yet' });
});

test('reusableHit refuses another signer before checking dirty inputs', () => {
  const row = { ...greenRow, attestation: { ...greenRow.attestation, agentId: 'f'.repeat(64) } };
  assert.deepEqual(reusableHit({ rows: [row], dirty: true }, { ...reuseContext, selectorCheck: unexpectedSelector }), { reuse: false, why: 'signer ffffffffffff is not this workspace' });
});

test('reusableHit refuses dirty declared inputs before consulting the selector', () => {
  assert.deepEqual(reusableHit({ ...cleanEvidence, dirty: true }, { ...reuseContext, selectorCheck: unexpectedSelector }), { reuse: false, why: 'declared inputs dirty' });
});

test('reusableHit refuses unknown working tree state before consulting the selector', () => {
  for (const dirty of [null, undefined]) {
    assert.deepEqual(reusableHit({ ...cleanEvidence, dirty }, { ...reuseContext, selectorCheck: unexpectedSelector }), { reuse: false, why: 'working tree state unknown' });
  }
});

test('a legacy signature never supplies a diff base, even on an apparently matching attachment', () => {
  for (const row of [legacyGreen, epochRow(legacyGreen.commit, 2), epochRow('b'.repeat(40), 2)]) {
    const evidence = { ...cleanEvidence, project: project.name, rows: [row] };
    const miss = reusableHit(evidence, { ...reuseContext, selectorCheck: unexpectedSelector });
    assert.equal(miss.reuse, false);
    assert.match(miss.why, /no signed commit/);
    const sibling = reusableHit(evidence, { ...reuseContext, candidates: [siblingGreen],
      admitCandidate: () => true, selectorCheck: commit => {
        assert.equal(commit, siblingGreen.commit);
        return { ok: true };
      } });
    assert.equal(sibling.row, siblingGreen);
  }
});

test('reusableHit preserves the selector refusal message', () => {
  assert.deepEqual(reusableHit(cleanEvidence, { ...reuseContext, selectorCheck: commit => {
    assert.equal(commit, greenRow.commit);
    return { ok: false, message: 'attested commit unreadable' };
  } }), { reuse: false, why: 'attested commit unreadable' });
});

test('reusableHit accepts only the newest green self-signed row without mutating evidence', function reuse_accepts_only_self_signed_newest_green() {
  const older = { ...greenRow, attestation: { ...greenRow.attestation, success: false, builtAt: '2026-10-24T11:00:00Z' } };
  const rows = Object.freeze([older, greenRow]);
  assert.deepEqual(reusableHit({ ...cleanEvidence, rows }, reuseContext), { reuse: true, row: greenRow });
  assert.equal(rows[0], older);
});

test('reusableHit accepts an admitted sibling green and labels its independence', function reuse_accepts_admitted_sibling_green() {
  assert.deepEqual(reusableHit(
    { rows: [], key: 'closure', project: project.name, dirty: false },
    { ...reuseContext, candidates: [siblingGreen], admitCandidate: () => true },
  ), { reuse: true, row: siblingGreen, independence: 'sibling' });
});

test('reusableHit refuses a sibling candidate the admission callback does not admit', () => {
  assert.deepEqual(reusableHit(
    { rows: [], key: 'closure', project: project.name, dirty: false },
    { ...reuseContext, candidates: [siblingGreen], admitCandidate: () => false, selectorCheck: unexpectedSelector },
  ), { reuse: false, why: 'no attestation for this closure yet' });
});

test('a sibling red forces a local run without ordering device clocks', function sibling_red_forces_local_run() {
  const red = { ...siblingGreen, success: false, at: '2020-01-01T00:00:00Z' };
  assert.deepEqual(reusableHit(
    { rows: [], key: 'closure', project: project.name, dirty: false },
    { ...reuseContext, candidates: [siblingGreen, red], admitCandidate: () => true, selectorCheck: unexpectedSelector },
  ), { reuse: false, why: 'sibling verdict is red' });
});

test('a released carry admits its late green alone, but a later red from either carrier vetoes reuse', () => {
  const evidence = { rows: [], key: 'closure', project: project.name, dirty: false };
  assert.deepEqual(reusableHit(evidence, {
    ...reuseContext, candidates: [siblingGreen], admitCandidate: () => true,
  }), { reuse: true, row: siblingGreen, independence: 'sibling' });
  const lateRed = { ...siblingGreen, commit: 'released-red', success: false };
  assert.deepEqual(reusableHit(evidence, {
    ...reuseContext, candidates: [siblingGreen, lateRed], admitCandidate: () => true,
    selectorCheck: unexpectedSelector,
  }), { reuse: false, why: 'sibling verdict is red' });
});

test('a local red and sibling green force a local run', () => {
  const localRed = { commit: 'local-red', attestation: { success: false, agentId: publicKey } };
  assert.deepEqual(reusableHit(
    { rows: [localRed], key: 'closure', project: project.name, dirty: false },
    { ...reuseContext, candidates: [siblingGreen], admitCandidate: () => true, selectorCheck: unexpectedSelector },
  ), { reuse: false, why: 'local attestation is red' });
});

test('dirty inputs force a run despite an admitted sibling green', () => {
  assert.deepEqual(reusableHit(
    { rows: [], key: 'closure', project: project.name, dirty: true },
    { ...reuseContext, candidates: [siblingGreen], admitCandidate: () => true, selectorCheck: unexpectedSelector },
  ), { reuse: false, why: 'declared inputs dirty' });
});

test('a selector-changing sibling commit forces a run', () => {
  assert.deepEqual(reusableHit(
    { rows: [], key: 'closure', project: project.name, dirty: false },
    { ...reuseContext, candidates: [siblingGreen], admitCandidate: () => true, selectorCheck: commit => {
      assert.equal(commit, siblingGreen.commit);
      return { ok: false, message: 'changed since sibling verdict' };
    } },
  ), { reuse: false, why: 'changed since sibling verdict' });
});

const modifiedFileDiff = path => `:100644 100644 ${'1'.repeat(40)} ${'2'.repeat(40)} M\0${path}\0`;

// F1r consumer: a typed sibling row (a Produce with a signed derivation, as `epr peer verdicts`
// prints it after its own checks) and what this device's own Task would be keyed on.
const expectedPair = { method: 'bafyreimethod0000000000000000', input: 'bafyreiinput00000000000000000' };
const typedGreen = {
  ...siblingGreen, commit: 'typedcommit1', agentId: 'ab'.repeat(32),
  derivation: {
    produce: 'bafyreiproduce000000000000000', output: 'bafyreioutput0000000000000000',
    method: expectedPair.method, input: expectedPair.input, inputForm: 'projected',
    note: 'bafyreinote00000000000000000000', signer: `ed01${'ab'.repeat(32)}`, signerBinding: 'channel-claim',
    basis: 'computed', deterministic: true,
    result: { v: 1, commit: 'typedcommit1', bytes: 'key', full: true, verdict: 'pass', findings: [] },
  },
};
const withDerivation = change => ({ ...typedGreen, derivation: { ...typedGreen.derivation, ...change } });
const withResult = change => withDerivation({ result: { ...typedGreen.derivation.result, ...change } });
const typedSiblingEvidence = { rows: [], key: 'closure', project: project.name, dirty: false };

test('typedCandidate tells a typed row, verified or refused, from a legacy row', () => {
  assert.equal(typedCandidate(siblingGreen), false);
  assert.equal(typedCandidate(typedGreen), true);
  assert.equal(typedCandidate({ ...siblingGreen, derivationRefused: 'signature-invalid' }), true);
});

test('corpus evidence requires the five successful targets and this checkout’s driver and closure', t => {
  const dir = mkdtempSync(join(tmpdir(), 'corpus-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const target of ['flow_cites', 'flow_scope', 'live_manifest_integrity', 'feedback_judge', 'feedback_readings']) {
    assert.throws(() => corpusCounts(dir));
    writeFileSync(join(dir, target), '2\n');
  }
  const targets = corpusCounts(dir);
  assert.deepEqual(corpusReceipt(dir), { targets }, 'the corpus receipt needs no view');
  assert.equal(Object.keys(targets).length, 5);
  // The measurement's receipt has its own one name, and zero scenarios is no receipt.
  assert.throws(() => corpusCounts(dir, 'measure-build-forecast'));
  writeFileSync(join(dir, 'scenarios'), '1\n');
  assert.deepEqual(corpusCounts(dir, 'measure-build-forecast'), { scenarios: 1 });
  // It must also name the view it read, without the newline: epr refuses a green whose view is malformed.
  const receipt = () => corpusReceipt(dir, 'measure-build-forecast');
  const view = '0f'.repeat(32);
  assert.throws(receipt, /ENOENT/);
  writeFileSync(join(dir, 'view'), view + '\n');
  assert.deepEqual(receipt(), { targets: { scenarios: 1 }, view });
  for (const bad of ['', '\n', view, view.toUpperCase() + '\n', view.slice(1) + '\n', view + '0\n', 'g' + view.slice(1) + '\n']) {
    writeFileSync(join(dir, 'view'), bad);
    assert.throws(receipt, /invalid (view|corpus result) for/, JSON.stringify(bad));
  }
  rmSync(join(dir, 'view'));
  mkdirSync(join(dir, 'view'));
  assert.throws(receipt, /invalid corpus result for view/);
  // A household measurement's receipt must also name the household, in the one agreed shape.
  rmSync(join(dir, 'view'), { recursive: true });
  writeFileSync(join(dir, 'view'), view + '\n');
  const asked = () => corpusReceipt(dir, 'measure-household-peers');
  const household = { peers: { james: '12D3KooW' + 'A'.repeat(44), jessica: '12D3KooW' + 'B'.repeat(44) } };
  assert.throws(asked, /ENOENT/);
  writeFileSync(join(dir, 'household'), JSON.stringify(household) + '\n');
  assert.deepEqual(asked(), { targets: { scenarios: 1 }, view, household });
  assert.deepEqual(receipt(), { targets: { scenarios: 1 }, view }, 'another measurement names none');
  for (const bad of ['', 'null', '{"peers":{}}', JSON.stringify({ ...household, dir: '/home' }), JSON.stringify({ peers: { ...household.peers, james: 'http://localhost:1' } }),
    ' '.repeat(5000)]) {
    writeFileSync(join(dir, 'household'), bad);
    assert.throws(asked, /JSON|invalid (household|corpus result) for/, JSON.stringify(bad.slice(0, 40)));
  }
  writeFileSync(join(dir, 'scenarios'), '0\n');
  assert.throws(() => corpusCounts(dir, 'measure-build-forecast'), /invalid corpus count/);
  for (const bad of ['0\n', '-1\n', '1\n2\n', '2']) {
    writeFileSync(join(dir, 'flow_cites'), bad);
    assert.throws(() => corpusCounts(dir));
  }
  const expected = { driver: 'a'.repeat(64), closure: 'b'.repeat(64) };
  const row = withResult({ ...expected, project: 'eprfs-live-corpus', targets });
  assert.equal(computedBinding(row, expected).ok, false, 'a generic pre-upgrade reader cannot attest the corpus');
  row.derivation.corpusVerified = 1;
  assert.equal(computedBinding(row, expected).ok, true);
  for (const other of [expectedPair, { ...expected, driver: 'other' }, { ...expected, closure: 'other' }]) {
    assert.equal(computedBinding(row, other).ok, false);
  }
  assert.equal(computedBinding(typedGreen, expected).ok, false);
});

test('a granted corpus Produce requires a confirmed append and never falls back to a plain verdict', t => {
  const root = mkdtempSync(join(tmpdir(), 'corpus-produce-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const env = { BIN_STORE: fixtureBinStore(root) };
  const carried = { carry: 'claim', grant: 'grant' };
  const sha = 'a'.repeat(40);
  const native = { corpus: { ...carried, targets: { flow_scope: 2 } } };
  for (const name of ['eprfs-live-corpus', 'measure-build-forecast', 'measure-household-peers']) for (const [reply, ok] of [
    [{ status: 0, stdout: 'bafy' + 'a'.repeat(55) }, true],
    [{ status: 0, stdout: '' }, false],
    [{ status: null, error: new Error('interrupted') }, false],
    [{ status: 2, stderr: 'invalid' }, false],
  ]) {
    const fake = fakeSpawn([
      [(_, args) => args[0] === 'peer', { status: 0, stdout: '{"standing":"device"}' }],
      [(bin, args) => bin === 'git' && args.includes('rev-parse'), { status: 0, stdout: sha }],
      [(_, args) => args[1] === 'gate-produce', reply],
    ]);
    assert.equal(emitGateVerdict({ name }, 'closure', {
      success: true, seconds: 1, commit: sha, put: { stdout: 'attestation' },
      root, env, spawn: fake.spawn, warn() {}, native, carried, required: true,
    }), ok);
    const receipt = fake.calls.find(c => c.args[1] === 'gate-produce');
    assert.deepEqual(JSON.parse(receipt.opts.input).verdict, native);
    assert.ok(!fake.calls.some(c => c.args[1] === 'note'));
  }
});

test('a signed result that does not name the view its receipt names is said aloud, and the append stands', t => {
  const root = mkdtempSync(join(tmpdir(), 'view-dropped-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const env = { BIN_STORE: fixtureBinStore(root) };
  const cid = 'bafy' + 'a'.repeat(55), other = 'bafy' + 'b'.repeat(55), sha = 'a'.repeat(40), view = '0f'.repeat(32);
  const log = join(root, '.eprfs/status/flows.jsonl');
  mkdirSync(dirname(log), { recursive: true });
  const row = (id, result) => JSON.stringify({ cid: id, record: { classifiedAs: ['env:project=x', 'env:resultBytes=' + Buffer.from(JSON.stringify(result)).toString('base64')] } }) + '\n';
  const cross = (receipt, text, name = 'measure-build-forecast') => {
    if (text === null) rmSync(log, { force: true }); else writeFileSync(log, text);
    const said = [];
    const fake = fakeSpawn([
      [(_, args) => args[0] === 'peer', { status: 0, stdout: '{"standing":"device"}' }],
      [(bin, args) => bin === 'git' && args.includes('rev-parse'), { status: 0, stdout: sha }],
      [(_, args) => args[1] === 'gate-produce', { status: 0, stdout: cid + '\n' }],
    ]);
    // Never a refusal: the green is appended and signed before anyone can look at it.
    assert.equal(emitGateVerdict({ name }, 'closure', {
      success: true, seconds: 1, commit: sha, put: { stdout: 'attestation' }, root, env, spawn: fake.spawn, warn() {}, notice: line => said.push(line),
      native: { corpus: { targets: { scenarios: 1 }, ...receipt } }, carried: { carry: 'claim', grant: 'grant' }, required: true,
    }), true);
    return said.join('');
  };
  const named = row(other, {}) + row(cid, { view }) + row(other, {});
  assert.equal(cross({ view }, named), '');
  assert.equal(cross({}, row(cid, {}), 'eprfs-live-corpus'), '', 'a receipt that names no view asks nothing');
  assert.match(cross({ view }, row(other, { view }) + row(cid, {})), /^\[gate\] measure-build-forecast WARNING: its signed result names no view \(this device's epr is older\)\n$/);
  assert.match(cross({ view }, row(cid, { view: '1f'.repeat(32) })), /WARNING: its signed result names another view\n$/);
  for (const unread of [null, '', row(other, { view }), `{"cid":"${cid}"\n`]) {
    assert.match(cross({ view }, unread), /WARNING: its signed result could not be read back for its view\n$/);
  }
  // The household is held to the same: read back, whatever the order of its keys.
  const household = { peers: { james: 'A', jessica: 'B' } };
  const asked = signed => cross({ view, household }, row(cid, { view, ...signed }), 'measure-household-peers');
  assert.equal(asked({ household: { peers: { jessica: 'B', james: 'A' } } }), '');
  assert.match(asked({}), /WARNING: its signed result names no household \(this device's epr is older\)\n$/);
  assert.match(asked({ household: { peers: { james: 'A', jessica: 'C' } } }), /WARNING: its signed result names another household\n$/);
  // Only the end of a long log is read, and it may begin inside a row.
  assert.equal(cross({ view }, 'x'.repeat(9 * 1024 * 1024) + '\n' + named), '');
});

test('computedBinding binds a verified row to this gate only on the same method, input and a full keyed pass', () => {
  assert.deepEqual(computedBinding(typedGreen, expectedPair), { ok: true });
  assert.deepEqual(computedBinding(withDerivation({ signerBinding: 'device-key' }), expectedPair), { ok: true });
  const notPass = "the signed result is not a full keyed pass on the row's commit";
  const refusals = [
    [{ ...siblingGreen, derivationRefused: 'signature-invalid' }, expectedPair, 'derivation refused: signature-invalid'],
    [siblingGreen, expectedPair, 'no derivation on the row'],
    [withDerivation({ basis: 'under-grant' }), expectedPair, 'basis under-grant is not computed'],
    [withDerivation({ deterministic: false }), expectedPair, 'the record is not deterministic'],
    [withDerivation({ inputForm: 'raw' }), expectedPair, 'input form raw is not projected'],
    [withDerivation({ signerBinding: 'self-asserted' }), expectedPair, 'signer binding self-asserted is not one this reader knows'],
    [withResult({ verdict: 'fail' }), expectedPair, notPass],
    [withResult({ full: false }), expectedPair, notPass],
    [withResult({ bytes: 'working-tree' }), expectedPair, notPass],
    [withResult({ v: 2 }), expectedPair, notPass],
    [withResult({ commit: 'anothercommit' }), expectedPair, notPass],
    [withDerivation({ result: null }), expectedPair, notPass],
    [typedGreen, null, 'no local derivation to compare (this gate has no native Task here)'],
    [typedGreen, { why: 'ark unavailable' }, 'no local derivation to compare (ark unavailable)'],
    [typedGreen, { ...expectedPair, method: 'bafyreiothermethod00000000000' }, 'method differs (sibling bafyreimethod000…, here bafyreiothermeth…)'],
    [typedGreen, { ...expectedPair, input: 'bafyreiotherinput000000000000' }, 'input differs (sibling bafyreiinput0000…, here bafyreiotherinpu…)'],
  ];
  for (const [row, expected, why] of refusals) {
    assert.deepEqual(computedBinding(row, expected), { ok: false, why });
  }
});

test('a measurement verdict is no computed binding and no reuse, however it is signed', () => {
  const result = { v: 1, full: true, verdict: 'pass', bytes: 'key', project: 'measure-build-forecast', commit: typedGreen.commit };
  const underGrant = { grant: 'bafygrant', signer: 'ed01aa', carry: 'bafycarry' };
  // As the native reader prints it: the grant beside the row, and no derivation to draw on.
  assert.equal(computedBinding({ ...siblingGreen, underGrant }, expectedPair).ok, false);
  // As a forged derivation: the basis alone refuses it, for this gate and for the corpus rule.
  const typed = { ...withDerivation({ basis: 'under-grant', result }), underGrant };
  for (const expected of [expectedPair, { driver: 'd', closure: 'c' }]) {
    assert.equal(computedBinding(typed, expected).why, 'basis under-grant is not computed');
  }
  assert.equal(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [typed], admitCandidate: () => true, bindDerivation: row => computedBinding(row, expectedPair),
  }).reuse, false);
  const policy = JSON.parse(readFileSync(join(import.meta.dirname, '../agentic/pool-policy.json'), 'utf8')).gate_reuse;
  for (const name of ['measure-build-forecast', 'measure-household-peers']) {
    assert.ok(!policy.projects.includes(name));
    assert.match(policy.withheld[name], /measurement, not a gate/);
  }
});

test('reusableHit reuses a bound typed sibling row and says its basis is computed', () => {
  const asked = [];
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [siblingGreen, typedGreen], admitCandidate: () => true,
    bindDerivation: row => { asked.push(row); return computedBinding(row, expectedPair); },
  }), { reuse: true, row: typedGreen, independence: 'sibling', basis: 'computed' });
  assert.deepEqual(asked, [typedGreen], 'only the typed row is bound; the legacy row beside it is never asked about');
});

test('a legacy sibling row keeps its decision exactly, and its binder is never asked', () => {
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [siblingGreen], admitCandidate: () => true,
    bindDerivation: () => { throw new Error('a legacy row is not bound'); },
  }), { reuse: true, row: siblingGreen, independence: 'sibling' });
});

test('a typed row the native reader refused is a miss with its cause, even beside a legacy green', () => {
  const refused = { ...siblingGreen, commit: 'typedcommit1', derivationRefused: 'output-not-result: the result bytes make tree x, signed y' };
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [siblingGreen, refused], admitCandidate: () => true, selectorCheck: unexpectedSelector,
    bindDerivation: () => ({ ok: true }),
  }), { reuse: false, why: 'sibling derivation refused: output-not-result: the result bytes make tree x, signed y' });
});

test('a held typed row (unknown note epoch or scheme) is absent: never a hit, never ends the search (D7)', () => {
  // Native-dev-plane design D7, unknown epoch: "verify, retain the bytes, name the record once, and
  // treat it as absent for every decision". `epr peer verdicts` prints such a row with a cause that
  // starts `held: ` (verdict_derivation.rs verify). Station C adversarial review 2026-12-17, F2.
  const held = { ...siblingGreen, commit: 'heldcommit01', derivationRefused: 'held: note epoch 2 (this reader knows 1)' };
  const context = { ...reuseContext, admitCandidate: () => true, bindDerivation: row => computedBinding(row, expectedPair) };
  assert.equal(heldDerivation(held), 'note epoch 2 (this reader knows 1)');
  assert.equal(heldDerivation({ ...held, derivationRefused: 'signature-invalid' }), null);
  assert.equal(heldDerivation(typedGreen), null);
  assert.equal(typedCandidate(held), true, 'a held row is still typed, so it is never read as a legacy row');
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, candidates: [held, typedGreen] }),
    { reuse: true, row: typedGreen, independence: 'sibling', basis: 'computed' }, 'a bound typed green read after it stands');
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, candidates: [held, siblingGreen] }),
    { reuse: true, row: siblingGreen, independence: 'sibling' }, 'a legacy green beside it stands');
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...context, selectorCheck: unexpectedSelector, candidates: [held],
    bindDerivation: () => { throw new Error('a held row is never bound'); },
  }), { reuse: false, why: 'sibling derivation held: note epoch 2 (this reader knows 1); this reader treats it as absent' },
  'alone it is a miss that names it once, and it is never reused as a legacy success');
  // An own green the selector accepts is reused whatever a held sibling row says.
  assert.deepEqual(reusableHit({ ...cleanEvidence, key: 'closure', project: project.name }, {
    ...context, candidates: [held],
  }), { reuse: true, row: greenRow });
  // A genuine refusal still ends the search: only `held: ` is absent.
  const refused = { ...held, derivationRefused: 'signature-invalid' };
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, selectorCheck: unexpectedSelector, candidates: [held, refused, typedGreen] }),
    { reuse: false, why: 'sibling derivation refused: signature-invalid' });
  // The verdict record's own red success slot is not the held note: the ordering rule (a red that
  // the green does not supersede forces a local run, steward-space D5) still applies to it.
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, selectorCheck: unexpectedSelector, candidates: [{ ...held, success: false }, typedGreen] }),
    { reuse: false, why: 'sibling verdict is red' });
});

test('a typed row that is not bound is never reused as a legacy success', () => {
  const unbound = { ...expectedPair, method: 'bafyreiothermethod00000000000' };
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [typedGreen], admitCandidate: () => true, selectorCheck: unexpectedSelector,
    bindDerivation: row => computedBinding(row, unbound),
  }), { reuse: false, why: 'sibling computed verdict not bound to this gate: method differs (sibling bafyreimethod000…, here bafyreiothermeth…)' });
  // With no binder at all (a caller that predates the typed row) a typed row is still never reused.
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [typedGreen], admitCandidate: () => true, selectorCheck: unexpectedSelector,
  }), { reuse: false, why: 'sibling computed verdict not bound to this gate: no local derivation to compare (this gate has no native Task here)' });
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [typedGreen], admitCandidate: () => true, selectorCheck: unexpectedSelector,
    bindDerivation: () => { throw new Error('ark went away'); },
  }), { reuse: false, why: 'sibling computed verdict not bound to this gate: binding unreadable (ark went away)' });
  // A separate, genuinely legacy row keeps its own policy and label: it is the row reused, with no basis.
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [typedGreen, siblingGreen], admitCandidate: () => true,
    bindDerivation: row => computedBinding(row, unbound),
  }), { reuse: true, row: siblingGreen, independence: 'sibling' });
});

test('a typed row this workspace itself signed is never a sibling verdict, and no binder is asked', () => {
  // Review of f5b6e4404b (2026-12-12): a derivation signed by the consuming workspace's own key can
  // cross back through a sibling's channel as a channel-claim row. It proves nothing a sibling did.
  const self = reuseContext.selfId;
  assert.match(self, /^[0-9a-f]{64}$/);
  const sibling = typedGreen;
  assert.equal(ownDerivation(sibling, self), false, 'another key signed it');
  const ownMultikey = withDerivation({ signer: `ed01${self}` });
  const ownBare = withDerivation({ signer: self.toUpperCase() });
  const ownAgent = { ...typedGreen, agentId: self };
  for (const own of [ownMultikey, ownBare, ownAgent]) assert.equal(ownDerivation(own, self), true);
  // Unknown is not independent: no workspace key, or a row whose signer is not a key.
  assert.equal(ownDerivation(sibling, null), true);
  assert.equal(ownDerivation(sibling, ''), true);
  assert.equal(ownDerivation(withDerivation({ signer: undefined }), self), true);
  assert.equal(ownDerivation(withDerivation({ signer: 'did:key:zSomeone' }), self), true);
  const cause = 'sibling computed verdict not bound to this gate: the record is signed by this workspace\'s own key or names no signer, so it is not a sibling\'s execution';
  for (const own of [ownMultikey, ownBare, ownAgent]) {
    assert.deepEqual(reusableHit(typedSiblingEvidence, {
      ...reuseContext, candidates: [own], admitCandidate: () => true, selectorCheck: unexpectedSelector,
      bindDerivation: () => { throw new Error('an own record is never bound'); },
    }), { reuse: false, why: cause });
  }
  // A genuine sibling's bound row beside it is still the one reused.
  const asked = [];
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [ownMultikey, typedGreen], admitCandidate: () => true,
    bindDerivation: row => { asked.push(row); return computedBinding(row, expectedPair); },
  }), { reuse: true, row: typedGreen, independence: 'sibling', basis: 'computed' });
  assert.deepEqual(asked, [typedGreen]);
});

// The live draw of 2026-12-12: shem held its own green for the closure at 42d0732ba, the
// candidate ad8651966 changed a path that selects the gate, and ethosengine's signed row sat at
// ad8651966 itself. The own refusal ended the decision and the sibling row was never read.
test('an own green refused by the selector does not hide a sibling green at this commit', () => {
  const asked = [];
  const selectorCheck = commit => {
    asked.push(commit);
    return commit === greenRow.commit
      ? { ok: false, message: 'changed since attested commit and selects this gate: a/path' }
      : { ok: true };
  };
  assert.deepEqual(reusableHit({ ...cleanEvidence, key: 'closure', project: project.name }, {
    ...reuseContext, selectorCheck, candidates: [typedGreen], admitCandidate: () => true,
    bindDerivation: row => computedBinding(row, expectedPair),
  }), { reuse: true, row: typedGreen, independence: 'sibling', basis: 'computed' });
  assert.deepEqual(asked, [greenRow.commit, typedGreen.commit], 'each row is checked against its own commit');
  asked.length = 0;
  assert.deepEqual(reusableHit({ ...cleanEvidence, key: 'closure', project: project.name }, {
    ...reuseContext, selectorCheck, candidates: [siblingGreen], admitCandidate: () => true,
  }), { reuse: true, row: siblingGreen, independence: 'sibling' }, 'a legacy sibling row keeps its own decision');
});

// Codex's review of the fix above: `epr peer verdicts` returns rows in store order, so an older
// sibling row for the same closure can be read before the one at this commit.
test('a sibling row refused by the selector does not hide a later sibling row that stands', () => {
  const stale = { ...typedGreen, commit: 'stalecommit1', derivation: { ...typedGreen.derivation, produce: 'bafyreistale', result: { ...typedGreen.derivation.result, commit: 'stalecommit1' } } };
  const asked = [];
  const selectorCheck = commit => {
    asked.push(commit);
    return commit === typedGreen.commit ? { ok: true } : { ok: false, message: `changed since ${commit}` };
  };
  const context = { ...reuseContext, selectorCheck, admitCandidate: () => true, bindDerivation: row => computedBinding(row, expectedPair) };
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, candidates: [stale, typedGreen] }),
    { reuse: true, row: typedGreen, independence: 'sibling', basis: 'computed' });
  assert.deepEqual(asked, ['stalecommit1', typedGreen.commit]);
  const staleLegacy = { ...siblingGreen, commit: 'stalecommit1' };
  const headLegacy = { ...siblingGreen, commit: typedGreen.commit };
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, candidates: [staleLegacy, headLegacy] }),
    { reuse: true, row: headLegacy, independence: 'sibling' });
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, candidates: [stale, headLegacy] }),
    { reuse: true, row: headLegacy, independence: 'sibling' }, 'a legacy row at this commit stands when the typed row is stale');
  asked.length = 0;
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, candidates: [stale, staleLegacy] }),
    { reuse: false, why: 'changed since stalecommit1' }, 'when none stands the first selector reason is the answer');
  assert.deepEqual(asked, ['stalecommit1'], 'one commit is asked about once');
  const red = { ...stale, success: false };
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, selectorCheck: unexpectedSelector, candidates: [red, typedGreen] }),
    { reuse: false, why: 'sibling verdict is red' });
  const refusedRow = { ...siblingGreen, commit: 'stalecommit1', derivationRefused: 'bad signature' };
  assert.deepEqual(reusableHit(typedSiblingEvidence, { ...context, selectorCheck: unexpectedSelector, candidates: [refusedRow, typedGreen] }),
    { reuse: false, why: 'sibling derivation refused: bad signature' });
});

test('an own green the selector accepts is reused, and no sibling row is asked about', () => {
  assert.deepEqual(reusableHit({ ...cleanEvidence, key: 'closure', project: project.name }, {
    ...reuseContext, candidates: [typedGreen], admitCandidate: () => true,
    bindDerivation: () => { throw new Error('the own green stands; no sibling row is bound'); },
  }), { reuse: true, row: greenRow });
});

test('an own green refused by the selector keeps its reason when no sibling verdict stands in', () => {
  const ownWhy = 'changed since attested commit and selects this gate: a/path';
  const base = { ...cleanEvidence, key: 'closure', project: project.name };
  const ownRefused = commit => (commit === greenRow.commit ? { ok: false, message: ownWhy } : { ok: true });
  assert.deepEqual(reusableHit(base, {
    ...reuseContext, selectorCheck: ownRefused, candidates: [siblingGreen], admitCandidate: () => false,
  }), { reuse: false, why: ownWhy }, 'an unadmitted sibling is no sibling');
  assert.deepEqual(reusableHit(base, {
    ...reuseContext, candidates: [siblingGreen], admitCandidate: () => true,
    selectorCheck: commit => (commit === greenRow.commit ? { ok: false, message: ownWhy } : { ok: false, message: 'changed since sibling verdict' }),
  }), { reuse: false, why: `${ownWhy}; no sibling verdict stands in (changed since sibling verdict)` });
  assert.deepEqual(reusableHit(base, {
    ...reuseContext, selectorCheck: ownRefused, candidates: [typedGreen], admitCandidate: () => true,
    bindDerivation: row => computedBinding(row, { ...expectedPair, input: 'bafyreianother' }),
  }).reuse, false, 'an unbound typed row is still a miss');
  assert.deepEqual(reusableHit(base, {
    ...reuseContext, selectorCheck: ownRefused, candidates: [withDerivation({})].map(row => ({ ...row, derivation: undefined, derivationRefused: 'bad signature' })), admitCandidate: () => true,
  }), { reuse: false, why: `${ownWhy}; no sibling verdict stands in (sibling derivation refused: bad signature)` });
  const red = { ...siblingGreen, success: false };
  assert.deepEqual(reusableHit(base, {
    ...reuseContext, selectorCheck: unexpectedSelector, candidates: [siblingGreen, red], admitCandidate: () => true,
  }), { reuse: false, why: 'sibling verdict is red' }, 'a sibling red vetoes before either green is read');
});

test('a typed sibling red still forces a local run before any binding is asked', () => {
  assert.deepEqual(reusableHit(typedSiblingEvidence, {
    ...reuseContext, candidates: [typedGreen, { ...typedGreen, success: false }], admitCandidate: () => true,
    selectorCheck: unexpectedSelector, bindDerivation: () => { throw new Error('a red is never bound'); },
  }), { reuse: false, why: 'sibling verdict is red' });
});

test('emitGateUse hands the device epr only the Produce, the gate, its closure and the gated commit', () => {
  const sha = 'c'.repeat(40);
  const lines = [];
  const table = reply => fakeSpawn([
    [(bin, args) => bin === 'git' && args.includes('--git-common-dir'), { status: 0, stdout: '/repo/.git\n' }],
    [(bin, args) => bin === 'git' && args.includes('--verify'), { status: 0, stdout: `${sha}\n` }],
    [(_, args) => args[0] === 'flow' && args[1] === 'gate-use', reply],
  ]);
  const emit = (row, fake) => emitGateUse(project, 'closure', {
    row, commit: 'HEAD', root: '/repo', env: {}, spawn: fake.spawn, warn: line => lines.push(line),
  });
  let fake = table({ status: 0, stdout: 'bafyreiuse0000\n', stderr: '' });
  assert.equal(emit(typedGreen, fake), 'bafyreiuse0000');
  const call = fake.calls.find(c => c.args[1] === 'gate-use');
  assert.deepEqual(call.args, ['flow', 'gate-use', '--root', '/repo']);
  assert.deepEqual(JSON.parse(call.opts.input), {
    produce: typedGreen.derivation.produce, project: project.name, closure: 'closure', commit: sha,
  });
  assert.deepEqual(lines, [`[gate] ${project.name} Use bafyreiuse0000 (of Produce ${typedGreen.derivation.produce})\n`]);

  // A refusal, an old epr, an empty answer and a thrown spawn are each one line and null: never a gate.
  for (const [reply, why] of [
    [{ status: 2, stdout: '', stderr: 'epr flow: invalid arguments: unknown flow subcommand `gate-use`\nusage…' }, 'epr flow: invalid arguments: unknown flow subcommand `gate-use`'],
    [{ status: 1, stdout: '', stderr: 'gate-use: no verified Produce folded from an admitted device\n' }, 'gate-use: no verified Produce folded from an admitted device'],
    [{ status: 0, stdout: '\n', stderr: '' }, 'gate-use exit 0'],
    [() => { throw new Error('spawn EAGAIN'); }, 'spawn EAGAIN'],
  ]) {
    lines.length = 0;
    fake = table(reply);
    assert.equal(emit(typedGreen, fake), null);
    assert.deepEqual(lines, [`[gate] ${project.name} Use not recorded: ${why}\n`]);
  }
  lines.length = 0;
  fake = table({ status: 0, stdout: 'never\n' });
  assert.equal(emit(siblingGreen, fake), null);
  assert.equal(fake.calls.length, 0, 'a row that names no Produce spawns nothing');
  assert.deepEqual(lines, [`[gate] ${project.name} Use not recorded: the reused row names no Produce\n`]);
});

test('the sibling governance class is data-driven and fails closed', function sibling_governance_class_fails_closed() {
  for (const path of [
    'genesis/orchestrator/gate-evidence.mjs',
    'genesis/orchestrator/gate-anything.mjs',
    'genesis/agentic/pool-policy.json',
    'elohim/eprfs/eprfs-peer/src/fold.rs',
    'elohim/eprfs/epr-cli/src/peer.rs',
    '.claude/epr-meta/measures.yaml',
  ]) {
    clearSiblingGovernanceCache();
    const { spawn } = fakeSpawn([
      [(bin, args) => bin === 'git' && args[0] === 'rev-parse', { status: 0, stdout: 'head\n' }],
      [(bin, args) => bin === 'git' && args[0] === 'merge-base', { status: 0, stdout: 'base\n' }],
      [(bin, args) => bin === 'git' && args[0] === 'diff', { status: 0, stdout: modifiedFileDiff(path) }],
    ]);
    assert.deepEqual(siblingGovernanceChange({ root: '/repo', spawn }), {
      changed: true, why: `governance-class change: ${path}`, paths: [path],
    });
  }
  const absent = siblingGovernanceChange({ root: '/repo', env: {}, spawn: () => ({ status: 1, stdout: '' }) });
  assert.deepEqual(absent, { changed: true, why: 'HEAD unresolvable' });
  const noBase = siblingGovernanceChange({ root: '/repo', env: {}, spawn: (bin, args) => (args[0] === 'rev-parse'
    ? { status: 0, stdout: 'head\n' } : { status: 1, stdout: '' }) });
  assert.deepEqual(noBase, { changed: true, why: 'integration merge base unavailable' });
});

test('HEAD moving inside one process is read at its new commit, not from a cache of the old one', t => {
  clearSiblingGovernanceCache();
  // Commit A edits only a non-gate recipe; commit B, on top, edits a gate recipe. One process asks
  // after each: the second answer must see B.
  const root = justfileGovernanceRepo(t,
    `${JUST_GATE}\n_gate-a:\n    @echo before\nhelper:\n    @echo before\n`,
    `${JUST_GATE}\n_gate-a:\n    @echo before\nhelper:\n    @echo after\n`);
  assert.deepEqual(siblingGovernanceChange({ root }), { changed: false, paths: [] });
  writeFileSync(join(root, 'justfile'), `${JUST_GATE}\n_gate-a:\n    @echo after\nhelper:\n    @echo after\n`);
  for (const args of [['add', 'justfile'], ['commit', '-q', '-m', 'B']]) {
    const r = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
  }
  assert.deepEqual(siblingGovernanceChange({ root }), {
    changed: true,
    why: 'governance-class change: justfile recipe _gate-a',
    paths: ['justfile recipe _gate-a'],
  });
  clearSiblingGovernanceCache();
});

test('a repeated governance question for the same HEAD and base reads git twice, not again in full', () => {
  clearSiblingGovernanceCache();
  const calls = [];
  const spawn = (bin, args) => {
    calls.push(args[0]);
    if (args[0] === 'merge-base') return { status: 0, stdout: 'base\n' };
    if (args[0] === 'rev-parse') return { status: 0, stdout: 'head\n' };
    if (args[0] === 'diff') return { status: 0, stdout: modifiedFileDiff('genesis/orchestrator/gate-runner.mjs') };
    return { status: 1, stdout: '' };
  };
  const first = siblingGovernanceChange({ root: '/memo-repo', spawn });
  const firstCalls = calls.length;
  const second = siblingGovernanceChange({ root: '/memo-repo', spawn });
  assert.deepEqual(second, first);
  assert.deepEqual(calls.slice(firstCalls), ['rev-parse', 'merge-base'], 'only HEAD and the base are re-read');
  // A fail-closed answer is not kept: a later ask may read what this one could not.
  clearSiblingGovernanceCache();
  const failing = (bin, args) => (args[0] === 'merge-base' ? { status: 0, stdout: 'base\n' }
    : args[0] === 'rev-parse' ? { status: 0, stdout: 'head2\n' } : { status: 1, stdout: '' });
  assert.equal(siblingGovernanceChange({ root: '/memo-repo', spawn: failing }).why, 'governance diff unavailable');
  assert.deepEqual(siblingGovernanceChange({ root: '/memo-repo', spawn }), first, 'the next ask reads again');
  clearSiblingGovernanceCache();
});

test('the sibling governance class covers every added carrier machinery path', () => {
  for (const path of [
    'genesis/orchestrator/run-local-gate.sh',
    'genesis/orchestrator/rust-style.sh',
    'genesis/orchestrator/rust-style/src/lib.rs',
    'genesis/orchestrator/ci-ignore.mjs',
    'genesis/orchestrator/cargo-affected.mjs',
    'genesis/orchestrator/crate-keys.mjs',
    'genesis/orchestrator/device-epr.mjs',
    'genesis/orchestrator/graph-walker.mjs',
    'genesis/orchestrator/manifest-utils.mjs',
    'genesis/orchestrator/pipeline-registry.mjs',
    'genesis/orchestrator/scripts/brit-attest.mjs',
    'genesis/orchestrator/fleet-roll-guard.mjs',
    'genesis/orchestrator/restart-forecast.mjs',
    'genesis/orchestrator/doc-cut-guard.mjs',
    'genesis/orchestrator/station-tick-guard.mjs',
    'genesis/orchestrator/station-check-guard.mjs',
    'genesis/orchestrator/c-baseline.mjs',
    'genesis/agentic/bin/held-tool-watch',
    '.ci-ignore',
    '.husky/pre-push.bash',
    'genesis/orchestrator/push-changed-files.sh',
    'genesis/orchestrator/gate-fence-scope.json',
  ]) assert.equal(isSiblingGovernancePath(path), true, path);
  assert.equal(isSiblingGovernancePath('justfile'), false, 'the recipe-aware rule is not a path rule');
});

// X1 compares declared coverage with inputs observed at the machinery batch's source.
const inventoryRoot = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const readInventory = path => readFileSync(join(inventoryRoot, path), 'utf8');

test('X1 covers literal relative module imports of the runner, task and suite', t => {
  // gate-tree reaches the same suite through pnpm, outside the justfile command walk.
  const roots = ['genesis/orchestrator/gate-runner.mjs', 'genesis/orchestrator/gate-task.mjs',
    'genesis/orchestrator/suite-run.mjs'];
  // Each literal repository import must resolve, regardless of its filename extension.
  const snapshot = (_bin, [, refPath]) => {
    const path = refPath.slice(refPath.indexOf(':') + 1);
    if (path === FENCE_SCOPE_TABLE) {
      const table = JSON.parse(readInventory(path));
      table.judge.importRoots = roots;
      return { status: 0, stdout: JSON.stringify(table) };
    }
    return { status: 0, stdout: readInventory(path) };
  };
  const { imports } = readDestinationFenceScope({ root: inventoryRoot, ref: 'X1-inputs', spawn: snapshot });
  assert.ok(imports.has('genesis/orchestrator/gate-preflight.mjs'));
  assert.ok(imports.has('genesis/orchestrator/attested-list.mjs'));
  assert.ok(imports.has('genesis/orchestrator/hc-shell-fixture.mjs'));
  t.diagnostic('This walk establishes literal relative imports; computed imports and PATH tools remain unresolved.');
  assert.deepEqual([...imports].filter(path => !isSiblingGovernancePath(path)).sort(), []);
});

test('X1 inventories gate recipes through the row-141 walk and classifies the watcher launchers', () => {
  const text = readInventory('justfile');
  const result = spawnSync('just', ['--dump', '--dump-format', 'json'], { cwd: inventoryRoot, encoding: 'utf8' });
  assert.equal(result.status, 0, result.stderr);
  const dump = JSON.parse(result.stdout);
  for (const [recipe, expected] of Object.entries({
    '_gate-eprfs': ['genesis/orchestrator/gate-eprfs.sh'],
    '_gate-eprfs-live-corpus': ['genesis/orchestrator/gate-eprfs-live-corpus.sh'],
    '_gate-memory-ceremony': ['genesis/orchestrator/gate-memory-ceremony.sh'],
    '_gate-address-profile-lint': ['scripts/ci/address-profile-lint.sh', 'scripts/ci/address-profile-lint.test.sh'],
    '_gate-pipeline-list-fresh': ['genesis/orchestrator/scripts/generate-pipeline-list.mjs'],
    '_gate-reach-drift': ['genesis/seeder/scripts/check-reach-drift.mjs'],
  })) {
    const closure = closureOfDump(dump, text, recipe);
    assert.ok(closure.digest, closure.why);
    for (const path of expected) assert.ok(closure.programs.paths.includes(path), `${recipe}: ${path}`);
  }
  const authority = '.epr-meta/elohim/packages/hooks/held-tool-ensure.json';
  const pkg = JSON.parse(readInventory(authority));
  assert.equal(pkg.metadata.master, 'package');
  const watcher = 'genesis/agentic/bin/held-tool-watch';
  for (const path of [authority, watcher, 'genesis/orchestrator/enrich-sample.mjs']) {
    assert.equal(isSiblingGovernancePath(path), true, path);
  }
  for (const runtime of ['claude', 'codex']) {
    const path = pkg.projections[runtime].path;
    assert.ok(pkg.registrations[runtime].some(entry => entry.command.includes(path)));
    assert.ok(readInventory(path).includes(watcher));
    assert.equal(isSiblingGovernancePath(path), true, path);
  }
});

test('X1 covers the style policy and the documents it declares', () => {
  const policy = '.epr-meta/rust-style-policy.json';
  const documents = Object.values(JSON.parse(readInventory(policy)).discipline).map(entry => entry.path);
  assert.ok(documents.some(path => path.startsWith('.epr-meta/rust-style/objects/')));
  assert.equal(isSiblingGovernancePath('genesis/agentic/pool-policy.json'), true);
  assert.deepEqual([policy, ...documents].filter(path => !isSiblingGovernancePath(path)).sort(), []);
});

function justfileGovernanceRepo(t, before, after, file = 'justfile', unchanged = {}) {
  const root = mkdtempSync(join(tmpdir(), 'gate-governance-justfile-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (...args) => {
    const result = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(result.status, 0, `${args.join(' ')}: ${result.stderr}`);
  };
  git('init', '-q');
  git('config', 'user.email', 'gate-test@example.test');
  git('config', 'user.name', 'Gate Test');
  for (const [path, content] of Object.entries(unchanged)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), content);
    git('add', path);
  }
  mkdirSync(dirname(join(root, file)), { recursive: true });
  writeFileSync(join(root, file), before);
  git('add', file);
  git('commit', '-q', '-m', 'base');
  git('branch', 'dev');
  writeFileSync(join(root, file), after);
  git('add', file);
  git('commit', '-q', '-m', 'candidate');
  return root;
}

test('a push is held to the destination the remote reported, not to what origin/dev says here', t => {
  clearSiblingGovernanceCache();
  t.after(clearSiblingGovernanceCache);
  const root = justfileGovernanceRepo(t, 'first\n', 'second\n', '.husky/pre-push.bash');
  const git = (...args) => {
    const r = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(r.status, 0, `${args.join(' ')}: ${r.stderr}`);
    return r.stdout.trim();
  };
  const [destination, hookChange] = [git('rev-parse', 'dev'), git('rev-parse', 'HEAD')];
  const hook = { changed: true, why: 'governance-class change: .husky/pre-push.bash', paths: ['.husky/pre-push.bash'] };
  const clear = { changed: false, paths: [] };
  const ask = pushRefs => siblingGovernanceChange({ root, pushRefs });
  assert.deepEqual(ask(), hook, 'the hook itself is governance');
  // This checkout's integration branch already names the hook change; the destination does not hold it.
  git('branch', '-f', 'dev', 'HEAD');
  assert.deepEqual(ask(), clear);
  assert.deepEqual(ask(`refs/heads/dev ${hookChange} ${destination}`), hook);
  // Several refs: the strictest answer holds, whichever comes first and wherever HEAD is.
  writeFileSync(join(root, 'notes.txt'), 'later\n');
  git('add', 'notes.txt');
  git('commit', '-q', '-m', 'later');
  const later = git('rev-parse', 'HEAD');
  const clean = `refs/heads/dev ${later} ${hookChange}`;
  assert.deepEqual(ask(clean), clear);
  assert.deepEqual(ask(`${clean}\nrefs/heads/other ${hookChange} ${destination}`), hook);
  // A new branch is held to the integration branch; a tag and an empty list add nothing.
  const none = '0'.repeat(40);
  assert.deepEqual(ask(`refs/heads/new ${later} ${none}`), clear);
  assert.deepEqual(ask(`refs/tags/v1 ${later} ${none}`), clear);
  assert.deepEqual(ask(''), clear);
  // A replace ref or a graft can hide a change, so either refuses until it is gone.
  const rewritten = { changed: true, why: 'this checkout replaces or grafts commits', paths: [] };
  clearSiblingGovernanceCache();
  const blob = git('rev-parse', `${later}:notes.txt`);
  git('replace', blob, git('rev-parse', `${destination}:.husky/pre-push.bash`));
  assert.deepEqual(ask(''), rewritten);
  git('replace', '-d', blob);
  const grafts = join(root, '.git/info/grafts');
  mkdirSync(dirname(grafts), { recursive: true });
  writeFileSync(grafts, '');
  assert.deepEqual(ask(''), rewritten);
  rmSync(grafts);
  assert.deepEqual(ask(''), clear);
  assert.deepEqual(ask(`refs/heads/dev ${later} ${none}`),
    { changed: true, why: 'refs/heads/dev has no destination to compare' });
  // A destination this checkout does not hold, or a list it cannot read, refuses the sibling.
  assert.deepEqual(ask(`refs/heads/dev ${later} ${'a'.repeat(40)}`),
    { changed: true, why: 'push destination of refs/heads/dev unavailable' });
  assert.deepEqual(ask('refs/heads/dev HEAD dev'), { changed: true, why: 'pushed ref list unreadable' });
});

const JUST_GATE = `gate:\n    @echo gate\n`;

test('a non-gate root recipe change does not change sibling governance', t => {
  const root = justfileGovernanceRepo(
    t,
    `${JUST_GATE}\nhelper:\n    @echo before\n`,
    `${JUST_GATE}\nhelper:\n    @echo after\n`,
  );
  assert.deepEqual(siblingGovernanceChange({ root }), { changed: false, paths: [] });
});

test('a changed gate recipe is named as sibling governance', t => {
  const root = justfileGovernanceRepo(
    t,
    `${JUST_GATE}\n_gate-eprfs:\n    @echo before\n`,
    `${JUST_GATE}\n_gate-eprfs:\n    @echo after\n`,
  );
  assert.deepEqual(siblingGovernanceChange({ root }), {
    changed: true,
    why: 'governance-class change: justfile recipe _gate-eprfs',
    paths: ['justfile recipe _gate-eprfs'],
  });
});

test('X1 compares only the selected project recipe and its reachable helpers when the project justfile changes', t => {
  const file = 'p/justfile';
  const before = 'gate: helper\n    true\n\nhelper:\n    echo before\n\nother:\n    true\n';
  const root = justfileGovernanceRepo(t, before, before.replace('echo before', 'echo after'), file);
  const project = recipe => ({ dir: 'p', run: { kind: 'just', recipe } });
  for (const recipe of ['gate', 'helper']) {
    const named = `${file} recipe ${recipe}`;
    assert.deepEqual(siblingGovernanceChange({ root, project: project(recipe) }), {
      changed: true, why: `governance-class change: ${named}`, paths: [named],
    });
  }
  assert.deepEqual(siblingGovernanceChange({ root, project: project('other') }), { changed: false, paths: [] });
});

test('the carrier resolves its named gate from committed manifests before classifying a recipe program', t => {
  const program = 'p/check.mjs';
  const config = { dir: 'p', run: { kind: 'just', recipe: 'verify' }, inputs: { sources: ['p/**'] } };
  const manifest = JSON.stringify({ pipeline: 'p', steps: {}, gate: { projects: { 'p-check': config } } });
  const root = justfileGovernanceRepo(t, 'export default 1;', 'export default 2;', program, {
    'build-manifest.json': manifest,
    'p/justfile': 'verify:\n    node check.mjs\n',
  });
  writeFileSync(join(root, 'build-manifest.json'), '{}');
  assert.deepEqual(siblingGovernanceChange({ root, projectName: 'p-check' }), {
    changed: true, why: `gate recipe program changed: ${program}`, paths: [program],
  });
  const unknown = siblingGovernanceChange({ root, projectName: 'other' });
  assert.equal(unknown.changed, true);
  assert.match(unknown.why, /project absent or ambiguous/);
});

test('X1 declines an unreadable selected recipe when its own file changes', t => {
  const root = justfileGovernanceRepo(t, JUST_GATE, 'gate:\n    just "$UNKNOWN_RECIPE"\n', 'p/justfile');
  const project = { dir: 'p', run: { kind: 'just', recipe: 'gate' } };
  const result = siblingGovernanceChange({ root, project });
  assert.equal(result.changed, true);
  assert.deepEqual(result.paths, []);
  assert.match(result.why, /^p\/justfile recipe gate closure unavailable at HEAD:/);
});

test('X1 preserves ordinary sibling selection for an unrelated edit when a recipe cannot be resolved', t => {
  const root = justfileGovernanceRepo(t, 'before\n', 'after\n', 'README.md', {
    'p/justfile': 'gate:\n    just "$UNKNOWN_RECIPE"\n',
    'q/justfile': 'gate:\n    node tools/generated.mjs\n',
  });
  for (const dir of ['p', 'q']) {
    const result = siblingGovernanceChange({ root, project: { dir, run: { kind: 'just', recipe: 'gate' } } });
    assert.deepEqual(result, { changed: false, paths: [] });
  }
});

test('added and removed gate recipes each change sibling governance', async t => {
  for (const [kind, before, after, recipe] of [
    ['added', JUST_GATE, `${JUST_GATE}\n_gate-added:\n    @echo added\n`, '_gate-added'],
    ['removed', `${JUST_GATE}\n_gate-removed:\n    @echo removed\n`, JUST_GATE, '_gate-removed'],
  ]) await t.test(kind, child => {
    const root = justfileGovernanceRepo(child, before, after);
    assert.deepEqual(siblingGovernanceChange({ root }), {
      changed: true,
      why: `governance-class change: justfile recipe ${recipe}`,
      paths: [`justfile recipe ${recipe}`],
    });
  });
});

test('an unreadable gate recipe closure fails sibling governance closed', t => {
  const root = justfileGovernanceRepo(
    t,
    `${JUST_GATE}\n_gate-eprfs:\n    @echo before\n`,
    `${JUST_GATE}\n_gate-eprfs:\n    just $recipe\n`,
  );
  const result = siblingGovernanceChange({ root });
  assert.equal(result.changed, true);
  assert.deepEqual(result.paths, []);
  assert.match(result.why, /^justfile recipe _gate-eprfs closure unavailable at HEAD:/);
});

function manifestGovernanceRepo(t, before, after) {
  const root = mkdtempSync(join(tmpdir(), 'gate-governance-manifest-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (...args) => {
    const result = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(result.status, 0, `${args.join(' ')}: ${result.stderr}`);
  };
  const write = files => {
    for (const [path, text] of Object.entries(files)) {
      const file = join(root, path);
      mkdirSync(dirname(file), { recursive: true });
      if (text === null) rmSync(file, { force: true });
      else writeFileSync(file, text);
    }
  };
  git('init', '-q');
  git('config', 'user.email', 'gate-test@example.test');
  git('config', 'user.name', 'Gate Test');
  writeFileSync(join(root, 'README'), 'base\n');
  write(before);
  git('add', '-A');
  git('commit', '-q', '-m', 'base');
  git('branch', 'dev');
  write(after);
  git('add', '-A');
  git('commit', '-q', '-m', 'candidate');
  return root;
}

const MANIFEST = {
  pipeline: 'proj',
  description: 'a project',
  steps: { 'rust-build-test': { inputs: { sources: ['src/**'] } }, other: { inputs: { sources: ['x/**'] } } },
  gate: { projects: { proj: { dir: 'proj', steps: ['rust-build-test'], run: { kind: 'root-just', recipe: '_gate-proj' } } } },
};
const manifestText = value => `${JSON.stringify(value, null, 2)}\n`;
const withChange = mutate => { const copy = JSON.parse(JSON.stringify(MANIFEST)); mutate(copy); return manifestText(copy); };

test('X1 reads a changed manifest from the two pinned module commits', t => {
  // A held module object store. Only the second commit adds the new fixture gate.
  const manifest = 'build-manifest.json';
  const consumer = structuredClone(MANIFEST);
  consumer.steps['rust-build-test'].depends = ['provider:build'];
  const augmented = structuredClone(consumer);
  augmented.gate.projects.additional = { ...consumer.gate.projects.proj };
  const root = manifestGovernanceRepo(t, { [manifest]: manifestText(consumer) },
    { [manifest]: manifestText(augmented) });
  const parent = mkdtempSync(join(tmpdir(), 'gate-inventory-parent-'));
  t.after(() => rmSync(parent, { recursive: true, force: true }));
  function git(cwd, ...args) {
    const found = spawnSync('git', args, { cwd, encoding: 'utf8' });
    assert.equal(found.status, 0, found.stderr);
    return found.stdout.trim();
  }
  git(parent, 'init', '-q');
  git(parent, 'config', 'user.email', 'gate-test@example.test');
  git(parent, 'config', 'user.name', 'Gate Test');
  for (const ref of ['dev', 'HEAD']) {
    const oid = git(root, 'rev-parse', ref);
    git(parent, 'update-index', '--add', '--cacheinfo', '160000', oid, 'module');
    git(parent, 'commit', '-qm', 'record module ' + ref);
  }
  const before = manifestBlob(root, git(parent, 'rev-parse', 'HEAD^:module'), manifest);
  const after = manifestBlob(root, git(parent, 'rev-parse', 'HEAD:module'), manifest);
  assert.ok(before && after);
  assert.notEqual(before, after);
  assert.equal(siblingGovernanceChange({ root }).changed, true);
  git(parent, 'branch', 'dev', 'HEAD^');
  git(parent, 'clone', '-q', '--no-local', root, 'module');
  const answer = siblingGovernanceChange({ root: parent });
  assert.deepEqual(answer.paths, ['build-manifest gate.projects module/build-manifest.json'], answer.why);
  // The pin now stays fixed. Its gate is the only consumer of a step added by the parent.
  git(parent, 'branch', '-f', 'dev', 'HEAD');
  writeFileSync(join(parent, manifest), manifestText({ pipeline: 'provider', steps: {
    build: { inputs: { sources: ['assets/**'] } },
  } }));
  git(parent, 'add', manifest);
  git(parent, 'commit', '-qm', 'define provider build');
  const dependency = siblingGovernanceChange({ root: parent });
  assert.deepEqual(dependency.paths, ['build-manifest step provider:build'], dependency.why);
  clearSiblingGovernanceCache();
  rmSync(join(parent, 'module'), { recursive: true });
  const unreadable = siblingGovernanceChange({ root: parent });
  assert.equal(unreadable.changed, true);
  assert.match(unreadable.why, /pinned manifests unreadable: module/);
  assert.match(unreadable.why, /provision <common \.git>\/modules\/module with brit clone --bare --revision [0-9a-f]+ /);
});

test('a gate project entry edited to run nothing, or a step it names, is sibling governance', t => {
  const projectNamed = 'build-manifest gate.projects proj/build-manifest.json';
  for (const [kind, mutate, named] of [
    ['steps emptied', m => { m.gate.projects.proj.steps = []; }, projectNamed],
    ['kind made attested', m => { m.gate.projects.proj.run.kind = 'attested'; }, projectNamed],
    ['project removed', m => { delete m.gate.projects.proj; }, projectNamed],
    ['project added', m => { m.gate.projects.second = { dir: 'b', steps: [], run: { kind: 'attested' } }; }, projectNamed],
    ['a named step narrowed', m => { m.steps['rust-build-test'].inputs.sources = []; }, 'build-manifest step proj:rust-build-test'],
  ]) {
    const root = manifestGovernanceRepo(t, { 'proj/build-manifest.json': manifestText(MANIFEST) },
      { 'proj/build-manifest.json': withChange(mutate) });
    assert.deepEqual(siblingGovernanceChange({ root }), {
      changed: true, why: `governance-class change: ${named}`, paths: [named],
    }, kind);
  }
});

test('B1: a project naming neither steps nor inputs triggers on every step, so each is compared', t => {
  const implicit = JSON.parse(JSON.stringify(MANIFEST));
  delete implicit.gate.projects.proj.steps;
  const narrowed = JSON.parse(JSON.stringify(implicit));
  narrowed.steps.other.inputs.sources = [];
  const root = manifestGovernanceRepo(t, { 'proj/build-manifest.json': manifestText(implicit) },
    { 'proj/build-manifest.json': manifestText(narrowed) });
  assert.deepEqual(siblingGovernanceChange({ root }), {
    changed: true,
    why: 'governance-class change: build-manifest step proj:other',
    paths: ['build-manifest step proj:other'],
  });
});

test('B2: a step one hop upstream of a gated step, in another manifest, is compared', t => {
  const upstream = { pipeline: 'up', steps: { build: { inputs: { sources: ['up/**'] } } } };
  const gated = JSON.parse(JSON.stringify(MANIFEST));
  gated.steps['rust-build-test'].depends = ['up:build'];
  for (const [kind, after, named] of [
    ['upstream sources narrowed', { ...upstream, steps: { build: { inputs: { sources: [] } } } }, 'build-manifest step up:build'],
    ['upstream pipeline renamed', { ...upstream, pipeline: 'up2' }, 'build-manifest step up:build'],
  ]) {
    const root = manifestGovernanceRepo(t,
      { 'proj/build-manifest.json': manifestText(gated), 'up/build-manifest.json': manifestText(upstream) },
      { 'up/build-manifest.json': manifestText(after) });
    assert.deepEqual(siblingGovernanceChange({ root }), {
      changed: true, why: `governance-class change: ${named}`, paths: [named],
    }, kind);
  }
  // An upstream manifest change no gated step depends on is not governance.
  const unrelated = manifestGovernanceRepo(t,
    { 'proj/build-manifest.json': manifestText(gated), 'up/build-manifest.json': manifestText(upstream) },
    { 'up/build-manifest.json': manifestText({ ...upstream, steps: { ...upstream.steps, extra: { inputs: { sources: [] } } } }) });
  assert.deepEqual(siblingGovernanceChange({ root: unrelated }), { changed: false, paths: [] });
});

test('a manifest change outside its gate projects and their steps is not sibling governance', t => {
  for (const [kind, mutate] of [
    ['description', m => { m.description = 'reworded'; }],
    ['a step no gate project names', m => { m.steps.other.inputs.sources = ['y/**']; }],
  ]) {
    const root = manifestGovernanceRepo(t, { 'proj/build-manifest.json': manifestText(MANIFEST) },
      { 'proj/build-manifest.json': withChange(mutate) });
    assert.deepEqual(siblingGovernanceChange({ root }), { changed: false, paths: [] }, kind);
  }
});

test('an added manifest with gate projects is governance, and an unparsable one fails closed', t => {
  const added = manifestGovernanceRepo(t, {}, { 'new/build-manifest.json': manifestText(MANIFEST) });
  assert.equal(siblingGovernanceChange({ root: added }).changed, true);
  const broken = manifestGovernanceRepo(t, { 'proj/build-manifest.json': manifestText(MANIFEST) },
    { 'proj/build-manifest.json': '{ not json' });
  const result = siblingGovernanceChange({ root: broken });
  assert.equal(result.changed, true);
  assert.deepEqual(result.paths, []);
  assert.match(result.why, /^build-manifest proj\/build-manifest.json is not JSON at /);
});

test('closure key v3 includes every new piece of material and is deterministic', () => {
  const base = { project, fingerprints: [], manifestBlob: 'manifest', cargoEnv: {}, ...closureMaterial, rustc: 'compiler', gitlinks: [{ path: 'elohim/brit', sha: 'abc' }], packages: [] };
  const key = closureKey(base);
  assert.equal(closureKey({ ...base }), key);
  for (const [piece, value] of Object.entries({
    recipeFile: 'recipe2', runner: 'runner2', dirTree: 'tree2', cargoConfig: 'config2',
    cargoConfigsAbove: [{ path: 'a/.cargo/config.toml', oid: 'c1' }],
    rustc: 'compiler2', gitlinks: [{ path: 'elohim/brit', sha: 'def' }], packages: ['some-crate'],
  })) {
    assert.notEqual(closureKey({ ...base, [piece]: value }), key, piece);
  }
  const canonical = value => Array.isArray(value) ? value.map(canonical)
    : value && typeof value === 'object' ? Object.fromEntries(Object.keys(value).sort().map(k => [k, canonical(value[k])])) : value;
  const material = { v: 3, project: project.name, run: project.run, manifest: 'manifest', steps: [], env: {}, ...closureMaterial, rustc: 'compiler', gitlinks: base.gitlinks, packages: [] };
  assert.equal(key, createHash('sha256').update(JSON.stringify(canonical(material))).digest('hex'));
});

test('a cargo config in any folder above a gate is a key row, and no other gate gets one', t => {
  const root = manifestGovernanceRepo(t, {
    '.cargo/config.toml': 'a', 'a/.cargo/config.toml': 'b', 'a/b/.cargo/config': 'c', 'a/b/c/.cargo/config.toml': 'd',
    'a/b/c/Cargo.toml': '', 'ab/c/Cargo.toml': '', 'a/b/c/deep/.cargo/config.toml': 'e',
  }, { 'other.txt': 'x' });
  const paths = dir => steeringFiles(root, 'HEAD', dir).configs?.map(row => row.path) ?? null;
  assert.deepEqual(paths('a/b/c'), ['a/.cargo/config.toml', 'a/b/.cargo/config'], 'its own is in its tree, the root one has its own field');
  assert.deepEqual(paths('a/b'), ['a/.cargo/config.toml']);
  assert.equal(paths('a'), null);
  assert.equal(paths('ab/c'), null, 'a folder whose name only starts the same is not above it');
  assert.equal(paths('.'), null, 'a gate at the root keys the whole tree');
  const before = steeringFiles(root, 'HEAD', 'a/b/c').configs;
  writeFileSync(join(root, 'a/.cargo/config.toml'), 'changed');
  spawnSync('git', ['commit', '-qam', 'config'], { cwd: root });
  assert.notDeepEqual(steeringFiles(root, 'HEAD', 'a/b/c').configs, before);
  assert.deepEqual(steeringFiles(root, 'no-such-commit', 'a/b/c').configs, { unreadable: true });
});

test('a commit that carries a node_modules folder gets no evidence', t => {
  const { root, env } = evidenceFixture(t);
  for (const path of ['node_modules/yaml/index.js', 'genesis/orchestrator/node_modules']) {
    const { spawn } = fakeSpawn([
      [(bin, args) => bin === 'git' && args[0] === 'ls-tree' && args.includes('-z') && !args.includes('--'),
        { status: 0, stdout: `100644 blob aaa\tREADME\u{0}100644 blob bbb\t${path}\u{0}` }],
      [isFingerprint, fingerprintReply('bafy-a')],
      ...closureReplies,
      [isStatus, { status: 0, stdout: '' }],
      [isFind, { status: 0, stdout: '[]' }],
    ]);
    const result = gateEvidence(project, { root, env, commit: 'abc', spawn });
    assert.equal(result.key ?? null, null);
    assert.match(result.line, new RegExp(`unavailable \\(${path} is committed`));
  }
});

test('a gate whose own device-epr reader scan cannot be read is refused evidence', t => {
  const { root, env } = evidenceFixture(t);
  const { spawn } = fakeSpawn([
    [(bin, args) => bin === 'git' && args[0] === 'grep', { status: 128, stdout: '', stderr: 'fatal: bad object\n' }],
    [isFingerprint, fingerprintReply('bafy-a')],
    ...closureReplies,
  ]);
  const result = gateEvidence(project, { env, root, commit: 'abc', spawn });
  assert.match(result.line, /unavailable \(device-epr reader scan failed: fatal: bad object; nothing is reused or recorded\)/);
  assert.equal(result.key, undefined);
});

test('a gate whose tests read the device epr keys its head; every other key is unchanged', () => {
  // Finding 6 (ruled 2026-12-06): the F3 tests assert this tree's JS with this device's epr.
  const base = { project, fingerprints: [], manifestBlob: 'manifest', cargoEnv: {}, ...closureMaterial, rustc: 'compiler', gitlinks: [], packages: [] };
  const plain = closureKey(base);
  assert.equal(closureKey({ ...base, deviceEpr: null }), plain, 'no reader: the key is what it was');
  const readers = ['genesis/orchestrator/gate-x2b-lander.test.mjs'];
  const older = closureKey({ ...base, deviceEpr: { readers, head: { cid: 'bafyreiolder' } } });
  const newer = closureKey({ ...base, deviceEpr: { readers, head: { cid: 'bafyreinewer' } } });
  const unreadable = closureKey({ ...base, deviceEpr: { readers, head: { unreadable: true } } });
  const namedSo = closureKey({ ...base, deviceEpr: { readers, head: { cid: 'unreadable' } } });
  assert.equal(new Set([plain, older, newer, unreadable, namedSo]).size, 5,
    'each head, an unreadable one, and a store that happens to be named "unreadable" key apart');
});

test('a recipe that declares the device epr read keys the head; a recipe that does not leaves the key alone', t => {
  const { root } = evidenceFixture(t);
  const recipeFile = 'justfile';
  const spawnWith = body => (bin, args) => {
    if (bin === 'git' && args[0] === 'grep') return { status: 1, stdout: '', stderr: '' };
    if (bin === 'git' && args[0] === 'show' && args[1].endsWith(`:${recipeFile}`)) return { status: 0, stdout: body, stderr: '' };
    return { status: 1, stdout: '', stderr: '' };
  };
  const gate = { name: 'tools', dir: 'genesis/tools', run: { kind: 'root-just', recipe: '_gate-tools' } };
  const declared = `_gate-tools:\n    # ${DEVICE_EPR_MARKER} (the tests run it)\n    epr="$(node genesis/orchestrator/device-epr.mjs)"\n`;
  const row = deviceEprRow(gate, { root, commit: 'abc', spawn: spawnWith(declared), env: { BIN_STORE: '/nonexistent-store' } });
  assert.deepEqual(row, { readers: ['recipe:_gate-tools'], head: { unreadable: true } });
  assert.equal(deviceEprRow(gate, { root, commit: 'abc', spawn: spawnWith('_gate-tools:\n    true\n'), env: {} }), null);
});

test('gateEvidence reads closure material at the commit and hashes the child compiler and sorted packages', t => {
  const { root, env } = evidenceFixture(t);
  const declared = ['vendor/**', 'elohim/brit'];
  const compiler = 'rustc 1.96.1\nbinary: rustc\n';
  const { spawn, calls } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    [isShow, { status: 0, stdout: JSON.stringify({ steps: { 'cargo-build-storage': { inputs: { sources: declared } } } }) }],
    [isTree, { status: 0, stdout: '160000 commit zzz\tvendor/z\n100644 blob regular\tvendor/file\n160000 commit aaa\tvendor/a\n160000 commit bbb\telohim/brit\n160000 commit no\tvendor\n160000 commit no\tvendors/other\n' }],
    [(bin) => bin === 'rustc', { status: 0, stdout: compiler }],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: '[]' }],
  ]);
  const cargoEnv = { RUSTUP_TOOLCHAIN: '1.96.1' };
  const result = gateEvidence(project, { root, env: { ...env, RUSTUP_TOOLCHAIN: 'nightly', GATE_CARGO_PACKAGES: ' zeta  alpha\n' }, commit: 'gated-sha', cargoEnv, spawn });
  assert.equal(result.key, closureKey({
    project, fingerprints: [{ step: 'cargo-build-storage', fingerprint: 'bafy-a' }], manifestBlob: 'blob1', cargoEnv,
    ...closureMaterial, rustc: createHash('sha256').update(compiler).digest('hex'),
    gitlinks: [{ path: 'elohim/brit', sha: 'bbb' }, { path: 'vendor/a', sha: 'aaa' }, { path: 'vendor/z', sha: 'zzz' }], packages: ['alpha', 'zeta'],
  }));
  assert.deepEqual(calls.find(c => c.bin === 'rustc').args, ['-vV']);
  assert.equal(calls.find(c => c.bin === 'rustc').opts.env.RUSTUP_TOOLCHAIN, '1.96.1');
  assert.deepEqual(calls.find(c => isShow(c.bin, c.args)).args, ['show', 'gated-sha:elohim/holochain/build-manifest.json']);
  assert.ok(calls.some(c => isTree(c.bin, c.args) && JSON.stringify(c.args) === JSON.stringify(['ls-tree', '-r', 'gated-sha'])));
  for (const path of ['elohim/elohim-storage/justfile', 'genesis/orchestrator/run-local-gate.sh', 'elohim/elohim-storage', '.cargo/config.toml']) {
    assert.ok(calls.some(c => isRevParse(c.bin, c.args) && c.args[1] === `gated-sha:${path}`), path);
  }
});

test('closure reads tolerate absent optional objects and a failed compiler', t => {
  const { root, env } = evidenceFixture(t);
  const { spawn } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    [(bin, args) => isRevParse(bin, args) && args[1].endsWith(':.cargo/config.toml'), () => { throw new Error('absent'); }],
    [isTree, { status: 128, stdout: '' }],
    [(bin) => bin === 'rustc', () => { throw new Error('no compiler'); }],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: '[]' }],
  ]);
  const result = gateEvidence(project, { root, env, commit: 'abc', spawn });
  assert.equal(result.key, closureKey({ project, fingerprints: [{ step: 'cargo-build-storage', fingerprint: 'bafy-a' }], manifestBlob: 'blob1', ...closureMaterial, cargoConfig: null, cargoConfigsAbove: { unreadable: true }, rustc: null, gitlinks: null }));
});

test('required recipe, runner and dir tree objects refuse an unavailable closure', t => {
  const { root, env } = evidenceFixture(t);
  for (const [piece, absent] of [
    ['recipeFile', ref => ref.endsWith('/justfile') || ref.endsWith(':justfile')],
    ['runner', ref => ref.endsWith(':genesis/orchestrator/run-local-gate.sh')],
    ['dirTree', ref => ref.endsWith(':elohim/elohim-storage')],
  ]) {
    const { spawn, calls } = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      [(bin, args) => isRevParse(bin, args) && absent(args[1]), { status: 128, stdout: '' }],
      ...closureReplies,
    ]);
    assert.equal(gateEvidence(project, { root, env, commit: '123456789abcd', spawn }).line, `unavailable (${piece} absent at 123456789)`);
    assert.equal(calls.filter(c => isFind(c.bin, c.args)).length, 0);
  }
});

test('root recipes, missing local justfiles and the root directory use the root objects', t => {
  const { root, env } = evidenceFixture(t);
  for (const p of [project, { ...project, run: { kind: 'root-just', recipe: 'gate' } }, { ...project, dir: '.' }]) {
    const { spawn, calls } = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      [(bin, args) => isRevParse(bin, args) && args[1] === 'abc:elohim/elohim-storage/justfile', { status: 128, stdout: '' }],
      ...closureReplies,
      [isStatus, { status: 0, stdout: '' }],
      [isFind, { status: 0, stdout: '[]' }],
    ]);
    assert.equal(gateEvidence(p, { root, env, commit: 'abc', spawn }).dirty, false);
    assert.ok(calls.some(c => isRevParse(c.bin, c.args) && c.args[1] === 'abc:justfile'));
    assert.ok(calls.find(c => isStatus(c.bin, c.args)).args.includes('justfile'));
    if (p.dir === '.') assert.ok(calls.some(c => isRevParse(c.bin, c.args) && c.args[1] === 'abc^{tree}'));
    if (p.run.kind === 'root-just') assert.ok(!calls.some(c => isRevParse(c.bin, c.args) && c.args[1] === 'abc:elohim/elohim-storage/justfile'));
  }
});

test('dirtyPaths passes declared sources and recipe with exhaust exclusions', () => {
  const { spawn, calls } = fakeSpawn([
    ...closureReplies,
    [isStatus, { status: 0, stdout: ' M .claude/data/failure-taxonomy.json\n' }],
  ]);
  assert.deepEqual(dirtyPaths(project, { root: '/repo', spawn }), ['.claude/data/failure-taxonomy.json']);
  assert.deepEqual(calls.find(c => isStatus(c.bin, c.args)).args, [
    'status', '--porcelain', '--untracked-files=normal', '--', ...COMPILER_GATE_INPUTS, 'genesis/orchestrator/run-local-gate.sh', project.dir, project.manifestPath,
    'elohim/elohim-storage/src/', '.claude/data/', 'elohim/brit', 'elohim/elohim-storage/justfile', '.',
    ...GATE_EXHAUST.map(path => `:(top,glob,exclude)${path}`),
  ]);
  assert.equal(dirtyPaths(project, { root: '/repo', env: {}, spawn: () => { throw new Error('unreadable'); } }), null);
});

test('real Git excludes staged, modified and untracked exhaust for both scopes, retaining input refusals', t => {
  const root = mkdtempSync(join(tmpdir(), 'gate-exhaust-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (...args) => {
    const result = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(result.status, 0, result.stderr);
  };
  git('init', '-q');
  mkdirSync(join(root, '.claude/data'), { recursive: true });
  for (const name of ['governance-findings.jsonl', 'architecture-findings.jsonl', 'ci-cursor.json', 'governance-cursor.json', 'runtime-cursor.json']) {
    writeFileSync(join(root, '.claude/data', name), '{}\n');
  }
  git('add', '--', '.claude/data/governance-findings.jsonl');
  writeFileSync(join(root, '.claude/data/governance-findings.jsonl'), '{}\n{}\n');
  const p = { ...project, dir: '.' };
  for (const reads of [{ scope: 'tree' }, { scope: 'paths', oids: [{ path: '.claude/data' }] }]) {
    const inspect = () => dirtyPaths(p, { root, sources: [], recipePath: 'justfile', reads });
    assert.deepEqual(inspect(), []);
    const dirty = inspect().length > 0;
    assert.equal(reusableHit({ rows: [greenRow], dirty }, { ...reuseContext, selectorCheck: () => ({ ok: true }) }).reuse, true);
    const { spawn, calls } = fakeSpawn([[isGet, getMiss], [isPut, { status: 0 }]]);
    assert.equal(recordEvidence(p, 'closure', { success: true, seconds: 2819, commit: 'abc',
      buildRefBin: '/x/brit-build-ref', root, dirty, spawn, warn: () => {} }).status, 0);
    assert.ok(calls.some(c => isPut(c.bin, c.args)));
    for (const name of ['source.rs', '.claude/data/failure-taxonomy.json', '.claude/data/nested/input.jsonl']) {
      mkdirSync(dirname(join(root, name)), { recursive: true });
      writeFileSync(join(root, name), 'real input');
      assert.ok(inspect().length > 0, name);
      assert.equal(reusableHit({ rows: [greenRow], dirty: true }, reuseContext).reuse, false);
      assert.equal(recordEvidence(p, 'closure', { root, dirty: true }).status, 1);
      rmSync(join(root, name));
    }
  }
});

test('gate-cycle writes architecture findings to the main checkout and keeps recipe context local', t => {
  const root = mkdtempSync(join(tmpdir(), 'gate-ledger-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const main = join(root, 'main');
  const linked = join(root, 'linked');
  mkdirSync(main); mkdirSync(linked);
  const commonDir = join(main, '.git');
  assert.equal(architectureLedgerPath(main, () => ({ gitDir: commonDir, commonDir })), join(main, '.claude/data/architecture-findings.jsonl'));
  assert.equal(architectureLedgerPath(linked, () => null), join(linked, '.claude/data/architecture-findings.jsonl'));
  const ledgerPath = architectureLedgerPath(linked, () => ({ gitDir: join(commonDir, 'worktrees/linked'), commonDir }));
  const measuresPath = join(linked, 'measures.yaml');
  writeFileSync(measuresPath, 'lenses:\n  - id: gate-cycle-full-ceiling\n    version: 1\n    consumes: [gate-cycle-seconds@1]\n    env: { run-kind: full-gate, exit: ok }\n    soft: 1\n    hard: 2\n');
  recordCycle(project, 2819, 0, {}, { root: linked, ledgerPath, measuresPath,
    runEpr: () => 0, print: () => {}, now: () => '2026-11-10T00:00:00Z' });
  assert.equal(JSON.parse(readFileSync(ledgerPath, 'utf8')).stock, 2819);
  assert.ok(!existsSync(join(linked, '.claude/data/architecture-findings.jsonl')));
});

test('an unreadable step declaration leaves the working tree state unknown', t => {
  const { root, env } = evidenceFixture(t);
  const { spawn } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    [isShow, { status: 0, stdout: '{}' }],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: '[]' }],
  ]);
  assert.equal(gateEvidence(project, { root, env, commit: 'abc', spawn }).dirty, null);
});

test('reuseSelector requires a readable diff and a real oracle answer when files changed', async function reuse_selector_requires_the_oracle(t) {
  const { reuseSelector } = await import('./gate-runner.mjs');
  const { root, env } = evidenceFixture(t);
  writeFileSync(join(root, 'build-manifest.json'), JSON.stringify({
    pipeline: 'fixture', steps: { build: { depends: [], inputs: { sources: ['src/**'] } } },
    gate: { projects: { fixture: { dir: '.', steps: ['build'], run: { kind: 'root-just', recipe: 'gate' } } } },
  }));
  const p = { name: 'fixture' };
  const old = 'a'.repeat(40);
  const cases = [
    { diff: { status: 128, stdout: '' }, expected: { ok: false, message: 'attested commit unreadable' } },
    { diff: { status: 0, stdout: '' }, expected: { ok: true } },
    { diff: { status: 0, stdout: 'other/file\n' }, oracle: { status: 1, stdout: '' }, expected: { ok: false, message: 'graph oracle unavailable (brit build affected exited 1); reuse needs it' } },
    { diff: { status: 0, stdout: 'src/file\n' }, oracle: { status: 0, stdout: JSON.stringify({ affected: [{ qualified_name: 'fixture:build', affected_by: [{ kind: 'changedFile', path: 'src/file' }] }] }) }, expected: { ok: false, message: 'changed since attested commit and selects this gate: src/file' } },
    { diff: { status: 0, stdout: 'other/file\n' }, oracle: { status: 0, stdout: '{"affected":[]}' }, expected: { ok: true } },
  ];
  for (const c of cases) {
    const { spawn, calls } = fakeSpawn([
      [(bin, args) => bin === 'git' && args[0] === 'diff', c.diff],
      [(bin, args) => bin.endsWith('brit') && args[0] === 'build' && args[1] === 'affected', c.oracle],
    ]);
    assert.deepEqual(reuseSelector(p, 'new', { root, env: { ...env, GATE_ORACLE: 'path' }, spawn })(old), c.expected);
    assert.deepEqual(calls[0].args, ['diff', '--name-only', '--end-of-options', old, 'new']);
    if (!c.diff.stdout) assert.equal(calls.length, 1);
  }
});

test('runProject reuses without executing or attesting and observes run-kind=reused', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const { root, env } = evidenceFixture(t);
  mkdirSync(join(root, 'genesis/agentic'), { recursive: true });
  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ gate_reuse: { projects: [project.name] } }));
  mkdirSync(join(root, '.git/brit'), { recursive: true });
  writeFileSync(join(root, '.git/brit/agent-key'), Buffer.from(seed, 'hex'));
  const { spawn, calls } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    [(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: JSON.stringify([greenRow]) }],
    signerReply,
    [(bin, args) => bin === 'git' && args[0] === 'diff', { status: 0, stdout: '' }],
    [isPeerVerdicts, { status: 0, stdout: '[]' }],
    [(bin) => bin === 'epr', { status: 0, stdout: '' }],
  ]);
  const lines = [];
  const status = runProject({ ...project, run: { kind: 'just', recipe: 'gate' } }, false, false, {
    root, env: { ...env, GATE_EVIDENCE: 'reuse', GATE_RUN_KIND: 'full-gate' }, spawn, write: line => lines.push(line),
  });
  assert.equal(status, 0);
  assert.match(lines.join(''), /\[gate\] elohim-storage reused: green .* at aaaaaaaaa \(signer this workspace\)/);
  assert.equal(calls.filter(c => c.bin === 'bash' || isPut(c.bin, c.args)).length, 0);
  // The own green is also put to the grant check (GATE_CARRY_ADMIT's default shadow); the note is
  // the first epr call that is neither a peer read nor that ask.
  const note = calls.find(c => c.bin === 'epr' && c.args[0] !== 'peer' && !isAdmitVerdict(c.bin, c.args));
  assert.ok(note.args.includes('run-kind=reused'));
  assert.ok(note.args.includes('exit=ok'));
  assert.equal(note.args[note.args.indexOf('--value') + 1], '0');
  assert.ok(!note.args.some(arg => COST_FIELDS.some(key => arg.startsWith(`${key}=`))),
    'reuse does not measure a new cost vector');
});

test('GATE_RECORD=off executes the closure while verdict notes and crossing events stay byte-identical', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const { root, env } = evidenceFixture(t);
  const notePath = join(root, 'verdict-note.fixture');
  const crossingPath = join(root, 'gate-verdict.fixture');
  writeFileSync(notePath, 'original build note\n');
  writeFileSync(crossingPath, 'original gate-verdict@1 crossing\n');
  const beforeNote = readFileSync(notePath);
  const beforeCrossing = readFileSync(crossingPath);
  const fake = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    [(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: '[]' }],
    [(bin) => bin === 'bash', { status: 0, stdout: '', stderr: '' }],
  ]);
  let recordingSpawns = 0;
  const spawn = (bin, args, options) => {
    const records = isPut(bin, args)
      || (bin === 'epr' && (args.includes('gate-verdict@1') || args.includes('gate-cycle-seconds@1')
        || args.includes('reading') || args.includes('carry')))
      || (String(bin).endsWith('ark') && args[0] === 'task');
    if (records) recordingSpawns += 1;
    return fake.spawn(bin, args, options);
  };
  const status = runProject({ ...project, run: { kind: 'just', recipe: 'gate' } }, false, false, {
    root,
    env: {
      ...env,
      GATE_RECORD: 'off',
      GATE_EVIDENCE: 'off',
      GATE_TASK: 'on',
      GATE_LIVE_RUN: crossingPath,
    },
    spawn,
    write: () => {},
  });
  assert.equal(status, 0);
  assert.equal(recordingSpawns, 0, 'no build put, gate-verdict, cycle, reading, carry or ark spawn');
  assert.deepEqual(readFileSync(notePath), beforeNote);
  assert.deepEqual(readFileSync(crossingPath), beforeCrossing);
  const recipe = fake.calls.find(call => call.bin === 'bash');
  assert.equal(recipe.opts.env.GATE_RECORD, 'off', 'the no-record contract reaches the recipe');
});

test('runProject reuses a sibling green, labels it sibling, and records sibling reuse', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const { root, env } = evidenceFixture(t);
  mkdirSync(join(root, 'genesis/agentic'), { recursive: true });
  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ gate_reuse: { projects: [project.name] } }));
  mkdirSync(join(root, '.git/brit'), { recursive: true });
  writeFileSync(join(root, '.git/brit/agent-key'), Buffer.from(seed, 'hex'));
  const { spawn, calls } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    [(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: '[]' }],
    signerReply,
    [isPeerVerdicts, (_bin, args) => ({ status: 0, stdout: JSON.stringify([{
      ...siblingGreen,
      closure: args[args.indexOf('--closure') + 1],
    }]) })],
    [isMergeBase, { status: 0, stdout: 'base\n' }],
    [(bin, args) => bin === 'git' && args[0] === 'diff', { status: 0, stdout: '' }],
    [(bin) => bin === 'epr', { status: 0, stdout: '' }],
  ]);
  const lines = [];
  assert.equal(runProject({ ...project, run: { kind: 'just', recipe: 'gate' } }, false, false, {
    root, env: { ...env, GATE_EVIDENCE: 'reuse' }, spawn, write: line => lines.push(line),
  }), 0);
  assert.match(lines.join(''), /reused: green in 12 s on the sibling at 51b11d951 \(signer sibling did:key:z6Mksibling0001, independence: sibling\)/);
  // The row's `at` is a checkout's HEAD author time, not a clock reading: no age is printed from it.
  assert.doesNotMatch(lines.join(''), /reused: green \d+[smhd] ago at 51b11d951/);
  assert.equal(calls.filter(c => c.bin === 'bash' || isPut(c.bin, c.args)).length, 0);
  const cycle = calls.find(c => c.bin === 'epr' && c.args.includes('run-kind=sibling-reused'));
  assert.ok(cycle, 'sibling reuse has its own gate-cycle run kind');
});

test('a run asked to answer a red reuses nothing and hands the names to nobody, and a wrong name runs nothing', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const { root, env } = evidenceFixture(t);
  mkdirSync(join(root, 'genesis/agentic'), { recursive: true });
  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ gate_reuse: { projects: [project.name] } }));
  mkdirSync(join(root, '.git/brit'), { recursive: true });
  writeFileSync(join(root, '.git/brit/agent-key'), Buffer.from(seed, 'hex'));
  // A sibling's green stands ready: with no names given, this run reuses it.
  const ran = asked => {
    const { spawn, calls } = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      [(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }],
      ...closureReplies,
      [isStatus, { status: 0, stdout: '' }],
      [isFind, { status: 0, stdout: '[]' }],
      signerReply,
      [isPeerVerdicts, (_bin, args) => ({ status: 0, stdout: JSON.stringify([{
        ...siblingGreen, closure: args[args.indexOf('--closure') + 1],
      }]) })],
      [isMergeBase, { status: 0, stdout: 'base\n' }],
      [(bin, args) => bin === 'git' && args[0] === 'diff', { status: 0, stdout: '' }],
      [() => true, { status: 0, stdout: '', stderr: '' }],
    ]);
    const lines = [];
    const status = runProject({ ...project, run: { kind: 'just', recipe: 'gate' } }, false, false, {
      root, env: { ...env, GATE_EVIDENCE: 'reuse', GATE_ANSWERS: asked }, spawn, tap: false,
      write: line => lines.push(line), warn: () => {},
    });
    return { status, calls, said: lines.join('') };
  };
  const fresh = ran(`did:key:z6MkOne/bafyrei${'a'.repeat(52)}`);
  assert.equal(fresh.status, 0, fresh.said);
  assert.doesNotMatch(fresh.said, /reused: green/);
  assert.equal(fresh.calls.filter(c => c.bin === 'bash').length, 1);
  assert.ok(fresh.calls.every(c => c.opts?.env?.GATE_ANSWERS === undefined));
  assert.match(ran('').said, /reused: green/);
  const wrong = ran('the last red');
  assert.equal(wrong.status, 2);
  assert.match(wrong.said, /refused: GATE_ANSWERS/);
  assert.equal(wrong.calls.length, 0);
});

test('a governance-class change refuses a sibling verdict and runs the gate', async function governance_change_runs_gate(t) {
  const { runProject } = await import('./gate-runner.mjs');
  const { root, env } = evidenceFixture(t);
  mkdirSync(join(root, 'genesis/agentic'), { recursive: true });
  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ gate_reuse: { projects: [project.name] } }));
  mkdirSync(join(root, '.git/brit'), { recursive: true });
  writeFileSync(join(root, '.git/brit/agent-key'), Buffer.from(seed, 'hex'));
  const { spawn, calls } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    [(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: '[]' }],
    signerReply,
    [isGet, getMiss],
    [isPeerVerdicts, (_bin, args) => ({ status: 0, stdout: JSON.stringify([{
      ...siblingGreen, closure: args[args.indexOf('--closure') + 1],
    }]) })],
    [isMergeBase, { status: 0, stdout: 'base\n' }],
    [(bin, args) => bin === 'git' && args[0] === 'diff', { status: 0, stdout: modifiedFileDiff('genesis/orchestrator/gate-runner.mjs') }],
    [(bin) => bin === 'bash', { status: 0, stdout: '', stderr: '' }],
    [isPut, { status: 0, stdout: 'bafyrecorded\n', stderr: '' }],
    [(bin) => bin === 'epr', { status: 0, stdout: '' }],
  ]);
  const lines = [];
  assert.equal(runProject({ ...project, run: { kind: 'just', recipe: 'gate' } }, false, false, {
    root, env: { ...env, GATE_EVIDENCE: 'reuse' }, spawn, write: line => lines.push(line), warn: () => {},
  }), 0);
  assert.match(lines.join(''), /not reused: governance-class change: genesis\/orchestrator\/gate-runner\.mjs/);
  // Row 101: the why is said under the evidence line's name before anything else runs, and the
  // later line is kept. Nothing but this gate's own shadow lines may stand between the two.
  const text = lines.join('').split('\n');
  const evidenceAt = text.findIndex(line => /^\[gate\] elohim-storage evidence: (?!not reused)/.test(line));
  const whyAt = text.findIndex(line => /^\[gate\] elohim-storage evidence: not reused: governance-class change: genesis\/orchestrator\/gate-runner\.mjs/.test(line));
  const laterAt = text.findIndex(line => /^\[gate\] elohim-storage not reused: governance-class change/.test(line));
  assert.ok(evidenceAt >= 0 && whyAt > evidenceAt && laterAt > whyAt, text.join('\n'));
  assert.deepEqual(text.slice(evidenceAt + 1, whyAt).filter(line => !/^\[gate\] elohim-storage (recipe-key|carry)/.test(line)), [], text.join('\n'));
  assert.equal(calls.findIndex(c => c.bin === 'bash') >= 0, true);
  assert.equal(calls.filter(c => c.bin === 'bash').length, 1);
});

// GATE_TASK on: the proving gate runs as an ark Task, whose own look-up reads only this
// workspace's attestations. A local miss asks the sibling channel before the Task runs.
function taskSiblingFixture(t, { sibling = siblingGreen, diff = '', rows = [], admit = null, extraEnv = {}, arkHit = false } = {}) {
  const { root, env } = evidenceFixture(t);
  mkdirSync(join(root, 'genesis/agentic'), { recursive: true });
  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ gate_reuse: { projects: [project.name] } }));
  mkdirSync(join(root, '.git/brit'), { recursive: true });
  writeFileSync(join(root, '.git/brit/agent-key'), Buffer.from(seed, 'hex'));
  mkdirSync(join(root, 'genesis/orchestrator'), { recursive: true });
  writeFileSync(join(root, 'genesis/orchestrator/run-local-gate.sh'), '#!/bin/sh\nexit 0\n');
  const ark = join(root, 'ark');
  writeFileSync(ark, '#!/bin/sh\nexit 0\n');
  chmodSync(ark, 0o755);
  const isArk = verb => (bin, args) => bin === ark && args[0] === 'task' && args[1] === verb;
  const reuseRequests = [];
  const { spawn, calls } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    [(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: JSON.stringify(rows) }],
    signerReply,
    [isGet, getMiss],
    [isArk('spec'), { status: 0, stdout: JSON.stringify({ spec: {}, derivation: { method: 'bafymethod', input: 'bafyinput' } }) }],
    // ark's own look-up misses (no attestation here) and runs the gate: an answered non-hit
    // (`arkHit` answers a hit instead). The reuse request it was handed is kept.
    [isArk('run'), (_bin, args) => {
      reuseRequests.push(JSON.parse(readFileSync(args[args.indexOf('--reuse') + 1], 'utf8')));
      writeFileSync(args[args.indexOf('--status') + 1], `${JSON.stringify({ status: 'answered', value: { hit: arkHit } })}\n`);
      return { status: 0, stdout: '', stderr: '' };
    }],
    [isPeerVerdicts, (_bin, args) => ({ status: 0, stdout: JSON.stringify([{
      ...sibling, closure: args[args.indexOf('--closure') + 1],
    }]) })],
    [isMergeBase, { status: 0, stdout: 'base\n' }],
    [(bin, args) => bin === 'git' && args[0] === 'diff', { status: 0, stdout: diff }],
    [isPut, { status: 0, stdout: 'bafyrecorded\n', stderr: '' }],
    ...(admit ? [[isAdmitVerdict, admit]] : []),
    [(bin) => bin === 'epr', { status: 0, stdout: '' }],
    // The direct path's recipe, when a Task falls back to it.
    [(bin, args) => bin === 'bash' && String(args[0]).endsWith('run-local-gate.sh'), { status: 0, stdout: '', stderr: '' }],
  ]);
  const lines = [];
  // The admit shadow's per-process budget starts fresh for each run, as each gate process does.
  // `fresh: false` gates a second project in the SAME process, as `just gate orchestrator` does for its halves.
  const status = (runProject, { fresh = true } = {}) => (fresh && clearAdmitShadowBudget(), runProject)({ ...project, run: { kind: 'just', recipe: 'gate' } }, false, false, {
    root, env: { ...env, GATE_EVIDENCE: 'reuse', GATE_TASK: 'on', GATE_SOURCE_VIEW: 'off', ARK_BIN: ark, ...extraEnv }, spawn,
    write: line => lines.push(line), warn: () => {},
  });
  const taskRuns = () => calls.filter(isArkCall => isArk('run')(isArkCall.bin, isArkCall.args)).length;
  return { status, calls, lines, taskRuns, reuseRequests };
}

test('the Task is asked to run, never to reuse: its reuse request has mode null and enabled false, under every GATE_CARRY_ADMIT', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  // The Task path's own `reused: derivation hit` (gate-runner.mjs) does not pass through
  // decideReuse or the grant check; it stays unreachable only because ark is never asked to reuse.
  for (const mode of ['shadow', 'on', 'on-own', 'off']) {
    const f = taskSiblingFixture(t, { sibling: { ...siblingGreen, success: false }, extraEnv: { GATE_CARRY_ADMIT: mode } });
    assert.equal(f.status(runProject), 0, mode);
    assert.equal(f.taskRuns(), 1, `${mode}: the Task runs`);
    assert.equal(f.reuseRequests.length, 1, mode);
    assert.equal(f.reuseRequests[0].mode, null, `${mode}: ark is not asked to reuse`);
    assert.equal(f.reuseRequests[0].enabled, false, mode);
    assert.equal(f.reuseRequests[0].selfId, null, mode);
  }
});

test('a hit ark was not asked for is a broken contract: the gate runs direct, under every GATE_CARRY_ADMIT, and records as a direct run', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const cases = [
    // on-own with the own green refused by the admit check: the probe that found the bypass.
    ['on-own', { rows: [greenRow], admit: admitReply(false, 'no-carrier-record') }],
    // shadow and off: the reuse decision declined (a sibling red), so the Task runs.
    ['shadow', { sibling: { ...siblingGreen, success: false } }],
    ['off', { sibling: { ...siblingGreen, success: false } }],
  ];
  for (const [mode, options] of cases) {
    const f = taskSiblingFixture(t, { ...options, arkHit: true, extraEnv: { GATE_CARRY_ADMIT: mode } });
    assert.equal(f.status(runProject), 0, mode);
    const text = f.lines.join('');
    assert.equal(f.taskRuns(), 1, `${mode}: the Task was asked to run`);
    assert.match(text, /gate-task: ark answered a hit it was not asked for — ran direct\n/, mode);
    assert.doesNotMatch(text, /reused: derivation hit/, `${mode}: an unasked hit is never a reuse`);
    assert.doesNotMatch(text, /\breused: green/, mode);
    assert.equal(f.calls.filter(c => c.bin === 'bash' && String(c.args[0]).endsWith('run-local-gate.sh')).length, 1, `${mode}: the recipe ran direct`);
    assert.equal(f.calls.filter(c => isPut(c.bin, c.args)).length, 1, `${mode}: the direct run's verdict is recorded`);
    const cycle = f.calls.find(c => c.bin === 'epr' && c.args.some(a => /^run-kind=/.test(a)));
    assert.ok(cycle && !cycle.args.some(a => /run-kind=(reused|sibling-reused)/.test(a)), `${mode}: the cycle is not a reuse`);
  }
});

test('a Task gate on a local miss stands on an admitted sibling green and does not run', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const f = taskSiblingFixture(t);
  assert.equal(f.status(runProject), 0);
  assert.match(f.lines.join(''), /\[gate\] elohim-storage reused: green in 12 s on the sibling at 51b11d951 \(signer sibling did:key:z6Mksibling0001, independence: sibling\)/);
  assert.equal(f.taskRuns(), 0, 'the Task does not run');
  assert.equal(f.calls.filter(c => c.bin === 'bash' || isPut(c.bin, c.args)).length, 0);
  // The sibling is asked by the closure key siblings emit, not ark's input CID.
  const asked = f.calls.find(c => isPeerVerdicts(c.bin, c.args));
  assert.match(asked.args[asked.args.indexOf('--closure') + 1], /^[0-9a-f]{64}$/);
  assert.ok(f.calls.find(c => c.bin === 'epr' && c.args.includes('run-kind=sibling-reused')));
});

test('a Task gate runs its Task when the sibling verdict is red', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const f = taskSiblingFixture(t, { sibling: { ...siblingGreen, success: false } });
  assert.equal(f.status(runProject), 0);
  assert.match(f.lines.join(''), /not reused: sibling verdict is red/);
  assert.doesNotMatch(f.lines.join(''), /reused: green/);
  assert.equal(f.taskRuns(), 1);
});

test('a Task gate runs its Task when the change touches sibling-reuse governance', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const f = taskSiblingFixture(t, { diff: modifiedFileDiff('genesis/orchestrator/gate-task.mjs') });
  assert.equal(f.status(runProject), 0);
  assert.match(f.lines.join(''), /not reused: governance-class change: genesis\/orchestrator\/gate-task\.mjs/);
  assert.equal(f.taskRuns(), 1);
});

test('a Task gate with its own green reuses it under the direct path\'s rules, before ark, after asking the sibling channel once', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const f = taskSiblingFixture(t, { rows: [greenRow] });
  assert.equal(f.status(runProject), 0);
  assert.equal(f.calls.filter(c => isPeerVerdicts(c.bin, c.args)).length, 1, 'a sibling red is looked up before the own green is accepted');
  assert.equal(f.calls.filter(c => c.bin === 'git' && c.args[0] === 'diff' && c.args.includes(greenRow.commit)).length, 1, 'the selector is asked, as on the direct path');
  assert.equal(f.taskRuns(), 0, 'ark is not asked');
  assert.ok(f.lines.some(line => /reused: green/.test(line)), f.lines.join('\n'));
});

test('own green plus a sibling red for the same closure does not reuse, on the Task path and the direct path', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const red = { ...siblingGreen, success: false };
  const task = taskSiblingFixture(t, { rows: [greenRow], sibling: red });
  assert.equal(task.status(runProject), 0);
  assert.equal(task.taskRuns(), 1, task.lines.join('\n'));
  assert.ok(task.lines.some(line => /not reused: sibling verdict is red/.test(line)), task.lines.join('\n'));
  const { decideReuse } = await import('./gate-runner.mjs');
  const evidence = { project: project.name, key: 'k', rows: [greenRow], dirty: false, unverifiable: [] };
  const context = { mode: 'reuse', enabled: true, selfId: greenRow.attestation.agentId, selectorCheck: () => ({ ok: true }) };
  const spawn = (bin, args) => (isPeerVerdicts(bin, args)
    ? { status: 0, stdout: JSON.stringify([{ ...red, project: project.name, closure: 'k' }]) }
    : { status: 0, stdout: '' });
  assert.deepEqual(decideReuse(project, evidence, context, { root: '/r', env: {}, spawn }), { reuse: false, why: 'sibling verdict is red' });
  assert.equal(decideReuse(project, evidence, context, { root: '/r', env: {}, spawn: () => ({ status: 0, stdout: '[]' }) }).reuse, true);
});

test('an answer about siblings that cannot be read whole refuses this workspace\'s own green too', async t => {
  const { decideReuse } = await import('./gate-runner.mjs');
  const root = mkdtempSync(join(tmpdir(), 'gate-sibling-answer-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const env = { BIN_STORE: fixtureBinStore(root) };
  const head = join(env.BIN_STORE, 'epr/bafyreifixturehead/epr');
  const evidence = { project: project.name, key: 'k', rows: [greenRow], dirty: false, unverifiable: [] };
  const context = { mode: 'reuse', enabled: true, selfId: greenRow.attestation.agentId, selectorCheck: () => ({ ok: true }) };
  let read;
  const decide = reply => decideReuse(project, evidence, context, { root, env, observe: seen => { read = seen; },
    spawn: (bin, args, options) => (args[0] === 'peer' ? (reply ? reply() : spawnSync(bin, args, options)) : { status: 0, stdout: '[]' }) });
  // A real child process, as the reader meets it. An honest answer past node's default 1 MiB is read whole.
  const red = { ...siblingGreen, project: project.name, closure: 'k', success: false, attestationId: 'x'.repeat(60_000) };
  writeFileSync(join(root, 'reds.json'), JSON.stringify(Array(20).fill(red)));
  writeFileSync(head, `#!/bin/sh\nexec cat '${root}/reds.json'\n`);
  const whole = decide();
  assert.equal(read.error, null);
  assert.deepEqual(whole, { reuse: false, why: 'sibling verdict is red' });
  // Past the reader's own limit whatever the answer held is lost, a red included.
  writeFileSync(head, `#!/bin/sh\nexec head -c ${SIBLING_READ_MAX_BUFFER + 1} /dev/zero\n`);
  const lost = decide();
  assert.deepEqual([read.candidates, read.error.kind], [[], 'overflow']);
  assert.equal(lost.reuse, false);
  assert.match(lost.why, /^sibling verdicts unreadable \(the answer is over 64 MiB\), so a sibling red could be hidden$/);
  for (const [script, why] of [['echo "[{"', /^sibling verdicts unreadable \(.+\), so/], ['echo "{}"', /\(not an array\)/], ['exit 0', /^sibling verdicts unreadable/]]) {
    writeFileSync(head, `#!/bin/sh\n${script}\n`);
    const decision = decide();
    assert.equal(decision.reuse, false, script);
    assert.match(decision.why, why);
    assert.doesNotMatch(decision.why, /\n/);
  }
  // A sibling that could not be asked at all is existing policy, and stays: own reuse stands.
  for (const [kind, reply] of [
    ['timeout', () => timedOut('SIGTERM')],
    ['spawn', () => ({ status: null, error: Object.assign(new Error('spawnSync epr ENOENT'), { code: 'ENOENT' }) })],
    ['exit', () => ({ status: 2, stdout: '', stderr: 'not a device' })],
  ]) {
    assert.equal(decide(reply).reuse, true, kind);
    assert.equal(read.error.kind, kind);
  }
  // Without an own green the reason stays the reader's old one.
  writeFileSync(head, '#!/bin/sh\necho "{}"\n');
  evidence.rows = [];
  assert.deepEqual(decide(), { reuse: false, why: 'no attestation for this closure yet' });
});

test('a gate with no native Task runs rather than reuse a typed sibling row, and says why on both lines', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const f = taskSiblingFixture(t, { sibling: typedGreen });
  assert.equal(f.status(runProject), 0);
  assert.equal(f.taskRuns(), 1, f.lines.join('\n'));
  const why = 'sibling computed verdict not bound to this gate: no local derivation to compare (this gate does not run as a native source-view Task here)';
  assert.ok(f.lines.some(line => line.includes(`evidence: not reused: ${why}`)), f.lines.join('\n'));
  assert.ok(f.lines.some(line => line.includes(` not reused: ${why}`) && !line.includes('evidence:')), f.lines.join('\n'));
  assert.ok(!f.lines.some(line => / reused: green/.test(line)), 'a typed row is never reused as a legacy success');
  assert.ok(!f.calls.some(c => c.args?.[1] === 'gate-use'), 'no Use is recorded for a gate that ran');
  // A typed row the native reader refused is the same miss, with the reader's own cause.
  const refused = taskSiblingFixture(t, { sibling: { ...siblingGreen, derivationRefused: 'signature-invalid' } });
  assert.equal(refused.status(runProject), 0);
  assert.equal(refused.taskRuns(), 1, refused.lines.join('\n'));
  assert.ok(refused.lines.some(line => line.includes('not reused: sibling derivation refused: signature-invalid')), refused.lines.join('\n'));
});

// The lander's grant check (GATE_CARRY_ADMIT, gate-grant.mjs), at the one reuse decision.
const admitReply = (admit, reason, status = admit ? 0 : 1) => ({
  status, stdout: JSON.stringify({ admit, reason, grant: null, clause: null, asOf: null, checks: admit ? [] : ['a check'] }),
});
const siblingReuseSpawn = (admit = null) => {
  const calls = [];
  const spawn = (bin, args) => {
    calls.push({ bin, args });
    if (isPeerVerdicts(bin, args)) return { status: 0, stdout: JSON.stringify([{ ...siblingGreen, closure: 'k' }]) };
    if (isAdmitVerdict(bin, args)) return admit ?? { status: 127, stdout: '' };
    if (isRevParse(bin, args) && args.includes('--verify')) return { status: 0, stdout: 'headsha\n' };
    if (isMergeBase(bin, args)) return { status: 0, stdout: 'base\n' };
    if (args[0] === 'for-each-ref') return { status: 0, stdout: '' };
    if (args.includes('--git-path')) return { status: 0, stdout: 'no-grafts\n' };
    if (bin === 'git' && args[0] === 'diff') return { status: 0, stdout: '' };
    return { status: 1, stdout: '' };
  };
  return { spawn, calls, admits: () => calls.filter(c => isAdmitVerdict(c.bin, c.args)) };
};
const siblingEvidence = { project: project.name, key: 'k', rows: [], dirty: false, unverifiable: [] };
const siblingContext = { mode: 'reuse', enabled: true, selfId: publicKey, selectorCheck: () => ({ ok: true }) };

test('decideReuse binds a typed sibling row to this gate\'s own derivation, and asks for it only for a typed row', async () => {
  const { decideReuse } = await import('./gate-runner.mjs');
  clearSiblingGovernanceCache();
  const typed = { ...typedGreen, closure: 'k' };
  const legacy = { ...siblingGreen, closure: 'k' };
  const reply = rows => (bin, args) => {
    if (isPeerVerdicts(bin, args)) return { status: 0, stdout: JSON.stringify(rows) };
    if (isRevParse(bin, args) && args.includes('--verify')) return { status: 0, stdout: 'headsha\n' };
    if (isMergeBase(bin, args)) return { status: 0, stdout: 'base\n' };
    if (args[0] === 'for-each-ref') return { status: 0, stdout: '' };
    if (args.includes('--git-path')) return { status: 0, stdout: 'no-grafts\n' };
    if (bin === 'git' && args[0] === 'diff') return { status: 0, stdout: '' };
    return { status: 1, stdout: '' };
  };
  let asked = 0;
  const here = pair => () => { asked++; return pair; };
  const decide = (rows, expectDerivation) => decideReuse(project, siblingEvidence, siblingContext, {
    root: '/r', env: {}, carryAdmit: 'off', spawn: reply(rows), ...(expectDerivation ? { expectDerivation } : {}),
  });

  assert.deepEqual(decide([typed], here(expectedPair)),
    { reuse: true, row: { source: 'sibling', ...typed }, independence: 'sibling', basis: 'computed' });
  assert.equal(asked, 1);

  // A legacy row never asks for the local derivation at all, and its decision is what it was.
  asked = 0;
  assert.deepEqual(decide([legacy], here(expectedPair)), { reuse: true, row: { source: 'sibling', ...legacy }, independence: 'sibling' });
  assert.equal(asked, 0);

  // Another method here: the typed row is a miss with the cause, and nothing stands in for it.
  assert.deepEqual(decide([typed], here({ ...expectedPair, method: 'bafyreiothermethod00000000000' })),
    { reuse: false, why: 'sibling computed verdict not bound to this gate: method differs (sibling bafyreimethod000…, here bafyreiothermeth…)' });
  // A gate with no native Task here says so; a caller that passes no expectation gets the same miss.
  assert.deepEqual(decide([typed], here({ why: 'this gate does not run as a native source-view Task here' })),
    { reuse: false, why: 'sibling computed verdict not bound to this gate: no local derivation to compare (this gate does not run as a native source-view Task here)' });
  assert.deepEqual(decide([typed], null),
    { reuse: false, why: 'sibling computed verdict not bound to this gate: no local derivation to compare (this gate has no native Task here)' });
});


test('decideReuse asks the grant check only for an accepted sibling green, and only on enforces it', async () => {
  const { decideReuse } = await import('./gate-runner.mjs');
  clearSiblingGovernanceCache();
  const reused = { reuse: true, row: { source: 'sibling', ...siblingGreen, closure: 'k' }, independence: 'sibling' };
  const decide = (carryAdmit, admitSibling, spawn = siblingReuseSpawn().spawn) =>
    decideReuse(project, siblingEvidence, siblingContext, { root: '/r', env: {}, spawn, carryAdmit, admitSibling });
  const asked = [];
  const refusing = candidate => { asked.push(candidate); return { admit: false, reason: 'voided', detail: '' }; };
  // off asks nothing; shadow asks and changes nothing; shadow with no asker asks nothing.
  assert.deepEqual(decide('off', refusing), reused);
  assert.equal(asked.length, 0, 'off never asks');
  assert.deepEqual(decide('shadow', null), reused);
  assert.deepEqual(decide('shadow', refusing), reused, 'shadow leaves the decision exactly as it was');
  assert.equal(asked.length, 1);
  assert.equal(asked[0].device, siblingGreen.device);
  assert.equal(asked[0].commit, siblingGreen.commit);
  assert.deepEqual(decide('shadow', () => { throw new Error('boom'); }), reused, 'a throwing shadow is never a red');
  // on enforces: a refusal, a throw or an answer without admit runs the gate; an admit reuses.
  assert.deepEqual(decide('on', refusing), { reuse: false, why: 'sibling green not admitted (voided)' });
  assert.deepEqual(decide('on', () => { throw new Error('boom'); }), { reuse: false, why: 'sibling green not admitted (admission-unreadable)' });
  assert.deepEqual(decide('on', () => null), { reuse: false, why: 'sibling green not admitted (admission-unreadable)' });
  assert.deepEqual(decide('on', () => ({ admit: true, reason: 'steward-device' })), reused);
  // A malformed answer is never quoted: its own reason does not read as the refusal (or a grant).
  assert.deepEqual(decide('on', () => ({ admit: 'true', reason: 'granted' })), { reuse: false, why: 'sibling green not admitted (admission-unreadable)' });
  assert.deepEqual(decide('on', () => ({ admit: false, reason: 'granted' })), { reuse: false, why: 'sibling green not admitted (admission-unreadable)' });
  // on-own enforces the sibling path exactly as on does.
  assert.deepEqual(decide('on-own', refusing), { reuse: false, why: 'sibling green not admitted (voided)' });
  assert.deepEqual(decide('on-own', () => ({ admit: true, reason: 'granted' })), reused);
});

test('decideReuse under on with no asker asks the command itself and fails closed on any unreadable answer', async () => {
  const { decideReuse } = await import('./gate-runner.mjs');
  clearSiblingGovernanceCache();
  const decide = admit => {
    const f = siblingReuseSpawn(admit);
    const decision = decideReuse(project, siblingEvidence, siblingContext, { root: '/r', env: { GATE_CARRY_ADMIT: 'on' }, spawn: f.spawn });
    return { decision, f };
  };
  assert.equal(decide(admitReply(true, 'granted')).decision.reuse, false, 'an older native grant lacks X2b');
  const granted = decide(admitReply(true, 'steward-device'));
  assert.equal(granted.decision.reuse, true);
  assert.equal(granted.decision.independence, 'sibling');
  const [call] = granted.f.admits();
  for (const [flag, value] of [['--project', project.name], ['--closure', 'k'], ['--commit', siblingGreen.commit], ['--device', siblingGreen.device]]) {
    assert.equal(call.args[call.args.indexOf(flag) + 1], value, flag);
  }
  assert.ok(!call.args.includes('--own'));
  for (const [reply, reason] of [
    [admitReply(false, 'no-carrier-record'), 'no-carrier-record'],
    [admitReply(false, 'carrier-stopped'), 'carrier-stopped'],
    [{ status: 2, stdout: '', stderr: 'usage' }, 'admission-unreadable'],
    [admitReply(true, 'granted', 1), 'admission-unreadable'],
    [{ status: 0, stdout: 'not json' }, 'admission-unreadable'],
  ]) {
    assert.deepEqual(decide(reply).decision, { reuse: false, why: `sibling green not admitted (${reason})` }, reason);
  }
  // The default mode is shadow: with no asker, a direct call asks nothing and decides as before.
  const f = siblingReuseSpawn(admitReply(false, 'voided'));
  assert.equal(decideReuse(project, siblingEvidence, siblingContext, { root: '/r', env: {}, spawn: f.spawn }).reuse, true);
  assert.equal(f.admits().length, 0);
});

test('decideReuse asks about this workspace\'s own green with --own and its row\'s commit; only on-own enforces it', async () => {
  const { decideReuse } = await import('./gate-runner.mjs');
  const evidence = { project: project.name, key: 'k', rows: [greenRow], dirty: false, unverifiable: [], buildRefBin: '/b/brit-build-ref' };
  const context = { mode: 'reuse', enabled: true, selfId: greenRow.attestation.agentId, selectorCheck: () => ({ ok: true }) };
  const ownSpawn = (admit = null) => {
    const calls = [];
    const spawn = (bin, args) => {
      calls.push({ bin, args });
      if (isPeerVerdicts(bin, args)) return { status: 0, stdout: '[]' };
      if (isFind(bin, args)) return { status: 0, stdout: JSON.stringify([greenRow]), stderr: '' };
      if (isAdmitVerdict(bin, args)) return admit ?? { status: 127, stdout: '' };
      return { status: 1, stdout: '' };
    };
    return { spawn, admits: () => calls.filter(c => isAdmitVerdict(c.bin, c.args)) };
  };
  const decide = (carryAdmit, admitOwn, spawn = ownSpawn().spawn) =>
    decideReuse(project, evidence, context, { root: '/r', env: {}, spawn, carryAdmit, admitOwn });
  const baseline = decide('off', null);
  assert.equal(baseline.reuse, true);
  assert.equal(baseline.independence, undefined);
  const asked = [];
  const refusing = row => { asked.push(row); return { admit: false, reason: 'no-carrier-record', detail: '' }; };
  assert.deepEqual(decide('off', refusing), baseline);
  assert.equal(asked.length, 0, 'off never asks');
  // shadow and on: the own path is print-only, so a refusal changes nothing.
  assert.deepEqual(decide('shadow', refusing), baseline);
  assert.deepEqual(decide('on', refusing), baseline);
  assert.equal(asked.length, 2);
  assert.equal(asked[0].commit, greenRow.commit, 'the own path asks about the commit its evidence row names');
  assert.deepEqual(decide('on', () => { throw new Error('boom'); }), baseline);
  // on-own enforces it.
  assert.deepEqual(decide('on-own', refusing), { reuse: false, why: 'own green not admitted (no-carrier-record)' });
  assert.deepEqual(decide('on-own', () => { throw new Error('boom'); }), { reuse: false, why: 'own green not admitted (admission-unreadable)' });
  assert.deepEqual(decide('on-own', () => ({ admit: true, reason: 'own-device' })), baseline);
  // With no asker, on-own asks the command itself with --own (never --device).
  const own = ownSpawn(admitReply(true, 'own-device'));
  assert.deepEqual(decide('on-own', null, own.spawn), baseline);
  const [call] = own.admits();
  assert.ok(call.args.includes('--own'));
  assert.ok(!call.args.includes('--device'));
  assert.equal(call.args[call.args.indexOf('--commit') + 1], greenRow.commit);
  assert.equal(call.args[call.args.indexOf('--closure') + 1], 'k');
  assert.deepEqual(decide('on-own', null, ownSpawn(admitReply(false, 'carrier-stopped')).spawn),
    { reuse: false, why: 'own green not admitted (carrier-stopped)' });
  // With no asker, shadow and on ask nothing on the own path from a direct call.
  for (const mode of ['shadow', 'on']) {
    const f = ownSpawn(admitReply(false, 'voided'));
    assert.deepEqual(decide(mode, null, f.spawn), baseline, mode);
    assert.equal(f.admits().length, 0, mode);
  }
});

test('through runProject: the default shadow asks, prints what on would do, and still reuses the sibling green', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const f = taskSiblingFixture(t, { admit: admitReply(false, 'no-carrier-record') });
  assert.equal(f.status(runProject), 0);
  const text = f.lines.join('');
  assert.match(text, /\[gate\] elohim-storage admit \(shadow\): refuse no-carrier-record \(a check\) \[\d+ ms\]\n/, 'the line carries the ask\'s wall time');
  assert.match(text, /\[gate\] elohim-storage reused: green in 12 s on the sibling/);
  assert.equal(f.taskRuns(), 0);
  const asked = f.calls.filter(c => isAdmitVerdict(c.bin, c.args));
  assert.equal(asked.length, 1);
  assert.equal(asked[0].args[asked[0].args.indexOf('--device') + 1], siblingGreen.device);
  assert.equal(asked[0].args[asked[0].args.indexOf('--commit') + 1], siblingGreen.commit);
  assert.match(asked[0].args[asked[0].args.indexOf('--closure') + 1], /^[0-9a-f]{64}$/, 'asked by the closure key the sibling verdict names');
});

test('through runProject: on with a refusing command runs the gate; on with an admitting one reuses', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const refused = taskSiblingFixture(t, { admit: admitReply(false, 'candidate-machinery'), extraEnv: { GATE_CARRY_ADMIT: 'on' } });
  assert.equal(refused.status(runProject), 0);
  assert.match(refused.lines.join(''), /\[gate\] elohim-storage evidence: not reused: sibling green not admitted \(candidate-machinery\) \[admission \d+ ms\]\n/);
  // The enforced ask's wall time is on the existing line only: the decision's own shape is unchanged.
  assert.match(refused.lines.join(''), /\[gate\] elohim-storage not reused: sibling green not admitted \(candidate-machinery\) \[admission \d+ ms\]\n/);
  assert.doesNotMatch(refused.lines.join(''), /reused: green/);
  assert.doesNotMatch(refused.lines.join(''), /admit \(shadow\)/, 'on prints no shadow line');
  assert.equal(refused.taskRuns(), 1, 'the gate runs');
  const unreadable = taskSiblingFixture(t, { admit: { status: 2, stdout: '' }, extraEnv: { GATE_CARRY_ADMIT: 'on' } });
  assert.equal(unreadable.status(runProject), 0);
  assert.match(unreadable.lines.join(''), /not reused: sibling green not admitted \(admission-unreadable\)/);
  assert.equal(unreadable.taskRuns(), 1);
  const granted = taskSiblingFixture(t, { admit: admitReply(true, 'steward-device'), extraEnv: { GATE_CARRY_ADMIT: 'on' } });
  assert.equal(granted.status(runProject), 0);
  assert.match(granted.lines.join(''), /reused: green in 12 s on the sibling/);
  assert.equal(granted.taskRuns(), 0);
});

test('through runProject: off asks nothing, and an exhausted shadow budget asks nothing', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const off = taskSiblingFixture(t, { admit: admitReply(false, 'voided'), extraEnv: { GATE_CARRY_ADMIT: 'off' } });
  assert.equal(off.status(runProject), 0);
  assert.equal(off.calls.filter(c => isAdmitVerdict(c.bin, c.args)).length, 0);
  assert.doesNotMatch(off.lines.join(''), /admit \(shadow\)/);
  assert.match(off.lines.join(''), /reused: green in 12 s on the sibling/);
  const spent = taskSiblingFixture(t, { admit: admitReply(false, 'voided'), extraEnv: { GATE_CARRY_ADMIT_BUDGET_MS: '0' } });
  assert.equal(spent.status(runProject), 0);
  assert.match(spent.lines.join(''), /\[gate\] elohim-storage admit \(shadow\): skipped for budget \(0 ms admit budget spent\); no further admit asks/);
  assert.equal(spent.calls.filter(c => isAdmitVerdict(c.bin, c.args)).length, 0);
  assert.match(spent.lines.join(''), /reused: green in 12 s on the sibling/, 'a skipped shadow changes nothing');
});

test('through runProject: the admit shadow keeps its own budget, so a spent read-shadow budget leaves it alone and it leaves that budget alone', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  // The shared read-shadow budget at 0: the read-shadow, grade and fence-scope skip; the admit ask does not.
  const shared = taskSiblingFixture(t, { rows: [greenRow], admit: admitReply(false, 'no-carrier-record'), extraEnv: { GATE_READ_SHADOW_BUDGET_MS: '0' } });
  assert.equal(shared.status(runProject), 0);
  assert.equal(shared.calls.filter(c => isAdmitVerdict(c.bin, c.args)).length, 1);
  assert.match(shared.lines.join(''), /admit \(shadow, own\): refuse no-carrier-record/);
  assert.doesNotMatch(shared.lines.join(''), /admit \(shadow, own\): skipped/);
  // An epr that predates the command: one unavailable line, the decision unchanged.
  const old = taskSiblingFixture(t, { rows: [greenRow], admit: { status: 2, stdout: '', stderr: 'epr flow: invalid arguments: usage: epr flow carry verify-grant <commitment-cid> [--json]\n' } });
  assert.equal(old.status(runProject), 0);
  assert.match(old.lines.join(''), /\[gate\] elohim-storage admit \(shadow, own\): unavailable \(epr predates admit-verdict\) \[\d+ ms\]; no further admit asks/);
  assert.match(old.lines.join(''), /reused: green .*signer this workspace/);
  // Enforced, the same epr fails closed.
  const enforced = taskSiblingFixture(t, { rows: [greenRow], admit: { status: 2, stdout: '', stderr: 'usage: epr flow carry verify-grant <commitment-cid>\n' }, extraEnv: { GATE_CARRY_ADMIT: 'on-own' } });
  assert.equal(enforced.status(runProject), 0);
  assert.match(enforced.lines.join(''), /not reused: own green not admitted \(admission-unreadable\)/);
  assert.equal(enforced.taskRuns(), 1);
});

test('through runProject: a later reuse in the same gate process says it was not asked, rather than nothing', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  // Found on a second device: `GATE_EVIDENCE=reuse just gate orchestrator` asked for the first half,
  // learnt the epr predates admit-verdict, and the second half's reuse printed no admit line at all.
  const old = { status: 2, stdout: '', stderr: 'usage: epr flow carry verify-grant <commitment-cid>\n' };
  const f = taskSiblingFixture(t, { rows: [greenRow], admit: old });
  assert.equal(f.status(runProject), 0);
  const first = f.lines.length;
  assert.equal(f.status(runProject, { fresh: false }), 0);
  const second = f.lines.slice(first).join('');
  assert.match(second, /\[gate\] elohim-storage admit \(shadow, own\): not asked \(epr predates admit-verdict, found earlier in this gate process\)\n/);
  assert.match(second, /reused: green .*signer this workspace/);
  assert.equal(f.calls.filter(c => isAdmitVerdict(c.bin, c.args)).length, 1, 'the second reuse asks nothing');
  // The same for a spent budget.
  const g = taskSiblingFixture(t, { rows: [greenRow], admit: admitReply(false, 'voided'), extraEnv: { GATE_CARRY_ADMIT_BUDGET_MS: '0' } });
  assert.equal(g.status(runProject), 0);
  const g1 = g.lines.length;
  assert.equal(g.status(runProject, { fresh: false }), 0);
  assert.match(g.lines.slice(g1).join(''), /admit \(shadow, own\): not asked \(admit budget spent earlier in this gate process\)/);
});

test('through runProject: the own green is asked with --own, printed under shadow and on, enforced only under on-own', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const ownAsks = f => f.calls.filter(c => isAdmitVerdict(c.bin, c.args));
  for (const mode of [null, 'shadow', 'on']) {
    const f = taskSiblingFixture(t, { rows: [greenRow], admit: admitReply(false, 'no-carrier-record'), extraEnv: mode ? { GATE_CARRY_ADMIT: mode } : {} });
    assert.equal(f.status(runProject), 0, String(mode));
    const asks = ownAsks(f);
    assert.equal(asks.length, 1, `${mode}: one ask`);
    assert.ok(asks[0].args.includes('--own') && !asks[0].args.includes('--device'), String(mode));
    assert.equal(asks[0].args[asks[0].args.indexOf('--commit') + 1], greenRow.commit, 'the attested commit the own row names');
    assert.match(f.lines.join(''), /\[gate\] elohim-storage admit \(shadow, own\): refuse no-carrier-record \(a check\) \[\d+ ms\]\n/, String(mode));
    assert.match(f.lines.join(''), /reused: green .*signer this workspace/, `${mode}: still reused`);
    assert.equal(f.taskRuns(), 0, String(mode));
  }
  const refused = taskSiblingFixture(t, { rows: [greenRow], admit: admitReply(false, 'no-carrier-record'), extraEnv: { GATE_CARRY_ADMIT: 'on-own' } });
  assert.equal(refused.status(runProject), 0);
  assert.match(refused.lines.join(''), /\[gate\] elohim-storage evidence: not reused: own green not admitted \(no-carrier-record\)/);
  assert.doesNotMatch(refused.lines.join(''), /admit \(shadow/, 'on-own prints no shadow line');
  assert.doesNotMatch(refused.lines.join(''), /reused: green/);
  assert.equal(refused.taskRuns(), 1, 'the gate runs');
  const admitted = taskSiblingFixture(t, { rows: [greenRow], admit: admitReply(true, 'own-device'), extraEnv: { GATE_CARRY_ADMIT: 'on-own' } });
  assert.equal(admitted.status(runProject), 0);
  assert.match(admitted.lines.join(''), /reused: green .*signer this workspace/);
  assert.equal(admitted.taskRuns(), 0);
  const off = taskSiblingFixture(t, { rows: [greenRow], admit: admitReply(false, 'voided'), extraEnv: { GATE_CARRY_ADMIT: 'off' } });
  assert.equal(off.status(runProject), 0);
  assert.equal(ownAsks(off).length, 0);
  assert.match(off.lines.join(''), /reused: green .*signer this workspace/);
  const spent = taskSiblingFixture(t, { rows: [greenRow], admit: admitReply(false, 'voided'), extraEnv: { GATE_CARRY_ADMIT_BUDGET_MS: '0' } });
  assert.equal(spent.status(runProject), 0);
  assert.match(spent.lines.join(''), /\[gate\] elohim-storage admit \(shadow, own\): skipped for budget \(0 ms admit budget spent\); no further admit asks/);
  assert.equal(ownAsks(spent).length, 0);
  assert.match(spent.lines.join(''), /reused: green .*signer this workspace/);
});

test('a habit atom changed since the green is no selector veto only for a suite list\'s named half', async t => {
  const { reuseSelector } = await import('./gate-runner.mjs');
  const diff = files => (bin, args) => (bin === 'git' && args[0] === 'diff'
    ? { status: 0, stdout: files.map(f => `${f}\n`).join('') }
    : { status: 1, stdout: '', stderr: 'no oracle here' });
  const env = { PATH: '/nonexistent' };
  const habit = ['genesis/orchestrator/.epr-meta/x.habit.md'];
  assert.deepEqual(reuseSelector({ name: 'orchestrator' }, 'HEAD', { root: '/r', env, spawn: diff(habit) })('a1'.repeat(20)), { ok: true });
  // Any other project, whose key does not provably drop habit atoms, keeps asking the oracle.
  assert.equal(reuseSelector(project, 'HEAD', { root: '/r', env, spawn: diff(habit) })('a1'.repeat(20)).ok, false);
  assert.equal(reuseSelector({ name: 'orchestrator' }, 'HEAD', { root: '/r', env, spawn: diff(['genesis/orchestrator/x.mjs']) })('a1'.repeat(20)).ok, false);
});

test('reuseSelector hands git only a full commit ID, after the end of options', async () => {
  const { reuseSelector } = await import('./gate-runner.mjs');
  const calls = [];
  const spawn = (bin, args) => {
    calls.push([bin, ...args]);
    return { status: 0, stdout: '' };
  };
  const select = reuseSelector({ name: 'orchestrator' }, 'b'.repeat(40), { root: '/r', env: { PATH: '/nonexistent' }, spawn });
  const refused = { ok: false, message: 'attested commit is not a full commit ID' };
  // A row's commit is a sibling's word: an option, a ref this device would resolve, a short or
  // upper-case ID and a padded ID are none of them revisions here, and git is not asked.
  for (const commit of ['--output=.husky/_/pre-push', '-p', 'HEAD', 'origin/dev', 'a'.repeat(39), 'A'.repeat(40), `${'a'.repeat(40)}\n`, ` ${'a'.repeat(40)}`, 'a'.repeat(41)]) {
    assert.deepEqual(select(commit), refused, JSON.stringify(commit));
  }
  assert.deepEqual(calls, []);
  for (const commit of ['a'.repeat(40), 'c'.repeat(64)]) assert.deepEqual(select(commit), { ok: true });
  assert.deepEqual(calls, [
    ['git', 'diff', '--name-only', '--end-of-options', 'a'.repeat(40), 'b'.repeat(40)],
    ['git', 'diff', '--name-only', '--end-of-options', 'c'.repeat(64), 'b'.repeat(40)],
  ]);
});

test('epr peer verdicts failure is a miss and the gate runs', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const { root, env } = evidenceFixture(t);
  mkdirSync(join(root, 'genesis/agentic'), { recursive: true });
  writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), JSON.stringify({ gate_reuse: { projects: [project.name] } }));
  mkdirSync(join(root, '.git/brit'), { recursive: true });
  writeFileSync(join(root, '.git/brit/agent-key'), Buffer.from(seed, 'hex'));
  const { spawn, calls } = fakeSpawn([
    [isFingerprint, fingerprintReply('bafy-a')],
    [(bin, args) => isRevParse(bin, args) && args[1] === '--git-common-dir', { status: 0, stdout: '.git\n' }],
    ...closureReplies,
    [isStatus, { status: 0, stdout: '' }],
    [isFind, { status: 0, stdout: '[]' }],
    signerReply,
    [isGet, getMiss],
    [isPeerVerdicts, { status: 2, stdout: '', stderr: 'not a device' }],
    [(bin) => bin === 'bash', { status: 0, stdout: '', stderr: '' }],
    [isPut, { status: 0, stdout: 'bafyrecorded\n', stderr: '' }],
    [(bin) => bin === 'epr', { status: 0, stdout: '' }],
  ]);
  assert.equal(runProject({ ...project, run: { kind: 'just', recipe: 'gate' } }, false, false, {
    root, env: { ...env, GATE_EVIDENCE: 'reuse' }, spawn, write: () => {}, warn: () => {},
  }), 0);
  assert.equal(calls.filter(c => c.bin === 'bash').length, 1);
});

test('runProject keeps running and recording in report mode or with an unreadable policy', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const { root, env } = evidenceFixture(t);
  mkdirSync(join(root, 'genesis/agentic'), { recursive: true });
  for (const [mode, policy] of [['report', null], ['reuse', null], ['reuse', 'not JSON'], ['reuse', 'null']]) {
    if (policy) writeFileSync(join(root, 'genesis/agentic/pool-policy.json'), policy);
    const { spawn, calls } = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      ...closureReplies,
      [isStatus, { status: 0, stdout: '' }],
      [isFind, { status: 0, stdout: JSON.stringify([greenRow]) }],
      [isPut, { status: 0, stdout: 'recorded' }],
      [(bin) => bin === 'bash' || bin === 'epr', { status: 0, stdout: '' }],
    ]);
    const lines = [];
    assert.equal(runProject({ ...project, run: { kind: 'just', recipe: 'gate' } }, false, false, {
      root, env: { ...env, GATE_EVIDENCE: mode }, spawn, write: line => lines.push(line),
    }), 0);
    assert.equal(calls.filter(c => c.bin === 'bash').length, 1);
    assert.equal(calls.filter(c => isPut(c.bin, c.args)).length, 1);
    if (mode === 'reuse') assert.match(lines.join(''), /not reused: project not enabled for reuse/);
    else assert.doesNotMatch(lines.join(''), /not reused:|reused:/);
  }
});

const measuredCost = { cpu_s: 42.5, throttled_s: 0, rss_peak_bytes: 123456,
  memory_high_events: 3, io_full_pct_max: 2.5 };
for (const [name, summary, status, tap] of [
  ['successful fd-3 measurements', measuredCost, 0, true],
  ['failed fd-3 measurements', measuredCost, 7, true],
  ['missing sensors', { cpu_s: 0, throttled_s: null }, 0, true],
  ['missing fd-3 summary', null, 0, true],
  ['untapped execution', null, 0, false],
]) {
  test(`runProject carries ${name} into cycle env and attestation output`, async t => {
    const { runProject } = await import('./gate-runner.mjs');
    const { root, env } = evidenceFixture(t);
    const fd3 = summary ? { ...summary, signals: { sawTestOutput: true }, firstRedSeconds: 2 } : null;
    const { spawn, calls } = fakeSpawn([
      [isFingerprint, fingerprintReply('bafy-a')],
      ...closureReplies,
      [isStatus, { status: 0, stdout: '' }],
      [isFind, { status: 0, stdout: '[]' }],
      [isGet, getMiss],
      [isPut, { status: 0, stdout: 'recorded' }],
      [(bin, args) => bin === process.execPath && args[0].endsWith('/gate-tap.mjs'),
        { status, output: [null, null, null, fd3 ? Buffer.from(`${JSON.stringify(fd3)}\n`) : null] }],
      [(bin) => bin === 'bash', { status, stdout: '' }],
      [(bin) => bin === 'epr', { status: 0, stdout: '' }],
    ]);
    assert.equal(runProject({ ...project, run: { kind: 'just', recipe: 'gate' } }, false, false, {
      root, env: { ...env, GATE_RUN_KIND: 'full-gate' }, spawn, tap, write: () => {}, warn: () => {},
    }), status);
    const executions = calls.filter(c => c.bin === 'bash' || c.bin === process.execPath);
    assert.equal(executions.length, 1);
    if (tap) assert.deepEqual(executions[0].opts.stdio, ['inherit', 'inherit', 'inherit', 'pipe']);
    const puts = calls.filter(c => isPut(c.bin, c.args));
    assert.equal(puts.length, 1);
    const verdict = JSON.parse(puts[0].args[puts[0].args.indexOf('--output-json') + 1]);
    assert.equal(verdict.exit, status === 0 ? 0 : 1);
    const cycles = calls.filter(c => c.bin === 'epr' && c.args[0] === 'flow' && c.args[1] === 'note');
    assert.equal(cycles.length, 1);
    const args = cycles[0].args;
    const cycleEnv = args.filter((_, i) => args[i - 1] === '--env');
    const costEnv = cycleEnv.filter(arg => COST_FIELDS.some(key => arg.startsWith(`${key}=`)));
    if (summary) {
      const expected = Object.fromEntries(COST_FIELDS.map(key => [key, summary[key] ?? null]));
      assert.deepEqual(verdict.cost, expected);
      assert.deepEqual(costEnv, COST_FIELDS.map(key => `${key}=${expected[key] ?? 'unknown'}`));
    } else {
      assert.equal(Object.hasOwn(verdict, 'cost'), false);
      assert.deepEqual(costEnv, [], 'unmeasured runs never fabricate zero cost');
    }
  });
}

test('native recovery names the declared workspace and omits unsafe shell commands', () => {
  const diagnose = workspace => nativeGateState({ dir: 'some/project', run: { cargo: { workspace } } }, {
    root: '/nowhere', toolchain: '1.100.0',
    run: () => ({ status: 0, stdout: JSON.stringify({ closure: [{ path: '.' }] }) }),
  }).miss;
  assert.match(diagnose('another/crate'), /worktree_slot_path .* another\/crate dev .*--manifest-path another\/crate\/Cargo.toml/);
  assert.match(diagnose(undefined), /--manifest-path some\/project\/Cargo.toml/);
  for (const path of ['../other', 'unsafe;id', '/abs']) assert.doesNotMatch(diagnose(path), /cargo fetch/);
});

test('a native evaluator older than the verb names itself, not the closure', function evaluator_miss_names_the_device(t) {
  const project = { dir: 'elohim/eprfs' };
  const fake = result => () => ({ status: 2, stdout: '', stderr: '', ...result });
  const old = nativeGateState(project, { root: '/nowhere', env: { EPR_BIN: '/old/epr' }, toolchain: '1.96.1',
    run: fake({ stderr: 'epr: invalid arguments: unknown command `bin`\nusage: epr ...' }) });
  assert.match(old.miss, /\/old\/epr predates `epr bin source-state`; set EPR_BIN/);
  assert.equal(old.key, undefined);
  const absent = nativeGateState(project, { root: '/nowhere', env: { EPR_BIN: '/no/epr' }, toolchain: '1.96.1',
    run: fake({ error: Object.assign(new Error('spawn ENOENT'), { code: 'ENOENT' }) }) });
  assert.match(absent.miss, /\/no\/epr did not run \(ENOENT\)/);
  const dirty = nativeGateState(project, { root: '/nowhere', env: { EPR_BIN: '/new/epr' }, toolchain: '1.96.1',
    run: fake({ status: 0, stdout: JSON.stringify({ clean: false, status: ' M x', closureCid: '', closure: [] }) }) });
  assert.equal(dirty.miss, 'source closure dirty');
  const sha2 = nativeGateState(project, { root: '/nowhere', env: { EPR_BIN: '/pre/epr' }, toolchain: '1.96.1',
    run: fake({ status: 0, stdout: JSON.stringify({ clean: true, status: '', closureCid: 'bafkreihox342' + 'a'.repeat(47), closure: ['x'] }) }) });
  assert.match(sha2.miss, /\/pre\/epr emitted closureCid bafkrei…, not a byte CID \(\^bafkr4i\); it predates abd66bdb1/);
  assert.equal(sha2.key, undefined);
  assert.equal(nativeGateState(project, { root: '/nowhere', env: {} }).miss, 'no toolchain declared');
});

test('the native evaluator runs under the gate\'s pinned toolchain, not the device default', function evaluator_runs_under_the_pin(t) {
  // A carrier whose watcher had no rustup default keyed another closure than the one announced
  // (2026-12-05, 916ac26871): the evaluator inherited no RUSTUP_TOOLCHAIN. The pin is the key's.
  const root = mkdtempSync(join(tmpdir(), 'native-pin-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const manifestPath = 'elohim/eprfs/build-manifest.json';
  mkdirSync(join(root, 'elohim/eprfs'), { recursive: true });
  writeFileSync(join(root, manifestPath), '{}\n');
  const project = { dir: 'elohim/eprfs', manifestPath };
  const head = 'a'.repeat(40);
  const closureCid = `bafkr4i${'a'.repeat(52)}`;
  const keys = [];
  for (const incoming of [{}, { RUSTUP_TOOLCHAIN: 'stable' }, { RUSTUP_TOOLCHAIN: '1.100.0' }]) {
    const calls = [];
    const run = (bin, args, options) => {
      calls.push({ bin, args, env: options.env });
      if (bin === 'git') return { status: 0, stdout: args[0] === 'rev-parse' ? `${head}\n` : '{}\n', stderr: '' };
      return { status: 0, stderr: '', stdout: JSON.stringify({ clean: true, status: '', head, closureCid, closure: ['x'] }) };
    };
    const env = { EPR_BIN: '/pin/epr', PATH: '/usr/bin', ...incoming };
    const state = nativeGateState(project, { root, env, run, toolchain: '1.100.0', commit: head });
    const [evaluator] = calls.filter(call => call.bin === '/pin/epr');
    assert.equal(evaluator.env.RUSTUP_TOOLCHAIN, '1.100.0', `incoming ${JSON.stringify(incoming)}`);
    assert.equal(evaluator.env.PATH, '/usr/bin', 'the rest of the environment is passed as it was');
    for (const call of calls.filter(c => c.bin === 'git')) assert.equal(call.env, env, 'git is spawned with the env it was given');
    assert.equal(env.RUSTUP_TOOLCHAIN, incoming.RUSTUP_TOOLCHAIN, 'the caller\'s env is not mutated');
    keys.push(state.key);
  }
  assert.deepEqual(keys[0], { closureCid, toolchain: '1.100.0', manifest: keys[0].manifest });
  assert.deepEqual(keys[1], keys[0], 'the key material is the same shape and value whatever env came in');
  assert.deepEqual(keys[2], keys[0]);
});

test('the keying read never sees a caller\'s EPR_FOLLOW_SIBLING: its environment is the same with or without it', t => {
  // Ruling (a), 2026-12-06: peer-first reads another path set (bin-build-view.json), so a lander that
  // exported the switch keyed a closure the carrier, whose watcher never forwards it, could not reproduce.
  const root = mkdtempSync(join(tmpdir(), 'native-mode-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const manifestPath = 'elohim/eprfs/build-manifest.json';
  mkdirSync(join(root, 'elohim/eprfs'), { recursive: true });
  writeFileSync(join(root, manifestPath), '{}\n');
  const project = { dir: 'elohim/eprfs', manifestPath };
  const head = 'b'.repeat(40);
  const seen = [];
  const keys = [];
  for (const incoming of [{}, { EPR_FOLLOW_SIBLING: '1' }, { EPR_FOLLOW_SIBLING: '0' }]) {
    // A stand-in evaluator whose closure follows the switch, as `epr bin source-state` does.
    const run = (bin, args, options) => {
      if (bin === 'git') return { status: 0, stdout: args[0] === 'rev-parse' ? `${head}\n` : '{}\n', stderr: '' };
      seen.push(options.env);
      const peer = options.env.EPR_FOLLOW_SIBLING === '1';
      return { status: 0, stderr: '', stdout: JSON.stringify({ clean: true, status: '', head, closure: ['x'],
        closureCid: `bafkr4i${(peer ? 'p' : 'd').repeat(52)}` }) };
    };
    const env = { EPR_BIN: '/pin/epr', PATH: '/usr/bin', HOME: '/h', ...incoming };
    keys.push(nativeGateState(project, { root, env, run, toolchain: '1.100.0', commit: head }).key);
    assert.equal(env.EPR_FOLLOW_SIBLING, incoming.EPR_FOLLOW_SIBLING, 'the caller\'s env is not mutated');
  }
  assert.deepEqual(seen[1], seen[0], 'the read\'s environment is identical with the switch set');
  assert.deepEqual(seen[2], seen[0]);
  assert.equal(Object.hasOwn(seen[1], 'EPR_FOLLOW_SIBLING'), false);
  assert.deepEqual(keys[1], keys[0]);
  assert.deepEqual(keys[2], keys[0]);
});


test('attestation output carries the measured cost vector unchanged', () => {
  const cost = { cpu_s: 42.5, throttled_s: 0, rss_peak_bytes: 123456,
    memory_high_events: null, io_full_pct_max: 2.5 };
  const { spawn, calls } = fakeSpawn([[isPut, { status: 0, stdout: 'cid', stderr: '' }], [isGet, getMiss]]);
  const put = recordEvidence(project, 'key', { success: true, seconds: 60, cost,
    commit: 'commit', buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn, warn: () => {} });
  assert.equal(put.status, 0);
  const args = calls.find(c => isPut(c.bin, c.args)).args;
  assert.deepEqual(JSON.parse(args[args.indexOf('--output-json') + 1]).cost, cost);
});

test('a basename read keys on every tracked match, and its dirt check finds a new untracked match anywhere', t => {
  const root = mkdtempSync(join(tmpdir(), 'gate-evidence-pattern-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (...args) => {
    const r = spawnSync('git', ['-c', 'user.email=t@t', '-c', 'user.name=t', ...args], { cwd: root, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout;
  };
  const put = (path, text) => { mkdirSync(join(root, dirname(path)), { recursive: true }); writeFileSync(join(root, path), text); };
  git('init', '-q');
  put('.epr-meta', 'root');
  put('a/b/.epr-meta', 'nested');
  put('a/x.epr-meta', 'not a manifest');
  put('notes.md', 'unrelated');
  git('add', '-A'); git('commit', '-qm', 'one');
  const first = patternDigest(root, 'HEAD', '**/.epr-meta');
  assert.match(first, /^[0-9a-f]{64}$/);

  put('notes.md', 'still unrelated'); put('a/x.epr-meta', 'still not a manifest');
  git('commit', '-qam', 'two');
  assert.equal(patternDigest(root, 'HEAD', '**/.epr-meta'), first, 'non-matching files do not move the key');

  put('a/b/.epr-meta', 'edited');
  git('commit', '-qam', 'three');
  const edited = patternDigest(root, 'HEAD', '**/.epr-meta');
  assert.notEqual(edited, first, 'editing a match moves the key');

  put('c/.epr-meta', 'added'); git('add', '-A'); git('commit', '-qm', 'four');
  assert.notEqual(patternDigest(root, 'HEAD', '**/.epr-meta'), edited, 'adding a match moves the key');
  assert.equal(patternDigest(root, 'no-such-ref', '**/.epr-meta'), null);

  put('d/e/.epr-meta', 'untracked'); put('loose.txt', 'untracked, not read');
  const dirty = dirtyPaths({ dir: 'proj', manifestPath: 'proj/build-manifest.json' }, {
    root, sources: [], recipePath: 'recipe.sh', reads: { scope: 'paths', oids: [{ path: '**/.epr-meta' }] },
  });
  assert.ok(dirty.some(path => path.startsWith('d/')), `a new untracked manifest is dirt: ${dirty}`);
  assert.ok(!dirty.includes('loose.txt'), 'an unread untracked file is not dirt');
});

// backlog gate-key-dirtree-rekeys-on-habit-atom-edit: a DELTA line in a habit atom under the
// crate re-ran elohim-storage's whole gate on unchanged source.
const lsTreeEntry = (oid, path) => `100644 blob ${oid}\t${path}`;
const dirListing = atomOid => [
  lsTreeEntry('aaa', 'elohim/elohim-storage/Cargo.toml'),
  lsTreeEntry('bbb', 'elohim/elohim-storage/src/lib.rs'),
  lsTreeEntry(atomOid, 'elohim/elohim-storage/.epr-meta/blob-durability.habit.md'),
  lsTreeEntry('ddd', 'elohim/elohim-storage/.epr-meta/policies.yaml'),
].join('\0') + '\0';
const treeSpawn = (treeOid, listing) => fakeSpawn([
  [isRevParse, { status: 0, stdout: `${treeOid}\n`, stderr: '' }],
  [isTree, { status: 0, stdout: listing, stderr: '' }],
]).spawn;

test('a habit atom is a .epr-meta/<id>.habit.md file at any depth, nothing else', () => {
  assert.ok(isHabitAtom('elohim/elohim-storage/.epr-meta/blob-durability.habit.md'));
  assert.ok(isHabitAtom('.epr-meta/x.habit.md'));
  assert.ok(isHabitAtom('a/src/.epr-meta/y.habit.md'));
  assert.ok(!isHabitAtom('elohim/elohim-storage/.epr-meta/policies.yaml'));
  assert.ok(!isHabitAtom('elohim/elohim-storage/docs/x.habit.md'));
  assert.ok(!isHabitAtom('elohim/elohim-storage/.epr-meta/sub/x.habit.md'));
});

test('a commit that edits only a habit atom under the project keeps the project tree key', () => {
  const before = projectTree('/r', 'c1', 'elohim/elohim-storage', treeSpawn('tree-1', dirListing('atom-1')));
  const after = projectTree('/r', 'c2', 'elohim/elohim-storage', treeSpawn('tree-2', dirListing('atom-2')));
  assert.match(before, /^tree-minus-habit-atoms:[0-9a-f]{64}$/);
  assert.equal(after, before);
});

test('every other edit under the project, governance files included, moves the project tree key', () => {
  const base = projectTree('/r', 'c1', 'elohim/elohim-storage', treeSpawn('tree-1', dirListing('atom-1')));
  const source = dirListing('atom-1').replace('bbb', 'bbb2');
  const policy = dirListing('atom-1').replace('ddd', 'ddd2');
  assert.notEqual(projectTree('/r', 'c2', 'elohim/elohim-storage', treeSpawn('tree-2', source)), base);
  assert.notEqual(projectTree('/r', 'c3', 'elohim/elohim-storage', treeSpawn('tree-3', policy)), base);
});

test('a project with no habit atom keys on its plain tree OID; an unreadable listing keeps the atoms in', () => {
  const noAtoms = [lsTreeEntry('aaa', 'elohim/elohim-storage/Cargo.toml')].join('\0') + '\0';
  assert.equal(projectTree('/r', 'c1', 'elohim/elohim-storage', treeSpawn('tree-1', noAtoms)), 'tree-1');
  const unreadable = fakeSpawn([
    [isRevParse, { status: 0, stdout: 'tree-1\n', stderr: '' }],
    [isTree, { status: 128, stdout: '', stderr: 'fatal' }],
  ]).spawn;
  assert.equal(projectTree('/r', 'c1', 'elohim/elohim-storage', unreadable), 'tree-1');
  const absent = fakeSpawn([[isRevParse, { status: 128, stdout: '', stderr: '' }]]).spawn;
  assert.equal(projectTree('/r', 'c1', 'elohim/elohim-storage', absent), null);
});

test('X1 each eprfs program edit changes its gate key and participates in the dirty check', t => {
  const gateProject = { ...project, run: { ...project.run, kind: 'root-just', recipe: '_gate-eprfs' } };
  const inspect = readEvidenceFixture(t, { gateProject });
  const initial = inspect().result;
  assert.match(initial.key, /^[a-f0-9]{64}$/, initial.line);
  for (const path of ['genesis/orchestrator/eprfs-produce.sh', 'scripts/ci/publish_eprfs.py',
    'genesis/orchestrator/gate-eprfs.sh', 'genesis/orchestrator/eprfs-ingest.sh', 'genesis/orchestrator/native-build-path.sh']) {
    const { result, calls } = inspect({ oids: { [path]: 'new-program-oid' } });
    assert.match(result.key, /^[a-f0-9]{64}$/, result.line);
    assert.notEqual(result.key, initial.key, path);
    assert.match(inspect({ oids: { [path]: null } }).result.line, /unavailable \(program/);
    assert.ok(calls.some(call => isStatus(call.bin, call.args) && call.args.includes(path)));
  }
});

// F3 slice 1, ruling H5: a recipe moved into a script keys on that script, and only that recipe does.
test('each extracted recipe script moves its own gate key and no other recipe\'s', t => {
  const keyed = (recipe, oids = {}) => readEvidenceFixture(t, {
    gateProject: { ...project, run: { ...project.run, kind: 'root-just', recipe } },
  })({ oids }).result;
  for (const [recipe, path] of [['_gate-eprfs-live-corpus', 'genesis/orchestrator/gate-eprfs-live-corpus.sh'],
    ['_gate-memory-ceremony', 'genesis/orchestrator/gate-memory-ceremony.sh']]) {
    const initial = keyed(recipe);
    assert.match(initial.key, /^[a-f0-9]{64}$/, initial.line);
    assert.notEqual(keyed(recipe, { [path]: 'new-program-oid' }).key, initial.key, path);
    assert.match(keyed(recipe, { [path]: null }).line, /unavailable \(program/);
    const other = keyed('_gate-eprfs');
    assert.equal(keyed('_gate-eprfs', { [path]: 'new-program-oid' }).key, other.key, `${path} keys only ${recipe}`);
  }
});

test('compiler helpers move the closure key and are dirt even outside a narrow project', t => {
  const inspect = readEvidenceFixture(t);
  const { result } = inspect();
  const material = JSON.parse(result.material);
  for (const path of COMPILER_GATE_INPUTS) {
    assert.ok(material.compilerTools.some(row => row.path === path && row.oid));
    const base = { project, ...closureMaterial };
    assert.notEqual(closureKey(base), closureKey({ ...base, compilerTools: base.compilerTools.map(row => row.path === path ? { ...row, oid: 'changed' } : row) }));
    const { spawn, calls } = fakeSpawn([[isStatus, { status: 0, stdout: ` M ${path}\n` }]]);
    assert.deepEqual(dirtyPaths(project, { root: '/repo', spawn, sources: [], recipePath: 'justfile', reads: { scope: 'paths', oids: [] } }), [path]);
    assert.ok(calls[0].args.includes(path));
  }
});

// S6 (native throughput): the rust-style gate split. The checker's own legs (fmt, lint,
// self-tests, distribution test) are the rust-style-checker project, keyed on the checker's
// closure; the repository scan stays in rust-style, which has no step and so no key, and runs on
// every push that selects it. Real project and step declarations, real checker sources (the
// audit reads discipline.rs's include of the root .cargo/config.toml), a real repository.
test('rust-style-checker keys on the checker closure alone; the scan project never keys', async t => {
  const { loadGateRegistry } = await import('./pipeline-registry.mjs');
  const { readdirSync } = await import('node:fs');
  const repo = join(dirname(new URL(import.meta.url).pathname), '../..');
  const registry = loadGateRegistry(repo);
  const real = registry.get('rust-style-checker');
  const scanProject = registry.get('rust-style');
  assert.ok(real, 'rust-style-checker is a registered gate project');
  assert.deepEqual(scanProject.steps, [], 'the scan project declares no step: it is never keyed');
  const manifestRel = 'genesis/orchestrator/build-manifest.json';

  const root = mkdtempSync(join(tmpdir(), 'gate-evidence-style-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const cleanEnv = { ...process.env };
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'GIT_COMMON_DIR', 'GATE_COMMIT']) delete cleanEnv[key];
  Object.assign(cleanEnv, {
    GIT_CEILING_DIRECTORIES: dirname(root), GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null', HOME: root,
    GIT_AUTHOR_NAME: 'Test Author', GIT_AUTHOR_EMAIL: 'author@example.test',
    GIT_COMMITTER_NAME: 'Test Committer', GIT_COMMITTER_EMAIL: 'committer@example.test',
    GIT_AUTHOR_DATE: '2026-11-17T12:00:00Z', GIT_COMMITTER_DATE: '2026-11-17T12:00:00Z',
  });
  const git = (...args) => spawnSync('git', args, { cwd: root, env: cleanEnv, encoding: 'utf8' });
  const put = (rel, text) => { mkdirSync(dirname(join(root, rel)), { recursive: true }); writeFileSync(join(root, rel), text); };
  const append = (rel, text) => put(rel, readFileSync(join(root, rel), 'utf8') + text);
  const commit = message => {
    git('add', '.');
    assert.equal(git('commit', '-q', '-m', message).status, 0, message);
    return git('rev-parse', 'HEAD').stdout.trim();
  };
  assert.equal(git('init', '-q').status, 0);
  const copy = rel => put(rel, readFileSync(join(repo, rel), 'utf8'));
  for (const rel of [manifestRel, 'justfile', 'genesis/orchestrator/run-local-gate.sh', 'genesis/orchestrator/rust-style.sh',
    'genesis/orchestrator/rust-style-build-env.sh', 'genesis/orchestrator/rust-style-ci.sh', '.cargo/config.toml',
    ...COMPILER_GATE_INPUTS]) copy(rel);
  const checker = 'genesis/orchestrator/rust-style';
  for (const rel of ['Cargo.toml', 'Cargo.lock', 'scan/Cargo.toml', 'scan/src/lib.rs', 'hook_test.py', 'test_source_distribution.py', 'source-distribution.py']) copy(`${checker}/${rel}`);
  for (const sub of ['src', 'tests']) {
    for (const name of readdirSync(join(repo, checker, sub)).filter(n => n.endsWith('.rs'))) copy(`${checker}/${sub}/${name}`);
  }
  put('elohim/eprfs/x/Cargo.toml', '[package]\nname="x"\nversion="0.1.0"\n');
  put('elohim/eprfs/x/src/lib.rs', 'pub fn x() -> u8 { 1 }\n');
  put('.claude/hooks/rust-style.py', '# adapter\n');
  put('.claude/settings.json', '{"hooks":"rust-style.py"}\n');
  put('genesis/docs/a.md', '# a\n');
  const revs = { base: commit('base') };
  const edits = [
    // [name, path, should the checker key move?]
    ['eprfs', 'elohim/eprfs/x/src/lib.rs', false],
    ['docs', 'genesis/docs/a.md', false],
    // Adapter registrations are read only by the hooks leg, which stays in the always-run scan.
    ['adapter', '.claude/settings.json', false],
    ['checker-src', `${checker}/src/lib.rs`, true],
    ['checker-test', `${checker}/tests/ratchet.rs`, true],
    ['distribution', `${checker}/source-distribution.py`, true],
    ['wrapper', 'genesis/orchestrator/rust-style.sh', true],
    ['build-env', 'genesis/orchestrator/rust-style-build-env.sh', true],
    ['cargo-config', '.cargo/config.toml', true],
    ['recipe', 'justfile', true],
  ];
  for (const [name, path] of edits) {
    append(path, path.endsWith('.json') ? '\n' : path.endsWith('.rs') ? '\n// edit\n' : '\n# edit\n');
    revs[name] = commit(name);
  }

  // brit's fingerprint is a function of the step's declared sources at the commit; this double
  // hashes the object ids those sources name, read from the manifest at that commit.
  const brit = join(root, 'brit');
  const buildRef = join(root, 'brit-build-ref');
  writeFileSync(brit, `#!/usr/bin/env node
const { execFileSync } = require('child_process');
const [, , , , manifest, , step, , rev] = process.argv;
const g = (...a) => execFileSync('git', ['-C', ${JSON.stringify(root)}, ...a], { encoding: 'utf8' });
const rel = require('path').relative(${JSON.stringify(root)}, manifest);
const sources = JSON.parse(g('show', rev + ':' + rel)).steps[step].inputs.sources;
const ids = sources.map(s => { try { return g('rev-parse', rev + ':' + s.replace(/\\/\\*\\*$/, '')).trim(); } catch { return 'absent'; } });
const fp = require('crypto').createHash('sha256').update(ids.join('\\n')).digest('hex');
process.stdout.write(JSON.stringify({ fingerprints: [{ step, fingerprint: fp }] }));
`);
  writeFileSync(buildRef, '#!/bin/sh\nprintf "[]"\n');
  chmodSync(brit, 0o755);
  chmodSync(buildRef, 0o755);
  const env = { ...cleanEnv, BRIT_BIN: brit, BRIT_BUILD_REF_BIN: buildRef, PATH: cleanEnv.PATH || '' };
  const isoSpawn = (cmd, args, opts) => spawnSync(cmd, args, { ...opts, env: { ...cleanEnv, ...(opts?.env || {}) } });
  const project = { ...real, manifestPath: manifestRel };
  const cargoEnv = { RUSTUP_TOOLCHAIN: '1.100.0', CARGO_BUILD_JOBS: '1' };
  const at = (rev, gp = project, ce = cargoEnv) => gateEvidence(gp, { root, commit: rev, env, cargoEnv: ce, spawn: isoSpawn });

  const base = at(revs.base);
  assert.ok(base.key, base.line);
  assert.match(base.line, /closure scope paths \(\d+ reads\)/, 'the audit names every checker read');
  const reads = JSON.parse(base.material).reads;
  assert.ok(reads.oids.some(row => row.path === '.cargo/config.toml'), 'the root cargo config is a named read');
  assert.ok(reads.oids.every(row => row.path === '.cargo/config.toml' || row.path.startsWith(`${checker}/`)),
    `every named read is the checker's own or the root cargo config: ${reads.oids.map(r => r.path)}`);
  let previous = base.key;
  for (const [name, path, moves] of edits) {
    const key = at(revs[name]).key;
    if (moves) assert.notEqual(key, previous, `${path} must re-key rust-style-checker`);
    else assert.equal(key, previous, `${path} must leave the rust-style-checker key equal (evidence still hits)`);
    previous = key;
  }
  // The pinned toolchain is keyed through the cargo environment and rustc -vV.
  assert.notEqual(at(revs.base, project, { ...cargoEnv, RUSTUP_TOOLCHAIN: '1.99.0' }).key, base.key,
    'a different pinned toolchain re-keys rust-style-checker');
  // Negative control: the scan project never has a key, at any commit.
  for (const rev of [revs.base, revs.eprfs, revs['checker-src']]) {
    const scan = at(rev, { ...scanProject, manifestPath: manifestRel });
    assert.equal(scan.key, undefined);
    assert.match(scan.line, /gate-only inputs, no step fingerprint/);
  }
});

// Row 28 (E12 graft): run-local-gate.sh runs every cargo gate and sources repository scripts into
// that run; a sourced file decides the slot the gate builds in, so it is an execution input of every
// verdict. Each file the runner sources from the repository must be a COMPILER_GATE_INPUT.
test('every repository file run-local-gate.sh sources is a closure input of every gate', () => {
  const runner = readFileSync(join(import.meta.dirname, 'run-local-gate.sh'), 'utf8');
  const sourced = [...runner.matchAll(/^\s*(?:source|\.)\s+"\$repo_root\/([^"$]+)"/gm)].map(m => m[1]);
  assert.ok(sourced.includes('genesis/agentic/bin/pool-lib.sh'), `the runner still sources pool-lib.sh: ${sourced}`);
  for (const path of sourced) assert.ok(COMPILER_GATE_INPUTS.includes(path), `${path} is sourced by every cargo gate and keyed by none`);
});

// E11: the orchestrator suite declares its reads in genesis/orchestrator/suite-reads.json. Its named
// side keys on those reads and its own directory, not on the step fingerprint, so a documentation
// commit, a habit DELTA and a Rust change the list does not name keep its evidence; a declared read,
// a named test outside the directory and the list itself re-key it. orchestrator-tree keys on the tree.
test('E11: orchestrator keys on its suite list, orchestrator-tree on the whole tree', t => {
  const root = mkdtempSync(join(tmpdir(), 'gate-evidence-suite-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const cleanEnv = { ...process.env };
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'GIT_COMMON_DIR',
    'GATE_COMMIT', 'RUSTUP_TOOLCHAIN']) delete cleanEnv[key];
  Object.assign(cleanEnv, {
    GIT_CEILING_DIRECTORIES: dirname(root), GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null', HOME: root,
    GIT_AUTHOR_NAME: 'Test Author', GIT_AUTHOR_EMAIL: 'author@example.test',
    GIT_COMMITTER_NAME: 'Test Committer', GIT_COMMITTER_EMAIL: 'committer@example.test',
    GIT_AUTHOR_DATE: '2026-11-19T00:00:00Z', GIT_COMMITTER_DATE: '2026-11-19T00:00:00Z',
  });
  const git = (...args) => spawnSync('git', args, { cwd: root, env: cleanEnv, encoding: 'utf8' });
  const commit = message => {
    git('add', '.');
    assert.equal(git('commit', '-m', message).status, 0);
    return git('rev-parse', 'HEAD').stdout.trim();
  };
  assert.equal(git('init').status, 0);
  const dir = join(root, 'genesis', 'orchestrator');
  for (const d of [dir, join(dir, '.epr-meta'), join(root, 'shared'), join(root, 'docs'), join(root, 'genesis', 'agentic'), join(root, 'crates', 'x')]) {
    mkdirSync(d, { recursive: true });
  }
  writeFileSync(join(dir, 'build-manifest.json'), JSON.stringify({ steps: { s: { inputs: { sources: ['genesis/orchestrator/**', 'crates/x/**'] } } } }));
  writeFileSync(join(dir, 'justfile'), 'gate:\n  true\ngate-tree:\n  true\n');
  writeFileSync(join(dir, 'run-local-gate.sh'), '#!/bin/sh\n');
  writeFileSync(join(dir, '.epr-meta', 'h.habit.md'), '---\nid: h\n---\n');
  // orchestrator-tree's declared envelope (suite-env.mjs): no tools, the epr the fixture names.
  const treeEnv = { tools: [], toolDirs: {}, versions: {}, fixed: { LANG: 'C.UTF-8' }, pass: { HOME: 'presence' }, runner: { GATE_EVIDENCE_RECORD: 'the evidence lookup' }, launcher: {} };
  const list = reads => JSON.stringify({ treeEnv, modules: { '.': ['p'] }, groups: [{ runner: 'node', files: [
    { file: 'a.test.mjs', reads }, { file: '../agentic/b.test.mjs', reads: [] }, { file: 'c.test.mjs', tree: 'reads the tree' }] }] });
  writeFileSync(join(dir, 'suite-reads.json'), list(['shared/data.json']));
  // An install the list's `modules` names: ignored by git, hashed into the named key.
  const pkg = join(root, 'node_modules', '.pnpm', 'p@1.0.0', 'node_modules', 'p');
  mkdirSync(pkg, { recursive: true });
  writeFileSync(join(pkg, 'package.json'), '{"name":"p","version":"1.0.0"}');
  writeFileSync(join(pkg, 'index.js'), 'module.exports = 1;\n');
  symlinkSync('.pnpm/p@1.0.0/node_modules/p', join(root, 'node_modules', 'p'));
  writeFileSync(join(root, '.gitignore'), 'node_modules\n');
  writeFileSync(join(root, 'genesis', 'agentic', 'b.test.mjs'), '// a named test outside the project dir\n');
  writeFileSync(join(root, 'shared', 'data.json'), '{"v":1}\n');
  writeFileSync(join(root, 'docs', 'a.md'), '# a\n');
  writeFileSync(join(root, 'crates', 'x', 'lib.rs'), 'pub fn x() {}\n');
  const revs = [commit('base')];
  const edit = (path, text, message) => { writeFileSync(join(root, path), text); revs.push(commit(message)); };
  edit('docs/a.md', '# a documentation edit\n', 'docs');
  edit('genesis/orchestrator/.epr-meta/h.habit.md', '---\nid: h\n---\nDELTA\n', 'habit delta');
  edit('crates/x/lib.rs', 'pub fn x() -> u8 { 1 }\n', 'a step source the list does not name');
  edit('shared/data.json', '{"v":2}\n', 'declared read');
  edit('genesis/agentic/b.test.mjs', '// the named test changed\n', 'named test outside the dir');
  edit('genesis/orchestrator/suite-reads.json', list(['shared/data.json', 'docs']), 'list');
  chmodSync(join(root, 'shared', 'data.json'), 0o755);
  revs.push(commit('a mode-only change to a declared read'));

  // The fake brit fingerprints the step from its sources, so a step-source edit moves it.
  const brit = join(root, 'brit');
  const buildRef = join(root, 'brit-build-ref');
  writeFileSync(brit,
    `#!/bin/sh\nprintf '{"fingerprints":[{"step":"%s","fingerprint":"%s%s"}]}' "$5" "$(git -C '${root}' rev-parse "$7:genesis/orchestrator")" "$(git -C '${root}' rev-parse "$7:crates/x")"\n`);
  writeFileSync(buildRef, '#!/bin/sh\nprintf "[]"\n');
  chmodSync(brit, 0o755);
  chmodSync(buildRef, 0o755);
  const env = {
    ...cleanEnv, BRIT_BIN: brit, BRIT_BUILD_REF_BIN: buildRef, PATH: cleanEnv.PATH || '',
    RUSTUP_TOOLCHAIN: '1.100.0', EPR_BIN: brit,
  };
  const isoSpawn = (cmd, args, opts) => cmd === 'rustc'
    ? { status: 0, stdout: `rustc ${opts?.env?.RUSTUP_TOOLCHAIN || 'unpinned'}\n`, stderr: '' }
    : spawnSync(cmd, args, { ...opts, env: { ...cleanEnv, ...(opts?.env || {}) } });
  const gateProject = (name, recipe) => ({
    name, dir: 'genesis/orchestrator', manifestPath: 'genesis/orchestrator/build-manifest.json', steps: ['s'],
    run: { kind: 'just', recipe },
  });
  const at = (gp, rev, execution = null) => gateEvidence(gp, {
    root, commit: rev, env, spawn: isoSpawn, ...(execution ? { execution } : {}),
  });
  const named = revs.map(rev => at(gateProject('orchestrator', 'gate'), rev));
  const tree = revs.map(rev => at(gateProject('orchestrator-tree', 'gate-tree'), rev));
  const [base, docs, habit, rust, data, outside, relisted, moded] = named;
  // The four implicit install-state reads (.npmrc, package.json, pnpm-lock.yaml, pnpm-workspace.yaml),
  // shared/data.json, and the named test outside the project dir.
  assert.match(base.line, /closure scope paths \(6 reads\)/, base.line);
  assert.match(tree[0].line, /closure scope tree/, tree[0].line);
  const executionEnv = carryExecutionEnv(env, undefined, root);
  assert.equal(executionEnv.RUSTUP_TOOLCHAIN, '1.100.0');
  const fenced = at(gateProject('orchestrator', 'gate'), revs[0], { cwd: root, env: executionEnv });
  assert.equal(fenced.key, base.key,
    'the carry fence keeps the honest orchestrator key when the project has no cargo env');
  assert.equal(docs.key, base.key, 'a documentation commit keeps the named suite closure');
  assert.equal(habit.key, docs.key, 'a habit DELTA under the project dir keeps it');
  assert.equal(rust.key, habit.key, 'a step source the list does not name keeps it');
  assert.notEqual(tree[1].key, tree[0].key, 'a documentation commit re-keys orchestrator-tree');
  assert.notEqual(tree[3].key, tree[2].key, 'a step-source edit re-keys orchestrator-tree');
  assert.notEqual(data.key, rust.key, 'a declared read re-keys the named suite');
  assert.notEqual(outside.key, data.key, 'a named test file outside the project dir re-keys it');
  assert.notEqual(relisted.key, outside.key, 'the list itself re-keys it');
  assert.match(relisted.line, /closure scope paths \(7 reads\)/);
  assert.notEqual(moded.key, relisted.key, 'a mode-only change to a declared read re-keys it');
  assert.notEqual(moded.suite.inventory, relisted.suite.inventory);
  assert.equal(moded.suite.commit, revs.at(-1), 'the key names the commit its inventory was resolved at');
  writeFileSync(join(pkg, 'index.js'), 'module.exports = 2;\n');
  const repackaged = at(gateProject('orchestrator', 'gate'), revs.at(-1));
  assert.notEqual(repackaged.key, moded.key, 'an edited installed package re-keys it at the same commit');
  assert.notEqual(repackaged.suite.packages, moded.suite.packages);
  // An unreadable named listing never falls back to the tree: no key, so nothing is reused or recorded.
  writeFileSync(join(dir, 'suite-reads.json'), '{ not a list');
  const broken = at(gateProject('orchestrator', 'gate'), commit('a broken list'));
  assert.equal(broken.key, undefined);
  assert.match(broken.line, /unavailable \(the named listing at \w+: genesis\/orchestrator\/suite-reads\.json is unreadable or not a suite list; nothing is reused or recorded\)/);
});

test('a local green is refused when a fresh read finds a newer local red, or its output is not a CID', async t => {
  const { decideReuse } = await import('./gate-runner.mjs');
  const evidence = { project: project.name, key: 'k', rows: [greenRow], dirty: false, unverifiable: [], buildRefBin: '/b/brit-build-ref' };
  const context = { mode: 'reuse', enabled: true, selfId: greenRow.attestation.agentId, selectorCheck: () => ({ ok: true }) };
  const red = { commit: 'aaaaaaaaa2', attestation: { success: false, agentId: publicKey, builtAt: '2026-10-24T13:00:00Z', outputCid: OUTPUT_CID } };
  const spawnWith = rows => (bin, args) => (isPeerVerdicts(bin, args) ? { status: 0, stdout: '[]' }
    : isFind(bin, args) ? { status: 0, stdout: JSON.stringify(rows), stderr: '' } : { status: 1, stdout: '' });
  assert.equal(decideReuse(project, evidence, context, { root: '/r', env: {}, spawn: spawnWith([greenRow]) }).reuse, true);
  assert.deepEqual(decideReuse(project, evidence, context, { root: '/r', env: {}, spawn: spawnWith([greenRow, red]) }),
    { reuse: false, why: 'a newer local red for this closure arrived' });
  const bare = { ...greenRow, attestation: { ...greenRow.attestation, outputCid: [1, 2, 3] } };
  assert.deepEqual(decideReuse(project, { ...evidence, rows: [bare] }, context, { root: '/r', env: {}, spawn: spawnWith([bare]) }),
    { reuse: false, why: 'the attested output is not a CID' });
  assert.equal(attestedOutputParses(greenRow), true);
  assert.equal(attestedOutputParses({ attestation: { outputCid: [0x12, 0x20, ...Array(32).fill(1)] } }), true, 'a version 0 CID');
  assert.equal(attestedOutputParses({ attestation: {} }), false);
});


test('a miss names the Node version only when the key holds one that .nvmrc does not declare', async t => {
  const { nodeVersionNote } = await import('./gate-runner.mjs');
  const root = mkdtempSync(join(tmpdir(), 'gate-node-note-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const declare = text => writeFileSync(join(root, '.nvmrc'), text);
  const suite = JSON.stringify({ suite: { node: 'v1.2.3' } });
  const said = 'the key names Node 1.2.3 and .nvmrc declares 1.2.4; no result from a device on 1.2.4 can match it';
  assert.equal(nodeVersionNote(suite, root), null, 'no .nvmrc');
  declare('1.2.4\n');
  assert.equal(nodeVersionNote(suite, root), said);
  assert.equal(nodeVersionNote(JSON.stringify({ envelope: { node: 'v1.2.3' } }), root), said, 'the tree half names it in its envelope');
  for (const material of [JSON.stringify({ project: 'eprfs' }), 'not json', undefined]) {
    assert.equal(nodeVersionNote(material, root), null, `${material}`);
  }
  for (const text of ['1.2.3\n', 'v1.2.3', '', 'lts/*\n', '24\n']) {
    declare(text);
    assert.equal(nodeVersionNote(suite, root), null, JSON.stringify(text));
  }
});

// The named half's builder writes one result per attempt; the gate decides from it, never from the
// status alone: no result is a red, a pass on other bytes records nothing, a red on the key's bytes
// is recorded, and a pass on the key's bytes records a green.
test('a named run is decided from its written result, through runProject', async t => {
  const { runProject } = await import('./gate-runner.mjs');
  const { decodeExpectation } = await import('./suite-inventory.mjs');
  const root = mkdtempSync(join(tmpdir(), 'gate-suite-outcome-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const cleanEnv = { ...process.env };
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'GIT_COMMON_DIR', 'GATE_COMMIT', 'GATE_LIVE_RUN']) delete cleanEnv[key];
  Object.assign(cleanEnv, {
    GIT_CEILING_DIRECTORIES: dirname(root), GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null', HOME: root,
    GIT_AUTHOR_NAME: 'T', GIT_AUTHOR_EMAIL: 't@example.test', GIT_COMMITTER_NAME: 'T', GIT_COMMITTER_EMAIL: 't@example.test',
  });
  const git = (...args) => spawnSync('git', args, { cwd: root, env: cleanEnv, encoding: 'utf8' });
  const dir = join(root, 'genesis', 'orchestrator');
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'build-manifest.json'), JSON.stringify({ steps: { s: { inputs: { sources: ['genesis/orchestrator/**'] } } } }));
  writeFileSync(join(dir, 'justfile'), 'gate:\n  true\n');
  writeFileSync(join(dir, 'run-local-gate.sh'), '#!/bin/sh\n');
  writeFileSync(join(dir, 'suite-reads.json'), JSON.stringify({ groups: [{ runner: 'node', files: [{ file: 'a.test.mjs', reads: [] }] }] }));
  writeFileSync(join(dir, 'a.test.mjs'), '// a\n');
  assert.equal(git('init', '-q').status, 0);
  git('add', '.');
  assert.equal(git('commit', '-q', '-m', 'base').status, 0);
  const brit = join(root, 'brit');
  writeFileSync(brit, `#!/bin/sh\nprintf '{"fingerprints":[{"step":"%s","fingerprint":"f"}]}' "$5"\n`);
  chmodSync(brit, 0o755);
  const buildRef = join(root, 'brit-build-ref');
  writeFileSync(buildRef, '#!/bin/sh\nexit 0\n');
  chmodSync(buildRef, 0o755);
  const ark = join(root, 'ark');
  writeFileSync(ark, '#!/bin/sh\nexit 0\n');
  chmodSync(ark, 0o755);
  // `write(expected)` returns the result the stub builder writes, or null for none. With `task`, the
  // first attempt runs as an ark Task whose status log is never written (unreadable to the gate).
  const run = (exit, write, { task = false, extraEnv = {} } = {}) => {
    const puts = [];
    const lines = [];
    const attempts = [];
    let resultDir = null;
    const builder = opts => {
      resultDir = opts.env.GATE_SUITE_RESULT;
      const result = write(decodeExpectation(opts.env.GATE_SUITE_EXPECT));
      if (result) writeFileSync(join(resultDir, 'result.json'), JSON.stringify(result));
      return { status: exit, signal: null, stdout: '', stderr: '' };
    };
    const spawn = (bin, args, opts = {}) => {
      if (bin === ark && args[1] === 'spec') return { status: 0, stdout: JSON.stringify({ spec: {}, derivation: { method: 'm', input: 'i' } }), stderr: '' };
      if (bin === ark && args[1] === 'run') { attempts.push('task'); return builder(opts); }
      if (bin === 'bash' && String(args[0]).endsWith('run-local-gate.sh')) { attempts.push('direct'); return builder(opts); }
      if (bin === buildRef && args.includes('put')) { puts.push(args); return { status: 0, stdout: 'bafyrecorded\n', stderr: '' }; }
      if (bin === buildRef && args.includes('find')) return { status: 0, stdout: '[]', stderr: '' };
      if (bin === buildRef) return { status: 1, stdout: '', stderr: 'no note' };
      if (String(bin).endsWith('no-epr')) return { status: 0, stdout: '' };
      return spawnSync(bin, args, { ...opts, env: { ...cleanEnv, ...(opts.env || {}) } });
    };
    const status = runProject({ name: 'orchestrator', dir: 'genesis/orchestrator', manifestPath: 'genesis/orchestrator/build-manifest.json',
      steps: ['s'], run: { kind: 'just', recipe: 'gate' } }, false, false, {
      root, spawn, write: line => lines.push(line), warn: () => {},
      // A test in the named suite gives device acts a fixture store (finding 6): no device read happens.
      env: { ...cleanEnv, BIN_STORE: fixtureBinStore(root), BRIT_BIN: brit, BRIT_BUILD_REF_BIN: buildRef, EPR_BIN: join(root, 'no-epr'), GATE_RUN_KIND: 'full-gate', JUST_NO_DEPS: 'true',
        ...(task ? { GATE_TASK: 'on', GATE_SOURCE_VIEW: 'off', ARK_BIN: ark } : { GATE_TASK: 'off' }), ...extraEnv },
    });
    assert.ok(resultDir && !existsSync(resultDir), 'the attempt\'s result directory is removed');
    return { status, puts, out: lines.join(''), attempts };
  };
  const result = (expected, verdict, extra = {}) => ({ v: 1, ...expected, bytes: 'key', why: [], full: true, groups: [], findings: [], verdict, ...extra });
  const silent = run(0, () => null);
  assert.equal(silent.status, 1, 'a recipe that exits 0 without a result is a red');
  assert.match(silent.out, /evidence: not recorded \(the named half did not report \(no result\)\)/);
  assert.equal(silent.puts.length, 0);
  const contradicted = run(1, e => result(e, 'pass'));
  assert.equal(contradicted.status, 1);
  assert.match(contradicted.out, /did not report \(result pass, process exit 1\)/);
  assert.equal(contradicted.puts.length, 0);
  const other = run(0, e => result(e, 'pass', { bytes: 'other', why: ['the view holds working-tree bytes'] }));
  assert.equal(other.status, 0, other.out);
  assert.match(other.out, /evidence: not recorded \(a pass, recorded nowhere: it tested other bytes \(the view holds working-tree bytes\)\)/);
  assert.equal(other.puts.length, 0);
  const red = run(1, e => result(e, 'fail'));
  assert.equal(red.status, 1, red.out);
  assert.equal(red.puts.length, 1, 'a red on the key\'s bytes is recorded: it vetoes reuse');
  const otherRed = run(1, e => result(e, 'fail', { packages: 'elsewhere' }));
  assert.equal(otherRed.status, 1);
  assert.equal(otherRed.puts.length, 0, 'a red on other bytes is recorded nowhere');
  // Asked for its result, a red says whether it was of the key's bytes.
  const sample = join(root, '.git', 'sample');
  for (const [write, moved] of [[e => result(e, 'fail'), null], [() => null, null], [e => result(e, 'fail', { packages: 'elsewhere' }), /^a red, recorded nowhere: its packages elsewhere/]]) {
    rmSync(sample, { force: true });
    assert.equal(run(1, write, { extraEnv: { GATE_SAMPLE_RESULT: sample } }).status, 1);
    const said = JSON.parse(readFileSync(sample, 'utf8'));
    if (moved) assert.match(said.moved, moved); else assert.equal(said.moved, null);
  }
  const green = run(0, e => result(e, 'pass'));
  assert.equal(green.status, 0, green.out);
  assert.equal(green.puts.length, 1, green.out);
  assert.ok(green.puts[0].includes('--success'), green.puts[0].join(' '));
  // Row 299: this key names Node, so a miss under a version `.nvmrc` does not declare says so.
  const pass = extraEnv => run(0, e => result(e, 'pass'), { extraEnv });
  const nodeLine = /^\[gate\] orchestrator evidence: the key names Node .*$/m;
  mkdirSync(join(root, 'genesis', 'agentic'), { recursive: true });
  writeFileSync(join(root, 'genesis', 'agentic', 'pool-policy.json'), JSON.stringify({ gate_reuse: { projects: ['orchestrator'] } }));
  assert.doesNotMatch(pass({ GATE_EVIDENCE: 'reuse' }).out, nodeLine, 'nothing declared');
  writeFileSync(join(root, '.nvmrc'), `${process.versions.node}\n`);
  assert.doesNotMatch(pass({ GATE_EVIDENCE: 'reuse' }).out, nodeLine, 'the declared version');
  writeFileSync(join(root, '.nvmrc'), '0.0.1\n');
  const differs = pass({ GATE_EVIDENCE: 'reuse' });
  assert.equal(differs.out.match(nodeLine)?.[0],
    `[gate] orchestrator evidence: the key names Node ${process.versions.node} and .nvmrc declares 0.0.1; no result from a device on 0.0.1 can match it`);
  assert.ok(differs.out.indexOf('evidence: not reused: ') < differs.out.search(nodeLine), 'beside the miss');
  assert.equal(differs.status, 0);
  assert.deepEqual(differs.attempts, ['direct'], 'the gate ran as it does without the line');
  assert.equal(differs.puts.length, 1, 'and recorded its verdict');
  assert.doesNotMatch(pass({}).out, nodeLine, 'no reuse was asked');
  // A Task whose builder reported fail, with ark's status log unreadable: red, no second attempt.
  const taskRed = run(1, e => result(e, 'fail'), { task: true });
  assert.equal(taskRed.status, 1, taskRed.out);
  assert.deepEqual(taskRed.attempts, ['task'], taskRed.out);
  assert.match(taskRed.out, /but the named half reported \(fail\): its result stands, no second attempt/);
  // A Task that produced no result at all falls back to the direct path, which reports.
  let first = true;
  const retried = run(0, e => (first ? (first = false, null) : result(e, 'pass')), { task: true });
  assert.deepEqual(retried.attempts, ['task', 'direct'], retried.out);
  assert.equal(retried.status, 0, retried.out);
  // A result path the Task's declared environment would drop (a brace) runs direct, saying so.
  const braced = mkdtempSync(join(tmpdir(), 'gate-suite-{brace}-'));
  t.after(() => rmSync(braced, { recursive: true, force: true }));
  const saved = process.env.TMPDIR;
  process.env.TMPDIR = braced;
  try {
    const direct = run(0, e => result(e, 'pass'), { task: true });
    assert.deepEqual(direct.attempts, ['direct'], direct.out);
    assert.match(direct.out, /gate-task: GATE_SUITE_RESULT would not reach the Task child \(braces are ark template syntax\) — ran direct/);
    assert.equal(direct.status, 0, direct.out);
  } finally {
    if (saved === undefined) delete process.env.TMPDIR; else process.env.TMPDIR = saved;
  }
});

for (const [name, stored, success, kept] of [
  ['legacy green gives way to a fresh commit-bound red', { inputsHash: 'closure', success: true }, false, false],
  ['matching signed green survives red', { epoch: 3, scheme: 0, sig: [2], key: [1], commit: 'a'.repeat(40), inputsHash: 'closure', success: true }, false, true],
  ['different green is replaced by red', { inputsHash: 'other', success: true }, false, false],
  ['red without green is recorded', null, false, false],
  ['green always replaces', { inputsHash: 'closure', success: true }, true, false],
  ['green replaces red', { inputsHash: 'closure', success: false }, true, false],
  ['foreign green is not preserved as this device evidence', { inputsHash: 'closure', success: true, agentId: 'cd'.repeat(32) }, false, false],
  ['existing red is replaced', { inputsHash: 'closure', success: false }, false, false],
]) test(`recordEvidence: ${name}`, () => {
  const warnings = [];
  const agentId = 'ab'.repeat(32);
  const fake = fakeSpawn([
    [isGet, stored ? { status: 0, stdout: JSON.stringify({ agentId, ...stored, stepName: attestationStep(project) }), stderr: '' } : getMiss],
    [isSigner, { status: 0, stdout: JSON.stringify({ agentId }) }],
    [isPut, { status: 0, stdout: 'recorded' }],
  ]);
  const result = recordEvidence(project, 'closure', { success, seconds: 1, commit: 'a'.repeat(40),
    buildRefBin: '/x/brit-build-ref', root: '/repo', dirty: false, spawn: fake.spawn,
    warn: line => warnings.push(line) });
  assert.equal(result.status, 0);
  assert.equal(result.keptGreen === true, kept);
  assert.equal(fake.calls.filter(c => isPut(c.bin, c.args)).length, kept ? 0 : 1);
  if (kept) assert.deepEqual(warnings, ['[gate] elohim-storage evidence: kept green for closure closure; this run was red for the same closure (a flake: the red stays in this run log and cycle row, and the stored green stands)\n']);
});

// Backlog row 128: a habit DELTA in a dependency's .epr-meta re-keyed every dependent gate, because a
// directory read (a crate root reached through CARGO_MANIFEST_DIR) keyed the plain tree. A directory
// read now keys its tree minus habit atoms, as a project's own tree does; files keep their blob id.
test('a directory read ignores a habit atom edit and still sees every other change in it', () => {
  const root = mkdtempSync(join(tmpdir(), 'read-dir-habit-'));
  const git = (...args) => {
    const r = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  const commitAll = message => { git('add', '-A'); git('commit', '-qm', message); return git('rev-parse', 'HEAD'); };
  try {
    git('init', '-q');
    git('config', 'user.email', 'test@example.invalid');
    git('config', 'user.name', 'test');
    mkdirSync(join(root, 'crate/src'), { recursive: true });
    mkdirSync(join(root, 'crate/.epr-meta'), { recursive: true });
    writeFileSync(join(root, 'crate/src/lib.rs'), 'pub fn a() {}\n');
    writeFileSync(join(root, 'crate/.epr-meta/keeps.habit.md'), 'DELTA one\n');
    writeFileSync(join(root, 'crate/Cargo.toml'), '[package]\nname = "c"\n');
    const base = commitAll('base');
    writeFileSync(join(root, 'crate/.epr-meta/keeps.habit.md'), 'DELTA one\nDELTA two\n');
    const habitOnly = commitAll('a habit delta');
    writeFileSync(join(root, 'crate/src/lib.rs'), 'pub fn b() {}\n');
    const source = commitAll('a source change');

    const paths = ['crate', 'crate/Cargo.toml', 'crate/.epr-meta/keeps.habit.md', 'absent'];
    const dirs = readDirectories(root, base, paths);
    assert.deepEqual([...dirs], ['crate'], 'only the directory is a tree; a missing path is not');

    const key = (commit, path) => readPathOid(root, commit, path, readDirectories(root, commit, [path]));
    assert.equal(key(habitOnly, 'crate'), key(base, 'crate'), 'a habit delta leaves the directory read unchanged');
    assert.notEqual(key(source, 'crate'), key(habitOnly, 'crate'), 'a source change in it still moves the key');
    assert.equal(key(base, 'crate/Cargo.toml'), git('rev-parse', `${base}:crate/Cargo.toml`), 'a file keeps its blob id');
    assert.notEqual(key(habitOnly, 'crate/.epr-meta/keeps.habit.md'), key(base, 'crate/.epr-meta/keeps.habit.md'),
      'a habit atom a gate names on purpose stays keyed');
    // A failing type check keys every path as before (the plain tree), never narrower.
    const failing = () => ({ status: 1, stdout: '' });
    assert.deepEqual([...readDirectories(root, base, paths, failing)], []);
    assert.equal(readPathOid(root, habitOnly, 'crate', new Set()), git('rev-parse', `${habitOnly}:crate`));
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('a directory read at or inside .epr-meta keeps habit atoms in its full tree key', () => {
  const root = mkdtempSync(join(tmpdir(), 'read-governance-dir-'));
  const git = (...args) => {
    const r = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  const commitAll = message => { git('add', '-A'); git('commit', '-qm', message); return git('rev-parse', 'HEAD'); };
  try {
    git('init', '-q');
    git('config', 'user.email', 'test@example.invalid');
    git('config', 'user.name', 'test');
    mkdirSync(join(root, 'crate/.epr-meta/inside/.epr-meta'), { recursive: true });
    writeFileSync(join(root, 'crate/.epr-meta/outer.habit.md'), 'DELTA one\n');
    writeFileSync(join(root, 'crate/.epr-meta/inside/.epr-meta/inner.habit.md'), 'DELTA one\n');
    const base = commitAll('base');
    writeFileSync(join(root, 'crate/.epr-meta/outer.habit.md'), 'DELTA two\n');
    const outer = commitAll('outer habit delta');
    writeFileSync(join(root, 'crate/.epr-meta/inside/.epr-meta/inner.habit.md'), 'DELTA two\n');
    const inner = commitAll('inner habit delta');

    const key = (commit, path) => readPathOid(root, commit, path, readDirectories(root, commit, [path]));
    assert.notEqual(key(outer, 'crate/.epr-meta'), key(base, 'crate/.epr-meta'),
      'a read of .epr-meta keeps its habit atom');
    assert.notEqual(key(inner, 'crate/.epr-meta/inside'), key(outer, 'crate/.epr-meta/inside'),
      'a directory inside .epr-meta keeps nested habit atoms too');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('a symlink named like a habit atom stays in its parent directory key', () => {
  const root = mkdtempSync(join(tmpdir(), 'read-habit-symlink-'));
  const git = (...args) => {
    const r = spawnSync('git', args, { cwd: root, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  const commitAll = message => { git('add', '-A'); git('commit', '-qm', message); return git('rev-parse', 'HEAD'); };
  try {
    git('init', '-q');
    git('config', 'user.email', 'test@example.invalid');
    git('config', 'user.name', 'test');
    mkdirSync(join(root, 'crate/.epr-meta'), { recursive: true });
    mkdirSync(join(root, 'targets'), { recursive: true });
    writeFileSync(join(root, 'targets/one'), 'one\n');
    writeFileSync(join(root, 'targets/two'), 'two\n');
    const link = join(root, 'crate/.epr-meta/x.habit.md');
    symlinkSync('../../targets/one', link);
    const base = commitAll('base');
    rmSync(link);
    symlinkSync('../../targets/two', link);
    const retargeted = commitAll('retarget habit-shaped symlink');

    assert.notEqual(projectTree(root, retargeted, 'crate'), projectTree(root, base, 'crate'),
      'mode 120000 is a keyed blob even when its path matches the habit-atom pattern');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('gateKeyMaterial routes an audited directory read through the habit-filtered path key', () => {
  const root = mkdtempSync(join(tmpdir(), 'gate-directory-read-'));
  const cleanEnv = { ...process.env };
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'GIT_COMMON_DIR',
    'GATE_COMMIT', 'RUSTUP_TOOLCHAIN']) delete cleanEnv[key];
  Object.assign(cleanEnv, {
    GIT_CEILING_DIRECTORIES: dirname(root), GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null', HOME: root,
    GIT_AUTHOR_NAME: 'Test Author', GIT_AUTHOR_EMAIL: 'author@example.test',
    GIT_COMMITTER_NAME: 'Test Committer', GIT_COMMITTER_EMAIL: 'committer@example.test',
  });
  const git = (...args) => {
    const r = spawnSync('git', args, { cwd: root, env: cleanEnv, encoding: 'utf8' });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  const commitAll = message => { git('add', '-A'); git('commit', '-qm', message); return git('rev-parse', 'HEAD'); };
  try {
    git('init', '-q');
    mkdirSync(join(root, 'crate/src'), { recursive: true });
    mkdirSync(join(root, 'shared/.epr-meta'), { recursive: true });
    mkdirSync(join(root, 'genesis/orchestrator'), { recursive: true });
    writeFileSync(join(root, 'build-manifest.json'), JSON.stringify({
      steps: { s: { inputs: { sources: ['crate/**'] } } },
    }));
    writeFileSync(join(root, 'crate/Cargo.toml'), '[package]\nname = "fixture"\nversion = "0.0.0"\n');
    writeFileSync(join(root, 'crate/justfile'), 'gate:\n  true\n');
    writeFileSync(join(root, 'crate/src/lib.rs'), [
      'pub fn fixture() {',
      '  let _ = std::fs::read_dir(',
      '    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../shared"),',
      '  );',
      '}',
      '',
    ].join('\n'));
    writeFileSync(join(root, 'genesis/orchestrator/run-local-gate.sh'), '#!/bin/sh\n');
    writeFileSync(join(root, 'shared/.epr-meta/read-key.habit.md'), 'DELTA one\n');
    writeFileSync(join(root, 'shared/source.txt'), 'one\n');
    const base = commitAll('base');
    writeFileSync(join(root, 'shared/.epr-meta/read-key.habit.md'), 'DELTA two\n');
    const habitOnly = commitAll('habit delta');
    writeFileSync(join(root, 'shared/source.txt'), 'two\n');
    const source = commitAll('source edit');

    const spawn = (bin, args, opts = {}) => {
      if (isFingerprint(bin, args)) return fingerprintReply('fixture')(bin, args);
      if (bin === 'rustc') return { status: 0, stdout: 'rustc fixture\n', stderr: '' };
      return spawnSync(bin, args, { ...opts, env: { ...cleanEnv, ...(opts.env || {}) } });
    };
    const fixtureProject = {
      name: 'directory-read-fixture', dir: 'crate', manifestPath: 'build-manifest.json', steps: ['s'],
      run: { kind: 'just', recipe: 'gate', cargo: { workspace: 'fixture' } },
    };
    const at = commit => gateKeyMaterial(fixtureProject, {
      root, commit, env: cleanEnv, spawn, britBin: '/fixture/brit',
    });
    const before = at(base);
    const habit = at(habitOnly);
    const changed = at(source);
    assert.match(before.key, /^[0-9a-f]{64}$/, before.line);
    assert.deepEqual(before.reads.oids.map(row => row.path), ['shared']);
    assert.equal(habit.key, before.key,
      'the wired closure ignores a habit-only edit inside an audited directory');
    assert.notEqual(changed.key, habit.key,
      'the wired closure still changes for an ordinary file edit inside that directory');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('gate-only projects have a tree-bound landing identity but still no reusable verdict', () => {
  const gate = { ...project, name: 'check-only', steps: [], inputs: { sources: ['app/**'] } };
  const options = { env: { BRIT_BIN: process.execPath, BRIT_BUILD_REF_BIN: process.execPath },
    root: '/repo', commit: 'abc123', cargoEnv: { RUSTUP_TOOLCHAIN: '1.96.1' } };
  const at = (p, tree, landingIntent = true) => {
    const { spawn, calls } = fakeSpawn([
      [(bin, args) => isRevParse(bin, args) && args[1].endsWith('^{tree}'), { status: 0, stdout: tree }],
      ...closureReplies,
    ]);
    const result = gateKeyMaterial(p, { ...options, spawn, landingIntent });
    assert.ok(!calls.some(c => isFind(c.bin, c.args)));
    return result;
  };
  const tree = 'a'.repeat(40);
  const first = at(gate, tree);
  assert.match(first.key, /^[0-9a-f]{64}$/);
  assert.deepEqual(first.reads, { scope: 'tree', oid: tree });
  assert.equal(at(gate, tree).key, first.key);
  assert.notEqual(at(gate, 'b'.repeat(40)).key, first.key);
  assert.notEqual(at({ ...gate, name: 'other' }, tree).key, first.key);
  assert.equal(at(gate, tree, false).key, undefined);
  assert.equal(at({ ...gate, inputs: {} }, tree).key, undefined);
  assert.equal(at(gate, '').key, undefined);
});

// ---- F1r-long-gates: the signed build note on the crossing row
// The slot a real gate note crossed in: `brit-build-ref` 0.3.24 signed it for `gate:steward-node`, and
// it is the `env:buildNote` of epr-cli tests/fixtures/signed-verdict-row.json, whose signature the
// Rust reader's tests verify (epr-cli tests/peer.rs). A slot equal to it is one that reader can check.
const GATE_SLOT = 'eyJib2R5Ijp7ImFnZW50SWQiOiI0MmVmN2FkNjA1NzUzM2E4ZDg5MjY0YjNiNTEyMmRhZjBlNzlmOGI2NDYwYTk3ZmYxMTQ2YWE0MGMwMzZmNjc3IiwiYnVpbGREdXJhdGlvbk1zIjo2MTI1MCwiYnVpbHRBdCI6IjIwMjYtMTItMjNUMDU6MTY6MTcuNjIyMTE4NjIzKzAwOjAwIiwiY29tbWl0IjoiMjU3NWZjZjhkZjI5MjE0MDRlZmE5ZjA2MjBmNDg1NzU3NDhiZjIzOCIsImhhcmR3YXJlUHJvZmlsZSI6e30sImlucHV0c0hhc2giOiJmaXh0dXJlLWNsb3N1cmUiLCJtYW5pZmVzdENpZCI6WzEsODUsMzAsMzIsMTY3LDE5NiwyMTMsNzEsMTE4LDI1MiwxNzcsMTIxLDI0MCw3MiwxMTQsMTM1LDEwMiwxNjUsNDUsMTE3LDIyMCw2OSwxMiwxOTQsMTY1LDcsNDMsMTI2LDQ0LDM1LDEzOCwxNjksMTc4LDIwNywyNDMsMTgyXSwib3V0cHV0Q2lkIjpbMSwxMTMsMTgsMzIsOTMsMTY2LDEzMiwxNTAsMTEyLDIxNSw1MCwyMTIsODYsMTE1LDQ5LDksOTksMTA3LDE2MCwyMjksMTA1LDgzLDQzLDY4LDEzNSwxMTksMzUsMTE4LDE4MCwxNTEsMjMyLDEwMSwxMTcsOTQsMTgyLDI0Nl0sInN0ZXBOYW1lIjoiZ2F0ZTpzdGV3YXJkLW5vZGUiLCJzdWNjZXNzIjp0cnVlfSwiZXBvY2giOjMsImtleSI6WzIzNywxLDY2LDIzOSwxMjIsMjE0LDUsMTE3LDUxLDE2OCwyMTYsMTQ2LDEwMCwxNzksMTgxLDE4LDQ1LDE3NSwxNCwxMjEsMjQ4LDE4Miw3MCwxMCwxNTEsMjU1LDE3LDcwLDE3MCw2NCwxOTIsNTQsMjQ2LDExOV0sInNjaGVtZSI6MCwic2lnIjpbMTI4LDEwOSw0MSw3OSwxOTgsMjAyLDEzMCw5NywyMzYsMjIxLDE3OSw1NCwxMTUsMCw1OCwxODksNzYsMTYxLDE1MCwxMDQsMjI4LDIzOSwxMDcsNzMsMTc0LDEyMSwxNjEsMiwxNzYsMTM4LDE1NCwyMzAsMjE0LDQzLDEzMCwxMTcsMjA2LDUyLDEzOCwxNDgsMTM1LDEyMyw2LDg1LDcwLDEzMiw5MiwxOTYsMTA3LDE3NiwxNTEsMTc2LDIwNywxMzMsMTkxLDgyLDE0OSwyMTksNTQsMTMxLDUwLDE1MCwxMTQsMTNdfQ';
const GATE_NOTE = JSON.parse(Buffer.from(GATE_SLOT, 'base64url').toString('utf8'));
const GATE_NOTE_CID = 'bafyreicoycqk34756udu5rnoydxp7q7kbq5ynq4wdcpc4sot5pf6oeuuhi';
const noteProject = { ...project, name: 'steward-node' };
const NOTE_COMMIT = GATE_NOTE.body.commit;
/** The flat view `brit-build-ref build get` prints for a stored note. */
const viewOf = ({ body, ...envelope }, cid = GATE_NOTE_CID) => ({ ...body, ...envelope, cid });
const crossedNote = args => {
  const slot = args.find(arg => arg.startsWith('buildNote='));
  return slot ? JSON.parse(Buffer.from(slot.slice('buildNote='.length), 'base64url').toString('utf8')) : null;
};

test('the buildNote slot is the stored note, unflattened, and only ever this verdict\'s own', () => {
  const view = viewOf(GATE_NOTE);
  const row = { project: noteProject, closure: 'fixture-closure', commit: NOTE_COMMIT, success: true, attestationId: GATE_NOTE_CID };
  assert.equal(buildNoteSlot(view, row), GATE_SLOT);
  // An older brit prints no `cid`; the reader compares the re-encoded note's CID itself.
  const { cid: _cid, ...uncidded } = view;
  assert.equal(buildNoteSlot(uncidded, row), GATE_SLOT);
  for (const [why, note, other] of [
    ['no note', null, {}],
    ['a note another put replaced', { ...view, cid: 'bafyreiother' }, {}],
    ['no attestation id', view, { attestationId: undefined }],
    ['another closure', view, { closure: 'closure-2' }],
    ['another gate', view, { project }],
    ['a step that is no gate', { ...view, stepName: 'steward-node' }, {}],
    ['no step', { ...view, stepName: undefined }, {}],
    ['another commit', view, { commit: 'f'.repeat(40) }],
    ['a stored green under a red verdict', view, { success: false }],
    ['a signed red under a green verdict', { ...view, success: false }, {}],
    ['an epoch that signs no commit', { ...view, epoch: 2 }, {}],
  ]) assert.equal(buildNoteSlot(note, { ...row, ...other }), null, why);
});

/** Record one verdict and cross it, with brit answering as it does without --json: a bare CID. */
function recordAndCross({ success, stored = null, readBack = note => note, help = '--dated-by', forge = put => put }) {
  let note = stored;
  const fake = fakeSpawn([
    [isGet, () => ({ status: 0, stdout: note ? JSON.stringify(readBack(note)) : '', stderr: '' })],
    [isSigner, { status: 0, stdout: JSON.stringify({ agentId: GATE_NOTE.body.agentId }) }],
    [isPut, (_bin, args) => {
      note = { ...viewOf(GATE_NOTE), success: args[args.indexOf('--success') + 1] === 'true' };
      return { status: 0, stdout: `${GATE_NOTE_CID}\n`, stderr: '' };
    }],
    [isRevParse, { status: 0, stdout: `${NOTE_COMMIT}\n` }],
    [(bin, args) => bin === 'epr' && args[1] === 'leases', { status: 0, stdout: '{"standing":"device"}' }],
    [(bin, args) => bin === 'epr' && args.includes('--help'), { status: 0, stdout: `usage: epr flow note ${help}\n` }],
    [(bin, args) => bin === 'epr' && args[1] === 'note', { status: 0, stdout: '' }],
  ]);
  const put = recordEvidence(noteProject, 'fixture-closure', { success, seconds: 2, commit: NOTE_COMMIT, buildRefBin: '/x/brit-build-ref',
    root: '/repo', dirty: false, spawn: fake.spawn, warn() {} });
  assert.equal(emitGateVerdict(noteProject, 'fixture-closure', { success, seconds: 2, commit: 'HEAD', put: forge(put), root: '/repo',
    env: {}, spawn: fake.spawn, warn() {}, capabilityCache: new Map() }), true);
  const crossed = fake.calls.find(call => call.bin === 'epr' && call.args[1] === 'note' && !call.args.includes('--help')).args;
  return { put, crossed };
}

test('an ordinary green and an ordinary red each cross their own signed note, and the row still names no agentId', () => {
  for (const success of [true, false]) {
    const { crossed } = recordAndCross({ success });
    const note = crossedNote(crossed);
    assert.equal(note.body.success, success);
    assert.equal(note.body.stepName, 'gate:steward-node');
    assert.deepEqual(note.sig, GATE_NOTE.sig);
    assert.ok(crossed.includes(`attestationId=${GATE_NOTE_CID}`) && crossed.includes('observedAt=2026-12-23T05:16:17Z'));
    assert.ok(!crossed.some(arg => arg.startsWith('agentId=')), 'an agentId slot would move carry admission');
  }
});

test('a red that kept an earlier green never crosses the stored green\'s note', () => {
  const stored = { ...viewOf(GATE_NOTE) };
  const { put, crossed } = recordAndCross({ success: false, stored });
  assert.equal(put.keptGreen, true);
  assert.equal(put.buildNote, undefined);
  assert.equal(crossedNote(crossed), null);
  assert.ok(crossed.includes('success=false'));
  // Even a caller that handed the stored green on could not put it beside a red.
  const forged = recordAndCross({ success: false, stored, forge: kept => ({ ...kept, stdout: GATE_NOTE_CID, builtAt: stored.builtAt, buildNote: stored }) });
  assert.equal(crossedNote(forged.crossed), null);
});

test('a note that is unverified, unbound to its commit or undated leaves the row as it was', () => {
  const plain = ({ crossed }) => assert.equal(crossedNote(crossed), null);
  plain(recordAndCross({ success: true, readBack: note => ({ ...note, epoch: 2 }) }));
  plain(recordAndCross({ success: true, readBack: note => ({ ...note, inputsHash: 'raced' }) }));
  // An epr without --dated-by writes no observedAt, and the reader binds the note to that second.
  plain(recordAndCross({ success: true, help: '' }));
});

test('no reuse decision moves with the signed build note, whatever the reader said of it', () => {
  const signedBuild = { note: 'bafyreinote', signer: `ed01${'cd'.repeat(32)}`, signerBinding: 'self-named', signerRead: { answer: 'unbound-signer' }, builtAt: 'x', durationMs: 1 };
  const own = { ...signedBuild, signerRead: { answer: 'one-device', device: siblingGreen.device, rowCid: 'bafyreirow' } };
  for (const base of [siblingGreen, { ...siblingGreen, success: false }]) {
    const decide = extra => {
      const { row: _row, ...decision } = reusableHit(typedSiblingEvidence, { ...reuseContext, candidates: [{ ...base, ...extra }], admitCandidate: () => true });
      return decision;
    };
    const without = decide({});
    for (const extra of [{ signedBuild }, { signedBuild: own }, { signedBuildRefused: 'signature-invalid' }, { signedBuildRefused: 'held: note epoch 4' },
      { signedBuildRefused: 'signed-red: the note is authentic' }]) assert.deepEqual(decide(extra), without);
    assert.equal(without.reuse, base.success);
  }
});

test('the check after a run asks for the same paths as the one before it', () => {
  const inputs = { matcher: undefined, sources: ['elohim/elohim-storage/src/**'], recipePath: 'elohim/elohim-storage/justfile',
    reads: { scope: 'paths', oids: [{ path: 'docs/read.md' }] } };
  const evidence = { dirty: false, fenceInputs: inputs };
  const commit = 'a'.repeat(40);
  const ask = (reply, { head = commit, was = evidence } = {}) => {
    const fake = fakeSpawn([[isStatus, reply]]);
    const why = changedDuringRun(project, was, { root: '/repo', commit, head, spawn: fake.spawn });
    return { why, status: fake.calls.find(call => isStatus(call.bin, call.args))?.args };
  };
  const clean = ask({ status: 0, stdout: '' });
  assert.equal(clean.why, null);
  const before = fakeSpawn([[isStatus, { status: 0, stdout: '' }]]);
  dirtyPaths(project, { root: '/repo', spawn: before.spawn, ...inputs });
  assert.deepEqual(clean.status, before.calls[0].args);
  assert.ok(!clean.status.includes('.'), 'never widened to the whole tree');
  assert.match(ask({ status: 0, stdout: ' M elohim/elohim-storage/src/lib.rs\n' }).why, /1 declared input path changed during the run, first elohim\/elohim-storage\/src\/lib\.rs/);
  assert.match(ask({ status: 128, stdout: '' }).why, /could not be read after the run/);
  assert.match(ask({ status: 0, stdout: '' }, { head: 'b'.repeat(40) }).why, /HEAD is bbbbbbbbb, not the gated commit/);
  assert.match(ask({ status: 0, stdout: '' }, { head: null }).why, /HEAD is unreadable/);
  assert.match(ask({ status: 0, stdout: '' }, { was: { dirty: true, fenceInputs: null } }).why, /not clean before the run/);
});
