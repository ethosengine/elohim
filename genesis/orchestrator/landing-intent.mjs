#!/usr/bin/env node
// Resolve a carrier hint, or prepare the device’s own ordinary fast-forward landing.

import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { CHANGE_ID_RE, parseChangeId } from './commit-tag-parser.mjs';
import { deviceEprResolution } from './device-epr.mjs';
import { changeClass } from './gate-change-class.mjs';
import { MARKERS } from './gate-landing-markers.mjs';
import { attemptExpired, UNKNOWN_OWNER_WINDOW_MS, gitOracle, landingBaseTrees, pickLandingBase, validRow } from './gate-landing-base.mjs';
import { deviceRoot, gateKeyMaterial, resolveBin } from './gate-evidence.mjs';
import { resolveGateInputs } from './gate-inputs.mjs';
import { gateChildEnv } from './gate-runner.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';

const DEFAULT_TIMEOUT_S = 5;
// Queue reads include the device's retained settled misses, even for a live-only query.
const QUEUE_MAX_BYTES = 16 * 1024 * 1024;

function oneLine(value, fallback) {
  return String(value ?? '').trim().split(/\r?\n/, 1)[0].trim() || fallback;
}

function timeoutMs(env) {
  const seconds = Number(env.LANDING_INTENT_TIMEOUT_S ?? DEFAULT_TIMEOUT_S);
  return Math.round((Number.isFinite(seconds) && seconds > 0 ? seconds : DEFAULT_TIMEOUT_S) * 1000);
}

function run(spawn, command, args, { root, env, timeout, maxBuffer }) {
  let result;
  try {
    result = spawn(command, args, {
      cwd: root,
      encoding: 'utf8',
      env,
      stdio: 'pipe',
      timeout,
      ...(maxBuffer && { maxBuffer }),
    });
  } catch (error) {
    return { error: oneLine(error?.message, `${command} could not run`) };
  }
  if (result?.error) {
    if (maxBuffer && result.error.code === 'ENOBUFS') {
      return { error: `native queue output exceeded ${maxBuffer} bytes` };
    }
    const timedOut = result.error.code === 'ETIMEDOUT';
    return { error: timedOut ? `timed out after ${timeout / 1000} s` : oneLine(result.error.message, `${command} could not run`) };
  }
  if (result?.status !== 0) {
    return { error: oneLine(result?.stderr, `${command} exited ${result?.status ?? result?.signal ?? 'without a status'}`) };
  }
  return { stdout: String(result.stdout ?? '') };
}

function uniqueIntents(rows) {
  return [...new Set(rows)].sort();
}

const OID = /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/;
const CID = /^bafy[a-z2-7]+$/;

function deviceCommand(env) {
  const resolved = deviceEprResolution({ env, warn: () => {} });
  return resolved.source === 'head' ? resolved.command : resolveBin('epr', ['EPR_BIN'], env);
}

function checked(spawn, command, args, context) {
  const result = run(spawn, command, args, context);
  if (result.error) throw new Error(result.error);
  return result.stdout.trim();
}

// Use the selector's projects and the runner's input policy. No verdict-store lookup is needed.
function selectedKeys(projects, head, { root, env, spawn }) {
  if (!projects.length) return {};
  const registry = loadGateRegistry(root);
  const closures = Object.create(null);
  for (const name of new Set(projects)) {
    const project = registry.get(name);
    if (!project) throw new Error(`unknown selected gate ${name}`);
    // An attested pin has an upstream check and no local recipe closure.
    if (project.run.kind === 'attested') continue;
    const childEnv = gateChildEnv(project, env, root);
    const britBin = resolveBin('brit', ['BRIT_BIN'], childEnv);
    const inputs = resolveGateInputs({ env: childEnv, britBin, spawn, log: () => {} });
    const material = gateKeyMaterial(project, {
      root, env: childEnv, commit: head, spawn, britBin, inputs, landingIntent: true,
      cargoEnv: JSON.parse(childEnv.GATE_CARGO_ENV || '{}'),
    });
    if (!/^[0-9a-f]{64}$/.test(material.key)) {
      throw new Error(`${name} closure: ${material.line || 'unavailable'}`);
    }
    closures[name] = material.key;
  }
  return closures;
}

