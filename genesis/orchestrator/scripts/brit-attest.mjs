#!/usr/bin/env node
// brit-attest — the device writes Jenkins verdicts when its harvest reads an archived graph.
// ci:<pipeline> records the pipeline verdict using --output-json (addressable brit content),
// keyed by the commit tree. ci:<pipeline>:<step> records a produced image using its raw digest
// CID and the exact sha256:-prefixed closure key. A closure hit produces no new step note.
// hardware identifies service:jenkins as performer and the downstream URL as provenance;
// writer identifies this device. brit's agentId remains this device's signing key.
// This script writes notes on this device only: no remote fetch or push, runner key, or roster entry.
// They are published with the device's other build notes to its own forge destination by
// device-notes-publish.mjs (`just dev notes publish`), so other nodes can use them for a while
// (steward, 2026-11-25; retention declared as pool-policy ci_note_retention_days, not yet enforced).
//
// A writer reads before it writes. `build get` is brit's verified read of the note already on
// the commit, and it only NAMES what the put replaces: an existing note with the same inputsHash
// and verdict (and, where carried, the same supervisor receipt) is preserved, including its builtAt timestamp (`present`); a verified note for
// another tree or verdict is named and replaced under the same lock (`rewritten`), except that a
// feature run never replaces another branch's verdict (deferred); a note brit
// reports `unverifiable:` is absent to this reader, named once with its ref and reason, and
// replaced; a note this device could not read is named and its write is deferred — nothing is
// written over what was not read. `build put` can refuse: `REFUSED concurrent update` (another
// writer moved this commit's note under us, brit CAS) and `refusing to write <ref>: <reason>`
// (the record would not pass the verified read). Both are expected outcomes of a shared notes
// ref: warned and counted under `refused`, never a failure. A concurrent update is also deferred
// so the next harvest reads the other writer's note; identical bytes would refuse again, so a
// would-not-verify refusal is not. The read-side helpers here are shared with gate-evidence.mjs.
// Every failure is advisory; --json always emits one report and exits 0 for harvest retries.

import { createHash } from 'node:crypto';
import { execFileSync, spawnSync } from 'node:child_process';
import { readFileSync, openSync, closeSync, mkdirSync } from 'node:fs';
import { arch, hostname, platform } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

import { loadPipelineRegistry } from '../pipeline-registry.mjs';

const ATTESTED = new Set(['SUCCESS', 'UNSTABLE', 'FAILURE', 'ABORTED']);
// These are valid graph outcomes, but none describes a completed execution to attest.
const UNATTESTED = new Set([
  'DISPATCHED', 'NOT_DISPATCHED', 'NOT_BUILT', 'ERROR', 'SKIPPED', 'NOT_PROVISIONED',
  'SKIPPED-BY-UPSTREAM-FAILURE', 'SKIPPED-PRODUCER-NOT-STARTED',
]);
const SUCCEEDED = new Set(['SUCCESS', 'UNSTABLE']);
export const NOTES_PREFIX = 'refs/notes/brit/build/';
const B32 = 'abcdefghijklmnopqrstuvwxyz234567';

function base32(bytes) {
  let bits = 0;
  let value = 0;
  let out = '';
  for (const byte of bytes) {
    value = (value << 8) | byte;
    bits += 8;
    while (bits >= 5) {
      out += B32[(value >>> (bits - 5)) & 31];
      bits -= 5;
    }
  }
  if (bits > 0) out += B32[(value << (5 - bits)) & 31];
  return out;
}

/** Raw CIDv1 (codec 0x55, sha2-256), base32: byte-identical to brit's BritCid::compute_raw. */
export function rawCid(bytes) {
  const digest = createHash('sha256').update(bytes).digest();
  return 'b' + base32(Buffer.concat([Buffer.from([0x01, 0x55, 0x12, 0x20]), digest]));
}

/** Wrap an OCI sha256 digest as raw CIDv1; the digest already hashes the manifest bytes. */
export function cidOfDigest(digest) {
  if (!/^sha256:[a-f0-9]{64}$/.test(digest)) throw new Error(`invalid sha256 digest: ${digest}`);
  return 'b' + base32(Buffer.concat([Buffer.from([0x01, 0x55, 0x12, 0x20]), Buffer.from(digest.slice(7), 'hex')]));
}

const REF_ESCAPES = { ':': '%3A', '@': '%40', '?': '%3F', '*': '%2A', '[': '%5B', '\\': '%5C', '^': '%5E', '~': '%7E', ' ': '%20' };

