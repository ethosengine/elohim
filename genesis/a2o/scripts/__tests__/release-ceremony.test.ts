/* eslint-disable @typescript-eslint/no-floating-promises -- node:test describe/it
   return promises that the test runner itself consumes; awaiting them is wrong. */
/**
 * T4 (2026-09-08) — "I have adopted" means "I run the target bytes" (D-A).
 *
 * `readAdoptedRelease` / `assertAdmissibleOverEarnedHead` read
 * `GET /admin/adoption`'s `channels[].verdict.runsTarget` /
 * `.alreadyCurrent` — the Rust side's `already_runs_target` exposed on the
 * wire (`elohim-storage/src/services/release_adoption/{state,watch}.rs`).
 * Before T4, an `observe`-mode peer that already ran a release's target
 * coordinator bytes (because the release was cut FOR the fleet, not for
 * this peer's own controller) never recorded `appliedRelease`, so `publish`
 * refused it `not_adopted` forever — the exact wedge
 * `runtime-steward-adoption-of-fleet-cut-release.md` describes and the it8
 * fleet-cut candidate below reproduces.
 *
 * Fixture grounding: `earnedCid` and `channelId` are lifted verbatim from
 * `genesis/a2o/reports/workspace-release/2026-09-06/
 * workspace-release-it8-fleet-cut.json` (gitignored; read from the shared
 * checkout, not the worktree) — `envelope.lineageParentCid` is the standing
 * earned head that manifest was built to publish over, and `channelId` is
 * the real channel the workspace-to-fleet crossing used. Only these two
 * string fields are copied in; no other repo/fleet fact is assumed.
 */
import { strict as assert } from 'node:assert';
import { execFile } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, it } from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  encodeHashToBase64,
  getSigningCredentials,
  setSigningCredentials,
  type CellId,
  type SigningCredentials,
} from '@holochain/client';

import { mintByteCid } from '../../src/framework/byte-address.js';
import {
  ADOPTION_PATH,
  assertAdmissibleOverEarnedHead,
  channelRootRecord,
  doorwayBindPatch,
  authoredReleaseCid,
  doorwayPublishRefusal,
  doorwayTransportRefusal,
  isCatchingUp,
  declareBound,
  electEarned,
  canonicalFields,
  isNotEarnedAuthority,
  requireStanding,
  mergeReleaseBinding,
  readAdoptedRelease,
  RELEASE_CHANNEL_KEY,
  withSigningCredentials,
  type Flags,
  type PeerConfig,
} from '../release-ceremony.js';

// From workspace-release-it8-fleet-cut.json (2026-09-06) — see module doc.
const IT8_CHANNEL_ID = 'runtime:coordinators:elohim:workspace';
const IT8_EARNED_CID = 'uhCkkU-TS7pi8E38KYo_p092bJLlObEkVpib4LAnBm3x4THNU0qiH';

const ACTING_PEER: PeerConfig = { name: 'workspace', admin: 0, app: 0 };

/** A manifest whose declared lineage parent is the it8 earned head — the
 * "candidate to publish next" half of `assertAdmissibleOverEarnedHead`'s
 * two-condition admission. Only `envelope.lineageParentCid` is read by the
 * function under test. */
function manifestOver(earnedCid: string) {
  return { envelope: { lineageParentCid: earnedCid } };
}

/** Starts a hermetic `GET /admin/adoption` stand-in serving exactly the body
 * given, and returns its base url + a stop() to close it — same pattern
 * `look.test.ts` uses for its localhost 404 fixture. */
async function withAdoptionServer(
  body: unknown,
  run: (adoptionUrl: string) => Promise<void>
): Promise<void> {
  const server = createServer((req, res) => {
    if (req.url === ADOPTION_PATH) {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(body));
    } else {
      res.writeHead(404);
      res.end();
    }
  });
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address() as { port: number };
  try {
    await run(`http://127.0.0.1:${port}`);
  } finally {
    await new Promise<void>((resolve, reject) =>
      server.close(err => (err ? reject(err) : resolve()))
    );
  }
}

describe('readAdoptedRelease — runsTarget wire parsing', () => {
  it('reads verdict.runsTarget + verdict.releaseCid off an "ok" row (observe-mode by-bytes exit)', async () => {
    await withAdoptionServer(
      {
        channels: [
          {
            channelId: IT8_CHANNEL_ID,
            appliedRelease: null, // observe mode never records an apply
            resolvedHead: { cid: IT8_EARNED_CID, tier: 'earned' },
            verdict: { state: 'ok', ok: true, releaseCid: IT8_EARNED_CID, runsTarget: true },
          },
        ],
      },
      async adoptionUrl => {
        const result = await readAdoptedRelease(adoptionUrl, IT8_CHANNEL_ID, 5_000);
        assert.equal(result.error, null);
        assert.equal(result.appliedCid, null, 'observe mode never sets appliedRelease');
        assert.equal(result.runsTarget, true);
        assert.equal(result.verdictReleaseCid, IT8_EARNED_CID);
      }
    );
  });

  it('reads verdict.alreadyCurrent off an "applied" row (apply-mode by-bytes exit)', async () => {
    await withAdoptionServer(
      {
        channels: [
          {
            channelId: IT8_CHANNEL_ID,
            appliedRelease: { cid: IT8_EARNED_CID },
            resolvedHead: { cid: IT8_EARNED_CID, tier: 'earned' },
            verdict: {
              state: 'applied',
              ok: true,
              releaseCid: IT8_EARNED_CID,
              vehicle: 'sync_coordinators',
              alreadyCurrent: true,
            },
          },
        ],
      },
      async adoptionUrl => {
        const result = await readAdoptedRelease(adoptionUrl, IT8_CHANNEL_ID, 5_000);
        assert.equal(result.runsTarget, true);
        assert.equal(result.verdictReleaseCid, IT8_EARNED_CID);
      }
    );
  });

  it('reports runsTarget=false and no verdictReleaseCid when the channel has no row yet', async () => {
    await withAdoptionServer({ channels: [] }, async adoptionUrl => {
      const result = await readAdoptedRelease(adoptionUrl, IT8_CHANNEL_ID, 5_000);
      assert.equal(result.error, null);
      assert.equal(result.appliedCid, null);
      assert.equal(result.runsTarget, false);
      assert.equal(result.verdictReleaseCid, null);
    });
  });

  it('never trusts runsTarget=true recorded for a DIFFERENT (stale) release', async () => {
    // The exact false-positive shape a reviewer should look for: a row whose
    // bit is true, but for a release that is not the one being asked about.
    await withAdoptionServer(
      {
        channels: [
          {
            channelId: IT8_CHANNEL_ID,
            appliedRelease: null,
            resolvedHead: { cid: 'uhCkkSomeOlderHead', tier: 'earned' },
            verdict: { state: 'ok', ok: true, releaseCid: 'uhCkkSomeOlderHead', runsTarget: true },
          },
        ],
      },
      async adoptionUrl => {
        const result = await readAdoptedRelease(adoptionUrl, IT8_CHANNEL_ID, 5_000);
        assert.equal(result.runsTarget, true, 'the row itself is honestly reported');
        assert.equal(
          result.verdictReleaseCid,
          'uhCkkSomeOlderHead',
          'the caller must compare this to the cid it cares about — see the next describe block'
        );
      }
    );
  });
});