// A verified announcement crosses devices before its Git objects do. Only the
// selector's explicit skips justify an empty chain on the advertised dev tree.
function siblingSkips(queue, rows, dev, change, context, spawn) {
  const me = { device: queue.device, change };
  if (queue.siblingsRead !== true || !me.device || !Number.isSafeInteger(queue.now) ||
      rows.some(row => !validRow(row, me) || row.own !== false || row.device === me.device ||
        row.verified !== true || !Number.isSafeInteger(row.deviceFoldedAt))) return [];
  const heads = new Map(rows.map(row => [row.device, Math.max(0, queue.now - row.deviceFoldedAt) / 1000]));
  // A change to freshness or skew cannot reclassify the queue it is joining.
  const policy = checked(spawn, 'git', ['show', dev.commit + ':genesis/agentic/pool-policy.json'], context);
  const settlement = JSON.parse(policy).berth.channel;
  if (![settlement.freshness_s, settlement.max_skew_s].every(n => Number.isSafeInteger(n) && n >= 0)) return [];
  const oracle = gitOracle(context.root, (cmd, args, opts) => {
    const read = spawn(cmd, args, { ...opts, timeout: context.timeout, env: context.env });
    // A failed object lookup must not masquerade as a missing sibling tree.
    if (read.error || ![0, 1].includes(read.status)) throw new Error('predecessor lookup failed');
    return read;
  });
  const picked = pickLandingBase({
    dev, queue: { ...queue, intents: rows }, me, heads, settlement, git: oracle, now: queue.now,
  });
  if (picked.degraded || picked.chainLen || !picked.skipped.length ||
      !picked.skipped.every(skip => ['bytes not on this device', 'dormant'].includes(skip.why)) ||
      (picked.stopped.at && !picked.skipped.some(skip => skip.intent === picked.stopped.at))) return [];
  return picked.skipped.map(skip => MARKERS.skipped.format(skip.intent, skip.why));
}

