#!/usr/bin/env node
// registry-npm-mirror.mjs — serve the npm packages a pnpm lockfile pins, from this device first.
//
//   node scripts/ci/registry-npm-mirror.mjs run   [options] -- pnpm install --frozen-lockfile
//   node scripts/ci/registry-npm-mirror.mjs fill  [options]     fetch and store every pinned package
//   node scripts/ci/registry-npm-mirror.mjs check [options]     what the store holds; no network
//   node scripts/ci/registry-npm-mirror.mjs serve [options]     stay up until stopped
//
//   --lockfile FILE   default pnpm-lock.yaml
//   --store DIR       default ${XDG_CACHE_HOME:-~/.cache}/elohim/npm-mirror
//   --peer URL        another of these mirrors, asked before the registry; may be repeated
//   --registry URL    the last source, default https://registry.npmjs.org
//   --port N          serve only, default 4873
//
// Exit: 0 done; 1 fill or check: a package is not in the store; 2 wrong use. run returns the command's
// code, 128 plus the signal that ended it, or 127 when it could not be started.
//
// The lockfile's sha512 is the package's address and the only judge of its bytes. They are checked
// on every read, from the store too, so a peer needs no trust for them. One that fails, redirects,
// stalls or sends a wrong file is not asked again in that run.
//
// It answers for pinned files only. Metadata and unlocked versions get a 404 that says so, never a
// redirect: pnpm would then write npmjs addresses into the lockfile. So use it to install what is
// locked, and add or update packages without it. Corepack's own download of pnpm is not pinned by the
// lockfile and does not come through here either.
//
// Conditions of the 2026-07-30 ruling that took public packages off Nexus: no cap on requests, and
// not in the publish path. This accepts GET and HEAD only, and our own @elohim packages keep their
// own registry line in .npmrc.
//
// It listens on 127.0.0.1 only. A second device reaches it through a tunnel its person sets up.
// The store is a cache on one device: not a pledged copy, not a pool, no credit for anyone. Nothing
// here is recorded in the signed log, which has no honest record for a file we only downloaded.
import { spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { mkdirSync, readFileSync, realpathSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { constants, homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const HOST = '127.0.0.1';
const MAX_BYTES = 64 * 1024 * 1024; // the largest pinned tarball in 2026-12 is 24 MB
const FILL_AT_ONCE = 16;

const sha512 = bytes => createHash('sha512').update(bytes).digest('hex');

/** `name@version` to sha512 (hex), from the `packages:` part of a version 9 lockfile. */
export function parseLockfile(text) {
  if (!/^lockfileVersion: '?9\./m.test(text)) throw new Error('lockfileVersion is not 9.x: this layout is not known here');
  const pins = new Map();
  const unpinned = [];
  let inside = false;
  let key = null;
  for (const line of text.split('\n')) {
    if (/^\S/.test(line)) { inside = line.startsWith('packages:'); key = null; continue; }
    if (!inside) continue;
    const entry = /^ {2}(?:'([^']+)'|([^\s'][^\s]*)):\s*$/.exec(line);
    if (entry) { key = entry[1] ?? entry[2]; continue; }
    if (!key || !/^ {4}resolution:/.test(line)) continue;
    const pin = /integrity: sha512-([A-Za-z0-9+/]{86}==)[,}\s]/.exec(line);
    // A tarball address of its own means the registry path would name something else.
    if (pin && !/[{\s]tarball:/.test(line)) pins.set(key, Buffer.from(pin[1], 'base64').toString('hex'));
    else unpinned.push(key);
    key = null;
  }
  if (!pins.size && !unpinned.length) throw new Error('no packages found in the lockfile');
  return { pins, unpinned };
}

/** `/@scope%2fname/-/name-1.0.0.tgz` to `@scope/name@1.0.0`; null for anything else. */
export function tarballOf(path) {
  let plain;
  try { plain = decodeURIComponent(path.split('?')[0]); } catch { return null; }
  const match = /^\/((?:@[^/@]+\/)?([^/@]+))\/-\/([^/]+)\.tgz$/.exec(plain);
  if (!match || !match[3].startsWith(`${match[2]}-`)) return null;
  return `${match[1]}@${match[3].slice(match[2].length + 1)}`;
}

const tarballPath = id => {
  const at = id.lastIndexOf('@');
  const name = id.slice(0, at);
  return `/${name}/-/${name.split('/').pop()}-${id.slice(at + 1)}.tgz`;
};

export const storePath = (store, hash) => join(store, hash.slice(0, 2), `${hash}.tgz`);