describe('assertAdmissibleOverEarnedHead — D-A: runsTarget counts as adopted', () => {
  it('ADMITS a publish when appliedRelease is null but runsTarget is true for the earned head (the it8 fleet-cut shape)', async () => {
    await withAdoptionServer(
      {
        channels: [
          {
            channelId: IT8_CHANNEL_ID,
            appliedRelease: null,
            resolvedHead: { cid: IT8_EARNED_CID, tier: 'earned' },
            verdict: { state: 'ok', ok: true, releaseCid: IT8_EARNED_CID, runsTarget: true },
          },
        ],
      },
      async adoptionUrl => {
        const flags: Flags = { 'adoption-url': adoptionUrl };
        // Must not throw: this is the exact fleet-cut-release wedge the
        // backlog atom names — coordinator_lineage_mismatch on the peers
        // this release WASN'T cut for is a separate refusal on a different
        // release; here the peer already runs these bytes.
        await assertAdmissibleOverEarnedHead(
          IT8_CHANNEL_ID,
          IT8_EARNED_CID,
          manifestOver(IT8_EARNED_CID),
          flags,
          [ACTING_PEER],
          ACTING_PEER,
          5_000
        );
      }
    );
  });

  it('still REFUSES not_adopted when runsTarget is true but for a different release than the earned head', async () => {
    await withAdoptionServer(
      {
        channels: [
          {
            channelId: IT8_CHANNEL_ID,
            appliedRelease: null,
            resolvedHead: { cid: 'uhCkkOlderHead', tier: 'earned' },
            verdict: { state: 'ok', ok: true, releaseCid: 'uhCkkOlderHead', runsTarget: true },
          },
        ],
      },
      async adoptionUrl => {
        const flags: Flags = { 'adoption-url': adoptionUrl };
        await assert.rejects(
          async () =>
            assertAdmissibleOverEarnedHead(
              IT8_CHANNEL_ID,
              IT8_EARNED_CID,
              manifestOver(IT8_EARNED_CID),
              flags,
              [ACTING_PEER],
              ACTING_PEER,
              5_000
            ),
          /not_adopted/,
          'a stale runsTarget bit for a different release must never count as adoption of THIS one'
        );
      }
    );
  });

  it('REFUSES not_adopted when neither appliedRelease nor runsTarget hold, and names BOTH facts in the message', async () => {
    await withAdoptionServer(
      {
        channels: [
          {
            channelId: IT8_CHANNEL_ID,
            appliedRelease: null,
            resolvedHead: { cid: IT8_EARNED_CID, tier: 'earned' },
            verdict: { state: 'ok', ok: true, releaseCid: IT8_EARNED_CID, runsTarget: false },
          },
        ],
      },
      async adoptionUrl => {
        const flags: Flags = { 'adoption-url': adoptionUrl };
        await assert.rejects(
          async () =>
            assertAdmissibleOverEarnedHead(
              IT8_CHANNEL_ID,
              IT8_EARNED_CID,
              manifestOver(IT8_EARNED_CID),
              flags,
              [ACTING_PEER],
              ACTING_PEER,
              5_000
            ),
          (err: Error) => {
            assert.match(err.message, /not_adopted/);
            // The controller row (appliedRelease) and the by-bytes bit
            // (runsTarget) must BOTH be visible in the refusal so a reader
            // can tell "never applied" apart from "applied nothing, and
            // does not run the target bytes either" — the task's explicit
            // ask, and the axis an Opus reviewer checks for a
            // false-positive-adoption path.
            assert.match(err.message, /appliedRelease=none/);
            assert.match(err.message, /runsTarget=false/);
            return true;
          }
        );
      }
    );
  });

  it('ADMITS via the legacy appliedRelease.cid path unchanged (T4 is additive, not a replacement)', async () => {
    await withAdoptionServer(
      {
        channels: [
          {
            channelId: IT8_CHANNEL_ID,
            appliedRelease: { cid: IT8_EARNED_CID },
            resolvedHead: { cid: IT8_EARNED_CID, tier: 'earned' },
            verdict: {
              state: 'applied',
              ok: true,
              releaseCid: IT8_EARNED_CID,
              vehicle: 'sync_coordinators',
              alreadyCurrent: false,
            },
          },
        ],
      },
      async adoptionUrl => {
        const flags: Flags = { 'adoption-url': adoptionUrl };
        await assertAdmissibleOverEarnedHead(
          IT8_CHANNEL_ID,
          IT8_EARNED_CID,
          manifestOver(IT8_EARNED_CID),
          flags,
          [ACTING_PEER],
          ACTING_PEER,
          5_000
        );
      }
    );
  });
});

