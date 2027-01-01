#!/usr/bin/env node
// sponsored-carry: the records of a gate that a sponsored runner ran for a device, and the device's reading of them.
// (Station push-gate-pays-once/Jenkins-carry-return; design: specs/2026-12-05-jenkins-sponsored-carry.md.)
//
// SHADOW ONLY. A reading says what it would say and counts for nothing. No gate imports this file, it
// writes nothing, and a green here leaves the gate owed. Admission is station Jenkins-carry-admit.
//
// The form. A record is one line of text, `<body>.<signature>`, both base64url without padding. `body` is
// the UTF-8 JSON of one object below, with exactly those keys. The signature is the service key's Ed25519
// over the repository's transcript v1 (elohim/epr/src/signature.rs) of (DOMAIN, EPOCH, scheme 0, multikey,
// body), so epr can check the same bytes and no signature made for another purpose can pass for one of these.
// The record's address is the raw CID of the whole line, and its file is named `<CID>.carry`.
//   claim    one runner intends to run one miss until `until`. It holds nobody back but that runner's own twin.
//   release  the claim has ended and there is no verdict. It has no exit, so it cannot be read as a failure.
//   return   the gate ran. Names shared with epr's carrier record (admit/carrier.rs) mean the same there.
//            `gateChanged` is true when the commit changes programs that judge gates. Its pass is then only the
//            word of its own runner, so the reading is `unusable`. A return that does not say is refused.
// Provider, sponsor, run id and source ref are fields. Nothing here knows a provider by name.
//
// WHAT IS TRUSTED, AND WHY. The candidate's code runs during the gate and may be root in its own container.
//   - The signature, because the service key is held by the supervisor (scripts/jenkins-supervisor.mjs),
//     outside every container a candidate runs in, and the device pins the public key itself.
//   - The pins (provider, sponsor, service, grant, own device): the operator's file on this device.
//   - The miss, because it is compared with the export this device signed and kept, not with what the record says.
//   - The grant, because epr on this device reads it from the steward's own store.
//   - The gate programs' bytes, because this device compares the commit's with the execution root's itself. The run
//     used the commit's own copy, so the record says `machinery: candidate`, never exec-root (admit/carrier.rs).
// Nothing else is. A file in the inbox is only bytes until its signature holds: whoever can write there,
// the candidate included, can at most leave something that is refused, and a refused file ends no wait.
// What no signature can give: the exit is the one the recipe's process gave. Code that takes over that process
// can end it with 0, as it can on a device. The recipe's envelope is that boundary (admit/carrier.rs).
//
//   node sponsored-carry.mjs wait --pins <file> --inbox <dir> --export <file> [--event <CID>]... [--for <seconds>] [--root <checkout>]
// Run it in the background: it ends once, on the first red or when every miss has an answer. Exit 0 every gate
// came back green; 1 the first red; 3 each has an answer and at least one is no verdict; 124 the time is up.
import { verify } from 'node:crypto';
import { readFileSync, readdirSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { parseArgs } from 'node:util';
import { pathToFileURL } from 'node:url';
import { EXEC_ROOT_MATCH, execRootRefusal } from './gate-evidence.mjs';
import { auditGrant, publicKey } from './gate-jenkins-shadow.mjs';
import { rawCid } from './scripts/brit-attest.mjs';

export const DOMAIN = 'elohim:sponsored-carry:v1:';
export const EPOCH = 1;
export const TYPE = 'sponsored-carry@1';
const MAX_RECORD = 16 * 1024;
const EXEC_ROOT_MS = 30_000;

const CID = /^baf[ky][a-z2-7]{50,100}$/;
const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const KEY = /^[0-9a-f]{64}$/;
const DID = /^did:key:z6Mk[1-9A-HJ-NP-Za-km-z]{44}$/;
const WORD = /^[a-zA-Z0-9_.-]{1,100}$/;
const REF = /^[a-zA-Z0-9_./-]{1,200}$/;
const is = form => value => typeof value === 'string' && form.test(value);
const time = value => typeof value === 'string' && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$/.test(value) && !Number.isNaN(Date.parse(value));
const shape = fields => value => value !== null && typeof value === 'object' && !Array.isArray(value)
  && JSON.stringify(Object.keys(value)) === JSON.stringify(Object.keys(fields))
  && Object.entries(fields).every(([name, ok]) => ok(value[name]));

const SPONSOR = is(/^[a-z]+:[a-zA-Z0-9_.-]{1,100}$/);
const MISS = shape({ record: is(CID), device: is(DID), event: is(CID), ref: is(REF) });
const COMMON = { type: value => value === TYPE, kind: is(WORD), service: is(DID), grant: is(CID) };
const WORK = { miss: MISS, project: is(WORD), commit: is(OID), closure: is(KEY), execRootCommit: is(OID) };
const FORMS = {
  claim: shape({ ...COMMON, worker: shape({ provider: is(WORD), sponsor: SPONSOR }), ...WORK, claimedAt: time, until: time }),
  release: shape({ ...COMMON, claim: is(CID), event: is(CID), releasedAt: time, reason: is(/^[ -~]{1,200}$/) }),
  return: shape({
    ...COMMON, claim: is(CID),
    worker: shape({ provider: is(WORD), sponsor: SPONSOR, runId: is(/^[a-zA-Z0-9_.:/#-]{1,200}$/), sourceRef: is(REF) }),
    ...WORK, machinery: value => value === 'candidate', gateChanged: value => typeof value === 'boolean', environment: is(/^sha256:[0-9a-f]{64}$/),
    startedAt: time, exitedAt: time, exitObservedBy: value => value === 'container-runtime',
    exitStatus: value => verdictOf(value) !== null,
  }),
};

/**
 * `green`, `red`, or null when an exit says nothing about the code. The gate passes its recipe's own code on,
 * and cargo's red is 101. 75 is "come back later", 124 a time limit, and from 126 the shell could not run it
 * or a signal (out of memory, a stopped pod) ended it.
 */
export function verdictOf(exit) {
  if (!Number.isInteger(exit) || exit < 0 || exit === 75 || exit >= 124) return null;
  return exit === 0 ? 'green' : 'red';
}

/** A grant names short branch names, so `refs/heads/x` is `x`; any other ref keeps its kind. */
export const grantRef = ref => String(ref).replace(/^refs\/(?:heads\/)?/, '');
export const grantRefs = (...refs) => [...new Set(refs.map(grantRef))];

/** What the operator pinned, or an error that names the field. `execRoot` is the supervisor's alone. */
export function readPins(pins, fields = ['provider', 'sponsor', 'service', 'grant', 'device']) {
  const forms = { provider: is(WORD), sponsor: SPONSOR, service: is(DID), grant: is(CID), device: is(DID), execRoot: is(OID) };
  for (const name of fields) if (!forms[name](pins?.[name])) throw new Error(`pin ${name} is missing or malformed`);
  return Object.fromEntries(fields.map(name => [name, pins[name]]));
}

/** Transcript v1 of `body` for the Ed25519 key that `did` names. */
export function transcript(body, did, domain = DOMAIN, epoch = EPOCH) {
  const key = Buffer.concat([Buffer.from([0xed, 0x01]), Buffer.from(publicKey(did).key.x, 'base64url')]);
  const u16 = n => { const b = Buffer.alloc(2); b.writeUInt16BE(n); return b; };
  return Buffer.concat([u16(Buffer.byteLength(domain)), Buffer.from(domain), u16(epoch), u16(0), u16(key.length), key, body]);
}

/** `record` signed by the service it names, as `{ cid, text }`. `sign` gets the transcript and answers 64 bytes. */
export async function seal(record, sign) {
  if (!FORMS[record.kind]?.(record)) throw new Error('not a sponsored-carry record');
  const body = Buffer.from(JSON.stringify(record));
  const bytes = transcript(body, record.service);
  const signature = await sign(bytes);
  if (!Buffer.isBuffer(signature) || signature.length !== 64 || !verify(null, bytes, publicKey(record.service), signature)) {
    throw new Error('the signer does not hold the pinned service key');
  }
  const text = `${body.toString('base64url')}.${signature.toString('base64url')}`;
  return { cid: rawCid(Buffer.from(text)), text };
}

/** The record in `text` when `service` signed it, as `{ record }`, else `{ why }`. */
export function unseal(text, service) {
  if (text.length > MAX_RECORD || !/^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]{86}$/.test(text)) return { why: 'not a sponsored-carry record' };
  const [body, signature] = text.split('.').map(part => Buffer.from(part, 'base64url'));
  if (`${body.toString('base64url')}.${signature.toString('base64url')}` !== text) return { why: 'not a sponsored-carry record' };
  if (!verify(null, transcript(body, service), publicKey(service), signature)) return { why: 'the pinned service did not sign it' };
  let record;
  try { record = JSON.parse(body.toString('utf8')); } catch { return { why: 'not a sponsored-carry record' }; }
  // One text per record: a repeated key or another spelling could be read differently elsewhere.
  if (!Object.hasOwn(FORMS, record?.kind) || !FORMS[record.kind](record) || JSON.stringify(record) !== body.toString('utf8')) {
    return { why: 'signed, in a form not known here' };
  }
  if (record.service !== service) return { why: 'the record names another service' };
  return { record };
}

/** The misses of an export this device signed and kept, each with what a record must say of it. */
export function wantedMisses(bytes, device) {
  const kept = JSON.parse(bytes);
  if (kept.type !== 'open-misses' || kept.device !== device || !Array.isArray(kept.misses)) throw new Error('the export is not this device\'s open misses');
  const record = rawCid(bytes);
  return kept.misses.map(({ event, project, commit, ref, closure }) => ({ miss: { record, device, event, ref }, project, commit, closure }));
}

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const EMPTY = { state: 'refused', later: false };

/**
 * What one inbox file says about `wanted`: `{ state: 'green'|'red'|'unusable'|'released'|'refused', why, line, later }`, or
 * null when it is about another miss or is only a claim. `later` marks a refusal that a later look could change.
 */
export function readRecord({ name, text, wanted, lookup, pins, root, env, spawn = spawnSync, now = Date.now(), execRootCheck = execRootMatches }) {
  const refuse = (why, later = false) => ({ ...EMPTY, later, why, line: `[sponsored] ${name.replace(/[^\w.-]/g, '?').slice(0, 20)} refused: ${why} (shadow; counts for nothing)` });
  if (`${rawCid(Buffer.from(text))}.carry` !== name) return refuse('its name is not its address');
  const opened = unseal(text, pins.service);
  if (!opened.record) return refuse(opened.why);
  const { record } = opened;
  const event = record.miss?.event ?? record.event;
  const want = wanted.find(one => one.miss.event === event);
  if (!want || record.kind === 'claim') return null;
  if (record.grant !== pins.grant) return refuse('another grant');

  const claimText = lookup(record.claim);
  if (claimText === null) return refuse('its claim is not here', true);
  const claim = rawCid(Buffer.from(claimText)) === record.claim ? unseal(claimText, pins.service).record : null;
  if (claim?.kind !== 'claim' || claim.grant !== record.grant) return refuse('its claim does not hold');
  // The claim repeats the whole miss, so this is also the check that a release is of this very miss.
  for (const field of ['miss', 'project', 'commit', 'closure']) {
    if (!same(claim[field], want[field])) return refuse(`its claim is for another ${field}`);
  }
  const label = `[sponsored] ${want.project} ${want.commit.slice(0, 9)} ${pins.provider} (${pins.sponsor})`;
  if (record.kind === 'release') {
    return { state: 'released', later: false, why: record.reason, line: `${label}: no verdict: ${record.reason}. The gate is this device's (shadow; counts for nothing)` };
  }

  for (const field of ['miss', 'project', 'commit', 'closure']) if (!same(record[field], want[field])) return refuse(`another ${field}`);
  if (record.execRootCommit !== claim.execRootCommit) return refuse('another execution root than it claimed');
  const { provider, sponsor } = record.worker;
  if (provider !== pins.provider || sponsor !== pins.sponsor || !same(claim.worker, { provider, sponsor })) return refuse('another provider or sponsor');
  const [claimed, started, exited, until] = [claim.claimedAt, record.startedAt, record.exitedAt, claim.until].map(Date.parse);
  if (!(claimed <= started && started <= exited && exited <= until && exited <= now)) return refuse('its times do not hold together');

  let bound = null;
  try {
    bound = auditGrant({ root, env, spawn, pins, project: record.project, refs: grantRefs(record.miss.ref, record.worker.sourceRef) });
  } catch { /* unreadable, said below */ }
  // Standing is read as of now: epr has no reading of a service grant at a past time yet. So a grant that ended
  // since the run refuses it too, which costs a run and admits nothing.
  if (!bound) return refuse('no live grant that this device can read covers it', true);
  if (!(Date.parse(bound.validFrom) <= started && exited < Date.parse(bound.validUntil))) return refuse('it ran outside the grant\'s time');
  const machinery = execRootCheck({ root, execRoot: record.execRootCommit, commit: record.commit, project: record.project, spawn });
  if (machinery !== true) return refuse(`execution root: ${machinery}`, true);

  if (record.gateChanged) {
    return { state: 'unusable', later: false, why: 'the commit changes what judges it', line: `${label} run ${record.worker.runId}: not usable: the commit changes what judges it, exit ${record.exitStatus} (shadow; counts for nothing)` };
  }
  const state = verdictOf(record.exitStatus);
  return { state, later: false, why: `exit ${record.exitStatus}`, line: `${label} run ${record.worker.runId}: ${state} for this exact closure, exit ${record.exitStatus} at ${record.exitedAt}`
    + `; carrier: ${provider}; basis: under-grant; independence: none (shadow; counts for nothing, the gate is still owed)` };
}

/** True when the candidate's committed gate machinery is the execution root's and that root is in dev, else why not. */
export function execRootMatches({ root, execRoot, commit, project, spawn = spawnSync }) {
  const answer = execRootRefusal({ root, base: execRoot, head: commit, project, spawn, deadline: performance.now() + EXEC_ROOT_MS });
  return answer === EXEC_ROOT_MATCH ? true : answer;
}

const readText = path => { try { return readFileSync(path, 'utf8'); } catch { return null; } };

/** Reads the inbox until the first red, an answer for every miss, or `deadline`; the answer is the exit code. */
export async function waitForReturns({ inbox, wanted, deadline, everyMs = 5000, say, ...context }) {
  const answers = new Map();
  const settled = new Set();
  const said = new Map();
  for (;;) {
    let names = [];
    try { names = readdirSync(inbox).filter(name => name.endsWith('.carry')).sort(); } catch { /* not there yet */ }
    for (const name of names) {
      if (settled.has(name)) continue;
      const text = readText(join(inbox, name));
      if (text === null) continue;
      const reading = readRecord({ ...context, name, text, wanted, lookup: cid => readText(join(inbox, `${cid}.carry`)) });
      if (!reading?.later) settled.add(name);
      if (!reading) continue;
      if (said.get(name) !== reading.line) { said.set(name, reading.line); say(reading.line); }
      if (reading.state === 'refused') continue;
      if (reading.state === 'red') return 1;
      const event = wantedEvent(text);
      if (answers.get(event) !== 'green') answers.set(event, reading.state);
    }
    const open = wanted.filter(one => !answers.has(one.miss.event));
    if (!open.length) return [...answers.values()].every(state => state === 'green') ? 0 : 3;
    const left = deadline - Date.now();
    if (left <= 0) {
      say(`[sponsored] no answer in time for ${open.map(one => one.project).join(', ')}. The gates are this device's`);
      return 124;
    }
    await sleep(Math.min(everyMs, left));
  }
}

function wantedEvent(text) {
  const record = JSON.parse(Buffer.from(text.split('.')[0], 'base64url'));
  return record.miss?.event ?? record.event;
}

async function main() {
  const text = { type: 'string' };
  const { values, positionals } = parseArgs({ allowPositionals: true, options: {
    pins: text, inbox: text, export: text, root: text, for: text, event: { type: 'string', multiple: true },
  } });
  const seconds = Number(values.for ?? 3 * 3600);
  if (positionals.join() !== 'wait' || !values.pins || !values.inbox || !values.export || !(seconds > 0)) {
    throw new Error('usage: sponsored-carry.mjs wait --pins <file> --inbox <dir> --export <file> [--event <CID>]... [--for <seconds>] [--root <checkout>]');
  }
  const pins = readPins(JSON.parse(readFileSync(values.pins, 'utf8')));
  const all = wantedMisses(readFileSync(values.export), pins.device);
  const wanted = values.event ? all.filter(one => values.event.includes(one.miss.event)) : all;
  if (!wanted.length || (values.event && wanted.length !== new Set(values.event).size)) throw new Error('the export does not hold each miss asked for');
  process.exitCode = await waitForReturns({ inbox: values.inbox, wanted, pins, root: values.root ?? process.cwd(), env: process.env,
    deadline: Date.now() + seconds * 1000, say: line => console.log(line) });
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(error => { console.error(`sponsored-carry: ${error.message}`); process.exitCode = 2; });
}
