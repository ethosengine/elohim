// Before Brit fixes the push OID, prepare one ordinary, unpublished commit.
// Remote bytes can predict a tree. Only origin/dev can authorize using it.
import { spawnSync } from 'node:child_process';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { setTimeout as sleep } from 'node:timers/promises';
import { parseChangeId } from './commit-tag-parser.mjs';
import { changeClass } from './gate-change-class.mjs';
import { attemptExpired, VERIFIED_WINDOW_MS, gitOracle, pickLandingBase, validRow } from './gate-landing-base.mjs';
import { ownQueue } from './landing-intent.mjs';

export function predecessor(queue, dev, change, settlement, git) {
  if (queue.error || !queue.device || queue.siblingsRead !== true || !Number.isSafeInteger(queue.now) ||
      ![settlement.freshness_s, settlement.max_skew_s].every(n => Number.isSafeInteger(n) && n >= 0)) return;
  const me = { change, device: queue.device };
  const live = queue.intents.filter(row => row.state === 'live');
  if (live.some(row => row.change === change || !validRow(row, me))) return;
  const bases = git.baseTrees(live.map(row => row.base));
  if (live.some(row => !bases.has(row.base))) return;
  const intents = live.filter(row => bases.get(row.base) === dev.tree);
  const heads = new Map();
  for (const row of intents) {
    if (row.own) continue;
    if (row.own !== false || row.device === me.device || row.verified !== true ||
        !Number.isSafeInteger(row.deviceFoldedAt)) return;
    heads.set(row.device, Math.max(0, queue.now - row.deviceFoldedAt) / 1000);
  }
  const { pending } = pickLandingBase({ queue: { ...queue, intents }, dev, me,
    settlement, git, heads, now: queue.now, prepare: true });
  return pending?.verified === true ? pending : undefined;
}

// A fast transfer can settle between queue reads. Never turn a historical
// settlement into a live bid: use only the exact tip already on the forge.
export function confirmed(queue, dev, change, policy, tip) {
  if (queue.error || !Number.isSafeInteger(queue.now) || !Number.isSafeInteger(policy.max_skew_s)) return;
  const matches = queue.intents.filter(row => row.state === 'landed' && row.verified === true &&
    validRow(row) && row.change !== change && [dev.commit, dev.tree].includes(row.base) &&
    !attemptExpired(row, queue.now, policy.max_skew_s) &&
    row.settled?.some(s => s.kind === 'landed' && s.commit === tip));
  if (matches.length === 1) return matches[0];
}

export async function awaitTransfer(base, verifiedAt, read, wait = sleep, now = Date.now) {
  let tip = read();
  for (const delay of [8_000, 22_000]) {
    if (tip !== base || now() + delay > verifiedAt + VERIFIED_WINDOW_MS) break;
    await wait(delay);
    tip = read();
  }
  return tip;
}

export async function prepare(root) {
  const run = (...args) => {
    const writer = ['branch', 'switch', 'rebase', 'fetch'].includes(args[0]);
    if (writer) args.splice(args[0] === 'branch' ? 2 : 1, 0, '--wait=30');
    const r = spawnSync(process.env.BRIT_BIN || 'brit', args, {
      cwd: root, encoding: 'utf8', timeout: args[0] === 'fetch' ? 90_000 : writer ? 0 : 60_000,
    });
    if (r.error || r.status !== 0) throw r.error || new Error('brit ' + args.join(' ') + ': ' + r.stderr);
    return r.stdout.trim();
  };
  const oid = ref => run('rev-parse', ref);
  const tree = commit => oid(commit + '^{tree}');
  const changeOf = commit => parseChangeId(run('log', '-1', '--format=%B', commit)).id;
  const head = oid('HEAD');
  const change = changeOf(head);
  if (!change) return;
  const base = run('log', '-1', '--format=%P', head);
  if (!/^[a-f0-9]{40}([a-f0-9]{24})?$/.test(base)) return;
  const dev = { commit: base, tree: tree(base) };
  const oracle = gitOracle(root);
  if (oracle.landingCommit(change) || !oracle.isAncestor(base, oid('origin/dev'))) return;
  const policy = JSON.parse(run('show', base + ':genesis/agentic/pool-policy.json')).berth.channel;
  const remote = ref => run('ls-remote', 'origin', 'refs/heads/' + ref).split(/\s+/)[0];
  const queue = ownQueue(root, process.env, spawnSync).queue;
  if (queue.intents.some(r => r.state === 'live' && r.change === change)) return;
  const initial = remote('dev');
  const row = initial === base ? predecessor(queue, dev, change, policy, oracle)
    : confirmed(queue, dev, change, policy, initial) ?? predecessor(queue, dev, change, policy, oracle);
  if (!row) return;
  const say = message => console.error('[landing] ' + row.intent + ' ' + message);
  const fetch = ref => {
    run('fetch', 'origin', ref);
    return oid('refs/remotes/origin/' + ref);
  };
  const predict = commit => {
    if (tree(commit) !== row.tree || changeOf(commit) !== row.change ||
        !oracle.isAncestor(base, commit)) throw new Error('predecessor mismatch: inspect the offer and rebase your local change if dev moved');
    const judged = changeClass({ root, head: commit, integrationTip: base });
    if (judged.base !== base || !['0', 'low', 'channel'].includes(judged.class)) {
      throw new Error('predecessor is not eligible for chaining');
    }
    const combined = run('merge', 'commit', '--in-memory', commit, head).split(/\s+/)[0];
    if (!/^[0-9a-f]{40}([0-9a-f]{24})?$/.test(combined) || combined === row.tree) {
      throw new Error('no distinct combined tree');
    }
    say('predicted tree ' + combined + ' above ' + commit);
    return combined;
  };

  let candidate = initial === base ? oracle.landingCommit(row.change)?.commit : undefined;
  if (!candidate && !row.own && initial === base) {
    const ref = 'self/' + row.change;
    if (remote(ref)) candidate = fetch(ref);
  }
  const predicted = candidate && predict(candidate);
  // A verified sibling may be in the middle of its transfer. Bound the wait
  // even if its daemon remains up forever. Never take a lease during this step.
  const tip = initial === base ? await awaitTransfer(base, row.verifiedAt, () => remote('dev')) : initial;
  if (tip === base) {
    say('not confirmed within preparation window, checking dev only');
    return;
  }
  if ((candidate && tip !== candidate) || fetch('dev') !== tip) throw new Error('dev moved during preparation: inspect origin/dev and rebase your local change');
  const expected = predicted || predict(tip);
  if (oid('HEAD') !== head || run('status', '--no-write') || oracle.landingCommit(change)) {
    throw new Error('preparation requires a clean, unmoved candidate without a resume point');
  }
  // Leave the original branch intact even when the same commit was shared.
  const branch = 'landing-' + head.slice(0, 12) + '-' + tip.slice(0, 12) + '-' + process.pid;
  say('retaining original branch, replaying on ' + branch);
  run('branch', 'create', branch, head);
  run('switch', branch);
  if (oid('HEAD') !== head) throw new Error('candidate moved before replay');
  run('rebase', tip);
  if (oid('HEAD^') !== tip || tree('HEAD') !== expected || changeOf('HEAD') !== change || run('status', '--no-write')) {
    throw new Error('prepared checkout differs from prediction, inspect before pushing');
  }
  say('confirmed predecessor on origin/dev, prepared ' + oid('HEAD'));
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await prepare(process.cwd());
}