/** brit's ref segment encoding (brit-epr refs.rs `encode_segment`): how a step names its notes ref. */
export function encodeRefSegment(segment) {
  let out = '';
  for (const c of String(segment)) {
    const code = c.codePointAt(0);
    if (Object.hasOwn(REF_ESCAPES, c)) out += REF_ESCAPES[c];
    else if (code < 0x20 || code === 0x7f) out += `%${code.toString(16).toUpperCase().padStart(2, '0')}`;
    else out += c;
  }
  return out.replaceAll('..', '%2E%2E');
}

/** The notes ref a step's build attestations live under, one note per commit. */
export function buildNotesRef(step) {
  return `${NOTES_PREFIX}${encodeRefSegment(step)}`;
}

/** The `unverifiable: <commit> <reason>` lines of a brit verified read's stderr. */
export function unverifiableNotes(stderr) {
  return String(stderr || '').split('\n').flatMap(line => {
    const m = /^unverifiable: (\S+) (.*)$/.exec(line);
    return m ? [{ commit: m[1], reason: m[2] }] : [];
  });
}

/** The `held: <commit> <reason>` lines of a brit read's stderr: notes in a format this brit does not implement. */
export function heldNotes(stderr) {
  return String(stderr || '').split('\n').flatMap(line => {
    const m = /^held: (\S+) (.*)$/.exec(line);
    return m ? [{ commit: m[1], reason: m[2] }] : [];
  });
}

/**
 * The build-note epochs this repository's readers accept: the ONE list. Every reader of a build
 * note decides through noteEpoch below, and note-epoch-contract.test.mjs fails when a file that
 * reads build notes keeps an epoch list or comparison of its own. brit 0.3.16 writes epoch 3
 * (brit.build@3: the @2 envelope, its signed body carrying the full commit id); validate, deploy
 * and covenant notes stay at epoch 2 and are not read here.
 */
// gate-reads: genesis/orchestrator/scripts/build-note-epochs.json
const NOTE_EPOCH_FILE = JSON.parse(readFileSync(new URL('./build-note-epochs.json', import.meta.url), 'utf8'));
export const BUILD_NOTE_EPOCHS = Object.freeze([...NOTE_EPOCH_FILE.epochs]);

/**
 * The signed full commit id of an epoch-3 build note: the one key @3 adds. brit 0.3.16 prints it as
 * `commit` in the `build get` view and in each `build find` row's `attestation` (the raw note keeps
 * it inside `body`), beside the row's own outer `commit`, the commit the note is attached to; the
 * two are equal on every row brit returns (captured from the 0.3.16 binary by the brit lane).
 */
export const SIGNED_COMMIT_FIELD = 'commit';

const envelopeBytes = v => Array.isArray(v) && v.length > 0 && v.every(b => Number.isInteger(b) && b >= 0 && b <= 255);
const FULL_COMMIT = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;

/**
 * How a note's `epoch` key reads (readers decide on that key alone):
 *   { epoch: 1 }                                  absent or 1: the frozen shape (`agentId` + hex `signature`);
 *   { epoch: 2, scheme, key, sig }                the envelope shape (body fields + epoch/scheme/key/sig, no `signature`);
 *   { epoch: 3, scheme, key, sig, commit }        the envelope shape whose signed body names the full commit id;
 *   { held: reason }                              any epoch outside BUILD_NOTE_EPOCHS, or an envelope missing what it carries.
 * A held note is reported and never admitted as a row.
 */
export function noteEpoch(note) {
  if (!note || typeof note !== 'object' || !('epoch' in note)) return { epoch: 1 };
  const e = note.epoch;
  if (!BUILD_NOTE_EPOCHS.includes(e)) return { held: `note epoch ${JSON.stringify(e)} is not implemented by this reader` };
  if (e === 1) return { epoch: 1 };
  if (!Number.isInteger(note.scheme) || !envelopeBytes(note.key) || !envelopeBytes(note.sig)) {
    return { held: `epoch ${e} row lacks scheme, key or sig` };
  }
  const envelope = { epoch: e, scheme: note.scheme, key: note.key, sig: note.sig };
  if (e === 2) return envelope;
  const commit = note[SIGNED_COMMIT_FIELD];
  if (typeof commit !== 'string' || !FULL_COMMIT.test(commit)) {
    return { held: `epoch ${e} row lacks its signed full commit id (${SIGNED_COMMIT_FIELD})` };
  }
  return { ...envelope, commit };
}

/**
 * The `misplaced-attestation: <attached> signed commit <signed>` lines of a brit 0.3.16 read's
 * stderr: an epoch-3 note that verifies but sits on another commit than the one it was signed for
 * (copied onto it). brit omits it from `build find` and prints no node from `build get`.
 */
export function misplacedNotes(stderr) {
  return String(stderr || '').split('\n').flatMap(line => {
    const m = /^misplaced-attestation: (\S+) signed commit (\S+)$/.exec(line);
    return m ? [{ commit: m[1], signed: m[2] }] : [];
  });
}