// ---------------------------------------------------------------------------
// Slice 2 (native-delivery Lane N) — channel bind and the doorway transport
// ---------------------------------------------------------------------------

const ALPHA_DEV_CHANNEL = 'runtime:app-bundle:alpha:dev';
const LANDING = 'elohim-host-landing';
const TRANSPORT_FLAG = '--transport';

const SERVER_CID = mintByteCid(Buffer.from('server bundle'));

describe('channel bind — the slug elects itself by its release channel', () => {
  const CHANNEL = ALPHA_DEV_CHANNEL;

  it('sets the binding and carries every other key unchanged', () => {
    const merged = JSON.parse(
      mergeReleaseBinding(JSON.stringify({ serverBlobCid: SERVER_CID, title: 'x' }), CHANNEL)
    );
    assert.deepEqual(merged, {
      serverBlobCid: SERVER_CID,
      title: 'x',
      [RELEASE_CHANNEL_KEY]: CHANNEL,
    });
  });

  it('unbind removes only the binding', () => {
    const merged = JSON.parse(
      mergeReleaseBinding(
        JSON.stringify({ serverBlobCid: SERVER_CID, releaseChannel: CHANNEL }),
        null
      )
    );
    assert.deepEqual(merged, { serverBlobCid: SERVER_CID });
  });

  it('binds an empty metadata, and refuses a non-channel id or non-object metadata', () => {
    assert.deepEqual(JSON.parse(mergeReleaseBinding(null, CHANNEL)), { releaseChannel: CHANNEL });
    assert.throws(() => mergeReleaseBinding('{}', 'app-bundle-dev'));
    assert.throws(() => mergeReleaseBinding('[1,2]', CHANNEL));
  });
});

describe('publish --transport doorway — the lineage pre-flight', () => {
  const HEAD = 'uhCkkCurrentHead';
  it('admits a first release, and a candidate naming the current head or staged candidate', () => {
    assert.equal(doorwayPublishRefusal(null, { envelope: { lineageParentCid: null } }), '');
    assert.equal(
      doorwayPublishRefusal({ headActionHash: HEAD }, { envelope: { lineageParentCid: null } }),
      ''
    );
    assert.equal(
      doorwayPublishRefusal({ headActionHash: HEAD }, { envelope: { lineageParentCid: HEAD } }),
      ''
    );
    assert.equal(
      doorwayPublishRefusal(
        { headActionHash: HEAD, stagingCandidate: 'uhCkkStaged' },
        { envelope: { lineageParentCid: 'uhCkkStaged' } }
      ),
      ''
    );
  });

  it('refuses a candidate that builds on a release the channel no longer stands on', () => {
    const refusal = doorwayPublishRefusal(
      { headActionHash: HEAD },
      { envelope: { lineageParentCid: 'uhCkkSomethingElse' } }
    );
    assert.ok(refusal.startsWith('lineage_parent_mismatch'), refusal);
  });
});

// ---------------------------------------------------------------------------
// channel create / bind --transport doorway (native-delivery N6 fleet leg): the
// one-time steward acts CI carries on an [app:channel-create] push.
// ---------------------------------------------------------------------------

describe('--transport doorway — which verbs carry it', () => {
  it('admits the verbs with a doorway path, and the default transport', () => {
    for (const [verb, sub] of [
      ['channel', 'create'],
      ['channel', 'bind'],
      ['channel', 'unbind'],
      ['publish', undefined],
    ] as const) {
      assert.equal(doorwayTransportRefusal(verb, sub, 'doorway'), '');
      assert.equal(doorwayTransportRefusal(verb, sub, 'admin-ws'), '');
      assert.equal(doorwayTransportRefusal(verb, sub, undefined), '');
    }
  });

  it('refuses a verb with no doorway path instead of falling back to a conductor admin port', () => {
    for (const verb of ['promote', 'revert', 'status', 'attestations']) {
      const refusal = doorwayTransportRefusal(verb, undefined, 'doorway');
      assert.ok(refusal.startsWith(`${verb} has no doorway transport`), refusal);
    }
    assert.match(
      doorwayTransportRefusal('channel', 'create', 'carrier-pigeon'),
      /expects admin-ws or doorway/
    );
  });
});

describe('channel bind --transport doorway — the PATCH body', () => {
  const CHANNEL = ALPHA_DEV_CHANNEL;

  it("binds with the slug's own reach riding along (the notarizing PATCH)", () => {
    assert.deepEqual(
      doorwayBindPatch({ reach: 'public', metadata: { serverBlobCid: 's' } }, CHANNEL),
      {
        reach: 'public',
        metadata: { [RELEASE_CHANNEL_KEY]: CHANNEL },
      }
    );
    assert.deepEqual(doorwayBindPatch({ metadata: null }, CHANNEL), {
      reach: 'commons',
      metadata: { [RELEASE_CHANNEL_KEY]: CHANNEL },
    });
  });

  it('is idempotent: an already-bound slug needs no write, an unbound slug no unbind', () => {
    assert.equal(
      doorwayBindPatch({ reach: 'commons', metadata: { releaseChannel: CHANNEL } }, CHANNEL),
      null
    );
    assert.equal(doorwayBindPatch({ reach: 'commons', metadata: {} }, null), null);
  });

  it('unbinds by writing the key null (the storage merges metadata key by key), and refuses a non-channel id', () => {
    assert.deepEqual(
      doorwayBindPatch({ reach: 'commons', metadata: { releaseChannel: CHANNEL } }, null),
      {
        reach: 'commons',
        metadata: { [RELEASE_CHANNEL_KEY]: null },
      }
    );
    assert.throws(() => doorwayBindPatch({ metadata: {} }, 'app-bundle-dev'));
  });
});

const CANONICAL_HEAD_PATH = '/canonical-head';

