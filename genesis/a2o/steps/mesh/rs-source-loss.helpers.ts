import { strict as assert } from 'node:assert';
import { setTimeout as delay } from 'node:timers/promises';

import { assertByteCid, mintByteCid } from '../../src/framework/byte-address.js';

import type { PeerStatusView } from '@elohim/storage-client';

// Same projection and eligibility as PeerSelection::select. A connected
// transport and a live pledge alone do not establish current availability.
export function missingPlacementPeers(
  projected: Pick<PeerStatusView, 'peerId' | 'status' | 'generalPoolMember' | 'timestamp'>[],
  required: string[],
  staleSeconds: number,
  nowMs = Date.now()
) {
  const eligible = projected.filter(row => {
    const at = Number(row.timestamp);
    return (
      row.generalPoolMember === true &&
      (row.status === 'online' || row.status === 'degraded') &&
      Number.isSafeInteger(at) &&
      at > 0 &&
      (staleSeconds <= 0 || at >= (nowMs - staleSeconds * 1000) * 1000)
    );
  });
  return required.filter(id => !eligible.some(row => row.peerId === id));
}

const MIB = 1024 * 1024;
const DATA = 4;
const TOTAL = 7;
const STRIPE_BYTES = 16 * MIB;

interface Stripe {
  index: number;
  byte_len: number;
  shards: { cid: string; len: number; index: number }[];
}

// The raw storage /manifest response follows ShardManifest in sharding.rs.
export interface ManifestWire {
  blob_cid: string;
  byte_len: number;
  erasure: { id: string; data: number; parity: number };
  stripes: Stripe[];
}

export function fixtureStripes(manifest: ManifestWire, hash: string, size: number): Stripe[] {
  assert.equal(size, 68 * MIB, 'expected the 68 MiB source-loss fixture');
  assert.equal(manifest.blob_cid, hash, 'manifest does not describe this run');
  assert.equal(manifest.byte_len, size, 'manifest byte length');
  assert.deepEqual(manifest.erasure, { id: 'rs-gf8-0x11d-v1', data: DATA, parity: TOTAL - DATA });
  assert.equal(manifest.stripes.length, Math.ceil(size / STRIPE_BYTES), 'stripe count');
  // All data is fresh random input. Aliasing would make a receipt ambiguous.
  const seen = new Set([hash]);
  for (const [position, stripe] of manifest.stripes.entries()) {
    const length = Math.min(STRIPE_BYTES, size - position * STRIPE_BYTES);
    assert.equal(stripe.index, position, 'stripe order');
    assert.equal(stripe.byte_len, length, `stripe ${position} coverage`);
    assert.equal(stripe.shards.length, TOTAL, `stripe ${position} shard count`);
    for (const [index, shard] of stripe.shards.entries()) {
      assert.equal(shard.index, index, `stripe ${position} shard order`);
      assert.equal(shard.len, Math.ceil(length / DATA), `stripe ${position} shard ${index} length`);
      assertByteCid(shard.cid, 'fixture shard');
      assert.ok(!seen.has(shard.cid), `repeated fixture CID ${shard.cid}`);
      seen.add(shard.cid);
    }
  }
  return manifest.stripes;
}

type Head = (cid: string) => Promise<number | undefined>;

export async function inventory(stripes: Stripe[], peer: string, head: Head): Promise<number[][]> {
  const held: number[][] = [];
  for (const stripe of stripes) {
    const indices: number[] = [];
    for (const shard of stripe.shards) {
      const size = await head(shard.cid);
      if (size === undefined) continue;
      assert.equal(size, shard.len, `${peer} stripe ${stripe.index} shard ${shard.index} length`);
      indices.push(shard.index);
    }
    held.push(indices);
  }
  return held;
}

export async function coldSurvivors(stripes: Stripe[], hash: string, jessica: Head, james: Head) {
  const left = await inventory(stripes, 'jessica', jessica);
  const right = await inventory(stripes, 'james', james);
  for (const { index } of stripes) {
    const distinct = new Set([...left[index], ...right[index]]);
    assert.ok(distinct.size >= DATA, `stripe ${index} has only ${distinct.size} survivor indices`);
    assert.ok(left[index].length < DATA, `jessica warmed stripe ${index}`);
    assert.ok(right[index].length < DATA, `james warmed stripe ${index}`);
  }
  assert.equal(await jessica(hash), undefined, 'jessica holds a complete copy');
  assert.equal(await james(hash), undefined, 'james holds a complete copy');
  return { jessica: left, james: right };
}