/**
 * The signed commit an epoch-3 note names when it is not `attachedTo` (the note was moved), else
 * null. brit 0.3.16 never returns such a note as a row; this is the reader's own check on what it
 * is handed. A misplaced note is a MISS for reuse, reported loudly and counted in the grade line's
 * "read and not counted"; it never vetoes the step (ruled 2026-11-30: the note is not ours, and a
 * veto would let anyone who can write a note ref block a device's reuse). `attachedTo` that is not
 * a full commit id (`HEAD`, a short sha) is not compared: brit's own read already did.
 */
export function signedFor(note, attachedTo) {
  const read = noteEpoch(note);
  if (read.commit === undefined || typeof attachedTo !== 'string' || !FULL_COMMIT.test(attachedTo)) return null;
  return read.commit === attachedTo ? null : read.commit;
}

// A verified legacy signature can describe a closure but never proves
// which commit ran it. Raw diagnostic readers must also check the shape,
// and separately label their output as unverified.
export function commitBound(step, note, commit) {
  const floor = NOTE_EPOCH_FILE.commitReadFloor[step.split(':', 1)[0]];
  const parsed = noteEpoch(note);
  return Number.isInteger(floor) && parsed.epoch >= floor && !!parsed.commit && parsed.commit === commit;
}

export function readCommitNote(step, commit, options) {
  const read = readBuildNote(step, commit, options);
  if (read.state !== 'verified' || commitBound(step, read.node, commit)) return read;
  return { state: 'held', commit, reason: 'no signed commit matching this attachment' };
}

/** The one line a misplaced note is reported with, by every reader that meets one. */
export function misplacedLine(ref, note) {
  return `misplaced note on ${ref} at ${note.commit}: signed for commit ${note.signed}; read and not counted (a moved note does not veto)`;
}

/** The signature a row carries as one string: epoch 1 its hex `signature`, an envelope `brit@<epoch>/<scheme>/<hex key>/<hex sig>`. */
export function noteSignature(note) {
  const read = noteEpoch(note);
  if (read.epoch >= 2) {
    const hex = bytes => bytes.map(b => b.toString(16).padStart(2, '0')).join('');
    return `brit@${read.epoch}/${read.scheme}/${hex(read.key)}/${hex(read.sig)}`;
  }
  return read.held ? null : (note?.signature ?? '');
}

/**
 * Fresh build notes bind their commit. Legacy notes stay readable without a backfill.
 * THE SWITCH IS THE `writer` VALUE of build-note-epochs.json (ruled 2026-11-30: not a pool-policy key, which would re-key every
 * gate that reads that file; only gates whose closure reads this file re-key when it changes).
 * The Rust readers and writers pin the same values with tests that read that file.
 */
export const WRITER_BUILD_EPOCH = NOTE_EPOCH_FILE.writer;
export const BUILD_EPOCH_ENV = 'BRIT_BUILD_EPOCH';

/**
 * `env` for a `build put`, with BRIT_BUILD_EPOCH set to WRITER_BUILD_EPOCH. A BRIT_BUILD_EPOCH
 * already in the environment does not override it: the repository decides, not a shell. brit
 * 0.3.16 defaults to 2 and opts in to 3 by this variable; an older brit ignores it and writes 2.
 */
export function britWriterEnv(env = process.env) {
  return { ...env, [BUILD_EPOCH_ENV]: String(WRITER_BUILD_EPOCH) };
}

// The two reasons brit's `held:` line carries (lookup_out::held, byte-identical 0.3.1 to 0.3.16;
// N is a u16 in decimal). A held view this reader made itself uses the first spelling too.
const HELD_EPOCH = /^note epoch (\d+) is not implemented by this reader$/;
const HELD_SCHEME = /^signature scheme (\d+) is not implemented by this reader$/;

/**
 * Why writing at `epoch` over the note `existing` (a readBuildNote result) must not happen, or
 * null. Refused: (a) a held note whose reason is `note epoch N …` with N above the writer's epoch
 * (an older brit's answer for @3); (b) a held note under a signature scheme this reader cannot
 * check (`signature scheme N …`: not ours to replace); (c) a verified view whose epoch is above the
 * writer's; (d) a misplaced @3 under a writer at 2. Any other held note (`note epoch N` with N at
 * or below the writer's, epoch 0 included; a malformed envelope) is not refused, and the gate writes
 * over it as before. Under an older brit this is the only guard; brit 0.3.16's put refuses (a) and
 * (c) itself (expectedRefusal kind `newer note`).
 */
