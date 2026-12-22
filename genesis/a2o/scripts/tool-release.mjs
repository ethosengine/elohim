// Private publication and fresh-store retrieval. No adoption or head discovery.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import {
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmdirSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { encode } from '@ipld/dag-cbor';
import { commitBound } from '../../orchestrator/scripts/brit-attest.mjs';
import {
  blob,
  manifest,
  project,
  publishRelease,
  recordCid,
  toolValidator,
  verifyArchivedBrit,
} from './brit-private-release.mjs';

const tools = {
  brit: {
    files: ['brit', 'brit-build-ref', 'brit-rebase-retained', 'brit-verify'],
    isa: 'x86-64-v2',
  },
  ark: { files: ['ark'], gate: 'elohim-ark', isa: 'x86-64' },
  epr: { files: ['epr', 'bin-launch'], gate: 'eprfs', isa: 'x86-64' },
};
const triple = 'x86_64-unknown-linux-gnu';
const read = path => JSON.parse(readFileSync(path));
const record = value => recordCid(encode(value));
// A changelog of a long range passes Node's default limit of 1 MiB of output.
const runCommand = (cwd, command, args) =>
  execFileSync(command, args, { cwd, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 }).trim();

function descriptor(tool) {
  assert(Object.hasOwn(tools, tool), 'unknown tool');
  return tools[tool];
}

// A slot can change between a cargo build and a cargo test. Use the producer's
// original method and put-<bin>.json receipt, never a guessed build recipe.
export function verifyProduction(receipt, gate, key, note, bytes) {
  const expected = {
    project: gate,
    agentId: note.agentId,
    commit: note.commit,
    method: key.method,
    input: key.input,
    key: key.keyCid,
    bytes: bytes.length,
    output: blob(bytes),
  };
  for (const [field, value] of Object.entries(expected)) {
    assert.equal(receipt[field], value, 'producer mismatch in ' + field);
  }
  return expected.output;
}

// The local gate and artifact tools supply the evidence. A release document cannot
// vouch for its own source, method, target, or passing test status.
export function nativeEvidence(tool, repo, methods, dir, run = runCommand) {
  const { files, gate, isa } = descriptor(tool);
  assert(gate);
  const commit = run(repo, 'brit', ['rev-parse', 'HEAD']);
  assert.match(commit, /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/);
  const step = 'gate:' + gate;
  const raw = run(repo, 'brit-build-ref', [
    '--repo',
    repo,
    'build',
    'get',
    '--step',
    step,
    '--commit',
    commit,
  ]);
  assert(raw, 'no verified gate evidence for ' + step + ' at ' + commit);
  const note = JSON.parse(raw);
  const signer = JSON.parse(run(repo, 'brit-build-ref', ['--repo', repo, 'signer', '--json']));
  assert(
    note.agentId &&
      note.agentId === signer.agentId &&
      commitBound(step, note, commit) &&
      note.success === true &&
      note.stepName === step &&
      note.cid &&
      note.inputsHash,
    'missing verified green'
  );
  const inventory = files.map(filename => {
    const path = join(methods, filename + '.json');
    const method = read(path);
    const key = JSON.parse(
      run(repo, 'epr', ['artifact', 'key', '--repo', repo, '--method', path, '--json'])
    );
    assert.deepEqual(key, read(path + '.key'));
    assert.equal(key.method, readFileSync(path + '.cid', 'utf8').trim());
    assert.deepEqual(key.dirty, []);
    assert.equal(key.head, commit);
    assert(key.keyCid && key.input && key.method);
    assert.equal(method.name, 'mesh-build');
    assert.equal(method.step, 'mesh-build:' + gate);
    for (const flag of ['--bin=' + filename, '--profile=dev', '--target=' + triple])
      assert(method.flags.includes(flag));
    if (filename === 'epr') assert(method.flags.includes('--features=blob-store'));
    assert.equal(method.nonPathInputs.CFLAGS_x86_64_unknown_linux_gnu, '-march=' + isa);
    assert.equal(method.tools.rustc, run(repo, 'rustc', ['-vV']));
    assert.equal(method.nonPathInputs.RUSTFLAGS, '');
    assert.equal(method.nonPathInputs.CXXFLAGS_x86_64_unknown_linux_gnu, '-march=' + isa);
    assert.equal(method.nonPathInputs.CARGO_PROFILE_DEV_DEBUG, '0');
    const output = verifyProduction(
      read(join(methods, 'put-' + filename + '.json')),
      gate,
      key,
      note,
      readFileSync(join(dir, filename))
    );
    return {
      filename,
      output,
      method: key.method,
      input: key.input,
      keyCid: key.keyCid,
      compiler: method.tools.rustc,
      profile: 'dev',
      flags: method.flags,
    };
  });
  return {
    commit,
    inventory,
    builderAgent: note.agentId,
    tests: { status: 'passed', step, attestation: note.cid, closure: note.inputsHash },
  };
}