export interface Placement {
  stripes: Stripe[];
  survivors: Awaited<ReturnType<typeof coldSurvivors>>;
}

type LogRow = Record<string, unknown>;

export function requirePlacement(
  { stripes, survivors }: Placement,
  matthew: number[][],
  fields: LogRow[],
  contentId: string,
  holders: { jessica: string; james: string }
): void {
  const rows = fields.filter(row => row.content_id === contentId);
  let assigned = 0;
  for (const { index, shards } of stripes) {
    const all = new Set([
      ...matthew[index],
      ...survivors.jessica[index],
      ...survivors.james[index],
    ]);
    assert.equal(all.size, TOTAL, `stripe ${index} incomplete household placement`);
    for (const name of ['jessica', 'james'] as const) {
      for (const position of survivors[name][index]) {
        assigned++;
        assert.ok(
          rows.some(
            row =>
              row.message === 'Shard distributed' &&
              row.peer === holders[name] &&
              row.stripe_index === index &&
              row.shard_index === position &&
              row.shard_cid === shards[position].cid &&
              (row.transport === 'libp2p' || row.transport === 'iroh')
          ),
          `missing acknowledgement for ${name} stripe ${index} shard ${position}`
        );
      }
    }
  }
  assert.ok(
    rows.some(
      row => row.message === 'Shard distribution complete' && Number(row.shards) >= assigned
    ),
    'distribution has not completed for all survivor placements'
  );
}

export interface TransferSource {
  peerId: string;
  irohNodeId?: string;
}

/** The dialed endpoint identifies the iroh sender. In iroh-only mode the
 * book can retain a libp2p routing label even when status exposes only the node ID. */
export function receivedFrom(row: LogRow, source: TransferSource): boolean {
  if (
    row.message !== 'share-blob received' ||
    !source.peerId ||
    typeof row.source_peer !== 'string' ||
    !row.source_peer
  )
    return false;
  if (row.transport === 'libp2p') return row.source_peer === source.peerId;
  if (row.transport !== 'iroh' || !source.irohNodeId || row.source_node !== source.irohNodeId)
    return false;
  return source.peerId === source.irohNodeId || row.source_peer === source.peerId;
}

export function transferEvidence(
  { stripes, survivors }: Placement,
  fields: LogRow[],
  source: TransferSource
) {
  return stripes.map(({ index, shards }) => {
    const missing = survivors.james[index].filter(i => !survivors.jessica[index].includes(i));
    const sourceLine = fields.find(
      row => receivedFrom(row, source) && missing.some(i => row.blob_cid === shards[i].cid)
    );
    assert.ok(sourceLine, `stripe ${index} lacks verified transfer from James of a missing shard`);
    return { stripe: index, sourceLine };
  });
}

// This clock belongs to the owned 68 MiB concurrent drill alone.
export async function concurrentHouseholdRead(
  hash: string,
  request: (signal: AbortSignal) => Promise<Response> | Response
) {
  const started = performance.now();
  const limitMs = 60_000;
  const signal = AbortSignal.timeout(limitMs);
  const read = async () => {
    let response = await request(signal);
    const firstStatus = response.status;
    const firstResponseMs = performance.now() - started;
    let retryDelayMs = 0;
    if (firstStatus === 503) {
      const body = (await response.json()) as { status?: string; blobCid?: string };
      assert.equal(body.status, 'syncing');
      assert.equal(body.blobCid, hash);
      const retry = response.headers.get('retry-after') ?? '';
      assert.match(retry, /^[1-9]\d*$/);
      retryDelayMs = Number(retry) * 1000;
      assert.ok(performance.now() - started + retryDelayMs < limitMs, 'retry outside trial budget');
      await delay(retryDelayMs, undefined, { signal });
      response = await request(signal);
    }
    assert.equal(response.status, 200, 'reader needs a complete response');
    const bytes = new Uint8Array(await response.arrayBuffer());
    const receivedMs = performance.now() - started;
    assert.equal(mintByteCid(bytes), hash, 'reader received different bytes');
    const verifiedMs = performance.now() - started;
    assert.ok(verifiedMs <= limitMs, 'verification exceeded the shared household budget');
    return {
      firstStatus,
      firstResponseMs,
      retryDelayMs,
      receivedMs,
      verifiedMs,
      bytes: bytes.length,
    };
  };

  // Wait for both clients before fault cleanup can restart the publisher.
  const results = await Promise.allSettled([read(), read()]);
  return results.map(result => {
    if (result.status === 'rejected') throw result.reason;
    return result.value;
  });
}

