#!/usr/bin/env node
// Hand-over record — step 1 of the `self/<name>` lane (row 9, ruling R1).
//
// A push whose every destination is `refs/heads/self/<name>` carries work from one of the steward's
// devices to another and moves no head anyone adopts. The pre-push hook runs its seconds checks and
// no project gate, then calls this to write down what was handed over: one JSON line per distinct
// pushed head, naming the head, its destinations, the time and the gate verdicts this device
// already holds for exactly that commit (read with brit's verified `build get`, the reader the gate
// itself uses). An empty inventory is allowed and printed as such; a note brit cannot read or
// verify is listed as unreadable, never dropped.
//
// The record is ADVISORY. It is a request to land, never a gate pass: nothing on the landing path
// reads it, and a `dev` landing of the same head computes and demands its own verdicts.
//
// The log is device-local, in the checkout this device's peer daemon serves (gate-evidence's
// `deviceRoot`), beside the gate-live run logs: <device>/.eprfs/status/handover/handovers.jsonl.
// A failed write exits non-zero, and the hook refuses the push.
//
// "Posted" is a local write. After posting, `epr peer status` is read once (bounded,
// HANDOVER_CROSSING_TIMEOUT_S, default 5 s) and one line is printed when no admitted sibling shows
// the write can have crossed (crossingLine). It reports only: it never refuses and changes no exit.
// HANDOVER_CROSSING=off skips the read.
//
//   printf '%s\n' "<push lines>" | node genesis/orchestrator/handover-record.mjs --root <checkout>
//
// Exit: 0 recorded (or nothing to record: deletions only), 1 the record was not written,
// 2 the input is not a hand-over batch.

import { spawnSync } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { closeSync, fstatSync, fsyncSync, ftruncateSync, mkdirSync, openSync, readFileSync, writeSync } from 'node:fs';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { costOf, isHandoverBranch, readCycleUnion } from './gate-cost.mjs';
import { changeClass } from './gate-change-class.mjs';
import { parseChangeId } from './commit-tag-parser.mjs';
import { deviceEprResolution } from './device-epr.mjs';
import { deviceRoot, gateEvidence, resolveBin, selfAgentId, siblingVerdicts } from './gate-evidence.mjs';
import { gateChildEnv } from './gate-runner.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';
import { commitBound, readCommitNote } from './scripts/brit-attest.mjs';

export const HANDOVER_SCHEMA = 'handover-record@1';
const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const ZERO = /^0+$/;
const B32 = 'abcdefghijklmnopqrstuvwxyz234567';

/** The log this device keeps, under the device checkout (not a linked worktree's own store). */
export function handoverLog(root, spawn = spawnSync) {
  return join(deviceRoot(root, spawn), '.eprfs', 'status', 'handover', 'handovers.jsonl');
}

/**
 * The push lines as git hands them to pre-push, or null unless the batch is a hand-over: non-empty,
 * every line four well-formed fields, every destination `refs/heads/self/<non-empty>`. The hook
 * classifies first; this is the same rule, checked again where the record is written.
 */
export function handoverLines(text) {
  const lines = String(text).split('\n');
  if (lines.at(-1) === '') lines.pop();
  if (lines.length === 0) return null;
  const parsed = [];
  for (const line of lines) {
    const fields = line.split(' ');
    if (fields.length !== 4) return null;
    const [localRef, localSha, remoteRef, remoteSha] = fields;
    if (!localRef || !OID.test(localSha) || !OID.test(remoteSha)) return null;
    if (!remoteRef.startsWith('refs/heads/') || !isHandoverBranch(remoteRef.slice('refs/heads/'.length))) return null;
    parsed.push({ localRef, localSha, remoteRef, remoteSha });
  }
  return parsed;
}

/** Distinct pushed heads, each with every destination it was pushed to. Deletions carry no head. */
export function pushedHeads(lines) {
  const heads = new Map();
  for (const line of lines) {
    if (ZERO.test(line.localSha)) continue;
    if (!heads.has(line.localSha)) heads.set(line.localSha, []);
    heads.get(line.localSha).push(line.remoteRef);
  }
  return [...heads].map(([head, destinations]) => ({ head, destinations }));
}