// Only announce the base actually checked. A queued predecessor needs its tree materialized
// before a gate could attest it. Existing hand-over hints may still be carried in that case.
function prepareOrdinary({ change, head, base, existing, liveRows, queue, epr, store, spawn, context, projects, keysFor }) {
  if (!OID.test(head) || !OID.test(base) || /^0+$/.test(base)) return { intent: null, reason: 'dev base unavailable' };
  const { root } = context;
  const git = args => checked(spawn, 'git', args, context);
  const tree = git(['rev-parse', head + '^{tree}']);
  const baseTree = git(['rev-parse', base + '^{tree}']);
  if (!OID.test(tree) || !OID.test(baseTree)) throw new Error('tree unavailable');
  const judged = changeClass({ root, head, integrationTip: base, spawn });
  if (judged.base !== base) return { intent: null, reason: 'advertised dev differs from the classification base' };

  const ref = 'refs/landing/' + change;
  if (existing && (!existing.own || existing.tree !== tree || existing.base !== baseTree ||
      existing.chainLen !== 0 || existing.moved || existing.class !== judged.class)) {
    return { intent: existing.intent, reason: 'carrying existing intent without settling it' };
  }
  // The first predecessor must start on the advertised dev tree. An unreadable base
  // leaves that question open, so keep the existing conservative response for it.
  let skipped = [];
  if (!existing && liveRows.length) {
    const bases = landingBaseTrees(liveRows.map(row => row.base), { ...context, spawn });
    const current = liveRows.filter(row => {
      if (bases.get(row.base) !== baseTree) return false;
      if (!row.own || !Number.isSafeInteger(queue.now)) return true;
      // This projection cannot inspect another worktree's active hook. The
      // unknown-owner cutoff never cancels that hook or takes its resume ref.
      return row.verified ? !attemptExpired(row, queue.now, 0)
        : queue.now - row.raisedAt <= UNKNOWN_OWNER_WINDOW_MS;
    });
    const unknown = liveRows.some(row => !bases.has(row.base));
    if (!unknown && current.length) {
      skipped = siblingSkips(queue, current, { commit: base, tree: baseTree }, change, context, spawn);
    }
    if (unknown || (current.length && !skipped.length)) {
      return { intent: null, reason: 'live queue requires a predecessor decision' };
    }
  }

  // A resume point belongs to a single immutable candidate, including on retries.
  // Never change a ref owned by a different push of the same Change-Id.
  const current = run(spawn, 'git', ['show-ref', '--verify', '--hash', ref], context);
  const previous = current.stdout?.trim();
  // The native rebase batch can commit before the hook updates its local resume ref.
  // Finish that exact compare-and-set when the next push presents the verified commit.
  const recovering = existing?.rebase?.commit === head && previous === existing.rebase.from;
  const wrongRebase = existing?.rebase && (!previous || existing.rebase.commit !== head);
  if (wrongRebase || (previous && previous !== head && !recovering)) {
    return { intent: null, reason: 'another candidate owns the resume point' };
  }
  const closures = keysFor(projects, head, { ...context, spawn });
  const selected = Object.entries(closures);
  const recorded = Object.entries(existing?.closures ?? {});
  if (recorded.length && ((!recovering && previous !== head) || recorded.length !== selected.length ||
      recorded.some(([name, key]) => closures[name] !== key))) {
    return { intent: existing.intent, reason: 'carrying existing intent without settling it' };
  }
  // Only upgrade an earlier unkeyed ordinary raise while its exact candidate owns the resume ref.
  const upgrade = existing && recorded.length === 0 && selected.length > 0;
  if (upgrade && previous !== head) return { intent: existing.intent, reason: 'unkeyed intent has no matching resume point' };
  if (git(['rev-parse', '--verify', 'HEAD']) !== head) {
    return { intent: null, reason: 'checked-out HEAD differs from the candidate whose inputs were keyed' };
  }
  const raised = JSON.parse(checked(spawn, epr, [
    'flow', 'intend', '--change', change, '--tree', tree, '--base', baseTree,
    ...selected.flatMap(([project, key]) => ['--closure', `${project}=${key}`]),
    ...(upgrade ? ['--supersedes', existing.intent] : []),
    '--class', judged.class, '--chain-len', '0', '--predicted-base', 'dev', '--root', store, '--json',
  ], context));
  if (!CID.test(raised.intent) || raised.change !== change || raised.state !== 'live') {
    throw new Error('native raise did not return a live own intent for this change');
  }
  if (previous !== head) git(['update-ref', ref, head, previous || '0'.repeat(head.length)]);
  return { intent: raised.intent, ownChange: change,
    reason: raised.appended ? 'ordinary landing' : 'resuming ordinary landing',
    marker: [...skipped, MARKERS.intent.format(raised.intent, change, base.slice(0, 12), 0,
      queue.siblingsRead === false ? 'dev (sibling queue unavailable)' : 'dev')].join('\n') };
}

export function ownQueue(root, env, spawn) {
  const context = { root, env, timeout: timeoutMs(env) };
  const store = deviceRoot(root, spawn);
  const epr = deviceCommand(env);
  if (!epr) throw new Error('no executable device epr');
  const queue = JSON.parse(checked(spawn, epr, ['peer', 'intents', '--all', '--json', '--root', store],
    { ...context, maxBuffer: QUEUE_MAX_BYTES }));
  if (queue.error || !Array.isArray(queue.intents)) throw new Error('own landing queue unavailable');
  return { context, store, epr, queue };
}

