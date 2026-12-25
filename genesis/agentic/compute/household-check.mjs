#!/usr/bin/env node
// Is the household in a directory running? One JSON line on stdout, within 10 seconds:
//
//   household-check.mjs --household <dir> [--addresses]
//   {"ok":true,"household":{"peers":{"<name>":"<peerId>"}}}              exit 0
//   {"ok":false,"missing":["household-fixture"|"household-peer-<name>"]} exit 1
//
// The peers are those household-fixture.json lists. The file stays when a household stops, so it is
// never proof: each peer must answer /health and state its transport id on /p2p/status. Only peers
// on this device's loopback count, because the question is about this device's own household.
// `--addresses` adds {"addresses":{"<name>":"<url>"}} for the program that runs a feature here.
import { readFileSync, realpathSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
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

export async function checkHousehold(dir, { timeoutMs = 8000 } = {}) {
  const listed = listedPeers(dir);
  if (!listed) return { ok: false, missing: ['household-fixture'] };
  const signal = AbortSignal.timeout(timeoutMs);
  const ids = await Promise.all(listed.map(([, url]) => peerId(url, signal)));
  // Two names answered by one peer are one peer: the later name has none of its own.
  const missing = listed.filter((_, at) => !ids[at] || ids.indexOf(ids[at]) !== at).map(([name]) => `household-peer-${name}`);
  if (missing.length) return { ok: false, missing };
  return { ok: true, household: householdOf({ peers: Object.fromEntries(listed.map(([name], at) => [name, ids[at]])) }),
    addresses: Object.fromEntries(listed) };
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [flag, dir, more, extra] = process.argv.slice(2);
  if (flag !== '--household' || !dir || extra || (more && more !== '--addresses')) {
    process.stderr.write('usage: household-check.mjs --household <dir> [--addresses]\n');
    process.exitCode = 2;
  } else {
    const { addresses, ...answer } = await checkHousehold(dir);
    process.stdout.write(JSON.stringify(more && addresses ? { ...answer, addresses } : answer) + '\n');
    process.exitCode = answer.ok ? 0 : 1;
  }
}