/** A note's CID byte array (brit's `outputCid`: the verdict node) as a base32 CIDv1 string, else null. */
export function cidString(bytes) {
  if (!Array.isArray(bytes) || bytes.length === 0 || bytes.some(b => !Number.isInteger(b) || b < 0 || b > 255)) return null;
  let bits = 0;
  let value = 0;
  let out = 'b';
  for (const byte of bytes) {
    value = ((value << 8) | byte) & 0xffff;
    bits += 8;
    while (bits >= 5) {
      out += B32[(value >>> (bits - 5)) & 31];
      bits -= 5;
    }
  }
  if (bits > 0) out += B32[(value << (5 - bits)) & 31];
  return out;
}

/**
 * This device's newest verdict for `project`'s closure at `head`, attested at any commit: the key
 * gate-evidence computes for `head` (what a dev landing's reuse would look up), matched against
 * every note under the project's step. `{ closure, row }`, `{ closure, row: null }` when nothing is
 * held for that closure, and `green` says whether this device or an admitted sibling has folded a
 * green for the key. Returns `{ error }` when the key cannot be computed here.
 */
export function closureVerdict(project, head, {
  root, env = process.env, spawn = spawnSync, selfId, evidenceOf = gateEvidence,
  siblingsOf = siblingVerdicts,
}) {
  const childEnv = gateChildEnv(project, env, root);
  let cargoEnv = {};
  try { cargoEnv = JSON.parse(childEnv.GATE_CARGO_ENV || '{}'); } catch { /* none declared */ }
  const evidence = evidenceOf(project, { env: childEnv, root, commit: head, cargoEnv, spawn, warn: () => {} });
  if (!evidence.key) return { error: evidence.line || 'no closure key' };
  const own = (evidence.rows || [])
    .filter(row => row?.attestation?.agentId && row.attestation.agentId === selfId)
    .sort((a, b) => Date.parse(b.attestation?.builtAt || 0) - Date.parse(a.attestation?.builtAt || 0));
  const sibling = siblingsOf(project, evidence.key, { root, env, spawn }).candidates || [];
  const green = own.some(row => row.attestation?.success === true)
    || sibling.some(row => row.success === true);
  return { closure: evidence.key, row: own[0] || null, green };
}

/** The default closure lookup: the gate registry's project, then {@link closureVerdict}. */
export function registryLookup({ root, env = process.env, spawn = spawnSync }) {
  let registry = null;
  let selfId;
  return (name, head) => {
    registry ??= loadGateRegistry(root);
    const project = registry.get(name);
    if (!project) return { error: 'not in the gate registry' };
    if (selfId === undefined) selfId = selfAgentId(root, spawn) ?? null;
    if (!selfId) return { error: 'no workspace signer' };
    return closureVerdict(project, head, { root, env, spawn, selfId });
  };
}

/** This device's recorded p90 for a gate, using the same union and fold as gate ordering. */
export function registryP90({ root }) {
  let registry = null;
  let rows = null;
  return name => {
    registry ??= loadGateRegistry(root);
    rows ??= readCycleUnion(root).rows;
    const project = registry.get(name);
    if (!project) return null;
    return project.run?.kind === 'attested' ? 0 : costOf(rows, { project, subjectFallback: null }).p90;
  };
}

function firstLine(value, fallback) {
  return String(value || '').trim().split('\n').pop() || fallback;
}

// An interrupted writer may already have appended the event. Keep the handover
// advisory and let the operator inspect the fold before another write.
class UnconfirmedWrite extends Error {}

function run(spawn, bin, args, root, timeout) {
  const writing = args[0] === 'flow' && args[1] === 'intend';
  // On a loaded lander the native writes exceeded the 30 s read budget.
  // This is per invocation, independent of the sibling's waitUntil.
  timeout ??= writing ? 90_000 : 30_000;
  let result;
  try {
    result = spawn(bin, args, { cwd: root, encoding: 'utf8', timeout });
  } catch (error) {
    if (!writing) throw error;
    result = { error };
  }
  if (writing && (result.error || result.signal)) {
    const posting = args.includes('--misses');
    const phase = posting ? 'post misses' : 'raise intent';
    const inspect = posting ? '--misses' : '--all --json';
    const reason = result.error?.code === 'ETIMEDOUT' ? `timed out after ${timeout / 1000} s`
      : result.signal ? `stopped by ${result.signal}` : `failed with ${result.error.code || 'spawn error'}`;
    throw new UnconfirmedWrite(`${phase} ${reason}. Check epr peer intents ${inspect} before retrying.`);
  }
  if (result.status !== 0) throw new Error(firstLine(result.stderr, `${bin} exited ${result.status}`));
  return String(result.stdout || '');
}

