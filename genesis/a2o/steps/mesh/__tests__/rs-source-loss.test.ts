import { strict as assert } from 'node:assert';
import { test } from 'node:test';

import { mintByteCid } from '../../../src/framework/byte-address.js';
import {
  coldSurvivors,
  concurrentHouseholdRead,
  fixtureStripes,
  missingPlacementPeers,
  requirePlacement,
  receivedFrom,
  transferEvidence,
  verifiedOverlap,
  recoveryPeaks,
  pathEvidence,
  type ManifestWire,
} from '../rs-source-loss.helpers.js';

const mib = 1024 * 1024;
const size = 68 * mib;
const hash = mintByteCid(Uint8Array.of(255));

function manifest(): ManifestWire {
  return {
    blob_cid: hash,
    byte_len: size,
    erasure: { id: 'rs-gf8-0x11d-v1', data: 4, parity: 3 },
    stripes: [16, 16, 16, 16, 4].map((length, stripe) => ({
      index: stripe,
      byte_len: length * mib,
      shards: Array.from({ length: 7 }, (_, index) => ({
        cid: mintByteCid(Uint8Array.of(stripe, index)),
        index,
        len: (length * mib) / 4,
      })),
    })),
  };
}

const stripes = fixtureStripes(manifest(), hash, size);

function held(indices: number[]) {
  return new Map(
    stripes.flatMap(stripe =>
      indices.map(i => [stripe.shards[i].cid, stripe.shards[i].len] as const)
    )
  );
}

async function read(left: Map<string, number>, right: Map<string, number>) {
  return coldSurvivors(
    stripes,
    hash,
    async cid => Promise.resolve(left.get(cid)),
    async cid => Promise.resolve(right.get(cid))
  );
}

void test('current RS fixture binds 35 distinct shards to five stripes of this artifact', () => {
  assert.deepEqual(
    stripes.map(s => s.shards[0].len / mib),
    [4, 4, 4, 4, 1]
  );
  const invalid: ((wire: ManifestWire) => void)[] = [
    m => {
      m.blob_cid = 'different';
    },
    m => {
      m.byte_len--;
    },
    m => {
      m.erasure.id = 'rs-4-7';
    },
    m => {
      m.stripes.pop();
    },
    m => {
      m.stripes[4].index = 3;
    },
    m => {
      m.stripes[4].byte_len--;
    },
    m => {
      m.stripes[4].shards.pop();
    },
    m => {
      m.stripes[4].shards[0].index = 1;
    },
    m => {
      m.stripes[4].shards[0].len = 4 * mib;
    },
    m => {
      m.stripes[4].shards[0].cid = m.stripes[0].shards[0].cid;
    },
  ];
  for (const mutate of invalid) {
    const wire = manifest();
    mutate(wire);
    assert.throws(() => fixtureStripes(wire, hash, size));
  }
});

void test('four indices in every full stripe cannot compensate for three on the tail', async () => {
  const left = held([0, 1]);
  const right = held([2, 3]);
  await read(left, right);
  right.delete(stripes[4].shards[3].cid);
  await assert.rejects(read(left, right), /stripe 4 has only 3/);
  await assert.rejects(read(left, held([1, 2])), /stripe 0 has only 3/);
});

void test('refuses a wrong length, a single warm stripe or a complete copy on either survivor', async () => {
  const left = held([0, 1]);
  const right = held([2, 3]);
  left.set(stripes[4].shards[0].cid, 4 * mib);
  await assert.rejects(read(left, right), /stripe 4 shard 0 length/);
  const warm = held([0, 1, 4]);
  warm.set(stripes[4].shards[5].cid, mib);
  await assert.rejects(read(warm, right), /jessica warmed stripe 4/);
  await assert.rejects(read(right, warm), /james warmed stripe 4/);
  const full = held([0, 1]);
  full.set(hash, size);
  await assert.rejects(read(full, right), /jessica holds a complete copy/);
  await assert.rejects(read(right, full), /james holds a complete copy/);
});

const JAMES_NODE = 'james-node';

