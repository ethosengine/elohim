// A sponsored runner and the device it serves, with throwaway keys and a stand-in epr. No real key, store or provider is read.
import { createHash, generateKeyPairSync, sign } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { superviseMiss } from './scripts/jenkins-supervisor.mjs';
import { readRecord, unseal, waitForReturns, wantedMisses } from './sponsored-carry.mjs';

const B58 = '123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz';
export function didOf(publicKey) {
  let did = '';
  for (let n = BigInt(`0xed01${Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url').toString('hex')}`); n; n /= 58n) did = B58[Number(n % 58n)] + did;
  return `did:key:z${did}`;
}
export function newKey() {
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  return { privateKey, did: didOf(publicKey), sign: bytes => sign(null, bytes, privateKey) };
}

export const GRANT = `bafyrei${'g'.repeat(52)}`;
export const EVENT = `bafyrei${'e'.repeat(52)}`;
export const ENVIRONMENT = `sha256:${'1'.repeat(64)}`;
export const material = project => JSON.stringify({ v: 3, project, run: {}, runner: 'r', recipeFile: 'f', manifest: 'm' });
export const closureOf = project => createHash('sha256').update(material(project)).digest('hex');
export const missRow = (project, more = {}) => ({ event: EVENT, project, commit: 'c'.repeat(40), ref: 'refs/heads/self/one', closure: closureOf(project), ...more });
export const openMisses = (device, misses) => Buffer.from(JSON.stringify({ type: 'open-misses', epoch: 1, device, head: {}, misses, sig: '' }));

/** `over` replaces a part: pins, grant (fields of the bound), misses, expiresAtMs, missStatus, adapter verbs. */
export function carry(t, over = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'sponsored-carry-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const name of ['state', 'box', 'head/current']) mkdirSync(join(dir, name), { recursive: true });
  writeFileSync(join(dir, 'head/current/epr'), '', { mode: 0o700 });
  const service = newKey();
  const device = newKey().did;
  const pins = { provider: 'jenkins', sponsor: 'human:someone', service: service.did, grant: GRANT, device, execRoot: 'd'.repeat(40), ...over.pins };
  const misses = over.misses ?? [missRow('tool')];
  const missRecord = openMisses(device, misses);
  const bound = { kind: 'service-grant@1', service: 'service:jenkins', mode: 'gate-only', steward: 'human:someone', runner: service.did,
    projects: ['tool', 'other'], refs: ['self/one'], validFrom: '2026-01-01T00:00:00Z', validUntil: '2100-01-01T00:00:00Z', ...over.grant };
  const calls = [];
  const fixture = {
    dir, service, pins, misses, missRecord, bound, calls, grantStatus: 0,
    root: dir,
    env: { EPR_STORE: join(dir, 'head') },
    spawn(command, args, options) {
      if (command === 'git') return { status: 0, stdout: join(dir, '.git') };
      if (args[1] === 'miss-verify') {
        calls.push('miss-verify');
        if (over.missStatus || args[3] !== device || !Buffer.from(options.input).equals(missRecord)) return { status: 1, stdout: '' };
        return { status: 0, stdout: JSON.stringify({ device, issuedAtMs: 0, expiresAtMs: over.expiresAtMs ?? Date.now() + 60_000, misses, means: '' }) };
      }
      calls.push('verify-grant');
      if (fixture.grantStatus) return { status: fixture.grantStatus, stdout: '' };
      return { status: 0, stdout: JSON.stringify({ status: 'verified', commitment: args[3], checks: [{ passed: true }], verifiedBound: fixture.bound }) };
    },
    adapter: {
      measure: job => { calls.push('measure'); fixture.job = job; return { material: material(job.project), execRootCommit: job.execRootCommit, environment: ENVIRONMENT, gateChanged: false }; },
      launch: job => { calls.push('launch'); fixture.launched = job; return { runId: 'gate-worker#7' }; },
      outcome: ({ runId }) => { calls.push('outcome'); return { runId, environment: ENVIRONMENT, observedBy: 'container-runtime', ended: 'exited', exitCode: 0 }; },
      stop: what => { calls.push('stop'); fixture.stopped = what; },
      ...over.adapter,
    },
    run: (more = {}) => superviseMiss({ root: dir, env: fixture.env, spawn: fixture.spawn, pins, missRecord, event: EVENT, adapter: fixture.adapter,
      sign: service.sign, state: join(dir, 'state'), outbox: join(dir, 'box'), execRootCheck: () => true, gateChange: () => false, ...more }),
    files: () => readdirSync(join(dir, 'box')).sort(),
    text: cid => readFileSync(join(dir, 'box', `${cid}.carry`), 'utf8'),
    record: cid => unseal(fixture.text(cid), service.did).record,
    kinds: () => fixture.files().map(name => fixture.record(name.replace('.carry', '')).kind).sort(),
    context: (more = {}) => ({ wanted: wantedMisses(missRecord, device), pins, root: dir, env: fixture.env, spawn: fixture.spawn, execRootCheck: () => true, ...more }),
    lookup: cid => { try { return fixture.text(cid); } catch { return null; } },
    read: (name, text, more) => readRecord({ name, text, lookup: fixture.lookup, ...fixture.context(more) }),
    readCid: (cid, more) => fixture.read(`${cid}.carry`, fixture.text(cid), more),
    async wait(more = {}) {
      const said = [];
      const code = await waitForReturns({ inbox: join(dir, 'box'), deadline: Date.now() + 250, everyMs: 20, say: line => said.push(line), ...fixture.context(), ...more });
      return { code, said };
    },
  };
  return fixture;
}