// The commitments whose fulfilment is in this device's ledger and landed after the previous
// release, up to this one. Another device's fulfilments cross only as station records, which the
// verb does not read, so they are absent and the release names the device whose ledger it read.
// The native verb places each fulfilment by the commit it names and refuses a tip that has not
// landed. The range covers the whole repository: it says what was delivered, not what changed
// inside one tool.
export function landedChangelog(root, base, commit, run = runCommand) {
  const range = base + '..' + commit;
  const args = ['flow', 'changelog', '--all', range, '--json', '--root', root];
  const report = JSON.parse(run(root, 'epr', args));
  assert.equal(report.tip, commit, 'the changelog was read for another tip');
  assert.match(report.base, /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/);
  const actor = ['actor', 'current', '--device', '--json', '--root', root];
  const device = JSON.parse(run(root, 'epr', actor)).standing?.device;
  assert.match(String(device), /^did:key:/, 'this device has no standing to name the ledger by');
  const changes = report.entries
    .filter(entry => ['DONE', 'DONE_WITH_CONCERNS'].includes(entry.status))
    .map(({ fulfilment, commitments, satisfies, commitsInRange, status }) => ({
      fulfilment,
      commitments,
      satisfies,
      commits: commitsInRange,
      status,
    }));
  // A fulfilment that names no known commit cannot be placed in or out of the range, so this
  // counts the whole ledger's, not the range's.
  const unplacedInLedger = report.unplacedFulfilments.length;
  return { base: report.base, tip: commit, device, changes, unplacedInLedger };
}

// `delivered` is the changelog above, or for the frozen Brit trial its ledger rows.
export function describe(tool, dir, delivered, evidence) {
  if (tool === 'brit') return manifest(dir, project(delivered));
  const { files, isa, gate } = descriptor(tool);
  const { commit, inventory, builderAgent, tests } = evidence;
  assert.equal(tests.step, 'gate:' + gate);
  assert.equal(tests.status, 'passed');
  assert(tests.attestation && tests.closure && builderAgent && commit);
  assert.deepEqual(
    inventory.map(item => item.filename),
    files
  );
  const appliesTo = { tool, triple, isa };
  const artifacts = files.map((filename, i) => {
    const data = readFileSync(join(dir, filename));
    assert(data.length > 0);
    const item = inventory[i];
    assert(
      item.compiler && item.input && item.method && item.keyCid && item.profile === 'dev',
      'incomplete derivation'
    );
    assert.equal(blob(data), item.output, 'different executable from producer receipt');
    return { filename, blobCid: item.output, bytes: data.length, profile: { epoch: 0 } };
  });
  const closure = record(Object.fromEntries(artifacts.map(a => [a.filename, a.blobCid])));
  const source = { repository: 'ethosengine/elohim', commit };
  const keyCid = record({ source, inventory, closure, appliesTo });
  const channelId = 'runtime:tool-binary:private:' + tool + '-trial-' + keyCid;
  const { base, tip, device, changes, unplacedInLedger } = delivered;
  assert.equal(tip, commit, 'the changelog ends at another commit');
  const release = {
    kind: 'release-manifest',
    manifestVersion: '2.0',
    artifactClass: 'tool-binary',
    channelId,
    declaredReach: 'private',
    appliesTo,
    artifacts,
    closure,
    derivation: { source, inventory, keyCid },
    envelope: { wireEpochs: [0], lineageParentCid: null, additiveOnly: true },
    provenance: {
      builderAgent,
      toolchain: inventory[0].compiler,
      buildInfo: { profile: 'dev' },
      builtFrom: { gitCommit: commit, dirty: false },
    },
    adoptionDiscipline: { soakSecs: 0, attestationThreshold: 1, canaryOrder: [] },
    changes,
    changelog: { base, tip, ledgers: [device], unplacedInLedger },
    provenanceGap: changes.length === 0,
    tests,
  };
  const validate = toolValidator(channelId, appliesTo);
  assert(validate(release), JSON.stringify(validate.errors));
  return release;
}

