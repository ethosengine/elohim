/** Alpha CI's existing steward cell authors. Storage is the readback, never a fallback writer. */
import { encodeHashToBase64, type Record as HolochainRecord } from '@holochain/client';
import { decode } from '@msgpack/msgpack';
import { isDeepStrictEqual } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { selectSeedCell } from './cell-target.js';
import { withStewardCell } from './node-identity.js';
import { parseNamedCsv } from './peer-id.js';
import { retryOnSourceChainHeadMoved } from './retry-source-chain-head-moved.js';
import {
  conductorUrlForHuman,
  humanShortName,
  parseConductorUrls,
} from './seed-conductor-identities.js';
import type { CommitmentBody } from './seed-operator-bindings.js';

export function stewardPeers(humanId: string, env: NodeJS.ProcessEnv) {
  const name = humanShortName(humanId);
  const conductors = parseConductorUrls(env.CONDUCTOR_URLS ?? '').filter((e) =>
    e.name !== null ? e.name === name : conductorUrlForHuman(humanId, [e]) !== null,
  );
  if (conductors.length !== 1 || !conductors[0].url) {
    throw new Error(`OPERATOR_STEWARD_CONDUCTOR: expected one conductor for ${humanId}`);
  }
  const override = env.OPERATOR_STEWARD_STORAGE_URL?.trim();
  const stores = parseNamedCsv(env.PEER_STORAGE_URLS ?? '').filter((e) => e.name === name);
  if (!override && (stores.length !== 1 || !stores[0].value.trim())) {
    throw new Error(`OPERATOR_STEWARD_STORAGE: expected one storage peer for ${humanId}`);
  }
  const value = override || stores[0].value.trim();
  const storage = new URL(value.includes('://') ? value : 'http://' + value);
  const conductor = new URL(conductors[0].url);
  for (const url of [storage, conductor]) {
    if (url.username || url.password || url.pathname !== '/' || url.search || url.hash) {
      throw new Error('OPERATOR_STEWARD_INVALID_PEER');
    }
  }
  if (
    !['ws:', 'wss:'].includes(conductor.protocol) ||
    !['https:', 'http:'].includes(storage.protocol)
  ) {
    throw new Error('OPERATOR_STEWARD_INVALID_PEER');
  }
  return { storage: storage.origin, conductor: conductor.origin };
}

type StorageReader = { getCommitment(id: string): Promise<Response> };

export async function authorThroughSteward(
  humanId: string,
  conductor: string,
  bodies: CommitmentBody[],
  storage: StorageReader,
): Promise<void> {
  const result = await withStewardCell(
    conductor,
    process.env.INSTALLED_APP_ID ?? 'elohim',
    Number(process.env.CONDUCTOR_CONNECT_TIMEOUT_MS ?? 10000),
    async (identity, app, admin, socket) => {
      const cell = selectSeedCell(app.cell_info, 'lamad');
      if (
        identity.embodiedHumanId !== humanId ||
        encodeHashToBase64(cell[1]) !== identity.agentPubKey
      ) {
        throw new Error(`OPERATOR_STEWARD_IDENTITY_MISMATCH: ${humanId}`);
      }
      await admin.authorizeSigningCredentials(cell);
      const call = (fn_name: string, payload: unknown) =>
        socket.callZome({ cell_id: cell, zome_name: 'content_store', fn_name, payload });
      if ((await call('is_bootstrap_steward', null)) !== true) {
        throw new Error(
          `OPERATOR_STEWARD_NOT_BOOTSTRAP: ${humanId} is not the installed DNA steward`,
        );
      }
      for (const body of bodies) {
        await ensureBinding(body, identity.agentPubKey, call, storage);
      }
      return true;
    },
  );
  if (!result) throw new Error(`OPERATOR_STEWARD_APP_MISSING: ${humanId}`);
}

async function ensureBinding(
  body: CommitmentBody,
  issuer: string,
  call: (fn: string, payload: unknown) => Promise<unknown>,
  storage: StorageReader,
) {
  const { id, action, provider, receiver, note } = body;
  const capabilities = JSON.parse(body.resourceClassifiedAs);
  const scope = JSON.parse(body.inScopeOf);
  // create_rea_commitment is an ensure by id. An existing root can have a different
  // author or capabilities even when its id matches. Check the conductor's local record.
  const output = (await retryOnSourceChainHeadMoved(id, () =>
    call('create_rea_commitment', {
      id,
      action,
      provider,
      receiver,
      note,
      resource_classified_as: capabilities,
      in_scope_of: scope,
      metadata_json: body.metadataJson,
    }),
  )) as { action_hash: Uint8Array };
  const anchor = encodeHashToBase64(output.action_hash);
  const carried = (await call('get_record_for_action', { action_hash: anchor })) as {
    record: Uint8Array;
  } | null;
  if (!carried) throw new Error(`OPERATOR_BINDING_RECORD_MISSING: ${id}`);
  const record = decode(carried.record) as HolochainRecord;
  const { hash, content } = record.signed_action.hashed;
  if (
    encodeHashToBase64(hash) !== anchor ||
    String(content.data.type) !== 'Create' ||
    encodeHashToBase64(content.header.author) !== issuer
  ) {
    throw new Error(`OPERATOR_BINDING_WRONG_ISSUER: ${id}`);
  }

  // Projection follows the post-commit signal. Retry reads only, never the grant.
  for (let attempt = 0; attempt < 20; attempt++) {
    if (attempt) await delay(500);
    const response = await storage.getCommitment(id);
    if (response.status === 404) continue;
    if (!response.ok)
      throw new Error(`OPERATOR_BINDING_READBACK_FAILED: ${id}: HTTP ${response.status}`);
    const row = await response.json();
    if (!row.dhtAnchorHash) continue;
    if (
      row.dhtAnchorHash !== anchor ||
      row.id !== id ||
      row.action !== action ||
      row.provider !== provider ||
      row.receiver !== receiver ||
      row.finished !== false ||
      !['created', 'active'].includes(row.state) ||
      !isDeepStrictEqual(row.inScopeOf, scope) ||
      !isDeepStrictEqual(row.resourceClassifiedAs, capabilities) ||
      !isDeepStrictEqual(row.metadata, JSON.parse(body.metadataJson))
    ) {
      throw new Error(`OPERATOR_BINDING_READBACK_MISMATCH: ${id}`);
    }
    console.log(`[seed-operator-bindings] verified ${id} at ${anchor}`);
    return;
  }
  throw new Error(`OPERATOR_BINDING_ANCHOR_MISSING: ${id}`);
}