void test('repeated shard indices require distinct placement acknowledgements and transfer evidence', async () => {
  const survivors = await read(held([0, 1]), held([2, 3]));
  const placement = { stripes, survivors };
  const source = stripes.map(() => [4, 5, 6]);
  const holders = { jessica: 'a', james: 'b' };
  const rows = stripes.flatMap(s =>
    s.shards.slice(0, 4).map(shard => ({
      message: 'Shard distributed',
      content_id: 'this-run',
      peer: shard.index < 2 ? 'a' : 'b',
      stripe_index: s.index,
      shard_index: shard.index,
      shard_cid: shard.cid,
      transport: 'libp2p',
    }))
  );
  const check = () =>
    requirePlacement(
      placement,
      source,
      [...rows, { message: 'Shard distribution complete', content_id: 'this-run', shards: 35 }],
      'this-run',
      holders
    );
  check();
  rows[19].shard_cid = rows[3].shard_cid;
  assert.throws(check, /stripe 4 shard 3/);
  const identity = { peerId: 'James', irohNodeId: JAMES_NODE };
  const receipts: Record<string, string>[] = stripes.map(s => ({
    message: 'share-blob received',
    source_peer: 'James',
    source_node: JAMES_NODE,
    transport: s.index === 4 ? 'iroh' : 'libp2p',
    blob_cid: s.shards[2].cid,
  }));
  assert.equal(transferEvidence(placement, receipts, identity).length, 5);
  receipts[4].source_peer = 'other';
  assert.throws(() => transferEvidence(placement, receipts, identity), /stripe 4 lacks/);
  receipts[4].source_peer = 'James';
  receipts[4].transport = 'unknown';
  assert.throws(() => transferEvidence(placement, receipts, identity), /stripe 4 lacks/);
  receipts[4].transport = 'iroh';
  receipts[4].blob_cid = stripes[4].shards[0].cid;
  assert.throws(() => transferEvidence(placement, receipts, identity), /stripe 4 lacks/);
});

void test('iroh-only evidence follows the endpoint even with a retained routing label', () => {
  const source = { peerId: JAMES_NODE, irohNodeId: JAMES_NODE };
  const receipt = {
    message: 'share-blob received',
    transport: 'iroh',
    source_peer: 'cached-label',
    source_node: JAMES_NODE,
  };
  assert.ok(receivedFrom(receipt, source));
  assert.ok(!receivedFrom({ ...receipt, source_node: 'other' }, source));
  assert.ok(!receivedFrom({ ...receipt, source_node: undefined }, source));
  assert.ok(!receivedFrom(receipt, { peerId: 'cached-label' }));
  assert.ok(!receivedFrom({ ...receipt, transport: 'libp2p' }, source));
});

void test('concurrent household trial verifies each client and honors one delayed retry', async () => {
  let calls = 0;
  const clients = await concurrentHouseholdRead(hash, () => {
    if (++calls === 1)
      return Response.json(
        { status: 'syncing', blobCid: hash },
        { status: 503, headers: { 'retry-after': '1' } }
      );
    return new Response(Uint8Array.of(255));
  });
  assert.equal(calls, 3);
  assert.deepEqual(
    clients.map(c => c.retryDelayMs),
    [1000, 0]
  );
  assert.ok(clients[0].verifiedMs >= 1000);
});

void test('generic shedding, wrong CID, excessive delay or one corrupt reply cannot pass', async () => {
  for (const bad of [
    new Response('Busy', { status: 503 }),
    Response.json(
      { status: 'syncing', blobCid: 'other' },
      { status: 503, headers: { 'retry-after': '1' } }
    ),
    Response.json(
      { status: 'syncing', blobCid: hash },
      { status: 503, headers: { 'retry-after': '60' } }
    ),
    Response.json({ status: 'syncing', blobCid: hash }, { status: 503 }),
    new Response(Uint8Array.of(0)),
  ]) {
    let calls = 0;
    await assert.rejects(
      concurrentHouseholdRead(hash, () => (++calls === 1 ? bad : new Response(Uint8Array.of(255))))
    );
    assert.equal(calls, 2);
  }
});

void test('placement checks heartbeat age in microseconds independently of connection and consent', () => {
  const row = { peerId: 'one', timestamp: '1000000', status: 'degraded', generalPoolMember: true };
  const required = ['one', 'two'];
  assert.deepEqual(missingPlacementPeers([row], required, 5, 6000), ['two']);
  assert.deepEqual(missingPlacementPeers([row], required, 5, 6001), required);
  assert.deepEqual(missingPlacementPeers([row], required, 0, 6001), ['two']);
  for (const override of [
    { status: 'offline' },
    { generalPoolMember: false },
    { timestamp: 'bad' },
  ]) {
    assert.deepEqual(missingPlacementPeers([{ ...row, ...override }], required, 5, 6000), required);
  }
});