/** `berth.channel.freshness_s` of the policy the peer daemon loaded, else the checkout's; 90 when unreadable (berth's default). */
export function channelFreshness(status, store, read = readFileSync) {
  const named = status?.rules?.policy;
  const path = typeof named === 'string' && isAbsolute(named) ? named : join(store, 'genesis/agentic/pool-policy.json');
  try {
    const value = Number(JSON.parse(read(path, 'utf8')).berth.channel.freshness_s);
    if (Number.isFinite(value) && value > 0) return value;
  } catch { /* the default below */ }
  return 90;
}

export const CROSSING_CURE = 'restart this device\'s peer daemon (dry run first: genesis/agentic/bin/peer-liveness), then read `epr peer status`';

/**
 * What one `epr peer status --json` reading says about a record this device has just written:
 * null when an admitted sibling is fresh (its head folded within `freshnessS`) and acknowledges
 * this device's sequence to within `lagSeqs`; otherwise the one line. A sibling's acknowledgement
 * arrives with its head, so a head older than `freshnessS` is an acknowledgement at least that old.
 * `lagSeqs` (default 1) is the acknowledgement in flight: a healthy exchange was measured one
 * sequence behind for a few seconds in each ~30 s round (2026-11-26, 2 of 14 reads).
 */
export function crossingLine(status, { freshnessS = 90, lagSeqs = 1 } = {}) {
  // Number(null) is 0: an own sequence that is not a number was not read, and is never "behind nobody".
  const own = typeof status?.ownSeq === 'number' ? status.ownSeq : NaN;
  const devices = Array.isArray(status?.devices) ? status.devices : null;
  if (!devices || !Number.isFinite(own)) {
    return 'hand-over: posted locally; `epr peer status` gave no sequence or device list: whether the misses crossed is not known; read `epr peer status`';
  }
  if (devices.length === 0) {
    return 'hand-over: posted locally; this device has no admitted sibling: nothing else reads the misses; bind a sibling (`just status device`)';
  }
  const fresh = devices.filter(d => Number.isFinite(Number(d?.ageS)) && d.ageS !== null && Number(d.ageS) <= freshnessS);
  if (fresh.some(d => Number(d.acked) >= own - lagSeqs)) return null;
  if (fresh.length === 0) {
    const ages = devices.map(d => (d?.ageS === null || d?.ageS === undefined ? NaN : Number(d.ageS))).filter(Number.isFinite);
    const since = ages.length ? `${Math.min(...ages)} s ago` : 'this daemon started (no sibling head folded)';
    return `hand-over: posted locally; no sibling has acknowledged this device since ${since} (freshness ${freshnessS} s): the misses have not crossed; ${CROSSING_CURE}`;
  }
  const best = Math.max(...fresh.map(d => (Number.isFinite(Number(d.acked)) ? Number(d.acked) : -1)));
  return `hand-over: posted locally; no sibling has acknowledged this device past seq ${best < 0 ? 'none' : best} (this device is at seq ${own}): the misses have not crossed; ${CROSSING_CURE}`;
}

/**
 * Read `epr peer status` once through `epr` and return {@link crossingLine}'s line, or null when
 * a sibling is fresh. An unreadable status is its own line. Never throws.
 */
export function crossingReport({ epr, store, root, env = process.env, spawn = spawnSync, read = readFileSync }) {
  if (env.HANDOVER_CROSSING === 'off') return null;
  const asked = Number(env.HANDOVER_CROSSING_TIMEOUT_S ?? 5);
  const timeoutS = Number.isFinite(asked) && asked > 0 ? asked : 5;
  let status;
  try {
    status = JSON.parse(run(spawn, epr, ['peer', 'status', '--root', store, '--json'], root, timeoutS * 1000));
  } catch (error) {
    const why = String(error?.message || error).split('\n')[0];
    return `hand-over: posted locally; \`epr peer status\` could not be read within ${timeoutS} s (${why}): whether the misses crossed is not known; read \`epr peer status\``;
  }
  try {
    return crossingLine(status, { freshnessS: channelFreshness(status, store, read) });
  } catch (error) {
    return `hand-over: posted locally; \`epr peer status\` could not be judged (${String(error?.message || error).split('\n')[0]}): whether the misses crossed is not known; read \`epr peer status\``;
  }
}

