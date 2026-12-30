/** Exercise whole-byte repair on the same owned household as the stripe drill.
 * Placement and inventory checks use the filesystem. A GET can heal a miss.
 */
import { strict as assert } from 'node:assert';
import { randomBytes } from 'node:crypto';
import { constants } from 'node:fs';
import { open, readFile, readdir } from 'node:fs/promises';
import { join } from 'node:path';

import { Given, Then, When } from '@cucumber/cucumber';

import { householdMeshDir } from '../../src/framework/fixtures/household-mesh.js';
import { destructiveAllowed } from '../../src/framework/fixtures/substrate-scope.js';
import { E2EWorld } from '../../src/framework/world.js';

import { byteAddress } from './oversized-blob-ingest.steps.js';
import {
  assertStopped,
  logFields,
  peerLogPath,
  peerUrl,
  stopOwnedSource,
} from './rs-source-loss-reconstruction.steps.js';
import { receivedFrom, type TransferSource } from './rs-source-loss.helpers.js';

function fresh() {
  const bytes = new Uint8Array(randomBytes(32 * 1024));
  return { bytes, cid: byteAddress(bytes) };
}

type Artifact = ReturnType<typeof fresh>;
type Peer = Parameters<typeof peerUrl>[0];
interface Trial {
  first: Artifact;
  second: Artifact;
  source: TransferSource;
  damaged?: Buffer;
  read?: { bytes: Uint8Array; log: string; elapsed: number };
  miss?: { status: number; body: string; retryAfter: string | null; elapsed: number };
}

const trials = new WeakMap<E2EWorld, Trial>();

function trial(world: E2EWorld): Trial {
  const state = trials.get(world);
  assert.ok(state, 'Whole artifact placement has not been verified');
  return state;
}

function local(name: Peer, { cid }: Artifact): string {
  return join(householdMeshDir(), name, 'blobs', 'blobs', cid.slice(7, 11), cid);
}

async function empty(art: Artifact) {
  await assert.rejects(readFile(local('jessica', art)), { code: 'ENOENT' });
  await assert.rejects(
    readFile(join(householdMeshDir(), 'jessica', 'blobs', 'chunks', art.cid.slice(7, 11), art.cid)),
    { code: 'ENOENT' }
  );
}

function verified(bytes: Uint8Array, art: Artifact) {
  assert.equal(bytes.length, art.bytes.length);
  assert.equal(byteAddress(bytes), art.cid);
  assert.ok(Buffer.from(bytes).equals(art.bytes), 'release bytes differ');
}

Given(
  'Matthew and James hold two fresh whole artifacts and Jessica holds neither',
  { timeout: 90_000 },
  async function (this: E2EWorld) {
    assert.ok(destructiveAllowed(), 'Requires an owned household');
    const first = fresh();
    const second = fresh();
    for (const name of ['matthew', 'james'] as const) {
      for (const art of [first, second]) {
        const response = await fetch(`${peerUrl(name)}/blob/${art.cid}`, {
          method: 'PUT',
          headers: { 'Content-Type': 'application/octet-stream' },
          body: art.bytes,
          redirect: 'error',
          signal: AbortSignal.timeout(15_000),
        });
        const body = await response.text();
        assert.ok(
          [200, 201].includes(response.status),
          `${name} PUT ${response.status}: ${body.slice(0, 180)}`
        );
        verified(await readFile(local(name, art)), art);
      }
    }
    await empty(first);
    await empty(second);
    const response = await fetch(`${peerUrl('james')}/p2p/status`, {
      signal: AbortSignal.timeout(5000),
    });
    assert.ok(response.ok);
    const source = (await response.json()) as Trial['source'];
    assert.ok(source.peerId);
    trials.set(this, { first, second, source });
  }
);

When(
  'the harness stops Matthew after verifying both artifacts on each source',
  { timeout: 180_000 },
  async function (this: E2EWorld) {
    trial(this);
    await stopOwnedSource(this, 'matthew');
  }
);

async function retrieve(state: Trial) {
  await assertStopped('matthew');
  const log = peerLogPath('jessica');
  const before = await readFile(log, 'utf8');
  const start = performance.now();
  const res = await fetch(`${peerUrl('jessica')}/blob/${state.first.cid}`, {
    redirect: 'error',
    signal: AbortSignal.timeout(15_000),
  });
  const bytes = new Uint8Array(await res.arrayBuffer());
  const elapsed = Math.round(performance.now() - start);
  assert.equal(res.status, 200, `Jessica returned ${res.status} in ${elapsed} ms`);
  const after = await readFile(log, 'utf8');
  assert.ok(after.startsWith(before), 'Reader log rotated during recovery');
  await assertStopped('matthew');
  state.read = { bytes, log: after.slice(before.length), elapsed };
}