// One receiver log is ordered. A completion alone can be a miss, and two
// successful transfers in one read window can still be strictly sequential.
function verifiedRaces(fields: LogRow[], units: Set<string>, source: TransferSource) {
  const active = new Map<string, { background: boolean; start: number; verified?: number }>();
  const finished: {
    cid: string;
    background: boolean;
    start: number;
    verified: number;
    end: number;
  }[] = [];
  for (const [index, row] of fields.entries()) {
    const cid = String(row.shard_cid ?? row.blob_cid);
    if (!units.has(cid)) continue;
    if (row.message === 'admitted unit race' && typeof row.background === 'boolean') {
      assert.ok(!active.has(cid), 'ambiguous concurrent admission for one unit');
      active.set(cid, { background: row.background, start: index });
      continue;
    }
    const race = active.get(cid);
    if (!race) continue;
    if (receivedFrom(row, source)) race.verified ??= index;
    if (row.message !== 'unit race completed' || row.background !== race.background) continue;
    active.delete(cid);
    if (race.verified !== undefined) {
      finished.push({ cid, ...race, verified: race.verified, end: index });
    }
  }
  return finished;
}

export function verifiedOverlap(
  fields: LogRow[],
  units: Set<string>,
  source: TransferSource,
  paths?: ReturnType<typeof pathEvidence>
) {
  const finished = verifiedRaces(fields, units, source).flatMap(race => {
    if (!paths) return [{ ...race, from: race.start, to: race.verified }];
    const receipt = fields[race.verified];
    const path = paths.attempts
      .filter(
        p =>
          p.cid === race.cid &&
          p.peer === receipt.source_peer &&
          p.transport === receipt.transport &&
          p.start > race.start &&
          p.end < race.verified
      )
      .at(-1);
    return path && paths.served.includes(race.cid)
      ? [{ ...race, from: path.start, to: path.end }]
      : [];
  });
  for (const repair of finished.filter(r => r.background)) {
    const read = finished.find(
      r => !r.background && r.cid !== repair.cid && r.from < repair.to && repair.from < r.to
    );
    if (read) return { repair, read };
  }
  return undefined;
}

/** Local device samples include unrelated active bytes. Count every unit
 * admitted during the observed window, including failed races. */
export function recoveryPeaks(fields: LogRow[]) {
  const open = new Set<string>();
  let bytes = 0;
  let races = 0;
  for (const row of fields) {
    if (typeof row.shard_cid !== 'string') continue;
    if (row.message === 'unit race completed') open.delete(row.shard_cid);
    if (row.message !== 'admitted unit race') continue;
    assert.ok(!open.has(row.shard_cid), 'duplicate outstanding unit');
    open.add(row.shard_cid);
    races = Math.max(races, open.size);
    const sample = Number(row.active_bytes);
    assert.ok(Number.isSafeInteger(sample) && sample > 0, 'missing device byte sample');
    bytes = Math.max(bytes, sample);
  }
  return { races, bytes };
}

// Count local path waiters separately from logical race admissions. The
// sender log also catches a reply that outlived its cancelled local waiter.
export function pathEvidence(fields: LogRow[], sender: LogRow[], units: Set<string>) {
  const active = new Map<string, { transport: string; start: number }>();
  const attempts: { cid: string; peer: string; transport: string; start: number; end: number }[] =
    [];
  let peak = 0;
  for (const [index, row] of fields.entries()) {
    const cid = String(row.blob_cid);
    if (!units.has(cid)) continue;
    if (row.message !== 'blob path started' && row.message !== 'blob path finished') continue;
    const { source_peer: peer, transport } = row;
    assert.ok(typeof peer === 'string' && peer);
    assert.ok(transport === 'libp2p' || transport === 'iroh');
    const key = `${peer}/${cid}`;
    if (row.message === 'blob path started') {
      assert.ok(!active.has(key), `parallel paths to one holder for ${cid}`);
      active.set(key, { transport, start: index });
      peak = Math.max(peak, active.size);
    } else {
      const path = active.get(key);
      assert.ok(path?.transport === transport, `unmatched path finish for ${cid}`);
      attempts.push({ cid, peer, ...path, end: index });
      active.delete(key);
    }
  }
  assert.equal(active.size, 0, 'path still active after both clients finished');
  const served = sender
    .filter(row => row.message === 'Serving shard' && units.has(String(row.cid)))
    .map(row => String(row.cid));
  assert.equal(new Set(served).size, served.length, 'James served a shard more than once');
  for (const cid of served) {
    assert.ok(
      attempts.some(path => path.cid === cid),
      `no path witness for ${cid}`
    );
  }
  return { attempts, served, peak };
}
