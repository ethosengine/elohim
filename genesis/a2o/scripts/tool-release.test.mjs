import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { blob, publishRelease } from './brit-private-release.mjs';
import {
  describe,
  landedChangelog,
  retrieve,
  verifyProduction,
  nativeEvidence,
} from './tool-release.mjs';

const nothingDelivered = {
  base: 'b'.repeat(40),
  tip: 'a'.repeat(40),
  device: 'did:key:zReleaser',
  changes: [],
  unplacedInLedger: 0,
};

function fixture(t, tool) {
  const dir = mkdtempSync(join(tmpdir(), 'private-tools-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const store = join(dir, 'store');
  const dest = join(dir, 'received');
  const files = tool === 'ark' ? ['ark'] : ['epr', 'bin-launch'];
  const inventory = files.map(filename => {
    const data = Buffer.from('fixture ' + filename);
    writeFileSync(join(dir, filename), data);
    return {
      filename,
      method: blob(data),
      input: blob(data),
      output: blob(data),
      keyCid: blob(data),
      compiler: 'fixture',
      profile: 'dev',
    };
  });
  const evidence = {
    commit: 'a'.repeat(40),
    inventory,
    builderAgent: 'fixture',
    tests: {
      status: 'passed',
      step: tool === 'ark' ? 'gate:elohim-ark' : 'gate:eprfs',
      closure: 'fixture',
      attestation: 'fixture',
    },
  };
  const release = describe(tool, dir, nothingDelivered, evidence);
  const draw = (target = release.appliesTo) => retrieve(store, dest, release, target);
  return { dir, store, dest, evidence, release, draw };
}

for (const tool of ['ark', 'epr']) {
  test(tool + ' rejects missing provenance and changed output', t => {
    const { dir, evidence } = fixture(t, tool);
    for (const key of ['input', 'method', 'compiler', 'keyCid', 'output']) {
      const bad = structuredClone(evidence);
      delete bad.inventory[0][key];
      assert.throws(() => describe(tool, dir, nothingDelivered, bad));
    }
    evidence.tests.status = 'failed';
    assert.throws(() => describe(tool, dir, nothingDelivered, evidence));
    evidence.tests.status = 'passed';
    writeFileSync(join(dir, tool), 'other');
    assert.throws(() => describe(tool, dir, nothingDelivered, evidence));
  });
  test(
    tool + ' refuses duplicates, conflicting heads, incompatible targets and partial retrieval',
    t => {
      const { dir, store, dest, release, draw } = fixture(t, tool);
      const head = publishRelease(store, dir, release);
      assert.throws(() => publishRelease(store, dir, release));
      assert.throws(() => draw({ ...release.appliesTo, isa: 'other' }));
      const channel = join(store, release.channelId);
      rmSync(channel);
      writeFileSync(channel, JSON.stringify({ ...head, cid: blob(Buffer.from('other')) }));
      assert.throws(() => draw());
      writeFileSync(channel, JSON.stringify(head));
      const path = join(store, release.artifacts.at(-1).blobCid);
      const data = readFileSync(path);
      rmSync(path);
      assert.throws(() => draw());
      writeFileSync(path, Buffer.alloc(data.length));
      assert.throws(() => draw());
      assert(!existsSync(dest));
      writeFileSync(path, data);
      assert.deepEqual(draw(), head);
      for (const a of release.artifacts) {
        assert.equal(blob(readFileSync(join(dest, 'verified', a.filename))), a.blobCid);
      }
      assert.throws(() => draw());
    }
  );
}

test('an interruption after staging epr exposes no launcher or executable and allows retry', t => {
  const { dir, store, dest, release, draw } = fixture(t, 'epr');
  const head = publishRelease(store, dir, release);
  const controller = new AbortController();
  let written = 0;
  const signal = {
    throwIfAborted() {
      if (written++ === 1) controller.abort();
      controller.signal.throwIfAborted();
    },
  };
  assert.throws(() => retrieve(store, dest, release, release.appliesTo, signal), {
    name: 'AbortError',
  });
  assert(!existsSync(dest));
  assert.deepEqual(draw(), head);
});

test('the native producer must bind each output to the actual gate inputs and builder', () => {
  const key = { method: 'gate-method', input: 'input', keyCid: 'key' };
  const note = { agentId: 'agent', commit: 'commit' };
  const bytes = Buffer.from('tested executable');
  const receipt = {
    ...note,
    project: 'eprfs',
    key: key.keyCid,
    input: key.input,
    method: key.method,
    bytes: bytes.length,
    output: blob(bytes),
  };
  const verify = row => verifyProduction(row, 'eprfs', key, note, bytes);
  assert.equal(verify(receipt), receipt.output);
  for (const field of Object.keys(receipt)) {
    assert.throws(() => verify({ ...receipt, [field]: 'other' }));
    assert.throws(() => verify({ ...receipt, [field]: undefined }));
  }
  assert.throws(() => verifyProduction(receipt, 'eprfs', key, note, Buffer.alloc(bytes.length)));
});

test('a consistent store cannot certify its own false closure or release key', t => {
  for (const field of ['closure', 'keyCid']) {
    const { dir, store, release, draw } = fixture(t, 'ark');
    if (field === 'closure') release.closure = 'wrong';
    else release.derivation.keyCid = 'bafyrei' + 'b'.repeat(52);
    publishRelease(store, dir, release);
    assert.throws(draw, /closure|derivation key/);
  }
});

test('nativeEvidence admits only a verified green bound to this signer, step and full commit', t => {
  const { dir } = fixture(t, 'ark');
  const commit = 'c'.repeat(40);
  const note = {
    commit,
    agentId: 'builder',
    epoch: 3,
    scheme: 0,
    key: [1],
    sig: [2],
    success: true,
    stepName: 'gate:elohim-ark',
    cid: 'note',
    inputsHash: 'closure',
  };
  function probe(row) {
    return nativeEvidence('ark', dir, dir, dir, (_repo, command, args) => {
      if (command === 'brit') return commit;
      assert.equal(command, 'brit-build-ref');
      if (args.includes('signer')) return JSON.stringify({ agentId: 'builder' });
      assert.deepEqual(args.slice(2), [
        'build',
        'get',
        '--step',
        note.stepName,
        '--commit',
        commit,
      ]);
      return row ? JSON.stringify(row) : '';
    });
  }
  assert.throws(() => probe(null), /no verified gate evidence/);
  for (const change of [
    { epoch: 2 },
    { epoch: 4 },
    { sig: [] },
    { commit: 'd'.repeat(40) },
    { commit: undefined },
    { success: false },
    { agentId: 'other' },
    { stepName: 'gate:eprfs' },
  ])
    assert.throws(() => probe({ ...note, ...change }), /missing verified green/);
  // Only a matching row reaches the independent method read.
  assert.throws(() => probe(note), /ENOENT.*ark.json/);
});

test('a release lists what this ledger delivered since the last one, apart from its tests', t => {
  const { dir, evidence } = fixture(t, 'epr');
  const [base, tip] = ['b'.repeat(40), 'a'.repeat(40)];
  const entry = (fulfilment, status) => ({
    fulfilment,
    status,
    commitments: ['promise-' + fulfilment],
    satisfies: [['station', 'habit/' + fulfilment]],
    commitsInRange: [tip],
    linkedUses: [],
  });
  const reads = [];
  const read = answer => (cwd, command, args) => {
    reads.push([cwd, command, ...args]);
    const standing = { device: 'did:key:zReleaser' };
    return JSON.stringify(args[0] === 'actor' ? { standing } : answer);
  };
  const report = {
    base,
    tip,
    entries: [entry('one', 'DONE'), entry('two', 'DONE_WITH_CONCERNS'), entry('three', 'BLOCKED')],
    unplacedFulfilments: ['four'],
  };
  const delivered = landedChangelog('/ledger', base, tip, read(report));
  assert.deepEqual(reads, [
    [
      '/ledger',
      'epr',
      'flow',
      'changelog',
      '--all',
      base + '..' + tip,
      '--json',
      '--root',
      '/ledger',
    ],
    ['/ledger', 'epr', 'actor', 'current', '--device', '--json', '--root', '/ledger'],
  ]);
  assert.deepEqual(
    delivered.changes.map(change => change.fulfilment),
    ['one', 'two']
  );
  const release = describe('epr', dir, delivered, evidence);
  assert.deepEqual(release.changes, delivered.changes);
  // The release names the one ledger it read, so nobody takes it for every device's work.
  assert.deepEqual(release.changelog, {
    base,
    tip,
    ledgers: ['did:key:zReleaser'],
    unplacedInLedger: 1,
  });
  assert.equal(release.provenanceGap, false);
  assert.deepEqual(release.tests, evidence.tests);

  // A changelog for another commit never describes this release.
  assert.throws(() => landedChangelog('/ledger', base, tip, read({ ...report, tip: base })));
  assert.throws(() => describe('epr', dir, { ...delivered, tip: base }, evidence));
});
