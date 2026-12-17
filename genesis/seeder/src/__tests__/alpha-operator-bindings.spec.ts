import { afterEach, describe, expect, it, vi } from 'vitest';
import { AdminWebsocket, AppWebsocket, encodeHashToBase64 } from '@holochain/client';
import { encode } from '@msgpack/msgpack';
import * as humans from '../seed-humans.js';
import { authorThroughSteward, stewardPeers } from '../alpha-operator-bindings.js';
import {
  buildOperatorCommitmentBody,
  defaultM5Bindings,
  seedConfiguredOperatorBindings,
  STEWARD_HUMAN_ID,
} from '../seed-operator-bindings.js';

const human = STEWARD_HUMAN_ID;
const conductor = 'ws://elohim-matthew-alpha-conductor.elohim-alpha.svc.cluster.local:4445';
const storage = 'http://elohim-matthew-alpha.elohim-alpha.svc.cluster.local:8090';
const topology = {
  CONDUCTOR_URLS: 'ws://elohim-adam-alpha-conductor:4445,' + conductor,
  PEER_STORAGE_URLS: 'adam=adam:8090,matthew=' + new URL(storage).host,
};
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllEnvs();
});

describe('alpha steward selection', () => {
  it('selects both peers by human regardless of map order', () => {
    expect(stewardPeers(human, topology)).toEqual({ conductor, storage });
    expect(
      stewardPeers(human, { ...topology, OPERATOR_STEWARD_STORAGE_URL: 'https://override' }),
    ).toEqual({ conductor, storage: 'https://override' });
  });
  it.each([
    { PEER_STORAGE_URLS: 'adam=other:8090' },
    { PEER_STORAGE_URLS: 'matthew=one,matthew=two' },
    { PEER_STORAGE_URLS: 'matthew=' },
    { CONDUCTOR_URLS: 'ws://other:4445' },
    { CONDUCTOR_URLS: conductor + ',matthew=ws://other:4445' },
  ])('rejects missing or ambiguous peers %o', (env) => {
    expect(() => stewardPeers(human, { ...topology, ...env })).toThrow('OPERATOR_STEWARD');
  });
  it('never enables peer authoring on staging or a lookalike hostname', async () => {
    vi.stubEnv('OPERATOR_STEWARD_FROM_PEERS', 'true');
    for (const url of [
      'https://doorway-staging.elohim.host',
      'https://doorway-alpha.elohim.host.invalid',
    ]) {
      await expect(seedConfiguredOperatorBindings(url)).rejects.toThrow('ALPHA_ONLY');
    }
  });
});

const agent = new Uint8Array(39).fill(1);
const hash = new Uint8Array(39).fill(2);
const body = buildOperatorCommitmentBody(defaultM5Bindings({})[1], 'uhCAk-adam-login');
const row = {
  ...body,
  state: 'created',
  finished: false,
  inScopeOf: JSON.parse(body.inScopeOf),
  resourceClassifiedAs: JSON.parse(body.resourceClassifiedAs),
  metadata: JSON.parse(body.metadataJson),
  dhtAnchorHash: encodeHashToBase64(hash),
};

function fixture(opts: { human?: string; steward?: boolean; author?: Uint8Array } = {}) {
  const cell = (id: number) => [
    { type: 'provisioned', value: { cell_id: [new Uint8Array([id]), agent] } },
  ];
  const close = vi.fn(async () => {});
  vi.spyOn(AdminWebsocket, 'connect').mockResolvedValue({
    listApps: async () => [
      {
        installed_app_id: 'elohim',
        agent_pub_key: agent,
        cell_info: { imagodei: cell(1), lamad: cell(2) },
      },
    ],
    authorizeSigningCredentials: vi.fn(),
    issueAppAuthenticationToken: async () => ({ token: [1] }),
    client: { close },
  } as unknown as AdminWebsocket);
  const callZome = vi.fn(async ({ fn_name }: { fn_name: string }) => {
    switch (fn_name) {
      case 'get_my_human':
        return { id: opts.human ?? human };
      case 'is_bootstrap_steward':
        return opts.steward ?? true;
      case 'create_rea_commitment':
        return { action_hash: hash };
      case 'get_record_for_action':
        return {
          record: encode({
            signed_action: {
              hashed: {
                hash,
                content: { header: { author: opts.author ?? agent }, data: { type: 'Create' } },
              },
            },
          }),
        };
      default:
        throw new Error(fn_name);
    }
  });
  vi.spyOn(AppWebsocket, 'connect').mockResolvedValue({
    callZome,
    client: { close },
  } as unknown as AppWebsocket);
  const getCommitment = vi.fn(async (_id: string) => Response.json(row));
  return {
    callZome,
    getCommitment,
    close,
    run: () => authorThroughSteward(human, conductor, [body], { getCommitment }),
  };
}