export function rebaseOrdinary({ root, head, from, base, change, intent, projects, seconds, env = process.env, spawn = spawnSync }) {
  if (![head, from, base].every(id => OID.test(id)) || head === from || !CID.test(intent) ||
      !CHANGE_ID_RE.test(change) || !Number.isSafeInteger(seconds) || seconds < 0) throw new Error('invalid rebase tuple');
  const { context, store, epr, queue } = ownQueue(root, env, spawn);
  const git = args => checked(spawn, 'git', args, context);
  const ref = 'refs/landing/' + change;
  if (git(['rev-parse', '--verify', ref]) !== from || git(['rev-parse', '--verify', 'HEAD']) !== head) {
    throw new Error('resume point or rebased checkout changed');
  }
  if (parseChangeId(git(['show', '-s', '--format=%B', head])).id !== change) throw new Error('rebased Change-Id changed');
  const before = git(['rev-parse', from + '^{tree}']);
  const prior = queue.intents.find(row => row.own && row.intent === intent && row.change === change &&
    row.tree === before && row.state === 'live' && row.chainLen === 0);
  if (!prior || (prior.rebase && prior.rebase.commit !== from)) throw new Error('previous own landing intent unavailable');
  const judged = changeClass({ root, head, integrationTip: base, spawn });
  if (judged.base !== base) throw new Error('rebased head does not descend from the observed dev');
  const tree = git(['rev-parse', head + '^{tree}']);
  const baseTree = git(['rev-parse', base + '^{tree}']);
  const closures = selectedKeys(projects, head, { root, env, spawn });
  if (git(['rev-parse', '--verify', 'HEAD']) !== head) throw new Error('checkout moved while rebase inputs were keyed');
  const regated = seconds + (prior.rebase?.regatedS || 0);
  if (!Number.isSafeInteger(regated)) throw new Error('invalid accumulated recheck time');
  const raised = JSON.parse(checked(spawn, epr, ['flow', 'intend', '--change', change, '--tree', tree, '--base', baseTree,
    '--class', judged.class, '--chain-len', '0', '--predicted-base', 'dev', '--supersedes', intent,
    '--rebased-from', from, '--commit', head, '--regated-s', String(regated),
    ...Object.entries(closures).flatMap(([name, key]) => ['--closure', `${name}=${key}`]), '--root', store, '--json'], context));
  if (raised.mode !== 'rebase' || !CID.test(raised.intent) || raised.state !== 'live' || raised.change !== change) {
    throw new Error('native rebase did not confirm the live candidate');
  }
  git(['update-ref', ref, head, from]);
  return raised.intent;
}

function ownCandidate({ root, head, change, intent, env, spawn }) {
  if (!OID.test(head) || !CID.test(intent) || !CHANGE_ID_RE.test(change)) throw new Error('invalid settlement tuple');
  const { context, store, epr, queue } = ownQueue(root, env, spawn);
  const ref = 'refs/landing/' + change;
  const git = args => checked(spawn, 'git', args, context);
  if (git(['rev-parse', '--verify', ref]) !== head) throw new Error('resume point changed');
  const tree = git(['rev-parse', head + '^{tree}']);
  const row = queue.intents.find(r => r.intent === intent && r.own === true && r.change === change && r.tree === tree);
  if (queue.error || !row || !['live', 'landed'].includes(row.state)) throw new Error('own landing intent unavailable');
  if (row.rebase && (row.rebase.commit !== head || !Number.isSafeInteger(row.rebase.regatedS) || row.rebase.regatedS < 0)) {
    throw new Error('verified rebase does not cover the landed commit');
  }
  return { context, store, epr, row, ref, git };
}

