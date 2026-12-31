/**
 * Acceptance glue for the cold RS source-loss station in
 * features/resilience/peer-byteplane-reconstruction.feature.
 *
 * This station has a deliberately narrow read contract:
 *
 *   - placement inventory is local-only `HEAD /shard/{hash}`;
 *   - the first `GET /blob/{hash}` happens only after the ingest holder is
 *     stopped, so inventory cannot heal the fixture it is measuring;
 *   - the request goes to a surviving storage peer directly, never through a
 *     doorway;
 *   - placement must be real: the source must report the existing
 *     distribute_shards acknowledgement and delivery peers must already carry
 *     live custody eligibility. Seeded shard-manifest rows are not evidence.
 *
 * These process faults require a live owned mesh with remote custody
 * bindings. A missing binding is a named precondition
 * failure before the 68 MiB PUT or any process fault.
 */

import { strict as assert } from 'node:assert';
import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process';
import { randomFillSync, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { readFile } from 'node:fs/promises';
import { stripVTControlCharacters } from 'node:util';

import { After, Before, Given, Then, When } from '@cucumber/cucumber';

import { authorDeclare, servedHead } from '../../src/framework/dataplane/carried-election.js';
import {
  householdMeshDir,
  loadHouseholdMeshFixture,
  requireFixtureStoragePeer,
  type HouseholdMeshFixture,
} from '../../src/framework/fixtures/household-mesh.js';
import {
  findSinglePidByArgv,
  processAlive,
  storagePeerArgvMatch,
} from '../../src/framework/fixtures/process-control.js';
import { destructiveAllowed } from '../../src/framework/fixtures/substrate-scope.js';
import { E2EWorld } from '../../src/framework/world.js';
import { meshControl } from '../dataplane/epr-app-deliverability.helpers.js';

import { artifact, byteAddress, type OversizedArtifact } from './oversized-blob-ingest.steps.js';
import {
  coldSurvivors,
  concurrentHouseholdRead,
  fixtureStripes,
  inventory,
  missingPlacementPeers,
  requirePlacement,
  transferEvidence,
  verifiedOverlap,
  recoveryPeaks,
  pathEvidence,
  type ManifestWire,
  type Placement,
  type TransferSource,
} from './rs-source-loss.helpers.js';

import type { PeerStatusView } from '@elohim/storage-client';

const HOUSEHOLD_PEERS = ['matthew', 'jessica', 'james'] as const;
type HouseholdPeerName = (typeof HOUSEHOLD_PEERS)[number];
const INGEST_PEER: HouseholdPeerName = 'matthew';
const SURVIVORS: readonly HouseholdPeerName[] = ['jessica', 'james'];
// The existing owned-mesh directory is shared intentionally for its exclusive fault lock.

const MESH_LOCK = householdMeshDir();

interface DeliveryPeerWire {
  peerId?: string;
  commitments?: unknown;
}

interface DrillState {
  lock?: ChildProcessWithoutNullStreams;
  placement?: Placement;
  sourceDown: boolean;
  jamesDown?: boolean;
  contentId?: string;
  mixedProfile?: boolean;
  adoptionId?: string;
  beforeAdoption?: string;
  beforeServing?: string;
  transferLog?: string;
  reconstructedBy?: HouseholdPeerName;
  reconstructedHash?: string;
  clients?: Awaited<ReturnType<typeof concurrentHouseholdRead>>;
  cleanup?: () => Promise<void>;
}

const states = new WeakMap<E2EWorld, DrillState>();

After(
  {
    tags: '@rs-adoption or @rs-source-loss or @rs-concurrent or @rs-insufficient or @whole-peer-repair',
    timeout: 360_000,
  },
  async function (this: E2EWorld) {
    // Cucumber must see restoration failures; world.runCleanup intentionally
    // swallows callback errors and cannot certify a process-fault drill.
    await states.get(this)?.cleanup?.();
  }
);

export function logFields(log: string): Record<string, unknown>[] {
  return log.split(/\r?\n/).flatMap(line => {
    try {
      const record = JSON.parse(stripVTControlCharacters(line)) as {
        fields?: Record<string, unknown>;
      };
      return record.fields && typeof record.fields === 'object' ? [record.fields] : [];
    } catch {
      return [];
    }
  });
}

function stateFor(world: E2EWorld): DrillState {
  let state = states.get(world);
  if (!state) {
    state = { sourceDown: false };
    states.set(world, state);
  }
  return state;
}

function fixture(): HouseholdMeshFixture {
  return loadHouseholdMeshFixture();
}

export function peerUrl(name: HouseholdPeerName): string {
  return requireFixtureStoragePeer(fixture(), name).url;
}

export function peerLogPath(name: HouseholdPeerName): string {
  const peer = requireFixtureStoragePeer(fixture(), name) as { logPath?: string };
  assert.ok(peer.logPath, `${name} has no owned log path for P2P source evidence`);
  return peer.logPath;
}

async function jsonAt<T>(url: string, path: string): Promise<T> {
  const response = await fetch(`${url}${path}`, { signal: AbortSignal.timeout(10_000) });
  const text = await response.text();
  assert.equal(
    response.status,
    200,
    `GET ${url}${path} → ${response.status}: ${text.slice(0, 400)}`
  );
  return JSON.parse(text) as T;
}

async function headShard(url: string, hash: string): Promise<number | undefined> {
  const response = await fetch(`${url}/shard/${encodeURIComponent(hash)}`, {
    method: 'HEAD',
    redirect: 'error',
    signal: AbortSignal.timeout(10_000),
  });
  if (response.status === 404) return undefined;
  assert.equal(response.status, 200, `HEAD ${url}/shard/${hash} → ${response.status}`);
  const length = response.headers.get('content-length');
  const size = Number(length);
  assert.ok(
    length !== null && Number.isSafeInteger(size),
    `HEAD /shard/${hash} omitted Content-Length`
  );
  return size;
}

async function directBlob(url: string, hash: string): Promise<Uint8Array> {
  const response = await fetch(`${url}/blob/${encodeURIComponent(hash)}`, {
    redirect: 'error',
    signal: AbortSignal.timeout(240_000),
  });
  const bytes = new Uint8Array(await response.arrayBuffer());
  assert.equal(response.status, 200, `GET ${url}/blob/${hash} → ${response.status}`);
  return bytes;
}

const runSpecificArtifacts = new WeakSet<OversizedArtifact>();

function makeRunSpecific(art: OversizedArtifact): void {
  if (runSpecificArtifacts.has(art)) return;
  // Fresh input throughout, including the tail stripe, prevents earlier runs
  // from supplying any of the shard CIDs used as transfer witnesses.
  randomFillSync(art.bytes);
  art.hash = byteAddress(art.bytes);
  runSpecificArtifacts.add(art);
}

Given(
  'the artifact is unique to this run and its original content hash is recorded',
  function (this: E2EWorld) {
    makeRunSpecific(artifact(this));
  }
);

async function restoreStopped(state: DrillState): Promise<void> {
  const names: HouseholdPeerName[] = [];
  if (state.jamesDown) names.push('james');
  if (state.sourceDown) names.push(INGEST_PEER);
  if (names.length === 0) return;
  await meshControl('storage-restart', ...names);
  state.sourceDown = false;
  state.jamesDown = false;
}

export async function assertStopped(name: HouseholdPeerName): Promise<void> {
  const url = peerUrl(name);
  const response = await fetch(`${url}/health`, {
    signal: AbortSignal.timeout(2_000),
  }).catch(() => undefined);
  assert.ok(
    !response && !findSinglePidByArgv(storagePeerArgvMatch(new URL(url).port)),
    `${name} still answers or has a running storage process`
  );
}

async function lockOwnedMesh(world: E2EWorld): Promise<void> {
  const state = stateFor(world);
  const owned = fixture();
  assert.equal(
    owned.processControl,
    true,
    `NEEDS_OWNED_SUBSTRATE: RS source-loss requires processControl=true; ` +
      `${owned.processControlReason ?? 'the fixture does not own local storage processes'}`
  );
  for (const name of HOUSEHOLD_PEERS) {
    const peer = requireFixtureStoragePeer(owned, name);
    assert.ok(peer.url, `fixture has no direct storage URL for ${name}`);
  }

  const lockPath = `${MESH_LOCK}/a2o.lock`;
  const child = spawn(
    '/usr/bin/flock',
    ['-n', lockPath, '/bin/bash', '-c', 'echo locked; read -r _'],
    { stdio: 'pipe' }
  );
  const granted = await Promise.race([
    once(child.stdout, 'data').then(([chunk]) => String(chunk).includes('locked')),
    once(child, 'exit').then(() => false),
  ]);
  assert.ok(granted, `NEEDS_OWNED_SUBSTRATE: ${lockPath} is already held by another drill`);
  state.lock = child;

  state.cleanup = async () => {
    try {
      await restoreStopped(state);
      await Promise.all(
        HOUSEHOLD_PEERS.map(async name => {
          const response = await fetch(`${peerUrl(name)}/health`, {
            signal: AbortSignal.timeout(10_000),
          });
          assert.ok(response.ok, `cleanup did not restore ${name} health: ${response.status}`);
        })
      );
    } finally {
      child.stdin.end('\n');
      if (child.exitCode === null && child.signalCode === null) {
        let timer: ReturnType<typeof setTimeout> | undefined;
        try {
          await Promise.race([
            once(child, 'exit'),
            new Promise((_, reject) => {
              timer = setTimeout(() => {
                child.kill('SIGKILL');
                reject(new Error('Mesh lock holder did not exit'));
              }, 5000);
              timer.unref();
            }),
          ]);
        } finally {
          clearTimeout(timer);
        }
      }
    }
  };
}

Before({ tags: '@rs-adoption' }, function (this: E2EWorld) {
  stateFor(this).mixedProfile = true;
});

// This is a named fixture, not a policy parser. Start from the household's
// peer-policy.toml and append the stanza below to separate copies. Select
// each with ELOHIM_STORAGE_PEER_POLICY_PATH via the storage-restart overlay.
// Enable RUST_LOG=info,recovery::transport=debug on Jessica for race evidence.
async function requireMixedProfile(world: E2EWorld) {
  const base = await readFile(`${householdMeshDir()}/peer-policy.toml`, 'utf8');
  for (const name of ['james', 'jessica'] as const) {
    const pid = findSinglePidByArgv(storagePeerArgvMatch(new URL(peerUrl(name)).port));
    assert.ok(pid && processAlive(pid), `no unique ${name} storage process`);
    const env = (await readFile(`/proc/${pid}/environ`, 'utf8')).split('\0');
    const key = 'ELOHIM_STORAGE_PEER_POLICY_PATH=';
    const path = env.find(entry => entry.startsWith(key))?.slice(key.length);
    const rate = (name === 'james' ? 4 : 32) * 1024 * 1024;
    const reservoir = `[reservoir]
recovery_slots = 2
inflight_bytes = 8388608
upload_bytes_per_second = ${rate}`;
    assert.ok(
      path && (await readFile(path, 'utf8')).trim() === `${base.trim()}\n\n${reservoir}`,
      `Expected the household policy for ${name} with a blank line followed by\n${reservoir}`
    );
    if (name === 'jessica') {
      assert.ok(env.includes('HEAL_ON_READ_BUDGET_MS=15000'), 'set the household 15s read budget');
    }
    world.attach(JSON.stringify({ name, reservoir }), 'application/json');
  }
}

Given(
  'the harness holds the exclusive drill lock on its owned household mesh',
  async function (this: E2EWorld) {
    await lockOwnedMesh(this);
    if (stateFor(this).mixedProfile) await requireMixedProfile(this);
  }
);

async function waitForPlacementProjection(): Promise<void> {
  const url = peerUrl(INGEST_PEER);
  const pid = findSinglePidByArgv(storagePeerArgvMatch(new URL(url).port));
  assert.ok(pid && processAlive(pid), 'Matthew has no uniquely owned storage process');
  const env = (await readFile(`/proc/${pid}/environ`, 'utf8')).split('\0');
  // Match distribute_shards and peer_status_fanout in this owned process.
  const seconds = (key: string, fallback: number) => {
    const value = env.find(item => item.startsWith(`${key}=`))?.split('=')[1];
    return value && /^-?\d+$/.test(value) ? Number(value) : fallback;
  };
  const stale = seconds('PEER_STATUS_STALENESS_SECS', 900);
  const fanout = seconds('PEER_STATUS_FANOUT_SECS', 300);
  const required = HOUSEHOLD_PEERS.map(holderIdentity);
  // Allow a refresh after restart. This is setup time, outside the read budget.
  const deadline = Date.now() + (fanout > 0 ? Math.min(fanout + 45, 345) * 1000 : 0);
  for (;;) {
    const projected = await jsonAt<PeerStatusView[]>(url, '/api/v1/peer-statuses');
    const missing = missingPlacementPeers(projected, required, stale);
    if (!missing.length) return;
    if (Date.now() >= deadline) {
      const names = HOUSEHOLD_PEERS.filter(name => missing.includes(holderIdentity(name)));
      throw new Error(
        `NEEDS_ELIGIBLE_REMOTE_CUSTODY: Matthew lacks fresh accepting peer status for ${names.join(', ')} before ingest`
      );
    }
    await new Promise(resolve => setTimeout(resolve, 5000));
  }
}

Given(
  'Jessica and James have active commons consent commitments and are eligible for public-artifact placement',
  { timeout: 420_000 },
  async function (this: E2EWorld): Promise<void> {
    await waitForPlacementProjection();
    const peers = await jsonAt<DeliveryPeerWire[]>(peerUrl(INGEST_PEER), '/api/v1/peers/delivery');
    const status = await jsonAt<Record<string, unknown>>(peerUrl(INGEST_PEER), '/p2p/status');
    const selfPeerId = String(status['peerId'] ?? '');
    const remote = peers.filter(peer => {
      const commitments = Array.isArray(peer.commitments) ? peer.commitments : [];
      return (
        typeof peer.peerId === 'string' &&
        peer.peerId.length > 0 &&
        peer.peerId !== selfPeerId &&
        commitments.includes('commons')
      );
    });
    const connectedPeers = Number(status['connectedPeers'] ?? 0);
    if (!selfPeerId || remote.length < 2 || connectedPeers < 2) {
      throw new Error(
        `NEEDS_ELIGIBLE_REMOTE_CUSTODY: delivery peers=${JSON.stringify(peers)}, ` +
          `selfPeerId=${selfPeerId || 'missing'}, eligibleRemote=${remote.length}, ` +
          `connectedPeers=${connectedPeers}. ` +
          'Refusing the 68 MiB ingest before placement or fault injection.'
      );
    }
    for (const name of SURVIVORS) {
      const survivor = await jsonAt<{ peerId: string }>(peerUrl(name), '/p2p/status');
      assert.ok(
        remote.some(peer => peer.peerId === survivor.peerId),
        `NEEDS_ELIGIBLE_REMOTE_CUSTODY: ${name} has no eligible delivery row`
      );
      const pid = findSinglePidByArgv(storagePeerArgvMatch(new URL(peerUrl(name)).port));
      assert.ok(pid && processAlive(pid), `${name} has no uniquely owned storage process`);
      const env = await readFile(`/proc/${pid}/environ`, 'utf8');
      const filter =
        env
          .split('\0')
          .find(value => value.startsWith('RUST_LOG='))
          ?.slice(9) ?? '';
      assert.ok(
        /(?:^|,)\s*recovery::transport=(?:debug|trace)\s*(?:,|$)/.test(filter),
        `NEEDS_BYTEPLANE_SOURCE_OBSERVABILITY: ${name} must enable recovery::transport=debug before ingest; verified transfer receipts are DEBUG events`
      );
    }
  }
);

When(
  'the harness sends the artifact to Matthew by PUT under its recorded content hash',
  { timeout: 300_000 },
  async function (this: E2EWorld): Promise<void> {
    assert.ok(
      destructiveAllowed(),
      'NEEDS_OWNED_SUBSTRATE: A2O_ALLOW_DESTRUCTIVE=1 is required before the 68 MiB PUT'
    );
    const art = artifact(this);
    makeRunSpecific(art);
    const state = stateFor(this);
    if (state.mixedProfile) state.adoptionId = await prepareDescription();
    const response = await fetch(`${peerUrl(INGEST_PEER)}/blob/${art.hash}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/octet-stream' },
      body: art.bytes,
      redirect: 'error',
      signal: AbortSignal.timeout(240_000),
    });
    art.putStatus = response.status;
    art.putBody = (await response.text()).slice(0, 400);
  }
);

When(
  'the harness publishes a content record to Matthew naming this artifact to request peer custody',
  { timeout: 60_000 },
  async function (this: E2EWorld): Promise<void> {
    const art = artifact(this);
    const id = `e2e-rs-cold-${Date.now()}-${randomUUID().slice(0, 8)}`;
    const response = await fetch(`${peerUrl(INGEST_PEER)}/db/content`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({
        id,
        contentType: 'narrative',
        contentFormat: 'external',
        reach: 'commons',
        title: id,
        blobCid: art.hash,
        contentBody: `RS source-loss acceptance fixture ${id}`,
      }),
      signal: AbortSignal.timeout(30_000),
    });
    const text = await response.text();
    assert.ok(
      response.status === 200 || response.status === 201,
      `POST ${peerUrl(INGEST_PEER)}/db/content → ${response.status}: ${text.slice(0, 400)}`
    );
    stateFor(this).contentId = id;
  }
);

function localHead(peer: HouseholdPeerName) {
  const url = peerUrl(peer);
  return async (cid: string) => headShard(url, cid);
}

function holderIdentity(name: HouseholdPeerName): string {
  const holder = requireFixtureStoragePeer(fixture(), name).agentPubKey;
  assert.ok(holder, `${name} lacks its custody agent identity in the owned fixture`);
  return holder;
}

async function readPlacement(art: OversizedArtifact, contentId: string): Promise<Placement> {
  const manifest = await jsonAt<ManifestWire>(
    peerUrl(INGEST_PEER),
    `/manifest/${encodeURIComponent(art.hash)}`
  );
  const stripes = fixtureStripes(manifest, art.hash, art.bytes.length);
  const matthew = await inventory(stripes, INGEST_PEER, localHead(INGEST_PEER));
  const survivors = await coldSurvivors(
    stripes,
    art.hash,
    localHead('jessica'),
    localHead('james')
  );
  const placement = { stripes, survivors };
  const fields = logFields(await readFile(peerLogPath(INGEST_PEER), 'utf8'));
  requirePlacement(placement, matthew, fields, contentId, {
    jessica: holderIdentity('jessica'),
    james: holderIdentity('james'),
  });
  return placement;
}

Then(
  "Matthew logs each survivor's shard acknowledgements and local-only checks find all seven indices of every stripe across the household",
  { timeout: 240_000 },
  async function (this: E2EWorld): Promise<void> {
    const art = artifact(this);
    const contentId = stateFor(this).contentId;
    assert.ok(contentId, 'content creation/distribution trigger did not run');
    const deadline = Date.now() + 180_000;
    let last: string | undefined;
    while (Date.now() < deadline) {
      try {
        stateFor(this).placement = await readPlacement(art, contentId);
        return;
      } catch (error) {
        last = String(error);
      }
      await new Promise(resolve => setTimeout(resolve, 3_000));
    }
    throw new Error(
      `NEEDS_ELIGIBLE_REMOTE_CUSTODY: placement never became fault-safe; ${last ?? 'no observation'}. ` +
        'No storage process was stopped.'
    );
  }
);

/** Both source-loss drills register cleanup before the process can disappear. */
export async function stopOwnedSource(world: E2EWorld, name: 'matthew' | 'james'): Promise<void> {
  const state = stateFor(world);
  assert.ok(
    state.lock && state.cleanup && destructiveAllowed(),
    'An owned fault lock and destructive scope are required'
  );
  if (name === 'james') {
    assert.ok(state.sourceDown);
    await assertStopped(INGEST_PEER);
  }
  const pid = findSinglePidByArgv(storagePeerArgvMatch(new URL(peerUrl(name)).port));
  assert.ok(pid && processAlive(pid), `No unique live storage process for ${name}`);
  if (name === 'james') state.jamesDown = true;
  else state.sourceDown = true;
  await meshControl('storage-stop', name);
  assert.ok(!processAlive(pid), `${name} is still running`);
  await assertStopped(name);
}

When(
  'the harness stops Matthew after placement is proven',
  { timeout: 180_000 },
  async function (this: E2EWorld): Promise<void> {
    assert.ok(
      stateFor(this).placement,
      'placement precondition was not proven; refusing to fault the mesh'
    );
    await stopOwnedSource(this, INGEST_PEER);
  }
);

Then(
  'local-only checks show Jessica and James hold at least four distinct indices together in every stripe, fewer than four each and no complete copy',
  function (this: E2EWorld) {
    assert.ok(
      stateFor(this).placement,
      'No acknowledged, size-checked survivor placement was observed'
    );
  }
);

When(
  'the harness restores Matthew after the recovery drill',
  { timeout: 320_000 },
  async function (this: E2EWorld) {
    const state = stateFor(this);
    assert.ok(state.sourceDown, 'Matthew was not stopped by this drill');
    await restoreStopped(state);
  }
);

Then(
  'all three storage peers respond successfully to their storage health checks',
  async function () {
    for (const name of HOUSEHOLD_PEERS) {
      const response = await fetch(`${peerUrl(name)}/health`, {
        signal: AbortSignal.timeout(10_000),
      });
      assert.ok(response.ok, `${name} is not healthy after restoration: ${response.status}`);
    }
  }
);

async function readAfterLoss(this: E2EWorld, concurrent: boolean): Promise<void> {
  const state = stateFor(this);
  const art = artifact(this);
  assert.ok(state.placement, 'no RS placement witness was recorded');
  const target = 'jessica';
  const cold = await coldSurvivors(
    state.placement.stripes,
    art.hash,
    localHead(target),
    localHead('james')
  );
  assert.deepEqual(cold, state.placement.survivors, 'survivor inventory changed after placement');
  const before = state.beforeAdoption ?? (await readFile(peerLogPath(target), 'utf8'));
  if (state.beforeAdoption !== undefined) {
    const current = await readFile(peerLogPath(target), 'utf8');
    const units = new Set(
      state.placement.stripes.flatMap(stripe => stripe.shards.map(shard => shard.cid))
    );
    assert.ok(
      !logFields(current.slice(before.length)).some(
        row => row.message === 'share-blob received' && units.has(String(row.blob_cid))
      ),
      'a shard arrived before the clients started'
    );
  }
  if (concurrent) {
    state.clients = await concurrentHouseholdRead(art.hash, async signal =>
      fetch(`${peerUrl(target)}/blob/${encodeURIComponent(art.hash)}`, {
        redirect: 'error',
        signal,
      })
    );
  } else {
    state.reconstructedHash = byteAddress(await directBlob(peerUrl(target), art.hash));
  }
  const after = await readFile(peerLogPath(target), 'utf8');
  assert.ok(
    after.startsWith(before),
    'Receiver log rotated during the read; source evidence is incomplete'
  );
  state.transferLog = after.slice(before.length);
  const sourceStillDown = await fetch(`${peerUrl(INGEST_PEER)}/health`, {
    signal: AbortSignal.timeout(2_000),
  }).catch(() => undefined);
  assert.ok(
    !sourceStillDown &&
      !findSinglePidByArgv(storagePeerArgvMatch(new URL(peerUrl(INGEST_PEER)).port)),
    'the ingest peer came back during the direct reconstruction; source loss was not observed'
  );
  state.reconstructedBy = target;
}

When(
  "with Matthew stopped the harness repeats both survivors' local-only checks immediately before the client requests the artifact directly from Jessica",
  { timeout: 300_000 },
  async function (this: E2EWorld): Promise<void> {
    await readAfterLoss.call(this, false);
  }
);

When(
  "with Matthew stopped the harness repeats both survivors' local-only checks immediately before two clients request the artifact together from Jessica",
  { timeout: 300_000 },
  async function (this: E2EWorld): Promise<void> {
    await readAfterLoss.call(this, true);
  }
);

// Establish an empty description before placement. A first publication can
// arrive via projection reconciliation alone. Updating this known head
// exercises the same notarized blob pointer change as a release.
async function prepareDescription() {
  const id = `e2e-rs-adopt-${randomUUID()}`;
  const anchor = await authorDeclare({
    storageUrl: peerUrl('james'),
    agent: holderIdentity('james'),
    id,
    body: 'Waiting for the household artifact',
    ensureLocalRoot: true,
  });
  const deadline = Date.now() + 150_000;
  while (Date.now() < deadline) {
    if ((await servedHead(peerUrl('jessica'), id)) === anchor) return id;
    await new Promise(resolve => setTimeout(resolve, 500));
  }
  assert.fail('Jessica did not receive the initial description');
}

When(
  'James publishes a second description naming the artifact and Jessica starts fetching its missing shards in the background',
  { timeout: 260_000 },
  async function (this: E2EWorld) {
    const state = stateFor(this);
    assert.ok(state.placement && state.sourceDown);
    const units = new Set(
      state.placement.stripes.flatMap(stripe => stripe.shards.map(shard => shard.cid))
    );
    const path = peerLogPath('jessica');
    const before = await readFile(path, 'utf8');
    state.beforeAdoption = before;
    state.beforeServing = await readFile(peerLogPath('james'), 'utf8');
    assert.ok(state.adoptionId);
    const blobCid = artifact(this).hash;
    const revision = await fetch(`${peerUrl('james')}/db/content/${state.adoptionId}`, {
      method: 'PATCH',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ contentBody: 'Household artifact', reach: 'commons', blobCid }),
      signal: AbortSignal.timeout(30_000),
    });
    assert.ok(revision.ok, `James could not publish the artifact: ${revision.status}`);
    const row = (await revision.json()) as { blobCid?: string; dhtAnchorHash?: string };
    assert.ok(row.dhtAnchorHash && row.blobCid === blobCid);
    const deadline = Date.now() + 150_000;
    while (Date.now() < deadline) {
      const log = await readFile(path, 'utf8');
      assert.ok(log.startsWith(before), 'receiver log rotated during adoption');
      if (
        logFields(log.slice(before.length)).some(
          row =>
            row.message === 'admitted unit race' &&
            row.background === true &&
            units.has(String(row.shard_cid))
        )
      )
        return;
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    assert.fail('Jessica did not admit a background repair for this artifact');
  }
);

When(
  'the harness rechecks both local inventories and starts both clients before Jessica receives any new shard',
  { timeout: 120_000 },
  async function (this: E2EWorld) {
    await readAfterLoss.call(this, true);
  }
);

Then(
  'Jessica starts a reader transfer and a background transfer before either verifies and checks both distinct shards from James within her device limits',
  { timeout: 45_000 },
  async function (this: E2EWorld) {
    const state = stateFor(this);
    assert.ok(
      state.placement && state.transferLog && state.adoptionId && state.beforeAdoption !== undefined
    );
    const fields = logFields(state.transferLog);
    const units = new Set(
      state.placement.stripes.flatMap(stripe => stripe.shards.map(shard => shard.cid))
    );
    const james = await jsonAt<TransferSource>(peerUrl('james'), '/p2p/status');
    const peaks = recoveryPeaks(fields);
    assert.ok(
      peaks.races === 2 && peaks.bytes <= 8 * 1024 * 1024,
      'expected two concurrent recovery slots within 8 MiB'
    );
    const sender = await readFile(peerLogPath('james'), 'utf8');
    const before = state.beforeServing;
    assert.ok(before !== undefined && sender.startsWith(before), 'holder log rotated');
    const paths = pathEvidence(fields, logFields(sender.slice(before.length)), units);
    const overlap = verifiedOverlap(fields, units, james, paths);
    this.attach(JSON.stringify({ overlap, peaks, paths }), 'application/json');
    assert.equal(paths.peak, 2, 'expected two active paths across the admitted races');
    assert.ok(overlap, 'no overlapping verified paths from James');
  }
);

Then(
  'Jessica finishes repairing the bytes for the second description',
  { timeout: 45000 },
  async function (this: E2EWorld) {
    const state = stateFor(this);
    assert.ok(state.adoptionId && state.beforeAdoption !== undefined);
    const hash = artifact(this).hash;
    const end = Date.now() + 30_000;
    while (Date.now() < end) {
      const log = await readFile(peerLogPath('jessica'), 'utf8');
      assert.ok(log.startsWith(state.beforeAdoption), 'receiver log rotated');
      const proof = logFields(log.slice(state.beforeAdoption.length)).find(
        row =>
          row.doc_id === 'head-adoption:' + state.adoptionId &&
          row.hash === hash &&
          String(row.message).startsWith('bytes-heal/Q4:') &&
          String(row.message).includes('serve path warm')
      );
      if (proof) {
        this.attach(JSON.stringify({ proof }), 'application/json');
        return;
      }
      await new Promise(resolve => setTimeout(resolve, 500));
    }
    assert.fail('no completed adoption repair for the second description');
  }
);

Then(
  'both clients verify the original hash within 60 seconds total with at most one delayed retry each',
  function (this: E2EWorld) {
    assert.equal(stateFor(this).clients?.length, 2);
  }
);

Then(
  'the harness records how many background searches for these shards Jessica logged as finished during the reads',
  function (this: E2EWorld) {
    const state = stateFor(this);
    assert.ok(state.clients && state.transferLog && state.placement);
    const art = artifact(this);
    const units = new Set(
      state.placement.stripes.flatMap(stripe => stripe.shards.map(shard => shard.cid))
    );
    const fields = logFields(state.transferLog);
    const races = fields.filter(
      row => row.message === 'unit race completed' && units.has(String(row.shard_cid))
    );
    const received = fields.filter(
      row => row.message === 'share-blob received' && units.has(String(row.blob_cid))
    );
    const admissions = fields.filter(
      row => row.message === 'admitted unit race' && units.has(String(row.shard_cid))
    );
    assert.ok(races.length > 0, 'missing recovery timing evidence');
    assert.ok(admissions.length > 0, 'missing recovery admission evidence');
    const peakBytes = Math.max(...admissions.map(row => Number(row.active_bytes)));
    assert.ok(Number.isSafeInteger(peakBytes) && peakBytes > 0);
    const distinctUnits = new Set(received.map(row => row.blob_cid)).size;
    this.attach(
      JSON.stringify({
        artifactHash: art.hash,
        clients: state.clients,
        backgroundRacesCompletedInWindow: races.filter(row => row.background === true).length,
        races,
        transfers: received.length,
        distinctUnits,
        repeatedTransfers: received.length - distinctUnits,
        peakBytes,
        admissions,
      }),
      'application/json'
    );
  }
);

Then('the returned bytes match the original artifact hash', function (this: E2EWorld) {
  assert.equal(
    stateFor(this).reconstructedHash,
    artifact(this).hash,
    'The direct reconstruction returned different bytes'
  );
});

Then(
  'local-only checks show Jessica now holds at least four distinct indices in every stripe',
  async function (this: E2EWorld) {
    const state = stateFor(this);
    assert.ok(
      state.placement && state.reconstructedBy === 'jessica',
      'Jessica did not complete the read'
    );
    const held = await inventory(state.placement.stripes, 'jessica', localHead('jessica'));
    for (const [index, indices] of held.entries()) {
      assert.ok(
        indices.length >= 4,
        `Jessica holds only ${indices.length} indices of stripe ${index} after recovery`
      );
    }
    this.attach(
      JSON.stringify({ artifactHash: artifact(this).hash, ...state.placement, recovered: held }),
      'application/json'
    );
  }
);

Then(
  'Jessica logs a verified transfer from James during this read for every stripe, naming the transport and a shard CID absent from her pre-read inventory',
  { timeout: 60_000 },
  async function (this: E2EWorld): Promise<void> {
    const state = stateFor(this);
    const placement = state.placement;
    assert.ok(placement && state.reconstructedBy, 'the direct reconstruction did not run');
    const receiver = state.reconstructedBy;
    const source = SURVIVORS.find(name => name !== receiver);
    assert.ok(source, 'No distinct surviving source peer');
    const sourceStatus = await jsonAt<TransferSource>(peerUrl(source), '/p2p/status');
    assert.ok(sourceStatus.peerId, 'Source peer has no transport identity');
    assert.ok(state.transferLog, 'No receiver log entries during the read');
    const evidence = logFields(state.transferLog);
    const transfers = transferEvidence(placement, evidence, sourceStatus);
    this.attach(
      JSON.stringify({
        artifactHash: artifact(this).hash,
        receiver,
        source,
        sourcePeerId: sourceStatus.peerId,
        transfers,
      }),
      'application/json'
    );
  }
);

Then(
  'Matthew has no running storage process and does not answer direct storage requests',
  async function () {
    await assertStopped(INGEST_PEER);
  }
);

When(
  'the harness also stops James before Jessica receives a read request',
  { timeout: 180_000 },
  async function (this: E2EWorld) {
    assert.ok(stateFor(this).placement);
    await stopOwnedSource(this, 'james');
  }
);

async function assertIsolatedInventory(world: E2EWorld): Promise<void> {
  const state = stateFor(world);
  assert.ok(state.jamesDown && state.sourceDown && state.placement);
  await Promise.all([assertStopped(INGEST_PEER), assertStopped('james')]);
  const head = localHead('jessica');
  const held = await inventory(state.placement.stripes, 'jessica', head);
  assert.deepEqual(held, state.placement.survivors.jessica);
  assert.ok(held.every(indices => indices.length < 4));
  assert.equal(await head(artifact(world).hash), undefined, 'Jessica has a whole copy');
}

Then(
  'Jessica has fewer than four indices of each stripe and no complete copy',
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    await assertIsolatedInventory(this);
  }
);

Then(
  'a direct read from Jessica reports the artifact incomplete within ten seconds without changing her inventory',
  { timeout: 60_000 },
  async function (this: E2EWorld) {
    const hash = artifact(this).hash;
    const start = performance.now();
    const response = await fetch(`${peerUrl('jessica')}/blob/${hash}`, {
      redirect: 'error',
      signal: AbortSignal.timeout(10_000),
    });
    const text = await response.text();
    const elapsedMs = performance.now() - start;
    let detail = text;
    if (response.status === 503) {
      const body = JSON.parse(text) as { status: string; blobCid: string; incomplete?: string };
      assert.equal(body.status, 'syncing');
      assert.equal(body.blobCid, hash);
      assert.match(response.headers.get('retry-after') ?? '', /^[1-9]\d*$/);
      assert.ok(body.incomplete, 'syncing alone cannot prove an incomplete artifact');
      detail = body.incomplete;
    } else {
      assert.equal(response.status, 404, 'expected a declared incomplete artifact');
    }
    const gap = /^Blob incomplete: shard (\d+) of 35 \(([^)]+)\) missing$/.exec(detail);
    assert.ok(gap, 'missing shard detail');
    const position = Number(gap[1]);
    const placement = stateFor(this).placement;
    assert.ok(placement);
    const shard = placement.stripes.flatMap(stripe => stripe.shards)[position];
    assert.equal(shard?.cid, gap[2], 'reported gap does not match this layout');
    assert.equal(await localHead('jessica')(gap[2]), undefined, 'reported gap is locally present');
    assert.ok(elapsedMs <= 10_000);
    await assertIsolatedInventory(this);
    this.attach(
      JSON.stringify({ hash, elapsedMs, status: response.status, text }),
      'application/json'
    );
  }
);

When(
  'the harness restores James and Matthew',
  { timeout: 320_000 },
  async function (this: E2EWorld) {
    const state = stateFor(this);
    assert.ok(state.sourceDown && state.jamesDown);
    await restoreStopped(state);
  }
);