async function verifyRead(world: E2EWorld) {
  const { read, first, source, damaged } = trial(world);
  assert.ok(read);
  verified(read.bytes, first);
  verified(await readFile(local('jessica', first)), first);
  const receipt = logFields(read.log).find(
    row => row['blob_cid'] === first.cid && receivedFrom(row, source)
  );
  assert.ok(receipt, 'No verified whole transfer from James during this request');
  world.attach(
    JSON.stringify({
      phase: damaged ? 'repair' : 'cold',
      cid: first.cid,
      bytes: read.bytes.length,
      source: 'james',
      peerId: source.peerId,
      sourceLabel: receipt['source_peer'],
      sourceNode: receipt['source_node'],
      transport: receipt['transport'],
      elapsedMs: read.elapsed,
    }),
    'application/json'
  );
}

When(
  'Jessica requests the first artifact with an empty local store for that CID',
  { timeout: 30_000 },
  async function (this: E2EWorld) {
    const state = trial(this);
    await empty(state.first);
    await retrieve(state);
  }
);

Then(
  'Jessica receives the original bytes from James and persists them under their byte CID',
  async function (this: E2EWorld) {
    await verifyRead(this);
  }
);

When(
  "the harness flips one bit in Jessica's disposable copy and requests that artifact again",
  { timeout: 30_000 },
  async function (this: E2EWorld) {
    const state = trial(this);
    assert.ok(state.read && destructiveAllowed());
    const file = await open(local('jessica', state.first), constants.O_RDWR | constants.O_NOFOLLOW);
    try {
      const bytes = await file.readFile();
      verified(bytes, state.first);
      assert.equal((await file.stat()).nlink, 1);
      bytes[0] ^= 1;
      assert.equal((await file.write(bytes, 0, 1, 0)).bytesWritten, 1);
      await file.sync();
      state.damaged = bytes;
    } finally {
      await file.close();
    }
    state.read = undefined;
    await retrieve(state);
  }
);

Then(
  'Jessica receives the original bytes on that same request, quarantines the damaged copy and persists the replacement from James',
  async function (this: E2EWorld) {
    const { first, damaged } = trial(this);
    assert.ok(damaged);
    await verifyRead(this);
    const root = join(householdMeshDir(), 'jessica', 'blobs', 'quarantine');
    const entries = (await readdir(root)).filter(name => name.startsWith(first.cid + '-'));
    assert.equal(entries.length, 1, 'Expected one quarantined copy for this fresh CID');
    const rejected = await readFile(join(root, entries[0], `0-blobs-${first.cid}`));
    assert.ok(rejected.equals(damaged), 'Quarantined bytes differ from the fault injected');
  }
);

When(
  'the harness stops James after the verified repair',
  { timeout: 180_000 },
  async function (this: E2EWorld) {
    const state = trial(this);
    assert.ok(state.read && state.damaged);
    await stopOwnedSource(this, 'james');
  }
);

async function bothDown() {
  await Promise.all([assertStopped('james'), assertStopped('matthew')]);
}

Then(
  'neither James nor Matthew has a running storage process or answers direct requests',
  bothDown
);

When(
  'Jessica requests the uncached second artifact while both sources are offline',
  { timeout: 25_000 },
  async function (this: E2EWorld) {
    const state = trial(this);
    await empty(state.second);
    await bothDown();
    const start = performance.now();
    const response = await fetch(`${peerUrl('jessica')}/blob/${state.second.cid}`, {
      redirect: 'error',
      signal: AbortSignal.timeout(10_000),
    });
    state.miss = {
      status: response.status,
      body: await response.text(),
      retryAfter: response.headers.get('retry-after'),
      elapsed: performance.now() - start,
    };
    await bothDown();
  }
);

Then(
  'Jessica reports the second artifact unavailable within ten seconds, either missing or syncing with a retry delay, and persists no copy',
  async function (this: E2EWorld) {
    const { second, miss } = trial(this);
    assert.ok(miss);
    if (miss.status === 404) {
      assert.equal(miss.body, 'Blob not found');
    } else {
      // The peer race can outlive the request. A pool or persistence 503 is a failure.
      assert.equal(miss.status, 503);
      assert.equal(miss.retryAfter, '5');
      const body = JSON.parse(miss.body) as { status: string; blobCid: string };
      assert.equal(body.status, 'syncing');
      assert.equal(body.blobCid, second.cid);
    }
    assert.ok(miss.elapsed <= 10_000);
    await empty(second);
    this.attach(
      JSON.stringify({
        cid: second.cid,
        status: miss.status,
        retryAfter: miss.retryAfter,
        elapsedMs: Math.round(miss.elapsed),
      }),
      'application/json'
    );
  }
);
