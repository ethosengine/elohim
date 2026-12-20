import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test from 'node:test';
import { blob, publishRelease } from './brit-private-release.mjs';
import { describe, retrieve } from './tool-release.mjs';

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
  const release = describe(tool, dir, [], evidence);
  const draw = (target = release.appliesTo) => retrieve(store, dest, release, target);
  return { dir, store, dest, evidence, release, draw };
}

for (const tool of ['ark', 'epr']) {
  test(tool + ' rejects missing provenance and changed output', t => {
    const { dir, evidence } = fixture(t, tool);
    for (const key of ['input', 'method', 'compiler', 'keyCid', 'output']) {
      const bad = structuredClone(evidence);
      delete bad.inventory[0][key];
      assert.throws(() => describe(tool, dir, [], bad));
    }
    evidence.tests.status = 'failed';
    assert.throws(() => describe(tool, dir, [], evidence));
    evidence.tests.status = 'passed';
    writeFileSync(join(dir, tool), 'other');
    assert.throws(() => describe(tool, dir, [], evidence));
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
