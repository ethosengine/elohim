import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { gzipSync } from 'node:zlib';
import test from 'node:test';

import { createMirror, parseLockfile, storePath, tarballOf } from './registry-npm-mirror.mjs';

const TOOL = fileURLToPath(new URL('./registry-npm-mirror.mjs', import.meta.url));
const LEFT = Buffer.from('left bytes');
const CORE = Buffer.from('scoped core bytes');
const hex = bytes => createHash('sha512').update(bytes).digest('hex');
const sri = bytes => `sha512-${createHash('sha512').update(bytes).digest('base64')}`;
const LOCK = `lockfileVersion: '9.0'

packages:

  '@scope/core@2.0.0-rc.1':
    resolution: {integrity: ${sri(CORE)}}
    engines: {node: '>=6'}

  left@1.0.0:
    resolution: {integrity: ${sri(LEFT)}}

  old@0.1.0:
    resolution: {integrity: sha1-AAAAAAAAAAAAAAAAAAAAAAAAAAA=}

  away@1.0.0:
    resolution: {tarball: https://example.invalid/away.tgz}

snapshots:

  left@1.0.0: {}
`;

function scratch(t) {
  const dir = mkdtempSync(join(tmpdir(), 'npm-mirror-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
}

/** A stand-in supplier: answers from a table and remembers what it was asked. */
async function supplier(t, answers) {
  const asked = [];
  const server = createServer((req, res) => {
    asked.push(req.url);
    const answer = answers[req.url];
    if (answer === 'hang') return;
    if (answer === undefined) return void res.writeHead(404).end();
    res.writeHead(200).end(answer);
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  t.after(() => { server.closeAllConnections(); server.close(); });
  return { url: `http://127.0.0.1:${server.address().port}`, asked };
}

async function mirror(t, options) {
  const lines = [];
  const made = createMirror({
    pins: parseLockfile(LOCK).pins, store: scratch(t), peers: [], registry: 'http://127.0.0.1:9',
    timeoutMs: 2000, log: line => lines.push(line), ...options,
  });
  const url = await made.listen(0);
  t.after(() => made.close());
  return { ...made, url, lines };
}

const get = async url => {
  const answer = await fetch(url, { redirect: 'manual' });
  return { status: answer.status, headers: answer.headers, bytes: Buffer.from(await answer.arrayBuffer()) };
};

test('the lockfile gives a sha512 pin per package and names what it cannot pin', () => {
  const { pins, unpinned } = parseLockfile(LOCK);
  assert.deepEqual([...pins], [['@scope/core@2.0.0-rc.1', hex(CORE)], ['left@1.0.0', hex(LEFT)]]);
  assert.deepEqual(unpinned, ['old@0.1.0', 'away@1.0.0']);
});

test('a lockfile in another layout is refused, not read as empty', () => {
  assert.throws(() => parseLockfile("lockfileVersion: '5.4'\npackages:\n\n  /left/1.0.0:\n"), /lockfileVersion/);
  assert.throws(() => parseLockfile("lockfileVersion: '9.0'\n"), /no packages/);
});

test('tarball addresses are read for plain and scoped names, escaped or not', () => {
  assert.equal(tarballOf('/left/-/left-1.0.0.tgz'), 'left@1.0.0');
  assert.equal(tarballOf('/@scope/core/-/core-2.0.0-rc.1.tgz'), '@scope/core@2.0.0-rc.1');
  assert.equal(tarballOf('/@scope%2fcore/-/core-2.0.0-rc.1.tgz'), '@scope/core@2.0.0-rc.1');
  for (const other of ['/left', '/left/-/right-1.0.0.tgz', '/left/-/left-1.0.0.tar', '/%', '/../left/-/left-1.0.0.tgz']) {
    assert.equal(tarballOf(other), null, other);
  }
});

test('a package comes from the registry once, then from the store with the registry gone', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const store = scratch(t);
  const first = await mirror(t, { store, registry: npm.url });
  assert.deepEqual((await get(`${first.url}/left/-/left-1.0.0.tgz`)).bytes, LEFT);
  assert.deepEqual((await get(`${first.url}/left/-/left-1.0.0.tgz`)).bytes, LEFT);
  assert.equal(npm.asked.length, 1);
  const alone = await mirror(t, { store });
  assert.deepEqual((await get(`${alone.url}/left/-/left-1.0.0.tgz`)).bytes, LEFT);
  assert.deepEqual(alone.counts(), { store: 1, peer: 0, registry: 0, refused: 0, missing: 0, unstored: 0, unpinned: 0 });
});

test('a peer is asked before the registry, by hash and not by name', async t => {
  const npm = await supplier(t, { '/@scope/core/-/core-2.0.0-rc.1.tgz': CORE });
  const store = scratch(t);
  const holder = await mirror(t, { store, registry: npm.url });
  await get(`${holder.url}/@scope/core/-/core-2.0.0-rc.1.tgz`);
  const asker = await mirror(t, { peers: [holder.url], registry: npm.url });
  assert.deepEqual((await get(`${asker.url}/@scope%2fcore/-/core-2.0.0-rc.1.tgz`)).bytes, CORE);
  assert.equal(asker.counts().peer, 1);
  assert.equal(npm.asked.length, 1);
});

test('a peer answers only for what it holds and never asks onward', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const holder = await mirror(t, { registry: npm.url });
  assert.equal((await get(`${holder.url}/-/sha512/${hex(LEFT)}`)).status, 404);
  assert.equal(npm.asked.length, 0);
});

test('wrong bytes from a peer are refused, not stored, and the registry is asked', async t => {
  const liar = await supplier(t, { [`/-/sha512/${hex(LEFT)}`]: 'something else' });
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const m = await mirror(t, { peers: [liar.url], registry: npm.url });
  assert.deepEqual((await get(`${m.url}/left/-/left-1.0.0.tgz`)).bytes, LEFT);
  assert.equal(m.counts().refused, 1);
  assert.match(m.lines.join('\n'), /left@1\.0\.0.*does not match/);
});

test('wrong bytes from every source are a 502 and leave the store empty', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': 'tampered' });
  const store = scratch(t);
  const m = await mirror(t, { store, registry: npm.url });
  assert.equal((await get(`${m.url}/left/-/left-1.0.0.tgz`)).status, 502);
  assert.deepEqual(readdirSync(store), []);
});

test('a damaged stored file is noticed and replaced', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const store = scratch(t);
  const m = await mirror(t, { store, registry: npm.url });
  await get(`${m.url}/left/-/left-1.0.0.tgz`);
  writeFileSync(storePath(store, hex(LEFT)), 'rot');
  assert.equal((await get(`${m.url}/-/sha512/${hex(LEFT)}`)).status, 404);
  assert.deepEqual((await get(`${m.url}/left/-/left-1.0.0.tgz`)).bytes, LEFT);
  assert.deepEqual(readFileSync(storePath(store, hex(LEFT))), LEFT);
});

