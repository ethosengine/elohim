/** Run from genesis/a2o with EPR_BIN, IROH_RELAY_BIN and the path to a two-role
 * fixture hApp. Each run owns fresh local conductors and a unique network seed.
 * The only peer introductions are signed agent infos exchanged by this fixture.
 */
import { strict as assert } from 'node:assert';
import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, openSync, readFileSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

import {
  AdminWebsocket,
  AppWebsocket,
  encodeHashToBase64,
  getSigningCredentials,
} from '@holochain/client';

const seed = randomUUID();
const passphrase = randomUUID();
const appId = 'meaning-fixture';
const base = resolve('../local-dev/meaning');
mkdirSync(base, { recursive: true });
const dir = mkdtempSync(resolve(base, 'trial-'));
const proposal = resolve(dir, 'proposal.json');
const bundle = resolve(process.argv[2] ?? '');
const processes = new Set<ChildProcess>();
const wsClientOptions = { origin: appId };

async function port() {
  const s = createServer();
  s.listen(0, '127.0.0.1');
  await once(s, 'listening');
  const address = s.address();
  assert(address && typeof address !== 'string');
  s.close();
  await once(s, 'close');
  return address.port;
}
function start(bin: string, args: string[], log: string) {
  const fd = openSync(resolve(dir, log), 'a');
  const child = spawn(bin, args, {
    stdio: ['pipe', fd, fd],
    env: { ...process.env, RUST_LOG: 'warn' },
  });
  processes.add(child);
  child.once('exit', () => processes.delete(child));
  child.stdin?.end(passphrase);
  return child;
}
async function poll<T>(read: () => Promise<T>, ready: (v: T) => boolean) {
  const stop = Date.now() + 120000;
  let last: unknown;
  do {
    try {
      const v = await read();
      if (ready(v)) return v;
      last = v;
    } catch (e) {
      last = e;
    }
    await delay(1500);
  } while (Date.now() < stop);
  throw new Error(
    'No matching observation in two minutes. Last read ' + String(last) + ' ' + JSON.stringify(last)
  );
}
function prepare(...args: string[]) {
  return JSON.parse(
    execFileSync(process.env.EPR_BIN ?? 'epr', ['flow', 'meaning', ...args, '--json'], {
      encoding: 'utf8',
    })
  );
}
async function peer(name: string, relay: number, resume = false) {
  const root = resolve(dir, name);
  mkdirSync(root, { recursive: true });
  const config = resolve(root, 'conductor.yaml');
  const adminPort = await port();
  writeFileSync(
    config,
    JSON.stringify({
      data_root_path: root,
      keystore: { type: 'lair_server_in_proc', lair_root: resolve(root, 'ks') },
      admin_interfaces: [
        { driver: { type: 'websocket', port: adminPort, allowed_origins: appId } },
      ],
      network: {
        bootstrap_url: 'http://127.0.0.1:1/',
        relay_url: 'http://localhost:' + relay + '/',
        target_arc_factor: 1,
        advanced: {
          irohTransport: { relayAllowPlainText: true },
          k2Gossip: {
            initiateIntervalMs: 1000,
            minInitiateIntervalMs: 1000,
            initialInitiateIntervalMs: 1000,
          },
        },
      },
    })
  );
  // The admin listener opens before the conductor has re-enabled its cells.
  // A resumed process gets its own log so a previous ready line cannot count.
  const log = name + (resume ? '-resumed' : '') + '.log';
  const child = start('holochain', ['--piped', '-c', config], log);
  const url = (p: number) => new URL('ws://127.0.0.1:' + p);
  let polls = 0;
  while (!readFileSync(resolve(dir, log), 'utf8').includes('Conductor ready.')) {
    assert.equal(child.exitCode, null, 'Conductor stopped. See ' + log);
    assert(polls < 360, 'Conductor startup timed out. See ' + log);
    polls++;
    await delay(500);
  }
  const admin = await AdminWebsocket.connect({ url: url(adminPort), wsClientOptions });
  admin.defaultTimeout = 600000;
  if (!resume) {
    await admin.installApp({
      source: { type: 'path', value: bundle },
      network_seed: seed,
      installed_app_id: appId,
    });
    await admin.enableApp({ installed_app_id: appId });
  }
  const info = (await admin.listApps({})).find(a => a.installed_app_id === appId);
  assert(info);
  for (const role of ['lamad', 'imagodei']) {
    const cell = info.cell_info[role][0];
    assert(cell.type === 'provisioned');
    if (!getSigningCredentials(cell.value.cell_id))
      await admin.authorizeSigningCredentials(cell.value.cell_id);
  }
  const iface = await admin.attachAppInterface({
    port: 0,
    allowed_origins: appId,
    installed_app_id: appId,
  });
  const { token } = await admin.issueAppAuthenticationToken({ installed_app_id: appId });
  const ws = await AppWebsocket.connect({ url: url(iface.port), token, wsClientOptions });
  const call = <T>(fn_name: string, payload: unknown, role_name = 'lamad') =>
    ws.callZome<T>(
      {
        role_name,
        zome_name: role_name === 'lamad' ? 'content_store' : 'imagodei',
        fn_name,
        payload,
      },
      60000
    );
  return {
    admin,
    call,
    agent: encodeHashToBase64(info.agent_pub_key),
    async close() {
      if ('close' in ws.client && typeof ws.client.close === 'function') await ws.client.close();
      await admin.client.close();
      const exit = once(child, 'exit');
      child.kill('SIGTERM');
      await exit;
    },
    async found() {
      return (
        'collective:' +
        encodeHashToBase64(
          await call<Uint8Array>(
            'create_collective',
            {
              charter: name + ' counts reports only',
              display_name: name,
              salt: randomUUID().replaceAll('-', ''),
            },
            'imagodei'
          )
        )
      );
    },
    async submit(...args: string[]) {
      const req = prepare(...args);
      assert.equal(req.zome, 'content_store');
      return call<{ cid: string }>(req.function, req.input);
    },
  };
}
type Peer = Awaited<ReturnType<typeof peer>>;
async function introduce(peers: Peer[]) {
  const agent_infos = (
    await Promise.all(peers.map(p => p.admin.agentInfo({ dna_hashes: null })))
  ).flat();
  await Promise.all(peers.map(p => p.admin.addAgentInfo({ agent_infos })));
}
interface Observation {
  both_observed: boolean;
  closed: boolean;
  unresolved: number;
  approvals: Record<string, string>;
  responses: Record<string, string>;
}
async function main() {
  console.log('Trial directory', dir);
  const relay = await port();
  const cfg = resolve(dir, 'relay.toml');
  writeFileSync(
    cfg,
    'enable_relay = true\nhttp_bind_addr = "127.0.0.1:' +
      relay +
      '"\nenable_quic_addr_discovery = false\nenable_metrics = false\n'
  );
  start(process.env.IROH_RELAY_BIN ?? 'iroh-relay', ['--dev', '-c', cfg], 'relay.log');
  const [a, b, c] = await Promise.all(
    ['growers', 'kitchen', 'observer'].map(name => peer(name, relay))
  );
  assert.equal(new Set([a.agent, b.agent, c.agent]).size, 3);
  await introduce([a, b, c]);
  const growers = await a.found(),
    kitchen = await b.found();
  const input = JSON.parse(
    readFileSync('../../elohim/eprfs/fixtures/meaning-delivery.json', 'utf8')
  );
  input.collectives = [growers, kitchen].sort();
  writeFileSync(proposal, JSON.stringify(input));
  const local = prepare('compare', proposal);
  assert.equal(local.comparison.leftToRight, 'broader');
  assert.equal(local.authority, 'unverified');
  const action = (await a.submit('propose', proposal, new Date(Date.now() + 1800000).toISOString()))
    .cid;
  const received = resolve(dir, 'received.json');
  const transport = process.env.MEANING_TRANSPORT_TEST;
  if (transport) {
    writeFileSync(resolve(dir, 'collectives.json'), JSON.stringify(input.collectives));
    execFileSync(transport, ['meaning_claim_reaches_a_third_reader'], {
      env: { ...process.env, ELOHIM_MEANING_TRIAL: dir },
      timeout: 60000,
      stdio: 'inherit',
    });
    assert.equal(prepare('compare', received).proposalCid, local.proposalCid);
  } else {
    console.log('Governance only. No runtime transport evidence.');
  }
  const req = prepare('reading', transport ? received : proposal, action);
  console.log('Reviewing', action);
  const read = (p: Peer) => p.call<Observation>(req.function, req.input);
  await poll(
    () => read(b),
    v => !v.closed && !v.both_observed
  );
  await poll(
    () => read(c),
    v => !v.closed && !v.both_observed
  );
  await assert.rejects(
    c.submit('ratify', proposal, action, growers),
    /unproven collective mandate/
  );
  const first = await a.submit('ratify', proposal, action, growers);
  const dissent = await b.submit(
    'respond',
    proposal,
    action,
    'reject',
    'Report alone does not prove acceptance'
  );
  const disputed = await poll(
    () => read(c),
    v => v.responses[dissent.cid] === 'reject' && !v.both_observed
  );
  await b.submit('withdraw', dissent.cid, 'The shared rule counts only reports');
  const second = await b.submit('ratify', proposal, action, kitchen);
  const before = await poll(
    () => read(c),
    v => v.both_observed
  );
  assert.deepEqual(before.approvals, { [growers]: first.cid, [kitchen]: second.cid });
  console.log(JSON.stringify({ proposalCid: local.proposalCid, action, before }));
  await c.close();
  await b.submit('withdraw', second.cid, 'Kitchen withdrew consent');
  const back = await peer('observer', relay, true);
  assert.equal(back.agent, c.agent);
  await introduce([a, b, back]);
  const after = await poll(
    () => read(back),
    v =>
      !v.closed &&
      !v.both_observed &&
      v.unresolved === 0 &&
      v.approvals[growers] === first.cid &&
      !v.approvals[kitchen]
  );
  console.log(
    JSON.stringify({
      trial: 'meaning@1',
      transport: !!transport,
      proposalCid: local.proposalCid,
      comparison: local.comparison,
      predicates: input.predicates,
      first: first.cid,
      second: second.cid,
      dissent: dissent.cid,
      disputed,
      before,
      after,
    })
  );
  await Promise.all([a.close(), b.close(), back.close()]);
}
main()
  .catch(e => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(() => {
    for (const child of processes) child.kill('SIGTERM');
  });