export function verifyOrdinary({ root, head, change, intent, projects, env = process.env, spawn = spawnSync, keysFor = selectedKeys }) {
  const { context, store, epr, row, git } = ownCandidate({ root, head, change, intent, env, spawn });
  if (row.state !== 'live' || !projects.length) throw new Error('no live checked candidate');
  if (git(['rev-parse', '--verify', 'HEAD']) !== head) throw new Error('checkout moved before verification');
  const keys = keysFor(projects, head, { ...context, spawn });
  const selected = Object.entries(keys);
  if (!selected.length || selected.length !== Object.keys(row.closures ?? {}).length ||
      selected.some(([name, key]) => row.closures[name] !== key)) {
    throw new Error('checked closures differ from the intent');
  }
  if (git(['rev-parse', '--verify', 'HEAD']) !== head) throw new Error('checkout moved during verification');
  const result = JSON.parse(checked(spawn, epr, ['flow', 'intend', '--verified', intent, '--root', store, '--json'], context));
  if (result.mode !== 'verified' || result.intent !== intent || result.change !== change || !CID.test(result.event)) {
    throw new Error('unconfirmed verification');
  }
}

export function settleOrdinary({ root, head, change, intent, withdraw = false, env = process.env, spawn = spawnSync }) {
  const { context, store, epr, row, ref, git } = ownCandidate({ root, head, change, intent, env, spawn });
  if (withdraw) {
    if (row.state !== 'live') throw new Error('intent already landed');
    const result = JSON.parse(checked(spawn, epr, ['flow', 'intend', '--withdraw', intent,
      '--why', 'interrupted', '--root', store, '--json'], context));
    if (result.mode !== 'withdraw' || result.intent !== intent || result.change !== change || !CID.test(result.event)) {
      throw new Error('unconfirmed withdrawal');
    }
    return; // The resume ref stays until a confirmed transfer.
  }
  checked(spawn, epr, ['flow', 'intend', '--land', intent, '--tip', head, '--commit', head,
    '--landed-as', row.rebase ? 'moved' : 'ff', '--regated-s', String(row.rebase?.regatedS ?? 0), '--root', store, '--json'], context);
  git(['update-ref', '-d', ref, head]);
}

/**
 * Find the one live intent associated with `head`, preferring an exact open-miss commit match over
 * the commit's Change-Id. The device projection is read once and failures never escape.
 */