/** A fake doorway: records every request, answers from a small content table. */
function fakeDoorway(
  rows: Record<string, Record<string, unknown>>,
  patchStatus = 200,
  override?: (method: string, url: string) => { status: number; body: unknown } | undefined
) {
  const requests: { method: string; url: string; key: string; body: string }[] = [];
  const declaredHeads: Record<string, string> = {};
  let writes = 0;
  const server = createServer((req, res) => {
    let body = '';
    req.on('data', chunk => (body += chunk));
    req.on('end', () => {
      const url = decodeURIComponent(req.url ?? '');
      requests.push({
        method: req.method ?? '',
        url,
        key: String(req.headers['x-api-key'] ?? ''),
        body,
      });
      const reply = (status: number, value: unknown) => {
        res.writeHead(status, { 'content-type': 'application/json' });
        res.end(JSON.stringify(value));
      };
      const scripted = override?.(req.method ?? '', url);
      if (scripted) return reply(scripted.status, scripted.body);
      if (req.method === 'POST' && url === '/db/content/bulk') {
        for (const row of JSON.parse(body) as Record<string, unknown>[]) rows[String(row.id)] = row;
        return reply(200, { created: 1 });
      }
      const m = /^\/db\/content\/([^/]+)(\/head|\/canonical-head)?(?:\?election=live)?$/.exec(url);
      if (!m || !rows[m[1]]) return reply(404, { error: 'not found' });
      if (m[2] === '/head')
        return reply(200, {
          headActionHash: declaredHeads[m[1]] ?? `uhCkkHead-${m[1]}`,
          earnedSource: 'live',
          electorSource: 'live',
        });
      if (m[2] === CANONICAL_HEAD_PATH) {
        declaredHeads[m[1]] = (JSON.parse(body) as { headActionHash: string }).headActionHash;
        return reply(200, { canonical: true });
      }
      if (req.method === 'PATCH' && patchStatus >= 300) {
        return reply(patchStatus, { error: 'Conductor bridge unavailable' });
      }
      if (req.method === 'PATCH') {
        const patch = JSON.parse(body) as { metadata?: Record<string, unknown> };
        rows[m[1]].metadata = { ...(rows[m[1]].metadata as object), ...(patch.metadata ?? {}) };
        writes += 1;
        // The row beside the receipt already describes somebody else's later write.
        const moved = {
          dhtAnchorHash: 'uhCkkSomebodyElse',
          authoredActionHash: `uhCkkWrote-${writes}`,
        };
        return reply(200, { ...rows[m[1]], ...moved });
      }
      return reply(200, rows[m[1]]);
    });
  });
  return { server, requests };
}

const CEREMONY = fileURLToPath(new URL('../release-ceremony.ts', import.meta.url));
const TSX = fileURLToPath(new URL('../../node_modules/.bin/tsx', import.meta.url));

async function ceremony(
  args: string[],
  env: Record<string, string> = {}
): Promise<{ code: number; stdout: string; stderr: string }> {
  return new Promise(resolve => {
    execFile(
      TSX,
      [CEREMONY, ...args],
      { env: { ...process.env, STORAGE_API_KEY_ADMIN: 'k-admin', ...env } },
      (err, stdout, stderr) => {
        resolve({ code: err ? Number((err as { code?: number }).code ?? 1) : 0, stdout, stderr });
      }
    );
  });
}

describe('channel create / bind over the doorway — the writes, end to end', () => {
  const CHANNEL = ALPHA_DEV_CHANNEL;

  it('create POSTs the channel root, notarizes it with a reach PATCH, then bind PATCHes and declares staging', async () => {
    const rows: Record<string, Record<string, unknown>> = {
      [LANDING]: {
        id: LANDING,
        reach: 'commons',
        metadata: { serverBlobCid: 's' },
      },
    };
    const { server, requests } = fakeDoorway(rows);
    await new Promise<void>(r => server.listen(0, '127.0.0.1', () => r()));
    const doorway = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    try {
      const created = await ceremony([
        'channel',
        'create',
        CHANNEL,
        TRANSPORT_FLAG,
        'doorway',
        '--doorway',
        doorway,
      ]);
      assert.equal(created.code, 0, created.stderr);
      const writes = requests.filter(r => r.method !== 'GET');
      assert.deepEqual(
        writes.map(r => `${r.method} ${r.url}`),
        ['POST /db/content/bulk', `PATCH /db/content/${CHANNEL}`]
      );
      const [root] = JSON.parse(writes[0].body);
      assert.deepEqual(root, {
        ...channelRootRecord(CHANNEL, 'commons', {}, root.metadata.createdAt),
      });
      assert.deepEqual(JSON.parse(writes[1].body), { reach: 'commons' });
      assert.ok(
        requests.every(r => r.key === 'k-admin'),
        'every request carries STORAGE_API_KEY_ADMIN'
      );

      requests.length = 0;
      const bound = await ceremony([
        'channel',
        'bind',
        LANDING,
        CHANNEL,
        TRANSPORT_FLAG,
        'doorway',
        '--doorway',
        doorway,
      ]);
      assert.equal(bound.code, 0, bound.stderr);
      assert.deepEqual(
        requests.filter(r => r.method !== 'GET').map(r => `${r.method} ${r.url}`),
        [
          'PATCH /db/content/elohim-host-landing',
          'POST /db/content/elohim-host-landing/canonical-head',
        ]
      );
      assert.equal(JSON.parse(bound.stdout).tier, 'staging');
      assert.equal(JSON.parse(bound.stdout).headActionHash, 'uhCkkWrote-2');
      assert.equal(
        rows[LANDING].metadata && (rows[LANDING].metadata as Record<string, unknown>).serverBlobCid,
        's'
      );

      requests.length = 0;
      const again = await ceremony([
        'channel',
        'bind',
        LANDING,
        CHANNEL,
        TRANSPORT_FLAG,
        'doorway',
        '--doorway',
        doorway,
      ]);
      assert.equal(again.code, 0, again.stderr);
      assert.equal(JSON.parse(again.stdout).alreadyBound, true);
      assert.ok(
        requests.every(r => r.method === 'GET'),
        'an already-bound slug is not re-written'
      );
    } finally {
      server.close();
    }
  });

  it('a doorway 5xx on the bind PATCH exits non-zero, names the reason last, and declares no head', async () => {
    const rows: Record<string, Record<string, unknown>> = {
      [LANDING]: { id: LANDING, reach: 'commons', metadata: {} },
    };
    const { server, requests } = fakeDoorway(rows, 503);
    await new Promise<void>(r => server.listen(0, '127.0.0.1', () => r()));
    const doorway = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    try {
      const bound = await ceremony([
        'channel',
        'bind',
        LANDING,
        CHANNEL,
        TRANSPORT_FLAG,
        'doorway',
        '--doorway',
        doorway,
      ]);
      assert.notEqual(bound.code, 0);
      assert.ok(
        !requests.some(r => r.url.endsWith(CANONICAL_HEAD_PATH)),
        'no canonical-head is declared after a refused PATCH'
      );
      const last = bound.stderr.trim().split('\n').pop() ?? '';
      assert.match(last, /^release-ceremony: channel bind: PATCH .* returned 503/);
    } finally {
      server.close();
    }
  });

  it('a verb with no doorway path refuses --transport doorway with exit 2 and one line', async () => {
    const refused = await ceremony([
      'promote',
      CHANNEL,
      'uhCkkX',
      TRANSPORT_FLAG,
      'doorway',
      '--doorway',
      'http://127.0.0.1:9',
    ]);
    assert.equal(refused.code, 2);
    assert.equal(refused.stderr.trim().split('\n').length, 1, refused.stderr);
    assert.match(refused.stderr, /promote has no doorway transport/);
  });
});