test('a peer that never answers costs its time limit, not the install', async t => {
  const stuck = await supplier(t, { [`/-/sha512/${hex(LEFT)}`]: 'hang' });
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const m = await mirror(t, { peers: [stuck.url], registry: npm.url, timeoutMs: 200 });
  assert.deepEqual((await get(`${m.url}/left/-/left-1.0.0.tgz`)).bytes, LEFT);
});

test('a peer that failed to answer is not asked again in this run', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT, '/@scope/core/-/core-2.0.0-rc.1.tgz': CORE });
  const stuck = await supplier(t, { [`/-/sha512/${hex(LEFT)}`]: 'hang' });
  const m = await mirror(t, { peers: [stuck.url], registry: npm.url, timeoutMs: 200 });
  await get(`${m.url}/left/-/left-1.0.0.tgz`);
  await get(`${m.url}/@scope/core/-/core-2.0.0-rc.1.tgz`);
  assert.equal(stuck.asked.length, 1);
});

test('two requests for one package at once make one fetch', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const m = await mirror(t, { registry: npm.url });
  const both = await Promise.all([1, 2].map(() => get(`${m.url}/left/-/left-1.0.0.tgz`)));
  assert.deepEqual(both.map(x => x.status), [200, 200]);
  assert.equal(npm.asked.length, 1);
});