export function newerNoteThan(existing, epoch = WRITER_BUILD_EPOCH) {
  if (existing?.state === 'held') {
    const reason = String(existing.reason || '');
    const held = HELD_EPOCH.exec(reason);
    if (held) return Number(held[1]) > epoch ? `a brit.build@${held[1]} note this reader does not implement, newer than this writer's brit.build@${epoch}` : null;
    const scheme = HELD_SCHEME.exec(reason);
    return scheme ? `a note under signature scheme ${scheme[1]}, which this reader cannot check` : null;
  }
  // Only an epoch-3 note names the commit it was signed for, so a misplaced note is @3.
  if (existing?.state === 'misplaced') {
    return 3 > epoch ? `a misplaced brit.build@3 note (signed for ${existing.signed}), newer than this writer's brit.build@${epoch}` : null;
  }
  if (existing?.state !== 'verified') return null;
  const at = noteEpoch(existing.node).epoch;
  return Number.isInteger(at) && at > epoch ? `a brit.build@${at} note, newer than this writer's brit.build@${epoch}` : null;
}

/** brit 0.3.16's own exit status for a put that would replace a note of a newer epoch. */
export const NEWER_NOTE_EXIT = 3;

/**
 * A `build put` stderr (and, when given, its exit status) that is one of brit's expected
 * refusals, or null for any other failure. `kind` names the class; `line` is brit's own line
 * without the anyhow `Error: ` prefix. brit 0.3.16 refuses to replace a note of a newer epoch
 * with exit 3 and a line saying "refusing to replace": either one is that refusal.
 */
export function expectedRefusal(stderr, status = null) {
  const lines = String(stderr || '').split('\n').map(raw => raw.replace(/^Error: /, '').trim());
  for (const line of lines) {
    if (line.startsWith('REFUSED concurrent update:')) return { kind: 'concurrent update', line };
    if (line.startsWith('refusing to write ')) return { kind: 'would not verify', line };
  }
  const replacing = lines.find(line => line.includes('refusing to replace'));
  if (replacing || status === NEWER_NOTE_EXIT) {
    return { kind: 'newer note', line: replacing || lines.filter(Boolean).pop() || `exit ${status}` };
  }
  return null;
}

const isFeature = branch => typeof branch === 'string' && branch !== '' && !['dev', 'main'].includes(branch);

/** The multibranch job name in a build URL (.../job/<pipeline>/job/<branch>/<n>/), or null. */
const jobBranch = url => /\/job\/[^/]+\/job\/([^/]+)\/[1-9][0-9]*\/?$/.exec(String(url ?? ''))?.[1] ?? null;

const lastLine = text => String(text || '').trim().split('\n').filter(Boolean).pop() || '';

/**
 * brit's verified read of the build note on `commit` for `step` (`build get`):
 *   { state: 'verified', node }                    stdout held the signed node (verified by brit);
 *   { state: 'absent' }                            no note, miss line only;
 *   { state: 'unverifiable', commit, reason }      a note is stored but failed verification;
 *   { state: 'misplaced', commit, signed }         an epoch-3 note that verifies but was signed for
 *                                                  commit `signed`, not this one (brit's
 *                                                  `misplaced-attestation:` line, or the reader's
 *                                                  own check of a node); never read as a row;
 *   { state: 'held', commit?, reason }             a note is stored in an epoch this reader does not
 *                                                  implement; reported, never read as a row;
 *   { state: 'unreadable', reason, code? }         git could not read the ref, or the output was
 *                                                  not brit's (exit 1, non-JSON stdout, no spawn;
 *                                                  `code` is the spawn error's, ENOENT = no binary).
 * Exit 0 with no node is absent-or-unverifiable; stderr tells which. Never throws.
 *
 * Stream contract (build_cmd.rs on both lineages): stdout carries the node and nothing else; the
 * miss line and `unverifiable:` go to stderr. Non-JSON stdout is therefore not brit's and is
 * unreadable, as it is to delivery-series.mjs and the epr-cli walk — no reader tolerates a miss
 * on stdout.
 *
 * Lineage note: the pinned 76ba95d8a0 prints a hit's `hardwareProfile` as a JSON OBJECT (observed
 * live); the verified-reads line (7e4a83115e) prints the signed STRING. `manifestCid`/`outputCid`
 * are byte arrays on both. Callers read only `inputsHash` and `success` from `node` — the two
 * fields spelled the same on both sides of the pin — never `hardwareProfile` or a CID.
 */