// The expected manifest comes from the builder's independent evidence path.
// Verify the entire inventory before creating a single executable.
export function retrieve(store, destination, expected, target, signal) {
  const { tool } = expected.appliesTo;
  const { files, isa } = descriptor(tool);
  assert.deepEqual(target, { tool, triple, isa });
  assert.deepEqual(expected.appliesTo, target);
  assert.deepEqual(
    expected.artifacts.map(a => a.filename),
    files
  );
  assert.match(expected.channelId, /^runtime:tool-binary:private:[a-z0-9-]+$/);
  const head = read(join(store, expected.channelId));
  assert.deepEqual(head, {
    key: expected.derivation.keyCid,
    cid: blob(Buffer.from(JSON.stringify(expected))),
  });
  assert.match(head.key, /^bafyrei[a-z2-7]{52}$/);
  assert.deepEqual(read(join(store, head.key)), head);
  const body = readFileSync(join(store, head.cid));
  assert.equal(blob(body), head.cid);
  assert.deepEqual(JSON.parse(body), expected);
  const verified = expected.artifacts.map(({ filename, blobCid, bytes }) => {
    assert.match(blobCid, /^bafkr4i[a-z2-7]{52}$/);
    const data = readFileSync(join(store, blobCid));
    assert.equal(data.length, bytes);
    assert.equal(blob(data), blobCid);
    return { filename, data, blobCid };
  });
  const outputs = Object.fromEntries(verified.map(({ filename, blobCid }) => [filename, blobCid]));
  if (tool === 'brit') verifyArchivedBrit(expected, outputs);
  else {
    const { source, inventory, keyCid } = expected.derivation;
    const closure = record(outputs);
    assert.equal(expected.closure, closure, 'different executable closure');
    assert.deepEqual(
      inventory.map(({ filename, output }) => [filename, output]),
      Object.entries(outputs),
      'different producer inventory'
    );
    assert.equal(
      keyCid,
      record({ source, inventory, closure, appliesTo: target }),
      'different derivation key'
    );
    assert.equal(source.commit, expected.provenance.builtFrom.gitCommit);
  }
  mkdirSync(destination, { mode: 0o700 });
  const stage = mkdtempSync(join(destination, '.partial-'));
  try {
    for (const { filename, data } of verified) {
      signal?.throwIfAborted();
      writeFileSync(join(stage, filename), data, { flag: 'wx', mode: 0o700 });
    }
    signal?.throwIfAborted();
    writeFileSync(join(stage, 'release.json'), body, { flag: 'wx' });
    renameSync(stage, join(destination, 'verified'));
  } catch (error) {
    rmSync(stage, { recursive: true, force: true });
    rmdirSync(destination);
    throw error;
  }
  return head;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  // `ledger` is the checkout whose ledger records the fulfilments, and `base` the commit of the
  // previous release. The frozen Brit trial takes a ledger file and no base.
  const [tool, repo, methods, dir, ledger, store, destination, base] = process.argv.slice(2);
  const report = {
    tool,
    tests: 'unmeasured',
    publication: 'not attempted',
    retrieval: 'not attempted',
    reproducibility: 'unmeasured',
  };
  let phase = 'tests';
  try {
    const evidence = tool === 'brit' ? null : nativeEvidence(tool, repo, methods, dir);
    const delivered = evidence
      ? landedChangelog(ledger, base, evidence.commit)
      : readFileSync(ledger, 'utf8')
          .split('\n')
          .filter(Boolean)
          .map(line => JSON.parse(line));
    const expected = describe(tool, dir, delivered, evidence);
    Object.assign(report, {
      tests: expected.tests,
      closure: expected.closure,
      changes: expected.changes,
      changelog: expected.changelog,
      provenanceGap: expected.provenanceGap,
    });
    phase = 'publication';
    report.publication = publishRelease(store, dir, expected);
    phase = 'retrieval';
    report.retrieval = retrieve(store, destination, expected, {
      tool,
      triple,
      isa: descriptor(tool).isa,
    });
  } catch (error) {
    if (phase !== 'tests') report[phase] = 'refused';
    report.error = error.message;
    process.exitCode = 1;
  }
  console.log(JSON.stringify(report));
}