void test('overlap needs two distinct admitted, verified transfers from the surviving peer', () => {
  const units = new Set(['a', 'b']);
  const peer = { peerId: 'james' };
  const leg = (cid: string, background: boolean) => [
    { message: 'admitted unit race', shard_cid: cid, background },
    { message: 'share-blob received', blob_cid: cid, transport: 'libp2p', source_peer: 'james' },
    { message: 'unit race completed', shard_cid: cid, background },
  ];
  const a = leg('a', true);
  const b = leg('b', false);
  const both = [a[0], ...b, a[1], a[2]];
  assert.ok(verifiedOverlap(both, units, peer));
  assert.equal(verifiedOverlap([...a, ...b], units, peer), undefined);
  assert.equal(verifiedOverlap([a[0], a[1], ...b, a[2]], units, peer), undefined);
  assert.equal(verifiedOverlap([a[0], ...b, a[2]], units, peer), undefined);
  assert.equal(verifiedOverlap(both, units, { peerId: 'other' }), undefined);
  assert.equal(verifiedOverlap(both, new Set(['a']), peer), undefined);
});

void test('count admissions for unrelated and failed races against the device limits', () => {
  const admitted = (cid: string, bytes: number) => ({
    message: 'admitted unit race',
    shard_cid: cid,
    active_bytes: bytes,
  });
  const a = admitted('a', 4);
  const done = { message: 'unit race completed', shard_cid: 'a' };
  assert.deepEqual(recoveryPeaks([a, admitted('b', 8), done, admitted('c', 9)]), {
    races: 2,
    bytes: 9,
  });
  assert.throws(() => recoveryPeaks([a, a]), /duplicate/);
  assert.throws(() => recoveryPeaks([admitted('a', Number.NaN)]), /missing/);
});

void test('path witnesses reject duplicate work and allow serial fallback or distinct holders', () => {
  const units = new Set(['unit']);
  const path = (transport: string, peer = 'james') =>
    ['started', 'finished'].map(action => ({
      message: `blob path ${action}`,
      blob_cid: 'unit',
      source_peer: peer,
      transport,
    }));
  const served = { message: 'Serving shard', cid: 'unit' };
  const a = path('iroh');
  const b = path('libp2p');
  const serial = pathEvidence([...a, ...b], [served], units);
  assert.equal(serial.peak, 1);
  assert.equal(serial.attempts.length, 2);
  const other = [a[0], ...path('libp2p', 'other'), a[1]];
  assert.equal(pathEvidence(other, [served], units).peak, 2);
  assert.throws(() => pathEvidence([a[0], ...b, a[1]], [], units), /parallel paths/);
  assert.throws(() => pathEvidence([...a, ...b], [served, served], units), /more than once/);
  assert.throws(() => pathEvidence([a[0]], [], units), /still active/);
  assert.throws(() => pathEvidence([], [served], units), /no path witness/);
});

void test('overlapping reservations cannot hide sequential path attempts', () => {
  const units = new Set(['a', 'b']);
  const peer = { peerId: 'james', irohNodeId: 'node' };
  const leg = (cid: string, background: boolean) => {
    const receipt = { blob_cid: cid, source_peer: 'james', source_node: 'node', transport: 'iroh' };
    return [
      { message: 'admitted unit race', shard_cid: cid, background },
      { message: 'blob path started', ...receipt },
      { message: 'blob path finished', ...receipt },
      { message: 'share-blob received', ...receipt },
      { message: 'unit race completed', shard_cid: cid, background },
    ];
  };
  const a = leg('a', true);
  const b = leg('b', false);
  const sender = [...units].map(cid => ({ message: 'Serving shard', cid }));
  const serial = [a[0], b[0], ...a.slice(1), ...b.slice(1)];
  const overlap = [a[0], a[1], ...b, ...a.slice(2)];
  assert.equal(
    verifiedOverlap(serial, units, peer, pathEvidence(serial, sender, units)),
    undefined
  );
  assert.ok(verifiedOverlap(overlap, units, peer, pathEvidence(overlap, sender, units)));
});
