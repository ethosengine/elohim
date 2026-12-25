#!/usr/bin/env node
// Is the household in a directory running? One JSON line on stdout, within 10 seconds:
//
//   household-check.mjs --household <dir> [--addresses]
//   {"ok":true,"household":{"peers":{"<name>":"<peerId>"}}}              exit 0
//   {"ok":false,"missing":["household-fixture"|"household-peer-<name>"|"household-unreadable"]} exit 1
//
// The peers are those household-fixture.json lists. The file stays when a household stops, so it is
// never proof: each peer must answer /health and state its transport id on /p2p/status. Only peers
// on this device's loopback count, because the question is about this device's own household.
// `--addresses` adds {"addresses":{"<name>":"<url>"},"processes":{"<name>":"<pid>:<start>[,…]"}} for the program
// that runs a feature here, and `processes` stays on this device. A peer that restarts keeps its transport id,
// so only its process shows it: a household whose processes cannot be read (another user's, or another
// namespace's) is `household-unreadable`, because no run in it could have a result.
import { readdirSync, readFileSync, readlinkSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { readStat } from '../../orchestrator/gate-stop.mjs';
import { householdOf, PEER_ID, PEER_NAME } from '../../orchestrator/household.mjs';

const LOOPBACK = /^http:\/\/(?:localhost|127\.0\.0\.1|\[::1\]):[0-9]{1,5}$/;

/** The peers' names and loopback addresses, or null when the file does not list a household. */
function listedPeers(dir) {
  try {
    const peers = Object.entries(JSON.parse(readFileSync(join(dir, 'household-fixture.json'), 'utf8')).storagePeers);
    if (peers.length < 2 || peers.length > 16 || peers.some(([name]) => !PEER_NAME.test(name))) return null;
    return peers.map(([name, peer]) => [name, String(peer?.url ?? '').replace(/\/+$/, '')]);
  } catch { return null; }
}

async function peerId(url, signal) {
  try {
    if (!LOOPBACK.test(url)) return null;
    const read = async path => {
      const answer = await fetch(url + path, { signal, redirect: 'error' });
      const text = await answer.text();
      return answer.ok ? text : null;
    };
    const [health, status] = await Promise.all([read('/health'), read('/p2p/status')]);
    const id = health !== null && status !== null && JSON.parse(status).peerId;
    return typeof id === 'string' && PEER_ID.test(id) ? id : null;
  } catch { return null; }
}

/**
 * Who listens on the port of a loopback `url`, from /proc: `<pid>:<start>` of the oldest process of each
 * socket, in one order. Null when nobody does, or when one of them cannot be read. An older listener on
 * another address of the port is one of several here and never stands in for the peer.
 */
export function servingProcesses(url) {
  const port = Number(new URL(url).port).toString(16).toUpperCase().padStart(4, '0');
  const sockets = new Map();
  for (const table of ['tcp', 'tcp6']) {
    let rows = [];
    try { rows = readFileSync(`/proc/net/${table}`, 'utf8').split('\n'); } catch { /* no such family here */ }
    for (const row of rows) {
      const [, local, , state, , , , , , inode] = row.trim().split(/\s+/);
      if (state === '0A' && local.endsWith(':' + port)) sockets.set(`socket:[${inode}]`, null);
    }
  }
  if (!sockets.size) return null;
  for (const pid of readdirSync('/proc').filter(name => /^\d+$/.test(name))) {
    let held = [];
    try { held = readdirSync(`/proc/${pid}/fd`); } catch { /* ended, or another user's */ }
    for (const fd of held) {
      let socket;
      try { socket = readlinkSync(`/proc/${pid}/fd/${fd}`); } catch { continue; }
      if (!sockets.has(socket)) continue;
      sockets.set(socket, [sockets.get(socket), readStat(pid)].filter(Boolean).sort((a, b) => a.start - b.start || a.pid - b.pid)[0] ?? null);
    }
  }
  const serving = [...sockets.values()];
  return serving.every(Boolean) ? [...new Set(serving.map(({ pid, start }) => `${pid}:${start}`))].sort().join() : null;
}

export async function checkHousehold(dir, { timeoutMs = 8000, serving = servingProcesses } = {}) {
  const listed = listedPeers(dir);
  if (!listed) return { ok: false, missing: ['household-fixture'] };
  const signal = AbortSignal.timeout(timeoutMs);
  const ids = await Promise.all(listed.map(([, url]) => peerId(url, signal)));
  // Two names answered by one peer are one peer: the later name has none of its own.
  const missing = listed.filter((_, at) => !ids[at] || ids.indexOf(ids[at]) !== at).map(([name]) => `household-peer-${name}`);
  if (missing.length) return { ok: false, missing };
  const processes = listed.map(([name, url]) => [name, serving(url)]);
  if (!processes.every(([, found]) => found)) return { ok: false, missing: ['household-unreadable'] };
  return { ok: true, household: householdOf({ peers: Object.fromEntries(listed.map(([name], at) => [name, ids[at]])) }),
    addresses: Object.fromEntries(listed), processes: Object.fromEntries(processes) };
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [flag, dir, more, extra] = process.argv.slice(2);
  if (flag !== '--household' || !dir || extra || (more && more !== '--addresses')) {
    process.stderr.write('usage: household-check.mjs --household <dir> [--addresses]\n');
    process.exitCode = 2;
  } else {
    const { addresses, processes, ...answer } = await checkHousehold(dir);
    if (more && addresses) Object.assign(answer, { addresses, processes });
    process.stdout.write(JSON.stringify(answer) + '\n');
    process.exitCode = answer.ok ? 0 : 1;
  }
}