export function readBuildNote(step, commit, { buildRefBin, root, spawn = spawnSync, env, timeout = 60_000 }) {
  let r;
  try {
    r = spawn(buildRefBin, ['--repo', root, 'build', 'get', '--step', step, '--commit', commit], {
      cwd: root, encoding: 'utf8', timeout, stdio: ['ignore', 'pipe', 'pipe'], ...(env ? { env } : {}),
    });
  } catch (error) {
    return { state: 'unreadable', reason: String(error?.message || error).split('\n')[0], ...(error?.code ? { code: error.code } : {}) };
  }
  if (r.status !== 0) {
    return { state: 'unreadable', reason: lastLine(r.stderr) || r.error?.message || `exit ${r.status}`, ...(r.error?.code ? { code: r.error.code } : {}) };
  }
  const text = String(r.stdout || '').trim();
  if (text) {
    try {
      const node = JSON.parse(text);
      if (node && typeof node === 'object' && noteEpoch(node).held) return { state: 'held', reason: noteEpoch(node).held };
      const signed = node && typeof node === 'object' ? signedFor(node, commit) : null;
      if (signed) return { state: 'misplaced', commit, signed };
      return node && typeof node === 'object' ? { state: 'verified', node } : { state: 'unreadable', reason: 'build get: not an object' };
    } catch {
      return { state: 'unreadable', reason: 'build get: not JSON' };
    }
  }
  const [held] = heldNotes(r.stderr);
  if (held) return { state: 'held', ...held };
  const [misplaced] = misplacedNotes(r.stderr);
  if (misplaced) return { state: 'misplaced', ...misplaced };
  const [note] = unverifiableNotes(r.stderr);
  return note ? { state: 'unverifiable', ...note } : { state: 'absent' };
}

const object = value => value !== null && typeof value === 'object' && !Array.isArray(value);
const buildNumber = value => /^(?:[1-9][0-9]*)$/.test(String(value)) && Number.isSafeInteger(Number(value));
// Brit releases return the signed hardware profile as an object or as JSON text.
export function ciHardware(node) {
  try {
    return typeof node.hardwareProfile === 'string' ? JSON.parse(node.hardwareProfile) : node.hardwareProfile;
  } catch { return null; }
}

export function validateGraph(graph) {
  if (!object(graph) || typeof graph.commitSha !== 'string' || !/^[a-f0-9]{40}$/i.test(graph.commitSha)) throw new Error('invalid commitSha: full 40-hex SHA required');
  if (!buildNumber(graph.buildNumber)) throw new Error('invalid buildNumber: numeric build identity required');
  if (!object(graph.results)) throw new Error('invalid results: map required');
  if (graph.executionOrder !== undefined && (!Array.isArray(graph.executionOrder) || graph.executionOrder.some(p => typeof p !== 'string' || !p))) throw new Error('invalid executionOrder');
  for (const [pipeline, r] of Object.entries(graph.results)) {
    if (!object(r)) throw new Error(`invalid results.${pipeline}: result record required`);
    if (!ATTESTED.has(r.result) && !UNATTESTED.has(r.result)) throw new Error(`invalid results.${pipeline}.result: ${JSON.stringify(r.result)}`);
    if (r.buildNumber != null && !buildNumber(r.buildNumber)) throw new Error(`invalid results.${pipeline}.buildNumber`);
    if (r.duration != null && (typeof r.duration !== 'number' || !Number.isFinite(r.duration) || r.duration < 0)) throw new Error(`invalid results.${pipeline}.duration`);
    if (r.url != null && typeof r.url !== 'string') throw new Error(`invalid results.${pipeline}.url`);
    for (const field of ['closure', 'outputDigest', 'closureHit']) {
      if (r[field] != null && (!object(r[field]) || Object.values(r[field]).some(v => typeof v !== (field === 'closureHit' ? 'boolean' : 'string')))) throw new Error(`invalid results.${pipeline}.${field}`);
    }
  }
}