test('what the lockfile does not pin is refused, not fetched and not redirected', async t => {
  const store = scratch(t);
  const npm = await supplier(t, { '/left': '{}', '/new/-/new-1.0.0.tgz': 'new' });
  const m = await mirror(t, { store, registry: npm.url });
  for (const path of ['/left', '/new/-/new-1.0.0.tgz', '/@scope%2fcore', '//evil.example/x']) {
    assert.equal((await get(m.url + path)).status, 404, path);
  }
  assert.deepEqual(npm.asked, []);
  assert.deepEqual(readdirSync(store), []);
  assert.equal(m.counts().unpinned, 4);
});

test('writes are refused', async t => {
  const m = await mirror(t, {});
  assert.equal((await fetch(`${m.url}/left`, { method: 'PUT', body: '{}' })).status, 405);
});

const run = (args, cwd) => new Promise(done => {
  const child = spawn(process.execPath, [TOOL, ...args], { cwd });
  let out = '';
  child.stdout.on('data', d => { out += d; });
  child.stderr.on('data', d => { out += d; });
  child.on('close', code => done({ code, out }));
});

test('fill stores every pinned package, and check then passes with no network', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT, '/@scope/core/-/core-2.0.0-rc.1.tgz': CORE });
  const dir = scratch(t);
  writeFileSync(join(dir, 'pnpm-lock.yaml'), LOCK);
  const base = ['--lockfile', 'pnpm-lock.yaml', '--store', 'held'];
  const before = await run(['check', ...base], dir);
  assert.equal(before.code, 1, before.out);
  assert.match(before.out, /0 of 2/);
  const filled = await run(['fill', ...base, '--registry', npm.url], dir);
  assert.equal(filled.code, 0, filled.out);
  const after = await run(['check', ...base], dir);
  assert.equal(after.code, 0, after.out);
  assert.match(after.out, /2 of 2/);
  assert.match(after.out, /old@0\.1\.0/);
});

test('fill fails when a package could not be had', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const dir = scratch(t);
  writeFileSync(join(dir, 'pnpm-lock.yaml'), LOCK);
  const filled = await run(['fill', '--store', 'held', '--registry', npm.url], dir);
  assert.equal(filled.code, 1);
  assert.match(filled.out, /@scope\/core@2\.0\.0-rc\.1/);
});

test('run points the command at the mirror and returns its exit code', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const dir = scratch(t);
  writeFileSync(join(dir, 'pnpm-lock.yaml'), LOCK);
  const script = `fetch(process.env.npm_config_registry + 'left/-/left-1.0.0.tgz').then(r => r.text()).then(x => { console.log(x); process.exit(7); })`;
  const ran = await run(['run', '--store', 'held', '--registry', npm.url, '--', process.execPath, '-e', script], dir);
  assert.equal(ran.code, 7, ran.out);
  assert.match(ran.out, /left bytes/);
  assert.match(ran.out, /registry 1/);
});

test('a wrong option is an error, not a guess', async t => {
  for (const args of [[], ['serve', '--prot', '1'], ['run'], ['fill', '--store'], ['fill', '--registry', 'http://me:secret@127.0.0.1:9']]) {
    assert.equal((await run(args, scratch(t))).code, 2, args.join(' '));
  }
});