/** The stored bytes when they still match their address, else null. */
function readHeld(store, hash) {
  let bytes;
  // Unreadable is the same as absent: the package is fetched again, and storing it reports the cause.
  try { bytes = readFileSync(storePath(store, hash)); } catch { return null; }
  return sha512(bytes) === hash ? bytes : null;
}

function keep(store, hash, bytes) {
  const path = storePath(store, hash);
  mkdirSync(dirname(path), { recursive: true });
  const part = `${path}.${randomUUID()}.part`;
  try {
    writeFileSync(part, bytes);
    renameSync(part, path);
  } finally {
    rmSync(part, { force: true });
  }
}

/**
 * Bytes, null for a plain "not here", or a thrown reason. The time limit is on silence, so a slow
 * download that still moves is not cut. A peer also has a limit on the whole, and may not redirect:
 * it could otherwise make this device call an address only this device can reach.
 */
async function download(url, timeoutMs, isPeer) {
  const stop = new AbortController();
  const giveUp = () => stop.abort(new Error('no answer in time'));
  let idle = setTimeout(giveUp, timeoutMs);
  const whole = isPeer ? setTimeout(giveUp, timeoutMs * 4) : undefined;
  try {
    const answer = await fetch(url, {
      signal: stop.signal, redirect: isPeer ? 'error' : 'follow', headers: { 'accept-encoding': 'identity' },
    });
    if (answer.status === 404) return null;
    if (!answer.ok) throw new Error(`HTTP ${answer.status}`);
    // fetch would unpack it, and a few bytes can unpack into very many.
    if (answer.headers.has('content-encoding')) throw new Error('compressed answer');
    const parts = [];
    let size = 0;
    for await (const part of answer.body) {
      clearTimeout(idle);
      idle = setTimeout(giveUp, timeoutMs);
      size += part.length;
      if (size > MAX_BYTES) throw new Error(`larger than ${MAX_BYTES} bytes`);
      parts.push(part);
    }
    return Buffer.concat(parts);
  } finally {
    clearTimeout(idle);
    clearTimeout(whole);
    stop.abort();
  }
}

export function createMirror({ pins, store, peers, registry, timeoutMs = 30_000, log = () => {} }) {
  const counts = { store: 0, peer: 0, registry: 0, refused: 0, missing: 0, unstored: 0, unpinned: 0 };
  const running = new Map();
  const dropped = new Set();

  async function fromSources(id, hash) {
    const sources = [
      ...peers.map(base => ({ kind: 'peer', base, url: `${base}/-/sha512/${hash}` })),
      { kind: 'registry', base: registry, url: registry + tarballPath(id) },
    ];
    for (const { kind, base, url } of sources) {
      if (dropped.has(base)) continue;
      let bytes;
      try { bytes = await download(url, timeoutMs, kind === 'peer'); } catch (e) {
        log(`${id}: ${base} failed: ${e.cause?.code ?? e.message}`);
        // One bad peer must not cost its time limit for each of thousands of packages.
        if (kind === 'peer') dropped.add(base);
        continue;
      }
      if (bytes === null) continue;
      if (sha512(bytes) !== hash) {
        counts.refused += 1;
        if (kind === 'peer') dropped.add(base);
        log(`${id}: the file from ${base} does not match the lockfile; not used`);
        continue;
      }
      try { keep(store, hash, bytes); } catch (e) {
        counts.unstored += 1;
        log(`${id}: could not be stored: ${e.message}`);
      }
      counts[kind] += 1;
      return bytes;
    }
    counts.missing += 1;
    log(`${id}: no source had the pinned file`);
    return null;
  }

  async function obtain(id) {
    const hash = pins.get(id);
    const held = readHeld(store, hash);
    if (held) { counts.store += 1; return held; }
    if (!running.has(hash)) running.set(hash, fromSources(id, hash).finally(() => running.delete(hash)));
    return running.get(hash);
  }

  async function answer(req, res) {
    const send = (status, body, headers = {}) => {
      res.writeHead(status, { 'content-length': Buffer.byteLength(body), ...headers });
      res.end(req.method === 'HEAD' ? undefined : body);
    };
    if (req.method !== 'GET' && req.method !== 'HEAD') return send(405, 'read only\n', { allow: 'GET, HEAD' });
    const asked = /^\/-\/sha512\/([0-9a-f]{128})$/.exec(req.url);
    if (asked) {
      const held = readHeld(store, asked[1]);
      return held ? send(200, held, { 'content-type': 'application/octet-stream' }) : send(404, 'not held\n');
    }
    const id = tarballOf(req.url);
    if (id && pins.has(id)) {
      const bytes = await obtain(id);
      return bytes ? send(200, bytes, { 'content-type': 'application/octet-stream' }) : send(502, `${id}: no source had the pinned file\n`);
    }
    counts.unpinned += 1;
    log(`${JSON.stringify(req.url)}: not a file the lockfile pins; add or update packages without the mirror`);
    return send(404, 'not a file the lockfile pins\n');
  }

  const server = createServer((req, res) => {
    answer(req, res).catch(e => {
      log(`${req.url}: ${e.message}`);
      if (res.headersSent) res.destroy(); else res.writeHead(500).end();
    });
  });
  return {
    obtain,
    counts: () => ({ ...counts }),
    listen: port => new Promise((done, fail) => {
      server.once('error', fail);
      server.listen(port, HOST, () => done(`http://${HOST}:${server.address().port}`));
    }),
    close: () => new Promise(done => { server.close(done); server.closeAllConnections(); }),
  };
}