describe('operator commitment through the installed steward', () => {
  it('uses the selected conductor to write and only GETs the matching storage projection', async () => {
    vi.stubEnv('OPERATOR_STEWARD_FROM_PEERS', 'true');
    vi.stubEnv('OPERATOR_STEWARD_STORAGE_URL', '');
    vi.stubEnv('PEER_STORAGE_URLS', topology.PEER_STORAGE_URLS);
    vi.stubEnv('CONDUCTOR_URLS', topology.CONDUCTOR_URLS);
    const binding = defaultM5Bindings({})[1];
    vi.spyOn(humans, 'operatorAgentKeysFromLogin').mockResolvedValue(
      new Map([[binding.operatorHumanId, body.provider]]),
    );
    const fetch = vi.spyOn(globalThis, 'fetch').mockResolvedValue(Response.json(row));
    const f = fixture();
    await seedConfiguredOperatorBindings('https://doorway-alpha.elohim.host', [binding]);
    expect(AppWebsocket.connect).toHaveBeenCalledWith(
      expect.objectContaining({ url: new URL(conductor) }),
    );
    expect(f.callZome).toHaveBeenCalledWith(expect.objectContaining({ fn_name: 'create_rea_commitment' }));
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(fetch.mock.calls[0][0]).toBe(`${storage}/api/v1/commitments/${body.id}`);
    expect(fetch.mock.calls[0][1]?.method ?? 'GET').toBe('GET');
  });

  it('authors for the login key and verifies the same anchor after projection catches up', async () => {
    const f = fixture();
    f.getCommitment.mockResolvedValueOnce(new Response(null, { status: 404 }));
    await f.run();
    expect(f.callZome).toHaveBeenCalledWith(
      expect.objectContaining({
        fn_name: 'create_rea_commitment',
        payload: expect.objectContaining({
          provider: body.provider,
          id: body.id,
          in_scope_of: row.inScopeOf,
          resource_classified_as: ['*'],
        }),
      }),
    );
    expect(f.callZome.mock.calls.map(([c]) => c.fn_name)).toEqual([
      'get_my_human',
      'is_bootstrap_steward',
      'create_rea_commitment',
      'get_record_for_action',
    ]);
    expect(f.getCommitment).toHaveBeenCalledTimes(2);
    expect(f.close).toHaveBeenCalledTimes(2);
  });
  it.each([{ human: 'human-adam-firstman' }, { steward: false }])(
    'refuses before authoring %o',
    async (opts) => {
      const f = fixture(opts);
      await expect(f.run()).rejects.toThrow('OPERATOR_STEWARD');
      expect(f.callZome.mock.calls.map(([c]) => c.fn_name)).not.toContain('create_rea_commitment');
      expect(f.getCommitment).not.toHaveBeenCalled();
      expect(f.close).toHaveBeenCalledTimes(2);
    },
  );
  it('rejects a root created by a different author even when its id matches', async () => {
    const f = fixture({ author: hash });
    await expect(f.run()).rejects.toThrow('WRONG_ISSUER');
    expect(f.getCommitment).not.toHaveBeenCalled();
  });
  it.each([{ dhtAnchorHash: 'other' }, { resourceClassifiedAs: [] }, { state: 'cancelled' }])(
    'rejects mismatched projection %o',
    async (change) => {
      const f = fixture();
      f.getCommitment.mockResolvedValueOnce(Response.json({ ...row, ...change }));
      await expect(f.run()).rejects.toThrow('READBACK_MISMATCH');
    },
  );
});