/** The native raise's refusal of a second live intent for one change, and the incumbent it names. */
const INCUMBENT = /already has live intent (b[a-z2-7]{20,}); pass --supersedes \1 to replace it/;

/**
 * Raise the landing intent and append its open gate misses. The inventory has already been made
 * durable when this runs; every thrown error is rendered by main as one advisory line.
 */
export function postMisses(record, projects, {
  root, env = process.env, spawn = spawnSync, now = () => new Date(), err = () => {},
  lookup = registryLookup({ root, env, spawn }), p90 = registryP90({ root }),
  classify = changeClass, resolveBinary = resolveBin, resolveDevice = deviceEprResolution,
  crossing = crossingReport,
} = {}) {
  if (env.HANDOVER_MISSES === 'off' || projects.length === 0) return null;

  const message = run(spawn, 'git', ['show', '-s', '--format=%B', record.head], root);
  const parsed = parseChangeId(message);
  if (!parsed.id) {
    err(`[pre-push] hand-over: no Change-Id on ${record.head.slice(0, 12)}; misses not posted (git commit --amend adds one)`);
    return null;
  }

  const judged = classify({ root, head: record.head, spawn });
  if (!judged?.base) throw new Error(judged?.why || 'integration merge base unavailable');
  const tree = run(spawn, 'git', ['rev-parse', `${record.head}^{tree}`], root).trim();
  if (!OID.test(tree)) throw new Error('head tree unavailable');
  const baseTree = run(spawn, 'git', ['rev-parse', `${judged.base}^{tree}`], root).trim();
  if (!OID.test(baseTree)) throw new Error('base tree unavailable');

  const closures = new Map();
  const misses = [];
  const fallbacks = [];
  for (const project of [...new Set(projects)]) {
    let found;
    try { found = lookup(project, record.head); } catch (error) {
      found = { error: String(error?.message || error).split('\n')[0] };
    }
    if (found?.closure) {
      closures.set(project, found.closure);
      if (found.green === true || found.row?.attestation?.success === true) continue;
      misses.push({ project, closure: found.closure });
      continue;
    }

    // A head note is less precise than a closure lookup: consult it only when the closure cannot
    // be computed, and never mistake an older same-closure inventory row for a note at this head.
    const atHead = record.verdicts.find(row => row.project === project && !row.attestedAt);
    const outcome = atHead ? `${atHead.verdictOf} verdict at head` : 'no verdict at head';
    if (atHead?.closure) closures.set(project, atHead.closure);
    if (atHead?.verdictOf !== 'green' && atHead?.closure) {
      misses.push({ project, closure: atHead.closure });
    }
    const omitted = atHead?.verdictOf !== 'green' && !atHead?.closure ? '; left out of misses' : '';
    fallbacks.push(`${project} (${found?.error || 'no closure key'}; ${outcome}${omitted})`);
  }
  if (fallbacks.length) {
    err(`[pre-push] hand-over: closure key unavailable; used head lookup fallback: ${fallbacks.join(', ')}`);
  }
  if (misses.length === 0) return null;

  // A device act: the intent and its misses are read by siblings, so the device's head epr posts
  // them (device-epr.mjs). When the head cannot be established the resolver has said so in one
  // line, and the candidate is resolved as before: declared executable, then PATH.
  const device = resolveDevice({ env, warn: err });
  const epr = device.source === 'head'
    ? device.command
    : resolveBinary('epr', ['EPR_BIN'], env);
  if (!epr) throw new Error('epr not on EPR_BIN or PATH');
  const raiseArgs = [
    'flow', 'intend', '--change', parsed.id, '--tree', tree, '--base', baseTree,
    '--class', judged.class || 'low',
  ];
  for (const [project, closure] of closures) raiseArgs.push('--closure', `${project}=${closure}`);
  // The intent lives in the device's channel store (the main checkout its peer serves), never a
  // worktree's: an intent written beside a worktree is read by no sibling.
  const store = deviceRoot(root, spawn);
  raiseArgs.push('--root', store, '--json');
  // A change re-handed over with another base or other closures already has a live intent, and the
  // native verb refuses a second one naming that incumbent. The hand-over replaces it: it raises once
  // more with --supersedes naming exactly the intent the refusal named, so the misses go on the new
  // intent (finding 4 of the first supervised carry, 2026-12-06). Any other refusal stands.
  let raisedText;
  try {
    raisedText = run(spawn, epr, raiseArgs, root);
  } catch (error) {
    if (error instanceof UnconfirmedWrite) throw error;
    const incumbent = INCUMBENT.exec(String(error?.message || ''))?.[1];
    if (!incumbent) throw error;
    raisedText = run(spawn, epr, [...raiseArgs, '--supersedes', incumbent], root);
  }
  const raised = JSON.parse(raisedText);
  if (typeof raised?.intent !== 'string' || !raised.intent) throw new Error('epr raise returned no intent');

  const ref = record.destinations[0];
  if (!ref?.startsWith('refs/heads/self/')) throw new Error('self destination unavailable');
  const wait = Number(env.HANDOVER_WAIT_S ?? 3600);
  const waitUntil = Math.floor(now().getTime() / 1000) + (Number.isFinite(wait) && wait >= 0 ? Math.floor(wait) : 3600);
  const missArgs = [
    'flow', 'intend', '--misses', raised.intent, '--commit', record.head, '--ref', ref,
  ];
  for (const miss of misses) missArgs.push('--miss', `${miss.project}=${miss.closure}`);
  for (const miss of misses) {
    let seconds = null;
    try { seconds = p90(miss.project); } catch { /* display evidence is optional */ }
    if (Number.isFinite(seconds) && seconds >= 0) missArgs.push('--p90', `${miss.project}=${Math.round(seconds)}`);
  }
  missArgs.push('--wait-until', String(waitUntil), '--root', store, '--json');
  run(spawn, epr, missArgs, root);
  const posted = `hand-over: posted ${misses.length} misses on intent ${raised.intent.slice(0, 12)}: ${misses.map(m => m.project).join(', ')}`;
  // "Posted" is this device's own store. One bounded read says whether a sibling can have it.
  let crossed = null;
  try { crossed = crossing({ epr, store, root, env, spawn }); } catch (error) {
    crossed = `hand-over: posted locally; the crossing read failed (${String(error?.message || error).split('\n')[0]}): whether the misses crossed is not known; read \`epr peer status\``;
  }
  return crossed ? `${posted}\n[pre-push] ${crossed}` : posted;
}