class Usage extends Error {}

function readArgs(argv) {
  const [command, ...rest] = argv;
  if (!['run', 'fill', 'check', 'serve'].includes(command)) throw new Usage('first word: run, fill, check or serve');
  const cache = process.env.XDG_CACHE_HOME || join(homedir(), '.cache');
  const options = {
    lockfile: 'pnpm-lock.yaml', store: join(cache, 'elohim', 'npm-mirror'), peers: [],
    registry: 'https://registry.npmjs.org', port: 4873, child: [],
  };
  const web = value => {
    if (!/^https?:$/.test(URL.canParse(value) ? new URL(value).protocol : '')) throw new Usage(`not a web address: ${value}`);
    if (new URL(value).username || new URL(value).password) throw new Usage('no credentials in a web address: it would be printed and passed on');
    return value.replace(/\/+$/, '');
  };
  while (rest.length) {
    const name = rest.shift();
    if (name === '--' && command === 'run') { options.child = rest.splice(0); break; }
    const value = rest.shift();
    if (value === undefined) throw new Usage(`${name} needs a value`);
    if (name === '--lockfile') options.lockfile = value;
    else if (name === '--store') options.store = value;
    else if (name === '--peer') options.peers.push(web(value));
    else if (name === '--registry') options.registry = web(value);
    else if (name === '--port' && command === 'serve' && /^\d{1,5}$/.test(value)) options.port = Number(value);
    else throw new Usage(`not an option of ${command}: ${name} ${value}`);
  }
  if (command === 'run' && !options.child.length) throw new Usage('run needs a command after --');
  return { command, ...options, store: resolve(options.store) };
}

const summary = c => `store ${c.store}, peer ${c.peer}, registry ${c.registry}, refused ${c.refused}, missing ${c.missing}, not stored ${c.unstored}, not pinned ${c.unpinned}`;

async function main(argv) {
  const { command, child, port, ...options } = readArgs(argv);
  const say = line => console.error(`[npm-mirror] ${line}`);
  const { pins, unpinned } = parseLockfile(readFileSync(options.lockfile, 'utf8'));
  if (unpinned.length) say(`not pinned by a sha512, so not served: ${unpinned.join(', ')}`);

  if (command === 'check') {
    const missing = [...pins].filter(([, hash]) => !readHeld(options.store, hash)).map(([id]) => id);
    say(`${pins.size - missing.length} of ${pins.size} pinned packages held and matching in ${options.store}`);
    for (const id of missing.slice(0, 20)) say(`missing: ${id}`);
    if (missing.length > 20) say(`and ${missing.length - 20} more`);
    return missing.length ? 1 : 0;
  }

  const mirror = createMirror({ pins, ...options, log: say });
  if (command === 'fill') {
    const queue = [...pins.keys()];
    await Promise.all(Array.from({ length: FILL_AT_ONCE }, async () => {
      while (queue.length) await mirror.obtain(queue.shift());
    }));
    say(summary(mirror.counts()));
    return mirror.counts().missing || mirror.counts().unstored ? 1 : 0;
  }

  const url = await mirror.listen(command === 'serve' ? port : 0);
  if (command === 'serve') {
    say(`${pins.size} pinned packages at ${url}`);
    await new Promise(done => { for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.once(signal, done); });
    await mirror.close();
    say(summary(mirror.counts()));
    return 0;
  }
  const code = await new Promise(done => {
    const started = spawn(child[0], child.slice(1), { stdio: 'inherit', env: { ...process.env, npm_config_registry: `${url}/` } });
    for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, () => started.kill(signal));
    started.once('error', e => { say(`could not start ${child[0]}: ${e.message}`); done(127); });
    started.once('close', (status, signal) => done(signal ? 128 + constants.signals[signal] : status));
  });
  await mirror.close();
  say(summary(mirror.counts()));
  return code;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then(code => { process.exitCode = code; }, e => {
    console.error(`[npm-mirror] ${e.message}`);
    process.exitCode = e instanceof Usage ? 2 : 1;
  });
}