export function findLandingIntent({ head, root, base, projects = [], keysFor = selectedKeys, env = process.env, spawn = spawnSync }) {
  try {
    const timeout = timeoutMs(env);
    const epr = deviceCommand(env);
    if (!epr) return { intent: null, reason: 'no executable device-head or fallback epr' };

    const store = deviceRoot(root, spawn);
    const read = run(spawn, epr, ['peer', 'intents', '--json', '--root', store], {
      root, env, timeout, maxBuffer: QUEUE_MAX_BYTES,
    });
    const unreadable = reason => ({
      intent: null, reason, ...(base ? { marker: MARKERS.degraded.format(reason) } : {}),
    });
    if (read.error) return unreadable(`intent read failed: ${read.error}`);

    let output;
    try {
      output = JSON.parse(read.stdout);
    } catch {
      return unreadable('intent read returned unparseable JSON');
    }
    if (!output || typeof output !== 'object' || !Array.isArray(output.intents) || !Array.isArray(output.misses)) {
      return unreadable('intent read returned an unrecognized JSON shape');
    }
    if (typeof output.error === 'string' && output.error.trim()) {
      return unreadable(`intent read failed: ${oneLine(output.error, 'unknown error')}`);
    }

    const live = new Map(output.intents
      .filter(row => row && typeof row === 'object' && row.state === 'live' && typeof row.intent === 'string')
      .map(row => [row.intent, row]));
    const byHead = uniqueIntents(output.misses
      .filter(row => row && typeof row === 'object' && row.commit === head && live.has(row.intent))
      .map(row => row.intent));
    if (byHead.length === 1) {
      return { intent: byHead[0], reason: `matched pushed head ${String(head).slice(0, 12)}` };
    }
    if (byHead.length > 1) {
      return { intent: null, reason: `${byHead.length} open intents match pushed head ${String(head).slice(0, 12)}` };
    }

    const message = run(spawn, 'git', ['show', '-s', '--format=%B', head], { root, env, timeout });
    if (message.error) return { intent: null, reason: `commit message unavailable: ${message.error}` };
    const change = parseChangeId(message.stdout);
    if (!change.id) {
      const result = { intent: null, reason: `no head-matched intent and ${change.why}` };
      if (base && change.why === 'no Change-Id trailer') {
        result.marker = MARKERS.noChangeId.format(head.slice(0, 12));
      }
      return result;
    }

    const liveRows = [...live.values()];
    const byChange = uniqueIntents(liveRows
      .filter(row => row.change === change.id)
      .map(row => row.intent));
    if (base && (byChange.length === 0 || (byChange.length === 1 && live.get(byChange[0]).own))) {
      if (byChange.length && [...output.misses, ...(output.settledMisses ?? [])].some(miss => miss.intent === byChange[0])) {
        return { intent: byChange[0], reason: 'carrying hand-over intent without settling it' };
      }
      return prepareOrdinary({ change: change.id, head, base, existing: live.get(byChange[0]),
        liveRows, queue: output, epr, store, spawn, projects, keysFor,
        context: { root, env, timeout } });
    }
    if (byChange.length === 1) {
      return { intent: byChange[0], reason: `matched Change-Id ${change.id}` };
    }
    if (byChange.length > 1) {
      return { intent: null, reason: `${byChange.length} open intents match Change-Id ${change.id}` };
    }
    return { intent: null, reason: `no open intent matches pushed head or Change-Id ${change.id}` };
  } catch (error) {
    return { intent: null, reason: `intent lookup failed: ${oneLine(error?.message, 'unknown error')}` };
  }
}

function cli(argv) {
  const option = name => argv.includes(name) ? argv[argv.indexOf(name) + 1] : null;
  const head = option('--head');
  const root = option('--root');
  if (!head || !root) return { reason: 'usage requires --head <sha> --root <checkout>' };
  if (argv.includes('--withdraw')) {
    const intent = option('--withdraw');
    settleOrdinary({ head, root: resolve(root), intent, change: option('--change'), withdraw: true });
    return { marker: MARKERS.interrupted.format(intent), reason: 'kept resume point for ' + head.slice(0, 12) };
  }
  if (argv.includes('--settle')) {
    settleOrdinary({ head, root: resolve(root), intent: option('--settle'), change: option('--change') });
    return { reason: 'recorded ordinary landing ' + head.slice(0, 12) };
  }
  const projects = (option('--projects') || '').trim().split(/\s+/).filter(Boolean);
  if (argv.includes('--verify')) {
    const intent = option('--verify');
    verifyOrdinary({ head, root: resolve(root), intent, change: option('--change'), projects });
    return { reason: 'verified ordinary landing intent ' + intent };
  }
  if (argv.includes('--rebased-from')) {
    const intent = rebaseOrdinary({ root: resolve(root), head, from: option('--rebased-from'), base: option('--base'),
      change: option('--change'), intent: option('--prior-intent'), projects, seconds: Number(option('--regated-s') ?? NaN) });
    return { reason: 'verified rebased landing intent ' + intent };
  }
  return findLandingIntent({ head, root: resolve(root), base: option('--base'), projects });
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const found = cli(process.argv.slice(2));
    if (found.intent) console.log([found.intent, found.ownChange].filter(Boolean).join(' '));
    if (found.marker) console.error(found.marker);
    console.error('[pre-push] landing intent: ' + oneLine(found.reason, 'not found'));
  } catch (error) {
    console.error('[pre-push] landing intent: ' + oneLine(error.message, 'unavailable'));
    process.exitCode = 1;
  }
}
