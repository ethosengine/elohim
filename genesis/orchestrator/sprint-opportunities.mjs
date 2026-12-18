// Advisory only. The native fold settles requests. Only the gate runner admits reuse.
import { execFile, spawnSync } from 'node:child_process';
import { isAbsolute } from 'node:path';
import { promisify } from 'node:util';
import { git } from './suite-inventory.mjs';

const execute = promisify(execFile);
const oid = /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/;
const projectName = /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,199}$/;
const idOf = m => [m.event, m.project, m.closure].join('/');
const valid = m => m && ['event', 'project', 'closure', 'commit'].every(key => typeof m[key] === 'string') &&
  /^[a-zA-Z0-9]+$/.test(m.event ?? '') && projectName.test(m.project ?? '') &&
  /^[a-f0-9]{64}$/.test(m.closure ?? '') && oid.test(m.commit ?? '');

async function peer(epr, root, args, signal) {
  if (epr !== 'epr' && !isAbsolute(epr)) throw new Error('no candidate');
  const { stdout } = await execute(epr, ['peer', ...args, '--root', root, '--json'],
    { cwd: root, signal, timeout: 5000, killSignal: 'SIGKILL', maxBuffer: 8 * 1024 * 1024 });
  return JSON.parse(stdout);
}

// Same read-only Git environment as the named suite, no object replacement or lazy fetch.
// brit cat-file accepts one object. Use the existing batch reader for the complete local set.
function localCommits(root, commits) {
  const text = git(['cat-file', '--batch-check=%(objectname) %(objecttype)'], {
    cwd: root, input: commits.join('\n') + '\n',
    spawn: (bin, args, options) => spawnSync(bin, args, { ...options, timeout: 2500, killSignal: 'SIGKILL' }),
  });
  return new Set(text.split('\n').filter(line => line.endsWith(' commit')).map(line => line.split(' ')[0]));
}

function stateOf(request, view) {
  const { miss, pending, verdicts } = request;
  const key = idOf(miss);
  const offered = view.open.get(key);
  const outcome = view.settled.get(key);
  const intent = view.states.get((miss.announcer ?? view.device) + '/' + miss.intent);
  if (view.sibling?.id === key) return ['sibling-verdict', view.sibling.label];
  if (verdicts.length) return ['completed', 'verdict observed · admission unconfirmed'];
  if (outcome === 'landing' || intent === 'landed') return ['completed', 'landed'];
  if (intent === 'superseded' || intent === 'withdrawn') return [intent, intent];
  if (outcome === 'waitUntil') return ['expired', 'wait ended'];
  if (!pending) return ['completed', 'closed by the native fold'];
  if (!offered || offered.commit !== miss.commit || offered.announcer !== miss.announcer ||
      offered.intent !== miss.intent || !Array.isArray(offered.carriedBy)) {
    return ['blocked', 'peer request unavailable or changed'];
  }
  if (offered.carriedBy.length) return ['carried', 'already carried'];
  if (!miss.announcer || miss.announcer === view.device) return ['waiting', 'waiting for a sibling'];
  if (view.devices.find(d => d.device === miss.announcer)?.exchange !== 'exchanging') {
    return ['blocked', 'requester silent or unknown'];
  }
  if (!view.commits?.has(miss.commit)) return ['blocked', view.commits ? 'commit missing here' : 'commit availability unknown'];
  if (!view.running) return ['blocked', 'running gates unknown'];
  if (view.running.some(g => g.project === miss.project)) return ['blocked', 'project already running here'];
  if (view.cargo !== 'admit') return ['blocked', view.cargo === 'refuse' ? 'no local capacity' : 'local capacity unknown'];
  return ['verify', 'available for manual verification'];
}

function recentUses(draws) {
  return (draws?.recent ?? []).flatMap(draw => {
    if (!draw.use || !draw.produce || !Number.isFinite(draw.seconds) || draw.seconds < 0) return [];
    const name = draw.kind === 'gate' ? 'gate reuse' : draw.installation ? 'variant install' : 'artifact read only';
    return [{ id: 'use/' + draw.use, kind: 'use', state: 'use', actionable: false, historical: true,
      use: draw.use, produce: draw.produce, project: draw.project, commit: draw.commit,
      producerSeconds: draw.seconds, summary: name + ' · ' + draw.seconds + ' producer seconds · ' + draw.use }];
  });
}