/**
 * Ask siblings to carry one measurement: one new intent, one miss on it, a wait of `waitS` from now.
 * The native writer returns the old event for a repeat of (intent, commit, ref, miss), and one change
 * holds one live intent. So each ask gets its own change id, and the same commit can be asked again.
 * Nothing here reads or replaces the landing's own intent. The intent names one tree as both its
 * base and its result, because a measurement has nothing to land.
 */
export function postMeasureMiss({
  root, store, epr, commit, ref, project, closure, seconds, waitS,
  spawn = spawnSync, now = Date.now, nonce = randomUUID(),
}) {
  if (!OID.test(commit)) throw new Error('the measured commit is not a full commit id');
  if (!ref?.startsWith('refs/heads/self/')) throw new Error('self destination unavailable');
  const tree = run(spawn, 'git', ['rev-parse', `${commit}^{tree}`], root).trim();
  if (!OID.test(tree)) throw new Error('head tree unavailable');
  const change = `I${createHash('sha1').update(['measure', project, commit, nonce].join('\n')).digest('hex')}`;
  const tail = ['--root', store, '--json'];
  const raised = JSON.parse(run(spawn, epr, [
    'flow', 'intend', '--change', change, '--tree', tree, '--base', tree, '--class', 'low',
    '--closure', `${project}=${closure}`, ...tail,
  ], root));
  if (typeof raised?.intent !== 'string' || !raised.intent) throw new Error('epr raise returned no intent');
  const waitUntil = Math.floor(now() / 1000) + waitS;
  try {
    const posted = JSON.parse(run(spawn, epr, [
      'flow', 'intend', '--misses', raised.intent, '--commit', commit, '--ref', ref,
      '--miss', `${project}=${closure}`, '--p90', `${project}=${seconds}`, '--wait-until', String(waitUntil), ...tail,
    ], root));
    if (typeof posted?.event !== 'string' || !posted.event) throw new Error('epr posted no miss event');
    return { intent: raised.intent, event: posted.event, change, waitUntil };
  } catch (error) {
    try { withdrawMeasureMiss({ root, store, epr, intent: raised.intent, why: 'the miss was not posted', spawn }); } catch { /* the first error is the cause */ }
    throw error;
  }
}

