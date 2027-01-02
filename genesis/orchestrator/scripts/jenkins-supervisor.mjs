#!/usr/bin/env node
// Install outside the checkout. Only the operator supplies the isolated executor,
// native verifier environment and signing callback. No candidate-facing signing API.
//
// Two ways in. `superviseGate` signs a receipt for a build that its caller already chose (the Edge job).
// `superviseMiss` runs one wanted miss of a device and returns the records of ../sponsored-carry.mjs
// (station push-gate-pays-once/Jenkins-carry-return).
//
// superviseMiss: WHO IS BELIEVED. The candidate's code may be root in the container that runs it. So its
// workspace, its log, its artifacts and anything it says about its own exit are never read here.
//   the miss       epr checks the device's signature on it; the operator pins which device.
//   the grant      epr reads it from the steward's store: before the claim, before the launch, after the exit.
//   exec root      the operator pins the commit; this process compares the candidate's committed machinery with it.
//   the closure    this process hashes the key material itself. The material comes from `adapter.measure`, which runs
//                  the execution root's own programs over the candidate's tree as data, before any of its code has run.
//   gateChanged    whether the commit changes programs that judge gates. This process works it out from the commit's
//                  changed paths (../gate-change-class.mjs). The runner's programs may know more kinds of such a change
//                  than this list does, so a yes of either is recorded as yes. A runner that does not say is refused.
//   the exit       `adapter.outcome` reads it from the container runtime, which the candidate does not write to.
//                  Jenkins' own result of an `sh` step does not do: that step writes its exit status to a
//                  file in the workspace, where the candidate can change it.
//   the identity   project, commit and closure are this process's own. None is copied from an answer. An answer has
//                  to name the run that `launch` named and the image digest that `measure` was made in.
//   the times      this process's clock.
// The key is used here and nowhere else: the adapter is handed a job, never the signer, the key's path or the pins.
//
// The adapter is the provider's half, supplied by the operator. `job` is { project, commit, ref, sourceRef, closure,
// execRootCommit, claim }, frozen. Each verb may answer a promise:
//   admit(job)          { admitted: true } | { admitted: false, reason }     optional; capacity and what the recipe needs
//   measure(job)        { material, execRootCommit, environment, gateChanged }   environment is the image's sha256 digest
//   launch(job)         { runId }                                            job also holds `environment`
//   outcome({ runId })  { runId, environment, observedBy: 'container-runtime', ended: 'exited'|'signaled'|..., exitCode }
//   stop({ claim, runId })  ends what was started for the claim; runId is null when launch gave none
import { existsSync, lstatSync, mkdirSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { join, resolve, sep } from 'node:path';
import { createHash, createPrivateKey, sign as signBytes, verify } from 'node:crypto';
import { parseArgs } from 'node:util';
import { pathToFileURL } from 'node:url';
import { deviceEprResolution } from '../device-epr.mjs';
import { withFileLock } from '../file-lock.mjs';
import { changeClass } from '../gate-change-class.mjs';
import { DEFAULT_PIPELINE, auditGrant, auditJenkins, jenkinsMethod, pipelineName, publicKey } from '../gate-jenkins-shadow.mjs';
import { TYPE, execRootMatches, grantRefs, readPins, seal, verdictOf } from '../sponsored-carry.mjs';
import { rawCid } from './brit-attest.mjs';

export async function superviseGate({ root, env, spawn, execute, sign, request }) {
  const { project, branch, commit, build, material } = request;
  const pipeline = request.pipeline ?? DEFAULT_PIPELINE;
  const method = jenkinsMethod(material);
  const key = createHash('sha256').update(material).digest('hex');
  if (!method || !pipelineName(pipeline) || JSON.parse(material).project !== project || !/^[a-f0-9]{40}(?:[a-f0-9]{24})?$/.test(commit)
      || !Number.isSafeInteger(build) || build < 1 || request.gateOnly !== true
      || request.key !== key || request.method !== method || typeof sign !== 'function') throw Error('invalid gate request');
  const audit = () => auditJenkins({ root, env, spawn, project, branch });
  const bound = audit();
  if (!bound) throw Error('service grant unavailable');
  const startedAt = new Date().toISOString();
  const actual = await execute({ project, branch, commit, build, key, method, gateOnly: true });
  const exitedAt = new Date().toISOString();
  if (actual.project !== project || actual.commit !== commit || actual.branch !== branch || actual.build !== build
      || actual.material !== material || actual.gateOnly !== true || actual.reused !== false
      || ![0, 1].includes(actual.exitCode) || JSON.stringify(audit()) !== JSON.stringify(bound)) {
    throw Error('unverified gate execution');
  }
  const bytes = Buffer.from(JSON.stringify({
    type: 'jenkins-gate-execution@1', pipeline, project, branch, commit, build, key, method,
    runner: bound.runner, grant: env.GATE_JENKINS_GRANT, gateOnly: true, result: actual.exitCode ? 'FAILURE' : 'SUCCESS',
    validFrom: bound.validFrom, validUntil: bound.validUntil, startedAt, exitedAt,
  }));
  const signature = await sign(bytes);
  if (!Buffer.isBuffer(signature) || signature.length !== 64) throw Error('invalid signature');
  const receipt = bytes.toString('base64url') + '.' + signature.toString('base64url');
  if (!verify(null, bytes, publicKey(bound.runner), signature) || receipt.length > 4096) throw Error('invalid receipt');
  return receipt;
}

// The supervisor owns a fresh per-build outbox. Jenkins receives only the
// completed file, never the signing interface or a writable mount of the outbox.
export async function exportExecution(options, outbox) {
  const receipt = await superviseGate(options);
  writeFileSync(join(outbox, 'gate-execution.txt'), receipt, { flag: 'wx', mode: 0o644 });
}

const PINS = ['provider', 'sponsor', 'service', 'grant', 'device', 'execRoot'];
const LIMIT_MS = 2 * 3600 * 1000;

/** The one miss of `event` in a signed export, as epr verified it for the pinned device, or `{ why }`. */
function verifiedMiss({ root, env, spawn, pins, missRecord, event }) {
  const epr = deviceEprResolution({ env, warn: () => {} });
  if (epr.why) return { why: 'no epr to check the miss with' };
  const r = spawn(epr.command, ['peer', 'miss-verify', '--device', pins.device, '-'],
    { cwd: root, input: missRecord, encoding: 'utf8', timeout: 30_000, maxBuffer: 64 * 1024 * 1024 });
  if (r.error || r.status !== 0) return { why: 'epr did not verify the miss record for the pinned device' };
  const answer = JSON.parse(r.stdout);
  const rows = answer.misses.filter(row => row.event === event);
  if (answer.device !== pins.device || rows.length !== 1) return { why: 'the verified record does not hold that miss' };
  return { ...rows[0], expiresAtMs: answer.expiresAtMs };
}

/**
 * Does `commit` change a program that judges gates, against its merge base with origin/dev? True when that
 * cannot be read. Every changed path is asked: the class of the whole change can be `high`, which would hide one.
 */
export function gateChangeOf({ root, commit, spawn = spawnSync }) {
  const change = changeClass({ root, head: commit, spawn });
  return change.class === 'governance' || change.paths.some(row => row.class === 'governance');
}

/** A stop that carries the reason the requester is given. Anything else thrown is only `the run failed`. */
class NoVerdict extends Error {}

async function before(until, promise) {
  let timer;
  const late = new Promise((_, no) => { timer = setTimeout(() => no(new NoVerdict('the time of the claim was up')), Math.max(0, until - Date.now())); });
  try { return await Promise.race([promise, late]); } finally { clearTimeout(timer); }
}

/**
 * Runs one miss. Answers `declined` (nothing was claimed and nothing is written), `released` (a claim that
 * ended without a verdict) or `returned`. The records go to `outbox` under their own addresses. `state` is
 * this supervisor's directory of live claims, so that a second one does not run the same miss.
 */
export async function superviseMiss({ root, env = process.env, spawn = spawnSync, pins: given, missRecord, event, sourceRef, adapter, sign,
  state, outbox, limitMs = LIMIT_MS, execRootCheck = execRootMatches, gateChange = gateChangeOf }) {
  const pins = readPins(given, PINS);
  const declined = why => ({ state: 'declined', why });
  const miss = verifiedMiss({ root, env, spawn, pins, missRecord, event });
  if (miss.why) return declined(miss.why);
  const { project, commit, closure, ref } = miss;
  const from = sourceRef ?? ref;
  const standing = () => auditGrant({ root, env, spawn, pins, project, refs: grantRefs(ref, from) });
  const bound = standing();
  if (!bound) return declined('no live grant covers this project and ref');
  const machinery = execRootCheck({ root, execRoot: pins.execRoot, commit, project, spawn });
  if (machinery !== true) return declined(`execution root: ${machinery}`);
  const gateChanged = gateChange({ root, commit, spawn });
  const work = { miss: { record: rawCid(Buffer.from(missRecord)), device: pins.device, event, ref }, project, commit, closure, execRootCommit: pins.execRoot };
  const plan = { project, commit, ref, sourceRef: from, closure, execRootCommit: pins.execRoot };
  const room = adapter.admit ? await adapter.admit(Object.freeze({ ...plan, claim: null })) : { admitted: true };
  if (room?.admitted !== true) return declined(`no capacity: ${room?.reason ?? 'not admitted'}`);

  const put = async record => {
    const { cid, text } = await seal({ type: TYPE, ...record }, sign);
    // Renamed into place, so a reader sees a whole record or none.
    const path = join(outbox, `${cid}.carry`);
    writeFileSync(`${path}.part`, text, { mode: 0o644 });
    renameSync(`${path}.part`, path);
    return cid;
  };
  const common = { service: pins.service, grant: pins.grant };
  const worker = { provider: pins.provider, sponsor: pins.sponsor };
  const claimedAt = Date.now();
  const until = Math.min(claimedAt + limitMs, Date.parse(bound.validUntil));
  const live = join(state, `${event}.json`);
  const taken = withFileLock(live, () => {
    const held = existsSync(live) ? JSON.parse(readFileSync(live, 'utf8')) : null;
    if (held && (held.returned || Date.now() < held.until)) return held;
    writeFileSync(live, JSON.stringify({ until }));
    return null;
  });
  if (taken) return declined(taken.returned ? 'this miss already has a return' : 'another attempt holds this miss');

  let claim = null, runId = null, started = false;
  try {
    claim = await put({ kind: 'claim', ...common, worker, ...work, claimedAt: new Date(claimedAt).toISOString(), until: new Date(until).toISOString() });
    const job = { ...plan, claim };
    started = true;
    const measured = await before(until, adapter.measure(Object.freeze({ ...job })));
    if (measured.execRootCommit !== pins.execRoot) throw new NoVerdict('the runner holds another execution root');
    const key = createHash('sha256').update(measured.material).digest('hex');
    if (key !== closure || JSON.parse(measured.material).project !== project) throw new NoVerdict('the runner computes another closure');
    if (typeof measured.gateChanged !== 'boolean') throw new NoVerdict('the runner does not say whether the commit changes what judges it');
    if (Date.now() >= miss.expiresAtMs) throw new NoVerdict('the miss expired before the launch');
    const still = () => JSON.stringify(standing()) === JSON.stringify(bound);
    if (!still()) throw new NoVerdict('the grant changed before the launch');

    const startedAt = new Date().toISOString();
    ({ runId } = await before(until, adapter.launch(Object.freeze({ ...job, environment: measured.environment }))));
    const seen = await before(until, adapter.outcome({ runId }));
    const exitedAt = new Date().toISOString();
    if (seen.observedBy !== 'container-runtime') throw new NoVerdict('the exit was not read from the container runtime');
    if (seen.runId !== runId || seen.environment !== measured.environment) throw new NoVerdict('the exit is of another run or image');
    if (seen.ended !== 'exited' || verdictOf(seen.exitCode) === null) throw new NoVerdict('the run ended without a verdict');
    if (!still()) throw new NoVerdict('the grant changed during the run');
    const cid = await put({ kind: 'return', ...common, claim, worker: { ...worker, runId, sourceRef: from }, ...work, machinery: 'candidate',
      gateChanged: gateChanged || measured.gateChanged,
      environment: measured.environment, startedAt, exitedAt, exitObservedBy: seen.observedBy, exitStatus: seen.exitCode });
    writeFileSync(live, JSON.stringify({ until, returned: cid }));
    return { state: 'returned', claim, return: cid, exitStatus: seen.exitCode };
  } catch (error) {
    const why = error instanceof NoVerdict ? error.message : 'the run failed';
    if (started) await before(Date.now() + 30_000, Promise.resolve().then(() => adapter.stop({ claim, runId }))).catch(() => {});
    rmSync(live, { force: true });
    if (claim) await put({ kind: 'release', ...common, claim, event, releasedAt: new Date().toISOString(), reason: why });
    return { state: 'released', claim, why, ...(error instanceof NoVerdict ? {} : { error }) };
  }
}

/** A signer over an Ed25519 key file (PKCS#8 PEM) that only its user can read and that no checkout holds. */
export function keyFileSigner(path, root) {
  const real = realpathSync(path);
  const stat = lstatSync(real);
  if (!stat.isFile() || (stat.mode & 0o077) !== 0) throw new Error('the service key file is readable by others');
  if (real.startsWith(realpathSync(root) + sep)) throw new Error('the service key file is inside the checkout');
  const key = createPrivateKey(readFileSync(real));
  if (key.asymmetricKeyType !== 'ed25519') throw new Error('the service key is not Ed25519');
  return bytes => signBytes(null, bytes, key);
}

// node jenkins-supervisor.mjs --config <file> --miss-record <file> --event <CID> [--source-ref <ref>]
// The config is JSON: the pins, and root, keyFile, adapter (a module that exports `adapter`), state, outbox, limitSeconds.
// It prints one line of JSON. Exit 0 returned, 1 declined or released, 2 it could not start.
async function main() {
  const text = { type: 'string' };
  const { values } = parseArgs({ options: { config: text, 'miss-record': text, event: text, 'source-ref': text } });
  if (!values.config || !values['miss-record'] || !/^baf[ky][a-z2-7]{50,100}$/.test(values.event ?? '')) {
    throw new Error('usage: jenkins-supervisor.mjs --config <file> --miss-record <file> --event <CID> [--source-ref <ref>]');
  }
  const config = JSON.parse(readFileSync(values.config, 'utf8'));
  const { adapter } = await import(pathToFileURL(resolve(config.adapter)).href);
  for (const dir of [config.state, config.outbox]) mkdirSync(dir, { recursive: true, mode: 0o700 });
  const { error, ...answer } = await superviseMiss({ root: config.root, pins: config, missRecord: readFileSync(values['miss-record']), event: values.event,
    sourceRef: values['source-ref'], adapter, sign: keyFileSigner(config.keyFile, config.root), state: config.state, outbox: config.outbox,
    ...(config.limitSeconds && { limitMs: config.limitSeconds * 1000 }) });
  if (error) console.error(`jenkins-supervisor: ${error.message}`);
  console.log(JSON.stringify(answer));
  process.exit(answer.state === 'returned' ? 0 : 1); // an adapter that still waits does not keep it
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(error => { console.error(`jenkins-supervisor: ${error.message}`); process.exitCode = 2; });
}