// App #1731 (2026-09-27): right after edge #1488 restarted both doorways, the
// channel create's notarize PATCH answered 503 {"status":"catching-up",
// "retryAfter":2} — the conductor upstream was still catching up — and the
// ceremony treated the doorway's "ask again in 2 s" as final. A catching-up
// 503 is transient (bounded by RELEASE_CEREMONY_RETRY_SECS); every other
// answer stays final.
describe('--transport doorway — a catching-up 503 is retried, anything else is final', () => {
  const CHANNEL = ALPHA_DEV_CHANNEL;
  const CATCHING = 'catching-up';
  const CATCHING_UP = {
    status: 503,
    body: { status: CATCHING, retryAfter: 1, cause: 'upstream', circuit: 'closed' },
  };
  const create = async (doorway: string, env: Record<string, string> = {}) =>
    ceremony(['channel', 'create', CHANNEL, TRANSPORT_FLAG, 'doorway', '--doorway', doorway], env);

  it('names only the catching-up 503 transient', () => {
    assert.equal(isCatchingUp(503, { status: CATCHING, retryAfter: 2 }), true);
    assert.equal(isCatchingUp(503, { error: 'Conductor bridge unavailable' }), false);
    assert.equal(isCatchingUp(503, CATCHING), false);
    assert.equal(isCatchingUp(503, null), false);
    assert.equal(isCatchingUp(502, { status: CATCHING }), false);
    assert.equal(isCatchingUp(200, { status: CATCHING }), false);
  });

  it('a notarize PATCH answered catching-up once is retried and the create succeeds', async () => {
    let refusals = 1;
    const { server, requests } = fakeDoorway({}, 200, (method, url) => {
      if (method === 'PATCH' && url === `/db/content/${CHANNEL}` && refusals > 0) {
        refusals -= 1;
        return CATCHING_UP;
      }
      return undefined;
    });
    await new Promise<void>(r => server.listen(0, '127.0.0.1', () => r()));
    const doorway = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    try {
      const created = await create(doorway);
      assert.equal(created.code, 0, created.stderr);
      assert.deepEqual(
        requests.filter(r => r.method !== 'GET').map(r => `${r.method} ${r.url}`),
        ['POST /db/content/bulk', `PATCH /db/content/${CHANNEL}`, `PATCH /db/content/${CHANNEL}`]
      );
      const retryLines = created.stderr.split('\n').filter(l => l.includes(CATCHING));
      assert.equal(retryLines.length, 1, created.stderr);
      assert.match(
        retryLines[0],
        new RegExp(
          String.raw`^release-ceremony: PATCH /db/content/${encodeURIComponent(CHANNEL)} 503 catching-up — retry in 1s \(\d+\.\ds/120s\)$`
        )
      );
      assert.equal(JSON.parse(created.stdout).actionHash, `uhCkkHead-${CHANNEL}`);
    } finally {
      server.close();
    }
  });

  it('a doorway that stays catching-up past the budget fails, naming the body and the elapsed time', async () => {
    const { server, requests } = fakeDoorway({}, 200, (method, url) =>
      method === 'PATCH' && url === `/db/content/${CHANNEL}` ? CATCHING_UP : undefined
    );
    await new Promise<void>(r => server.listen(0, '127.0.0.1', () => r()));
    const doorway = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    try {
      const created = await create(doorway, { RELEASE_CEREMONY_RETRY_SECS: '3' });
      assert.notEqual(created.code, 0);
      const last = created.stderr.trim().split('\n').pop() ?? '';
      assert.match(
        last,
        /^release-ceremony: channel create: PATCH .* returned 503: \{"status":"catching-up".*still catching-up after (\d+\.\d)s \(budget 3s, \d+ retries\)$/
      );
      const elapsed = Number(/after (\d+\.\d)s/.exec(last)?.[1]);
      assert.ok(elapsed >= 2.9 && elapsed < 10, `elapsed ${elapsed}s within a 3 s budget`);
      const patches = requests.filter(r => r.method === 'PATCH').length;
      assert.ok(patches >= 3 && patches <= 5, `${patches} PATCH attempts inside 3 s`);
      assert.ok(
        !requests.some(r => r.url.endsWith('/head')),
        'no head is read after a refused notarize'
      );
    } finally {
      server.close();
    }
  });

  it('a 503 without the catching-up body is final — one attempt, no retry line', async () => {
    const rows: Record<string, Record<string, unknown>> = {
      [LANDING]: { id: LANDING, reach: 'commons', metadata: {} },
    };
    const { server, requests } = fakeDoorway(rows, 503);
    await new Promise<void>(r => server.listen(0, '127.0.0.1', () => r()));
    const doorway = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    try {
      const bound = await ceremony([
        'channel',
        'bind',
        LANDING,
        CHANNEL,
        TRANSPORT_FLAG,
        'doorway',
        '--doorway',
        doorway,
      ]);
      assert.notEqual(bound.code, 0);
      assert.equal(requests.filter(r => r.method === 'PATCH').length, 1);
      assert.ok(!bound.stderr.includes('catching-up — retry'), bound.stderr);
      assert.match(
        bound.stderr.trim().split('\n').pop() ?? '',
        /^release-ceremony: channel bind: PATCH .* returned 503: \{"error":"Conductor bridge unavailable"\}$/
      );
    } finally {
      server.close();
    }
  });
});

// App #1731 left the alpha channel half-created: its bulk POST landed, its
// notarize PATCH was refused catching-up. The projection row answers 200 while
// its `/head` answers 404 (storage: "no notarized head declared"). A re-run
// must RESUME that create — re-send the notarize PATCH — not refuse "already
// exists" forever, and a notarized channel must still refuse.
describe('channel create --transport doorway — resumes a half-created channel', () => {
  const CHANNEL = ALPHA_DEV_CHANNEL;
  const halfCreated = () => {
    const rows: Record<string, Record<string, unknown>> = {
      [CHANNEL]: { id: CHANNEL, reach: 'commons', metadata: {} },
    };
    let notarized = false;
    return fakeDoorway(rows, 200, (method, url) => {
      if (method === 'PATCH' && url === `/db/content/${CHANNEL}`) notarized = true;
      if (method === 'GET' && url === `/db/content/${CHANNEL}/head` && !notarized) {
        return { status: 404, body: { error: 'no notarized head declared for this content' } };
      }
      return undefined;
    });
  };

  it('an existing row with no notarized head skips the bulk POST, sends the notarize PATCH, exits 0', async () => {
    const { server, requests } = halfCreated();
    await new Promise<void>(r => server.listen(0, '127.0.0.1', () => r()));
    const doorway = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    try {
      const resumed = await ceremony([
        'channel',
        'create',
        CHANNEL,
        '--reach',
        'commons',
        TRANSPORT_FLAG,
        'doorway',
        '--doorway',
        doorway,
      ]);
      assert.equal(resumed.code, 0, resumed.stderr);
      assert.deepEqual(
        requests.filter(r => r.method !== 'GET').map(r => `${r.method} ${r.url}`),
        [`PATCH /db/content/${CHANNEL}`]
      );
      assert.deepEqual(JSON.parse(requests.find(r => r.method === 'PATCH')?.body ?? '{}'), {
        reach: 'commons',
      });
      assert.match(
        resumed.stderr,
        new RegExp(
          `^release-ceremony: channel ${CHANNEL} exists un-notarized — resuming notarize$`,
          'm'
        )
      );
      const out = JSON.parse(resumed.stdout);
      assert.equal(out.resumed, true);
      assert.equal(out.actionHash, `uhCkkHead-${CHANNEL}`);
    } finally {
      server.close();
    }
  });

  it('a notarized channel still refuses "already exists" and writes nothing', async () => {
    const rows: Record<string, Record<string, unknown>> = {
      [CHANNEL]: { id: CHANNEL, reach: 'commons', metadata: {} },
    };
    const { server, requests } = fakeDoorway(rows);
    await new Promise<void>(r => server.listen(0, '127.0.0.1', () => r()));
    const doorway = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
    try {
      const again = await ceremony([
        'channel',
        'create',
        CHANNEL,
        TRANSPORT_FLAG,
        'doorway',
        '--doorway',
        doorway,
      ]);
      assert.notEqual(again.code, 0);
      assert.ok(
        requests.every(r => r.method === 'GET'),
        'nothing is written'
      );
      assert.match(again.stderr.trim().split('\n').pop() ?? '', /already exists behind/);
    } finally {
      server.close();
    }
  });
});

it('a doorway publish declares only the version its own PATCH reports having written', () => {
  // The rest of the answer can already describe another write; it is never used as a stand-in.
  const moved = { authoredActionHash: 'uhCkkMINE', dhtAnchorHash: 'uhCkkOTHER' };
  assert.equal(authoredReleaseCid(moved), 'uhCkkMINE');
  assert.throws(() => authoredReleaseCid({ dhtAnchorHash: 'uhCkkOTHER' }), /no authoredActionHash/);
  assert.throws(() => authoredReleaseCid({ authoredActionHash: '' }), /no authoredActionHash/);
  assert.throws(() => authoredReleaseCid(null), /no authoredActionHash/);
});

it('a borrowed signing credential is used for one call and always put back', async () => {
  const cell = [new Uint8Array(39).fill(1), new Uint8Array(39).fill(2)] as unknown as CellId;
  const credential = (n: number) =>
    ({
      capSecret: new Uint8Array(64).fill(n),
      keyPair: { publicKey: new Uint8Array(32), secretKey: new Uint8Array(64) },
      signingKey: new Uint8Array(39).fill(n),
    }) as unknown as SigningCredentials;
  const own = credential(1);
  const borrowed = credential(2);
  const issue = async () => Promise.resolve(getSigningCredentials(cell));

  await assert.rejects(
    async () => withSigningCredentials(cell, borrowed, issue),
    /no signing credential of its own/
  );
  setSigningCredentials(cell, own);
  const pending = withSigningCredentials(cell, borrowed, issue);
  assert.equal(getSigningCredentials(cell), own);
  assert.equal(await pending, borrowed);
  await assert.rejects(async () =>
    withSigningCredentials(cell, borrowed, () => {
      throw new Error('failed before it was sent');
    })
  );
  assert.equal(getSigningCredentials(cell), own);
});

it('only a peer without the authority stages a bind instead of declaring it earned', () => {
  const refused =
    "declare_earned_canonical_head: earned canonical declaration for id 'x' is restricted to the root author, a device it delegated, or the bootstrap steward";
  assert.equal(isNotEarnedAuthority(new Error(refused)), true);
  for (const other of [
    'invocation authority: malformed native mandate',
    'household device binding not found',
    'Websocket closed',
  ])
    assert.equal(isNotEarnedAuthority(new Error(other)), false);
});

it('a device that cannot declare is told so before bind or revert contacts a peer', async () => {
  const manifest = fileURLToPath(import.meta.url); // any readable file: it must not be parsed
  for (const args of [
    ['channel', 'bind', LANDING, ALPHA_DEV_CHANNEL],
    ['revert', ALPHA_DEV_CHANNEL, manifest],
  ]) {
    const run = await ceremony(args, { A2O_DEVICE_BINDING: '/nonexistent/binding.json' });
    assert.notEqual(run.code, 0);
    assert.match(run.stderr, /household device binding not found/);
  }
});

describe('a declaration is reported only for the version the election took', () => {
  const MINE = 'uhCkkMINE';
  const OTHER = 'uhCkkOTHER';
  const WROTE = 'uhCkkWrote-1';
  const LIVE = '/head?election=live';
  const QUICK = { RELEASE_STANDING_READ_PAUSE_MS: '1' };
  const REFUSED = "earned canonical declaration for id 'x' is restricted to the root author, …";
  const ROOT = new Uint8Array(39).fill(7);
  const HEAD_CID = encodeHashToBase64(ROOT);
  const bindingFile = join(mkdtempSync(join(tmpdir(), 'ceremony-binding-')), 'binding.json');
  writeFileSync(bindingFile, JSON.stringify({ binding: HEAD_CID }));

  /** A connection whose earned call answers from `earned`, one entry per attempt. */
  function connection(earned: (Error | object)[], staged: object = {}) {
    const calls: string[] = [];
    return {
      calls,
      call: async (fn: string) => {
        calls.push(fn);
        return Promise.resolve(fn === 'get_content_lineage' ? { root_action_hash: ROOT } : staged);
      },
      callMandated: async (fn: string) => {
        calls.push(fn);
        const next = earned.shift();
        return next instanceof Error ? Promise.reject(next) : Promise.resolve(next);
      },
    };
  }
  const withBinding = async <T>(act: () => Promise<T>): Promise<T> => {
    const before = process.env.A2O_DEVICE_BINDING;
    process.env.A2O_DEVICE_BINDING = bindingFile;
    try {
      return await act();
    } finally {
      if (before === undefined) delete process.env.A2O_DEVICE_BINDING;
      else process.env.A2O_DEVICE_BINDING = before;
    }
  };
  const bind = async (conn: ReturnType<typeof connection>) =>
    withBinding(async () => declareBound(conn, 'matthew', 'channel bind', 'slug', HEAD_CID));
  const EARNED = { head_action_hash: HEAD_CID, canonical_earned: true };

  it('names the winner when the declared version lost', () => {
    const lost = { head_action_hash: OTHER, canonical_earned: true, canonical: true };
    assert.throws(() => requireStanding('revert', lost, MINE, 'earned'), /stands on uhCkkOTHER/);
    assert.throws(() => requireStanding('publish', lost, MINE, 'staging'), /stands on uhCkkOTHER/);
    const beneath = { ...lost, staging_candidate: MINE };
    assert.doesNotThrow(() => requireStanding('publish', beneath, MINE, 'staging'));
    assert.throws(() => requireStanding('promote', beneath, MINE, 'earned'), /not the earned/);
    const unearned = { head_action_hash: MINE, canonical_earned: false };
    assert.throws(() => requireStanding('promote', unearned, MINE, 'earned'), /not the earned/);
  });

  it('a bind retries a moved chain head, and stages only when the peer lacks the authority', async () => {
    const moved = connection([new Error('source chain head has moved'), EARNED]);
    assert.equal((await bind(moved)).tier, 'earned');
    assert.equal(moved.calls.filter(c => c === 'declare_earned_canonical_head').length, 2);

    const staged = connection([new Error(REFUSED)], { head_action_hash: HEAD_CID });
    assert.equal((await bind(staged)).tier, 'staging');

    const overtaken = connection([{ head_action_hash: OTHER, canonical_earned: true }]);
    await assert.rejects(bind(overtaken), /stands on uhCkkOTHER/);

    const broken = connection([new Error('Websocket closed')], { head_action_hash: HEAD_CID });
    await assert.rejects(bind(broken), /Websocket closed/);
    assert.ok(!broken.calls.includes('declare_canonical_content_head'));
  });

  it('a promote or revert that the election decides for another release fails', async () => {
    const payload = { id: ALPHA_DEV_CHANNEL, head_action_hash: HEAD_CID };
    const won = connection([EARNED]);
    assert.equal(await withBinding(async () => electEarned(won, 'promote', payload)), EARNED);
    const lost = connection([{ head_action_hash: OTHER, canonical_earned: true, canonical: true }]);
    await assert.rejects(
      withBinding(async () => electEarned(lost, 'revert', payload)),
      /revert: .* stands on uhCkkOTHER \(earned\)/
    );
  });

  it('a doorway publish sends its own version, and fails when another one is staged', async () => {
    const dir = mkdtempSync(join(tmpdir(), 'ceremony-publish-'));
    const manifest = join(dir, 'manifest.json');
    const parent = `uhCkkHead-${ALPHA_DEV_CHANNEL}`;
    writeFileSync(
      manifest,
      JSON.stringify({ channelId: ALPHA_DEV_CHANNEL, envelope: { lineageParentCid: parent } })
    );
    const publish = async (head?: (reads: number) => object | undefined) => {
      let reads = 0;
      const { server, requests } = fakeDoorway(
        { [ALPHA_DEV_CHANNEL]: { id: ALPHA_DEV_CHANNEL, reach: 'commons', metadata: {} } },
        200,
        (method, url) => {
          const body = method === 'GET' && url.endsWith(LIVE) ? head?.(++reads) : undefined;
          return body && { status: 200, body };
        }
      );
      await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
      try {
        const doorway = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
        const args = ['publish', manifest, TRANSPORT_FLAG, 'doorway', '--doorway', doorway];
        const run = await ceremony(args, QUICK);
        const declared = requests.find(r => r.url.endsWith(CANONICAL_HEAD_PATH));
        return { run, declared: JSON.parse(declared?.body ?? '{}') as { headActionHash?: string } };
      } finally {
        server.close();
      }
    };
    const own = await publish();
    assert.equal(own.run.code, 0, own.run.stderr);
    assert.equal(own.declared.headActionHash, WROTE);
    assert.equal(JSON.parse(own.run.stdout).releaseCid, WROTE);
    assert.equal(JSON.parse(own.run.stdout).standing, 'elected');

    const silent = { headActionHash: WROTE, earnedSource: 'cached', electorSource: 'cached' };
    const late = await publish(n =>
      n < 4 ? silent : { headActionHash: parent, earnedSource: 'live', stagingCandidate: WROTE }
    );
    assert.equal(JSON.parse(late.run.stdout).standing, 'staged');

    // The row alone names our version: that is no election, and it is said, not counted as one.
    const unheard = await publish(() => silent);
    assert.equal(unheard.run.code, 0, unheard.run.stderr);
    assert.equal(JSON.parse(unheard.run.stdout).standing, 'unconfirmed');
    assert.equal(JSON.parse(unheard.run.stdout).tier, undefined);
    assert.match(unheard.run.stderr, /gave no answer about uhCkkWrote-1/);

    const lost = await publish(() => ({
      headActionHash: parent,
      earnedSource: 'live',
      stagingCandidate: OTHER,
    }));
    assert.notEqual(lost.run.code, 0);
    assert.match(lost.run.stderr, /does not name.*uhCkkOTHER.*version uhCkkWrote-1 is written/);

    // One silent read at the end does not erase five live answers; a later win does.
    const other = { headActionHash: parent, earnedSource: 'live', stagingCandidate: OTHER };
    const lostThenSilent = await publish(n => (n < 6 ? other : silent));
    assert.notEqual(lostThenSilent.run.code, 0, lostThenSilent.run.stdout);
    assert.match(lostThenSilent.run.stderr, /does not name.*uhCkkOTHER/);
    const lostThenWon = await publish(n => (n < 6 ? other : { ...silent, electorSource: 'live' }));
    assert.equal(JSON.parse(lostThenWon.run.stdout).standing, 'elected');
  });

  it('a bind that was refused is not called bound when it is run again', async () => {
    const rows = { [LANDING]: { id: LANDING, reach: 'commons', metadata: {} } };
    const { server, requests } = fakeDoorway(rows, 200, (method, url) => {
      if (method === 'POST') return { status: 409, body: { error: 'earned head is protected' } };
      return method === 'GET' && url.endsWith(LIVE)
        ? { status: 200, body: { headActionHash: WROTE, earnedSource: 'live' } }
        : undefined;
    });
    await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
    try {
      const doorway = `http://127.0.0.1:${(server.address() as { port: number }).port}`;
      const args = ['channel', 'bind', LANDING, ALPHA_DEV_CHANNEL];
      const via = [TRANSPORT_FLAG, 'doorway', '--doorway', doorway];
      const first = await ceremony([...args, ...via], QUICK);
      assert.notEqual(first.code, 0);
      assert.match(first.stderr, /version uhCkkWrote-1 is written/);
      requests.length = 0;
      const second = await ceremony([...args, ...via], QUICK);
      assert.notEqual(second.code, 0, second.stdout);
      assert.ok(requests.every(r => r.method === 'GET'));

      requests.length = 0;
      const delegated = await ceremony([...args, ...via, '--delegation', bindingFile], QUICK);
      assert.match(delegated.stderr, /nothing was written/);
      assert.equal(requests.length, 0);
    } finally {
      server.close();
    }
  });

  it('a candidate is not described with the canonical flag and clock of the winner', () => {
    const answer = {
      head_action_hash: OTHER,
      canonical: true,
      canonical_declared_at: 1_000_000,
      staging_candidate: MINE,
      staging_candidate_declared_at: 2_000_000,
    };
    assert.deepEqual(canonicalFields(answer, MINE), {
      canonical: false,
      stagedBeneath: OTHER,
      stagedAt: '1970-01-01T00:00:02.000Z',
    });
    assert.equal(canonicalFields(answer, OTHER).canonical, true);
  });

  it('a binding that is no action hash stops a bind before it contacts a peer', async () => {
    const bad = join(mkdtempSync(join(tmpdir(), 'ceremony-bad-')), 'binding.json');
    writeFileSync(bad, JSON.stringify({ binding: 'uhCkkBINDING' }));
    const run = await ceremony(['channel', 'bind', LANDING, ALPHA_DEV_CHANNEL], {
      A2O_DEVICE_BINDING: bad,
    });
    assert.notEqual(run.code, 0);
    assert.match(run.stderr, /not an action hash: uhCkkBINDING/);
  });

  it('a delegation is refused for a version that is only written now', async () => {
    for (const args of [
      ['channel', 'bind', LANDING, ALPHA_DEV_CHANNEL],
      ['revert', ALPHA_DEV_CHANNEL, bindingFile],
    ]) {
      const run = await ceremony([...args, '--delegation', bindingFile], {
        A2O_DEVICE_BINDING: bindingFile,
      });
      assert.notEqual(run.code, 0);
      assert.match(run.stderr, /nothing was written/);
    }
  });
});