/** Pure plan: repository reads and the device identity are supplied by the caller. */
export function planAttestations(graph, ctx) {
  validateGraph(graph);
  const planned = [];
  const skipped = [];
  // Jenkins env.BUILD_NUMBER is a decimal string in archived graphs.
  const orchestratorBuild = Number(graph.buildNumber) || null;
  const results = graph?.results ?? {};
  const order = graph?.executionOrder?.length ? graph.executionOrder : Object.keys(results);
  for (const pipeline of order) {
    const r = results[pipeline];
    const result = r?.result ?? 'NOT_DISPATCHED';
    if (!ATTESTED.has(result)) {
      skipped.push({ pipeline, ...(typeof r?.upstream === 'string' ? { upstream: r.upstream } : {}), why: result === 'DISPATCHED' ? 'fire-and-forget: no verdict yet' : `result ${result}` });
      continue;
    }
    const manifest = ctx.manifestBytes(pipeline);
    if (!manifest) {
      skipped.push({ pipeline, why: 'no build-manifest.json for this pipeline' });
      continue;
    }
    const durationMs = Math.max(0, Math.round(Number(r.duration) || 0));
    const record = {
      pipeline, commit: ctx.commit, result, buildNumber: r.buildNumber ?? null,
      url: r.url ?? null, durationMs, orchestratorBuild,
    };
    for (const field of ['closure', 'outputDigest', 'closureHit']) {
      if (r[field] != null) record[field] = r[field];
    }
    const hardware = {
      runner: 'jenkins', performer: 'service:jenkins', provenance: r.url ?? null,
      orchestratorBuild, writer: ctx.machine,
    };
    // Relay only opaque, bounded gate-only artifacts. This device signs provenance,
    // not execution. The shadow independently checks the supervisor and its grant.
    const sponsor = r.sponsoredGate;
    if (pipeline === 'elohim-edge' && buildNumber(r.buildNumber) && object(sponsor)
        && typeof sponsor.receipt === 'string' && sponsor.receipt.length <= 4096
        && typeof sponsor.branch === 'string' && /^[a-zA-Z0-9_./-]{1,200}$/.test(sponsor.branch)
        && !['dev', 'main'].includes(sponsor.branch)) {
      try {
        hardware.sponsoredGate = { row: JSON.parse(sponsor.receipt), branch: sponsor.branch, build: Number(r.buildNumber) };
      } catch { /* a malformed observation cannot interrupt the harvest */ }
    }
    const gate = r.gateExecution;
    if (pipeline === 'elohim-edge' && buildNumber(r.buildNumber) && object(gate)
        && typeof gate.receipt === 'string' && gate.receipt.length <= 4096
        && /^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]{86}$/.test(gate.receipt)
        && typeof gate.branch === 'string' && /^[a-zA-Z0-9_./-]{1,200}$/.test(gate.branch)
        && !['dev', 'main'].includes(gate.branch)) {
      hardware.gateExecution = { receipt: gate.receipt, branch: gate.branch, build: Number(r.buildNumber), result };
    }
    const plan = (step, kind, output, inputs, success, extra = {}) => planned.push({
      pipeline, step, kind,
      args: ['build', 'put', '--step', step, '--manifest', rawCid(manifest), ...output,
        '--inputs-hash', inputs, '--success', String(success), '--duration-ms', String(durationMs),
        '--hardware', JSON.stringify({ ...hardware, inputsHashKind: kind, ...extra }), '--commit', ctx.commit],
    });
    plan(`ci:${pipeline}`, 'tree', ['--output-json', JSON.stringify(record)], ctx.tree, SUCCEEDED.has(result));
    delete hardware.gateExecution;
    delete hardware.sponsoredGate;
    for (const [step, closure] of Object.entries(r.closure ?? {})) {
      if (r.closureHit?.[step] === true) {
        skipped.push({ pipeline, step, why: 'closure hit: nothing produced' });
        continue;
      }
      const digest = r.outputDigest?.[step];
      if (!/^sha256:[a-f0-9]{64}$/.test(digest)) {
        skipped.push({ pipeline, step, why: 'no digest archived' });
        continue;
      }
      if (!/^sha256:[a-f0-9]{64}$/.test(closure)) {
        skipped.push({ pipeline, step, why: 'invalid closure key' });
        continue;
      }
      const image = { 'build-storage': 'elohim-storage', 'build-doorway': 'elohim-doorway' }[step];
      plan(`ci:${pipeline}:${step}`, 'closure-v3', ['--output', cidOfDigest(digest)], closure, true,
        image ? { artifact: `harbor.ethosengine.com/ethosengine/${image}@${digest}` } : {});
    }
  }
  return { planned, skipped };
}

let deadline = Infinity;
function timeout() {
  const left = deadline - performance.now();
  if (left <= 0) throw new Error('attestation budget exhausted');
  return Math.max(1, Math.min(5000, Math.floor(left)));
}

function git(repo, args, opts = {}) {
  return execFileSync('git', args, { cwd: repo, stdio: ['ignore', 'pipe', 'pipe'], timeout: timeout(), ...opts });
}

function warn(msg) {
  console.error(`[brit-attest] WARN: ${msg}`);
}