/** Close one measurement's own intent, so that no sibling starts it after the asker has stopped waiting. */
export function withdrawMeasureMiss({ root, store, epr, intent, why, spawn = spawnSync }) {
  run(spawn, epr, ['flow', 'intend', '--withdraw', intent, '--why', why, '--root', store, '--json'], root);
}

/**
 * The gate verdicts this device holds for `head`: every `gate:*` step brit lists, read at that
 * commit with the gate's own verified reader; and, for a step with no note at `head`, this
 * device's verdict for the same closure attested at another commit (a reuse hit records nothing
 * at the head it served), found with `lookup` and named with the commit that attested it.
 * `{ verdicts, unreadable, inventory }`; a listing that fails makes the inventory unavailable and
 * says why.
 */
export function inventory(head, { root, buildRefBin, spawn = spawnSync, lookup = null }) {
  if (!buildRefBin) return { verdicts: [], unreadable: [], inventory: 'unavailable: brit-build-ref not on BRIT_BUILD_REF_BIN or PATH' };
  let listed;
  try {
    listed = spawn(buildRefBin, ['--repo', root, 'build', 'list'], { cwd: root, encoding: 'utf8', timeout: 30_000 });
  } catch (error) {
    return { verdicts: [], unreadable: [], inventory: `unavailable: build list: ${String(error?.message || error).split('\n')[0]}` };
  }
  if (listed.status !== 0) {
    const why = String(listed.stderr || '').trim().split('\n').pop() || `exit ${listed.status}`;
    return { verdicts: [], unreadable: [], inventory: `unavailable: build list: ${why}` };
  }
  const steps = String(listed.stdout || '').split('\n').map(s => s.trim()).filter(s => s.startsWith('gate:')).sort();
  const verdicts = [];
  const unreadable = [];
  for (const step of steps) {
    const project = step.slice('gate:'.length);
    const note = readCommitNote(step, head, { buildRefBin, root, spawn, timeout: 30_000 });
    if (note.state === 'absent') {
      // Advisory, like the record: a lookup that cannot run lists nothing, never refuses.
      let found = null;
      try { found = lookup ? lookup(project, head) : null; } catch { found = null; }
      if (found?.row && commitBound(step, found.row.attestation, found.row.commit)) {
        const { attestation } = found.row;
        verdicts.push({
          project,
          closure: found.closure,
          verdict: cidString(attestation.outputCid),
          signer: attestation.agentId,
          verdictOf: attestation.success === true ? 'green' : 'red',
          attestedAt: String(found.row.commit || ''),
          mintedAt: String(found.row.commit || ''),
        });
      }
      continue;
    }
    if (note.state !== 'verified') {
      unreadable.push({ project, state: note.state, reason: note.reason || '' });
      continue;
    }
    const { node } = note;
    verdicts.push({
      project,
      closure: typeof node.inputsHash === 'string' ? node.inputsHash : null,
      verdict: cidString(node.outputCid),
      signer: typeof node.agentId === 'string' ? node.agentId : null,
      verdictOf: node.success === true ? 'green' : 'red',
      mintedAt: head,
    });
  }
  return { verdicts, unreadable, inventory: 'read' };
}

export function summaryLine(record, log) {
  const held = record.verdicts.length
    ? record.verdicts.map(v => `${v.project} ${v.verdictOf}${v.attestedAt ? ` (same closure, minted at ${v.attestedAt.slice(0, 12)})` : v.mintedAt ? ` (minted at ${v.mintedAt.slice(0, 12)})` : ''}`).join(', ')
    : 'none';
  const parts = [
    `[pre-push] hand-over ${record.head.slice(0, 12)} → ${record.destinations.join(' ')}:`,
    `verdicts this device holds for this head: ${held}`,
  ];
  if (record.inventory !== 'read') parts.push(`(inventory ${record.inventory})`);
  if (record.unreadable.length) {
    parts.push(`; UNREADABLE evidence: ${record.unreadable.map(u => `${u.project} (${u.state}${u.reason ? `: ${u.reason}` : ''})`).join(', ')}`);
  }
  parts.push(`; recorded in ${log} (advisory: a dev landing demands its own gates)`);
  return parts.join(' ').replaceAll(' ;', ';');
}