export async function opportunities({ sprint, delivery, root, epr, signal, previousPending }, { read = peer, available = localCommits } = {}) {
  signal?.throwIfAborted();
  if (!Array.isArray(sprint?.verificationRequests)) return { items: [], unavailable: ['sprint requests'] };
  const unavailable = [];
  const store = sprint.ledgerRoot || root;
  const native = args => read(epr || 'epr', store, args, signal);
  const unique = new Map();
  for (const request of sprint.verificationRequests) {
    if (!valid(request?.miss) || typeof request.pending !== 'boolean' || !Array.isArray(request.verdicts)) {
      if (!unavailable.includes('invalid verification request')) unavailable.push('invalid verification request');
      continue;
    }
    const key = idOf(request.miss);
    const prior = unique.get(key);
    if (prior && (prior.pending !== request.pending || prior.miss.commit !== request.miss.commit ||
        prior.miss.announcer !== request.miss.announcer || prior.miss.intent !== request.miss.intent ||
        prior.verdicts.length !== request.verdicts.length)) {
      return { items: [], unavailable: ['conflicting verification requests'] };
    }
    unique.set(key, request);
  }
  const all = [...unique.values()].sort((a, b) => Number(b.miss.at) - Number(a.miss.at));
  const pending = all.filter(r => r.pending);
  // A long-running miss can finish behind hundreds of newer rows. Keep every
  // transition for its observer, then fill the ordinary history window.
  const closed = all.filter(r => !r.pending);
  const transitions = closed.filter(r => previousPending?.has(idOf(r.miss)));
  const recent = [...transitions, ...closed.slice(0, 8).filter(r => !previousPending?.has(idOf(r.miss)))];
  const requests = [...pending, ...recent];
  if (!requests.length) return { items: recentUses(sprint.draws), unavailable };

  const devices = delivery?.devices ?? [];
  const local = devices.find(d => d.exchange === 'local');
  const view = { devices, cargo: local?.cargo, device: local?.device, running: delivery?.gates?.running,
    open: new Map(), settled: new Map(), states: new Map() };
  try {
    const data = await native(['intents', '--all']);
    if (data.error || data.siblingsRead !== true || !data.device || data.standing !== 'device' ||
        (local?.device && data.device !== local.device) || (sprint.ledgerRoot && data.store !== sprint.ledgerRoot)) {
      throw new Error('different or unavailable peer store');
    }
    view.device = data.device;
    view.states = new Map(data.intents.map(i => [i.announcer + '/' + i.intent, i.state]));
    view.settled = new Map(data.settledMisses.map(row => [idOf(row.miss), row.by]));
    view.open = new Map(data.misses.map(m => [idOf(m), m]));
  } catch { signal?.throwIfAborted(); unavailable.push('peer intents'); }

  signal?.throwIfAborted();
  const commits = [...new Set(pending.filter(r => r.miss.announcer && view.open.has(idOf(r.miss)))
    .map(r => r.miss.commit))];
  if (commits.length) {
    try { view.commits = available(root, commits); } catch { unavailable.push('local commit availability'); }
  }

  // Bound attribution to one lookup. A raw verdict CID alone gives neither signer nor outcome.
  const target = recent.find(r => !r.miss.announcer && r.verdicts.length)?.miss;
  if (target && !unavailable.includes('peer intents')) {
    try {
      const rows = await native(['verdicts', '--project', target.project, '--closure', target.closure]);
      const exact = rows.filter(v => v.device && v.device !== view.device && v.commit === target.commit &&
        v.project === target.project && v.closure === target.closure && typeof v.success === 'boolean');
      if (exact.length) {
        const failed = exact.some(v => !v.success);
        const label = failed ? 'sibling red · inspect failure'
          : exact.some(v => v.derivationRefused != null) ? 'sibling derivation refused · inspect evidence'
          : exact.some(v => v.derivation != null) ? 'sibling green · admission unconfirmed'
          : 'sibling pass reported · unverified · admission unconfirmed';
        view.sibling = { id: idOf(target), label };
      }
    } catch { signal?.throwIfAborted(); unavailable.push('sibling verdicts'); }
  }

  signal?.throwIfAborted();
  const items = requests.map(request => {
    const { miss, verdicts } = request;
    const { event, project, closure, commit, p90S } = miss;
    const [state, label] = stateOf(request, view);
    const from = typeof miss.announcer === 'string' && /^[A-Za-z0-9:._-]+$/.test(miss.announcer)
      ? ' from ' + miss.announcer.slice(-10) : '';
    const stations = (Array.isArray(request.stations) ? request.stations : []).map(s => s?.address)
      .filter(s => typeof s === 'string' && /^[A-Za-z0-9._:@/+-]{1,200}$/.test(s));
    const where = stations.length ? ' · ' + stations.slice(0, 3).join(', ') : '';
    const estimateSeconds = Number.isFinite(p90S) && p90S >= 0 ? p90S : null;
    return { id: idOf(miss), kind: state, state, actionable: state === 'verify',
      historical: !['verify', 'waiting', 'blocked', 'carried'].includes(state),
      event, project, closure, commit, announcer: miss.announcer, verdicts, stations: request.stations,
      carriers: view.open.get(idOf(miss))?.carriedBy ?? [], estimateSeconds,
      summary: project + ' ' + commit + from + ' · ' + label + where +
        (estimateSeconds !== null && state === 'verify' ? ' · p90 estimate ' + estimateSeconds + 's' : '') };
  });
  items.sort((a, b) => Number(b.actionable) - Number(a.actionable));
  return { items: [...items, ...recentUses(sprint.draws)], unavailable };
}