function manifestReader(repo, commit) {
  let registry = new Map();
  try {
    registry = loadPipelineRegistry(repo);
  } catch (e) {
    warn(`pipeline registry unreadable (${e.message}); no manifest CIDs`);
  }
  return pipeline => {
    const rel = registry.get(pipeline)?.manifestPath?.replace(/^\.\//, '');
    if (!rel) return null;
    try {
      return git(repo, ['show', `${commit}:${rel}`]);
    } catch {
      // A manifest inside a submodule is not in this repo's tree: read the checkout.
      try {
        return readFileSync(join(repo, rel));
      } catch {
        return null;
      }
    }
  };
}

function machine(env) {
  return { node: env.HOSTNAME ?? hostname(), os: platform(), arch: arch() };
}

const firstLine = text => String(text || '').trim().split('\n')[0];

/** Always 0; deferred work is explicitly reported so the harvest does not memoise it. */
export async function main(argv, { env = process.env } = {}) {
  deadline = performance.now() + (Number(env.ATTEST_BUDGET_MS) > 0 ? Number(env.ATTEST_BUDGET_MS) : 60_000);
  const graphPath = argv.find(arg => arg !== '--json');
  const bin = env.BRIT_BUILD_REF_BIN;
  const repo = env.REPO_ROOT || process.cwd();
  const report = { commit: null, orchestratorBuild: null, written: [], present: [], refused: [], skipped: [], deferred: [] };
  const defer = why => { report.deferred.push({ why }); warn(why); };
  let lock;
  let planned = [];
  let short = '';
  try {
    const graph = JSON.parse(readFileSync(graphPath, 'utf8'));
    validateGraph(graph);
    report.commit = graph.commitSha;
    report.orchestratorBuild = Number(graph.buildNumber) || null;
    if (!bin) { defer('brit-build-ref absent'); return 0; }
    let commit;
    let tree;
    try {
      commit = git(repo, ['rev-parse', `${graph.commitSha}^{commit}`]).toString().trim();
      tree = git(repo, ['rev-parse', `${commit}^{tree}`]).toString().trim();
    } catch {
      defer(`commit ${graph.commitSha} not in this clone`);
      return 0;
    }
    report.commit = commit;
    short = commit.slice(0, 12);
    const plan = planAttestations(graph, {
      commit, tree, manifestBytes: manifestReader(repo, commit), machine: machine(env),
    });
    planned = plan.planned;
    report.skipped = plan.skipped;
    for (const s of plan.skipped) console.error(`[brit-attest] skip ${s.pipeline}: ${s.why}`);
    // flock locks the inherited open file description; this parent owns it until close.
    // The common directory serializes direct invocations across every linked worktree.
    const common = resolve(repo, git(repo, ['rev-parse', '--git-common-dir']).toString().trim());
    mkdirSync(join(common, 'brit'), { recursive: true });
    lock = openSync(join(common, 'brit', 'attest.lock'), 'a');
    const acquired = spawnSync('flock', ['-n', '-E', '75', '3'], { stdio: ['ignore', 'pipe', 'pipe', lock], timeout: timeout() });
    if (acquired.status === 75) { defer('deferred: attest lock busy'); return 0; }
    if (acquired.error || acquired.status !== 0) throw new Error('attest lock unavailable');
    for (const p of planned) {
      const entry = { pipeline: p.pipeline, step: p.step, kind: p.kind };
      const ref = buildNotesRef(p.step);
      const inputs = p.args[p.args.indexOf('--inputs-hash') + 1];
      const success = p.args[p.args.indexOf('--success') + 1] === 'true';
      const verdict = success ? 'success' : 'failure';
      try {
        // The selected path consumes this override. Passing it to bin-launch again
        // asks the launcher to execute itself and is correctly refused as launcher-alias.
        // The put writes at the repository's held build-note epoch (britWriterEnv).
        const childEnv = britWriterEnv(env);
        delete childEnv.BRIT_BUILD_REF_BIN;
        const options = { cwd: repo, env: childEnv, stdio: ['ignore', 'pipe', 'pipe'], encoding: 'utf8' };
        // Read before write: what does the commit's note already say, verified by brit?
        const existing = readBuildNote(p.step, commit, { buildRefBin: bin, root: repo, env: childEnv, timeout: timeout() });
        if (existing.state === 'unreadable') {
          if (existing.code === 'ENOENT') { defer('brit-build-ref absent'); break; }
          // A harvest projects a verdict the forge already holds, and the next harvest retries it
          // for nothing, so a note this device could not read is never written over blind. The gate
          // (gate-evidence.mjs recordEvidence) rules the other way for its own fresh verdict.
          defer(`${ref} on ${short} could not be read (${existing.reason}); ${p.step} not written`);
          continue;
        }
        if (existing.state === 'held') {
          // A note this reader does not implement is not ours to overwrite blind (unchanged).
          defer(`${ref} on ${short} holds a note this reader does not implement (${existing.reason}); ${p.step} not written`);
          continue;
        }
        // Nor one of a newer epoch than this writer writes: a verified view above it, or a
        // misplaced @3 under a writer at 2.
        const newer = newerNoteThan(existing);
        if (newer) {
          defer(`${ref} on ${short} holds ${newer}; ${p.step} not written`);
          continue;
        }
        if (existing.state === 'misplaced') {
          warn(`${ref} on ${short}: ${misplacedLine(ref, existing)}; replacing it`);
        } else if (existing.state === 'unverifiable') {
          warn(`${ref} on ${existing.commit} is unverifiable (${existing.reason}); replacing it`);
        } else if (existing.state === 'verified') {
          const incoming = JSON.parse(p.args[p.args.indexOf('--hardware') + 1]);
          const previous = ciHardware(existing.node);
          // One commit can hold a feature run and then a dev run. Their build numbers do not
          // compare, so the branch decides: a feature run never replaces a verdict that is not
          // known to be a feature run's, and dev's verdict replaces a feature run's.
          const previousIsFeature = isFeature(jobBranch(previous?.provenance));
          if (isFeature(graph.branch) && !previousIsFeature) {
            if (commitBound(p.step, existing.node, commit) && existing.node.inputsHash === inputs
                && ['sponsoredGate', 'gateExecution'].every(field => isDeepStrictEqual(incoming[field], previous?.[field]))) {
              report.present.push(entry);
              console.error(`[brit-attest] present ${p.step}`);
            } else {
              defer(`${ref} on ${short} holds the verdict of ${previous?.provenance || 'a run it does not name'}; a run of ${graph.branch} does not replace it`);
            }
            continue;
          }
          const devOverFeature = previousIsFeature && ['dev', 'main'].includes(graph.branch);
          // Keep the last receipt with its original build and result even when
          // the pipeline-only verdict changes. Never relabel it as the new build.
          if (previous?.gateExecution && (!incoming.gateExecution ||
              incoming.orchestratorBuild < previous.orchestratorBuild)) {
            incoming.gateExecution = previous.gateExecution;
            p.args[p.args.indexOf('--hardware') + 1] = JSON.stringify(incoming);
          }
          if (previous?.sponsoredGate && (!incoming.sponsoredGate ||
              incoming.orchestratorBuild < previous.orchestratorBuild)) {
            incoming.sponsoredGate = previous.sponsoredGate;
            p.args[p.args.indexOf('--hardware') + 1] = JSON.stringify(incoming);
          }
          const sponsorChanged = JSON.stringify(incoming.sponsoredGate) !== JSON.stringify(previous?.sponsoredGate);
          const gateChanged = incoming.gateExecution
            && incoming.orchestratorBuild >= (previous?.orchestratorBuild ?? 0)
            && ['receipt', 'branch', 'build', 'result'].some(field =>
              incoming.gateExecution?.[field] !== previous?.gateExecution?.[field]);
          if (commitBound(p.step, existing.node, commit) && !sponsorChanged && !gateChanged && !devOverFeature
              && existing.node.inputsHash === inputs && existing.node.success === success) {
            report.present.push(entry);
            console.error(`[brit-attest] present ${p.step}`);
            continue;
          }
          console.error(`[brit-attest] ${p.step} replacing ${ref} on ${short} (it attests ${existing.node.success ? 'success' : 'failure'} for ${p.kind} ${String(existing.node.inputsHash).slice(0, 12)})`);
        }
        const r = spawnSync(bin, ['--repo', repo, ...p.args], { ...options, timeout: timeout() });
        if (r.error?.code === 'ENOENT') { defer('brit-build-ref absent'); break; }
        if (r.error) throw r.error;
        if (r.status === 0) {
          const cid = String(r.stdout).trim();
          const rewritten = existing.state !== 'absent';
          report.written.push({ ...entry, cid, ...(rewritten ? { rewritten: true } : {}) });
          console.error(`[brit-attest] ${rewritten ? 'rewritten' : 'written'} ${p.step} ${verdict} → ${cid}`);
          continue;
        }
        const refusal = expectedRefusal(r.stderr, r.status);
        if (refusal) {
          report.refused.push({ ...entry, refusal: refusal.kind, why: refusal.line });
          warn(`build put ${p.step} refused (${refusal.kind}, expected; not a failure): ${refusal.line}`);
          if (refusal.kind === 'concurrent update') defer(`deferred: ${p.step} moved by another writer; the next harvest reads it`);
          continue;
        }
        defer(`build put ${p.step} failed: ${firstLine(r.stderr) || `exit ${r.status}`}`);
      } catch (e) {
        defer(`build get/put ${p.step} failed: ${firstLine(e.stderr?.toString() || e.message)}`);
      }
    }
    const tally = [report.present.length ? `${report.present.length} present` : '', report.refused.length ? `${report.refused.length} refused` : '']
      .filter(Boolean).map(t => `, ${t}`).join('');
    console.error(`[brit-attest] ${report.written.length}/${planned.length} notes attested on ${short}${tally}`);
  } catch (e) {
    defer(`${graphPath ?? 'graph'} unreadable or attestation failed: ${e.message.split('\n')[0]}`);
  } finally {
    if (lock !== undefined) closeSync(lock);
    if (argv.includes('--json')) console.log(JSON.stringify(report));
  }
  return 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  main(process.argv.slice(2)).finally(() => process.exit(0));
}