test('a peer that sent wrong bytes once is not asked again', async t => {
  const liar = await supplier(t, { [`/-/sha512/${hex(LEFT)}`]: 'x', [`/-/sha512/${hex(CORE)}`]: 'x' });
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT, '/@scope/core/-/core-2.0.0-rc.1.tgz': CORE });
  const m = await mirror(t, { peers: [liar.url], registry: npm.url });
  await get(`${m.url}/left/-/left-1.0.0.tgz`);
  await get(`${m.url}/@scope/core/-/core-2.0.0-rc.1.tgz`);
  assert.equal(liar.asked.length, 1);
});

/** A supplier that answers every request with its own function. */
async function custom(t, answer) {
  const server = createServer(answer);
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  t.after(() => { server.closeAllConnections(); server.close(); });
  return `http://127.0.0.1:${server.address().port}`;
}

test('a peer cannot send this device to another address', async t => {
  const inside = await supplier(t, { '/admin': 'done' });
  const peer = await custom(t, (req, res) => res.writeHead(302, { location: `${inside.url}/admin` }).end());
  const m = await mirror(t, { peers: [peer] });
  assert.equal((await get(`${m.url}/left/-/left-1.0.0.tgz`)).status, 502);
  assert.deepEqual(inside.asked, []);
});

test('a compressed answer is refused, so a small one cannot unpack into a large one', async t => {
  const peer = await custom(t, (req, res) => res.writeHead(200, { 'content-encoding': 'gzip' }).end(gzipSync(LEFT)));
  const m = await mirror(t, { peers: [peer] });
  assert.equal((await get(`${m.url}/left/-/left-1.0.0.tgz`)).status, 502);
  assert.match(m.lines.join('\n'), /compressed/);
});

test('a slow registry that keeps sending is waited for', async t => {
  const slow = await custom(t, async (req, res) => {
    res.writeHead(200);
    for (const byte of LEFT) { res.write(Buffer.from([byte])); await new Promise(next => setTimeout(next, 60)); }
    res.end();
  });
  const m = await mirror(t, { registry: slow, timeoutMs: 300 });
  assert.deepEqual((await get(`${m.url}/left/-/left-1.0.0.tgz`)).bytes, LEFT);
});

test('a peer that only trickles is given up', async t => {
  const peer = await custom(t, (req, res) => {
    res.writeHead(200);
    const timer = setInterval(() => res.write('x'), 30);
    res.on('close', () => clearInterval(timer));
  });
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const m = await mirror(t, { peers: [peer], registry: npm.url, timeoutMs: 100 });
  assert.deepEqual((await get(`${m.url}/left/-/left-1.0.0.tgz`)).bytes, LEFT);
});

test('a stored file that cannot be read is fetched again', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT });
  const store = scratch(t);
  // A directory in its place fails to read for every user, root included.
  mkdirSync(storePath(store, hex(LEFT)), { recursive: true });
  const m = await mirror(t, { store, registry: npm.url });
  assert.deepEqual((await get(`${m.url}/left/-/left-1.0.0.tgz`)).bytes, LEFT);
});

test('fill fails when the packages could not be stored', async t => {
  const npm = await supplier(t, { '/left/-/left-1.0.0.tgz': LEFT, '/@scope/core/-/core-2.0.0-rc.1.tgz': CORE });
  const dir = scratch(t);
  writeFileSync(join(dir, 'pnpm-lock.yaml'), LOCK);
  writeFileSync(join(dir, 'held'), 'a file where the store should be');
  const filled = await run(['fill', '--store', 'held', '--registry', npm.url], dir);
  assert.equal(filled.code, 1, filled.out);
  assert.match(filled.out, /not stored 2/);
});

test('run ends when its command cannot be started or is stopped by a signal', async t => {
  const dir = scratch(t);
  writeFileSync(join(dir, 'pnpm-lock.yaml'), LOCK);
  const none = await run(['run', '--store', 'held', '--', 'no-such-command-here'], dir);
  assert.equal(none.code, 127, none.out);
  const killed = await run(['run', '--store', 'held', '--', process.execPath, '-e', 'process.kill(process.pid, "SIGTERM"); setTimeout(() => {}, 9999)'], dir);
  assert.equal(killed.code, 143, killed.out);
});