/**
 * Append the whole batch with one O_APPEND write and fsync. A short or failed write is rolled back
 * to the log's prior length, so the JSONL never keeps a torn line; the caller still refuses.
 */
export function appendBatch(log, text, fs = { closeSync, fstatSync, fsyncSync, ftruncateSync, mkdirSync, openSync, writeSync }) {
  fs.mkdirSync(dirname(log), { recursive: true });
  const bytes = Buffer.from(text, 'utf8');
  const fd = fs.openSync(log, 'a');
  let before = null;
  try {
    before = fs.fstatSync(fd).size;
    const written = fs.writeSync(fd, bytes, 0, bytes.length);
    if (written !== bytes.length) throw new Error(`short write: ${written} of ${bytes.length} bytes`);
    fs.fsyncSync(fd);
  } catch (error) {
    if (before !== null) {
      try { fs.ftruncateSync(fd, before); } catch { /* the refusal below still stands */ }
    }
    throw error;
  } finally {
    fs.closeSync(fd);
  }
}

export function main(argv, {
  stdin = () => readFileSync(0, 'utf8'), env = process.env, spawn = spawnSync,
  now = () => new Date(), out = line => process.stdout.write(`${line}\n`), err = line => process.stderr.write(`${line}\n`),
  logOf = handoverLog, append = appendBatch, inventoryOf = inventory,
  lookupFactory = registryLookup, p90Factory = registryP90, classify = changeClass, resolveBinary = resolveBin,
} = {}) {
  const at = argv.indexOf('--root');
  const root = resolve(at >= 0 && argv[at + 1] ? argv[at + 1] : process.cwd());
  const lines = handoverLines(stdin());
  if (!lines) {
    err('[pre-push] REFUSED: handover-record: the push is not a hand-over batch (every destination must be refs/heads/self/<name>)');
    return 2;
  }
  const heads = pushedHeads(lines);
  if (heads.length === 0) {
    out('[pre-push] hand-over: deletion only — nothing recorded');
    return 0;
  }
  const projectAt = argv.indexOf('--projects');
  const projects = projectAt >= 0 && argv[projectAt + 1]
    ? argv[projectAt + 1].trim().split(/\s+/).filter(Boolean)
    : [];
  const log = logOf(root, spawn);
  const buildRefBin = resolveBinary('brit-build-ref', ['BRIT_BUILD_REF_BIN', 'BRIT_BUILD_REF'], env);
  const time = now().toISOString();
  const records = heads.map(({ head, destinations }) => ({
    schema: HANDOVER_SCHEMA,
    advisory: 'a request to land; never a gate pass',
    head,
    destinations,
    at: time,
    worktree: root,
    // Opt-in: the closure lookup recomputes each unnoted step's key (measured 75 s against 0.46 s
    // for the head-only read, 2026-11-18, on 6616ce547), which would double a hand-over push.
    ...inventoryOf(head, { root, buildRefBin, spawn, lookup: env.HANDOVER_CLOSURE_LOOKUP === '1' ? lookupFactory({ root, env, spawn }) : null }),
  }));
  try {
    append(log, records.map(r => `${JSON.stringify(r)}\n`).join(''));
  } catch (error) {
    err(`[pre-push] handover-record: could not write ${log}: ${String(error?.message || error).split('\n')[0]}`);
    return 1;
  }
  for (const record of records) {
    out(summaryLine(record, log));
    try {
      const line = postMisses(record, projects, {
        root, env, spawn, now, err, lookup: lookupFactory({ root, env, spawn }),
        p90: p90Factory({ root }), classify, resolveBinary,
      });
      if (line) for (const each of line.split('\n')) out(each);
    } catch (error) {
      const outcome = error instanceof UnconfirmedWrite ? 'posting unconfirmed' : 'misses not posted';
      err(`[pre-push] hand-over: ${outcome}: ${String(error?.message || error).split('\n')[0]}`);
    }
  }
  return 0;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2));
}
