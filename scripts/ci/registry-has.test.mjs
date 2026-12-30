// Runs scripts/ci/registry-has.sh and the three publish steps that ask it, against a server on this
// machine and against a port nothing listens on. pnpm and cargo are stubs that only record their call.
import assert from 'node:assert/strict';
import { execFile, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test, { after, before } from 'node:test';
import { fileURLToPath } from 'node:url';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const ASK = join(HERE, 'registry-has.sh');
const NEXUS = 'https://nexus.ethosengine.com/repository';
const APP = readFileSync(new URL('../../Jenkinsfile', import.meta.url), 'utf8');
const SOPHIA = readFileSync(new URL('../../sophia.Jenkinsfile', import.meta.url), 'utf8');

const tmp = mkdtempSync(join(tmpdir(), 'registry-has-'));
const bin = join(tmp, 'bin'), standIn = join(tmp, 'npm-stand-in'), home = join(tmp, 'home'), calls = join(tmp, 'calls');
const put = (path, text, mode = 0o644) => { mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, text, { mode }); };

// The publish steps run from a small copy of the tree that sees the real scripts/ci.
const root = join(tmp, 'tree');
put(join(root, 'elohim/sdk/storage-client-ts/package.json'), '{"name":"@elohim/storage-client","version":"1.2.3"}');
put(join(root, 'sophia/packages/sophia-element/package.json'), '{"name":"@ethosengine/sophia-element","version":"1.2.3"}');
put(join(root, 'crates/elohim-address/Cargo.toml'), '[package]\nname = "elohim-address"\nversion = "1.2.3"\n');
put(join(root, 'elohim/epr/Cargo.toml'), '[package]\nname = "elohim-epr"\nversion = "1.2.3"\n');
mkdirSync(join(root, 'scripts'));
symlinkSync(HERE, join(root, 'scripts/ci'));
mkdirSync(home);
put(join(bin, 'pnpm'), '#!/bin/bash\necho "pnpm $*" >> "$CALLS"\n', 0o755);
put(join(bin, 'cargo'), '#!/bin/bash\necho "cargo $*" >> "$CALLS"\necho "$CARGO_SAYS"\nexit "${CARGO_EXIT:-0}"\n', 0o755);
// Asks over HTTP as npm does, and answers in the words npm 9, 10 and 11 were seen to use.
put(join(standIn, 'npm'), `#!${process.execPath}
const [verb, name, field] = process.argv.slice(2);
const option = start => process.argv.find(a => a.startsWith(start)).slice(start.length);
const at = option('--registry=');
require('fs').appendFileSync(process.env.CALLS + '-cache', option('--cache=') + '\\n');
const fail = (code, text) => { console.error('npm error code ' + code + '\\nnpm error ' + text); process.exit(1); };
if (verb !== 'view' || field !== 'versions') fail('EUSAGE', 'not a question the stand-in knows');
require('http').get(at + name.replace('/', '%2f'), r => {
  let body = '';
  r.on('data', d => { body += d; }).on('end', () => {
    if (r.statusCode !== 200) fail('E' + r.statusCode, r.statusCode + ' - GET ' + at);
    if (!body) fail('ENODATA', 'no data');
    let versions;
    try { versions = Object.keys(JSON.parse(body).versions || {}); } catch { fail('FETCH_ERROR', 'invalid json'); }
    if (versions.length) console.log(JSON.stringify(versions, null, 2));
  });
}).on('error', e => fail(e.code, 'request to ' + at + ' failed'));
`, 0o755);

const packument = versions => JSON.stringify({ name: '@s/p', 'dist-tags': { latest: versions.at(-1) },
  versions: Object.fromEntries(versions.map(version => [version, { name: '@s/p', version, dist: {} }])) });
const crates = (name, ...versions) => versions.map(vers => JSON.stringify({ name, vers, deps: [{ name: 'other', req: '^1' }], cksum: 'a' })).join('\n') + '\n\n';
// The first part of the path chooses the answer.
const ANSWERS = { present: ['1.2.3', '1.2.30'], absent: ['1.2.30', '11.2.3', '1.2.3-rc.1'], single: ['1.2.3'] };
let server, port, asked = [], closed;
before(async () => {
  server = http.createServer((req, res) => {
    const [, mode, ...rest] = req.url.split('/');
    asked.push(req.url);
    if (mode === 'hang') return;
    if (mode === 'recovers') { if (asked.length < 2) { res.statusCode = 503; res.end(); } else res.end(packument(['1.2.3'])); return; }
    if (mode === 'private' && req.headers.authorization !== 'Bearer tok') { res.statusCode = 401; res.end('{}'); return; }
    if (/^\d+$/.test(mode)) { res.statusCode = Number(mode); res.end('{}'); return; }
    if (mode === 'html') { res.end('<html>please sign in</html>\n'); return; }
    if (mode === 'object') { res.end('{}'); return; }
    if (mode === 'other') { res.end(crates('elsewhere', '1.2.3')); return; }
    if (mode === 'cut') { res.end(crates('elohim-epr', '1.2.30').trim().slice(0, -5)); return; }
    // The first crate is absent, then the index stops answering.
    if (mode === 'half') { res.statusCode = rest.at(-1) === 'elohim-address' ? 404 : 503; res.end(); return; }
    const versions = ANSWERS[mode === 'private' ? 'present' : mode];
    res.end(!versions ? '' : rest[0] === 'el' ? crates(rest.at(-1), ...versions) : packument(versions));
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  port = server.address().port;
  const spare = http.createServer();
  await new Promise(done => spare.listen(0, '127.0.0.1', done));
  closed = `http://127.0.0.1:${spare.address().port}/`;
  await new Promise(done => spare.close(done));
});
after(() => { server.closeAllConnections(); server.close(); rmSync(tmp, { recursive: true, force: true }); });

const at = mode => `http://127.0.0.1:${port}/${mode}/`;
const installed = process.env.PATH.split(':').some(dir => existsSync(join(dir, 'npm')));

/** Run bash; resolves to { status, text, published }. `npm` is a directory to find npm in first. */
function bash(args, { npm = standIn, cwd = tmp, env = {} } = {}) {
  asked = [];
  writeFileSync(calls, '');
  const base = Object.fromEntries(Object.entries(process.env)
    .filter(([name]) => !/^(npm_|nexus_|cargo_|registry_ask_|workspace$|https?_proxy$|all_proxy$)/i.test(name)));
  return new Promise(resolve => execFile('bash', args, { cwd, encoding: 'utf8', env: {
    ...base, HOME: home, CALLS: calls, PATH: [bin, ...(npm ? [npm] : []), process.env.PATH].join(':'),
    REGISTRY_ASK_TRIES: '1', REGISTRY_ASK_PAUSE: '0', REGISTRY_ASK_TIMEOUT: '20', ...env,
  } }, (error, stdout, stderr) => resolve({ status: error ? error.code : 0, text: stdout + stderr, published: readFileSync(calls, 'utf8') })));
}
const askNpm = (url, options) => bash([ASK, 'npm', '@s/p', '1.2.3', url], options);
const askCargo = (url, env) => bash([ASK, 'cargo', 'elohim-epr', '1.2.3', `${url}el/oh/elohim-epr`], { env });

/** The sh block that follows `marker` in a Jenkinsfile. */
function shBlock(text, marker) {
  const start = text.indexOf(marker);
  assert.ok(start >= 0, `no ${marker}`);
  return text.slice(start).match(/sh '''([\s\S]*?)'''/)[1];
}
const NPM_CALLERS = [
  { name: 'App: @elohim/storage-client', cwd: join(root, 'elohim/sdk/storage-client-ts'),
    block: shBlock(APP, 'if (mayPublishPackages()) {'), publish: /^pnpm publish --no-git-checks\n$/ },
  { name: 'Sophia: @ethosengine/sophia-element', cwd: join(root, 'sophia'),
    block: shBlock(SOPHIA, "stage('Publish to Nexus')"), publish: /^pnpm --filter @ethosengine\/sophia-element publish .*npm-hosted\/\n$/ },
];
const runCaller = (caller, url, npm) => bash(['-c', caller.block], { npm, cwd: caller.cwd, env: { NEXUS_NPM_REGISTRY: url, NEXUS_TOKEN: 'unused' } });
const runCrates = (url, env = {}) => bash([join(HERE, 'cargo-publish-epr.sh')],
  { env: { WORKSPACE: root, NEXUS_NPM_TOKEN: 'unused', NEXUS_CARGO_INDEX: url.replace(/\/$/, ''), ...env } });

async function npmAnswers(npm) {
  for (const [mode, status] of [['present', 0], ['single', 0], ['absent', 3], ['404', 3],
    ['401', 4], ['403', 4], ['429', 4], ['500', 4], ['503', 4], ['empty', 4], ['html', 4], ['object', 4]]) {
    const run = await askNpm(at(mode), { npm });
    assert.equal(run.status, status, `${mode}: ${run.text}`);
    if (status === 4) assert.ok(run.text.includes(`registry unreachable: ${at(mode)}`), run.text);
    else assert.equal(run.text, '', mode);
    if (/^\d+$/.test(mode) && status === 4) assert.match(run.text, new RegExp(`E${mode}`));
  }
  const refused = await askNpm(closed, { npm });
  assert.equal(refused.status, 4);
  assert.match(refused.text, /ECONNREFUSED/);
  const slow = await askNpm(at('hang'), { npm, env: { REGISTRY_ASK_TIMEOUT: '2' } });
  assert.equal(slow.status, 4, slow.text);
}
async function npmCallers(npm) {
  for (const caller of NPM_CALLERS) {
    const down = await runCaller(caller, closed, npm);
    assert.equal(down.status, 1, `${caller.name}: ${down.text}`);
    assert.ok(down.text.includes(`registry unreachable: ${closed}`), down.text);
    assert.match(down.text, /ECONNREFUSED[\s\S]*Nothing was published/);
    assert.equal(down.published, '', caller.name);
    const there = await runCaller(caller, at('present'), npm);
    assert.deepEqual([there.status, there.published], [0, ''], there.text);
    for (const mode of ['absent', '404']) {
      const missing = await runCaller(caller, at(mode), npm);
      assert.equal(missing.status, 0, missing.text);
      assert.match(missing.published, caller.publish);
    }
  }
}

test('npm: present, absent and could-not-ask are three answers', () => npmAnswers(standIn));
test('npm publish steps: an unreachable registry is named and nothing is published', () => npmCallers(standIn));
test('the installed npm answers as the stand-in does, and keeps its credentials', { skip: installed ? false : 'no npm on PATH' }, async () => {
  await npmAnswers(null);
  await npmCallers(null);
  assert.equal((await askNpm(at('private'), { npm: null })).status, 4);
  // The scope's own registry in .npmrc must not take the question elsewhere.
  writeFileSync(join(home, '.npmrc'), `//127.0.0.1:${port}/private/:_authToken=tok\n@s:registry=${closed}\n`);
  const run = await askNpm(at('private'), { npm: null });
  assert.equal(run.status, 0, run.text);
});

test('cargo index: present, absent and could-not-ask are three answers', async () => {
  for (const [mode, status, why] of [['present', 0], ['single', 0], ['absent', 3], ['404', 3],
    ['401', 4, /HTTP 401/], ['403', 4, /HTTP 403/], ['429', 4, /HTTP 429/], ['503', 4, /HTTP 503/],
    ['empty', 4, /empty/], ['html', 4, /not an index file/], ['object', 4, /not an index file/], ['other', 4, /not an index file/], ['cut', 4, /not an index file/]]) {
    const run = await askCargo(at(mode));
    assert.equal(run.status, status, `${mode}: ${run.text}`);
    if (why) assert.match(run.text, why); else assert.equal(run.text, '', mode);
  }
  assert.equal((await askCargo(closed)).status, 4);
  const lost = await askCargo('http://no-such-host.invalid/');
  assert.equal(lost.status, 4);
  assert.ok(lost.text.includes('registry unreachable: http://no-such-host.invalid/'), lost.text);
  assert.equal((await askCargo(at('hang'), { REGISTRY_ASK_TIMEOUT: '1' })).status, 4);
});

test('crate publish step: an unreachable index is named and nothing is published', async () => {
  const down = await runCrates(closed);
  assert.equal(down.status, 1, down.text);
  assert.ok(down.text.includes(`registry unreachable: ${closed}el/oh/elohim-address`), down.text);
  assert.match(down.text, /Nothing was published/);
  assert.equal(down.published, '');
  // Absent for the first crate and no answer for the second: the first is not published either.
  const half = await runCrates(at('half'));
  assert.deepEqual([half.status, half.published], [1, ''], half.text);
  const there = await runCrates(at('present'), { NEXUS_NPM_TOKEN: '' });
  assert.deepEqual([there.status, there.published], [0, ''], there.text);
  const both = 'cargo publish -p elohim-address --registry elohim\ncargo publish -p elohim-epr --registry elohim\n';
  const missing = await runCrates(at('absent'));
  assert.deepEqual([missing.status, missing.published], [0, both], missing.text);
  const raced = await runCrates(at('absent'), { CARGO_EXIT: '101', CARGO_SAYS: 'error: status 409 Conflict' });
  assert.deepEqual([raced.status, raced.published], [0, both], raced.text);
  const broken = await runCrates(at('absent'), { CARGO_EXIT: '101', CARGO_SAYS: 'error: does not build' });
  assert.equal(broken.status, 101, broken.text);
});

test('only could-not-ask is asked again', async () => {
  const again = { env: { REGISTRY_ASK_TRIES: '3' } };
  assert.equal((await askNpm(at('recovers'), again)).status, 0);
  assert.equal(asked.length, 2);
  assert.equal((await askNpm(at('404'), again)).status, 3);
  assert.equal(asked.length, 1);
  assert.match((await askNpm(at('503'), again)).text, /tries: 3/);
  assert.equal(asked.length, 3);
});

test('npm gets a new cache for each question, so an old answer cannot stand in for the registry', async () => {
  rmSync(`${calls}-cache`, { force: true });
  await askNpm(at('present'));
  await askNpm(at('present'));
  const caches = readFileSync(`${calls}-cache`, 'utf8').trim().split('\n');
  assert.equal(new Set(caches).size, 2);
  for (const cache of caches) assert.equal(existsSync(dirname(cache)), false, cache);
});

test('a user and password in the address are not printed', async () => {
  const secret = closed.replace('//', '//user:sekret@');
  const runs = [await askNpm(secret), await askCargo(secret), await runCrates(secret)];
  for (const caller of NPM_CALLERS) runs.push(await runCaller(caller, secret));
  for (const run of runs) {
    assert.ok([1, 4].includes(run.status), run.text);
    assert.ok(run.text.includes(`registry unreachable: ${closed}`), run.text);
    assert.doesNotMatch(run.text, /sekret/);
  }
});

test('a wrong call is never an answer', async () => {
  for (const [name, values] of [['TRIES', ['abc', '0', '-1', '1.5']], ['PAUSE', ['abc', '-1']], ['TIMEOUT', ['abc', '0', '1.5']]]) {
    for (const value of values) {
      const run = await askNpm(closed, { env: { [`REGISTRY_ASK_${name}`]: value } });
      assert.equal(run.status, 2, `${name}=${value}: ${run.text}`);
      assert.ok(run.text.includes(`REGISTRY_ASK_${name}=${value}`), run.text);
    }
  }
  for (const args of [[], ['npm', '@s/p', '', at('present')], ['pip', 'p', '1', at('present')]]) {
    assert.equal((await bash([ASK, ...args])).status, 2);
  }
});

test('the addresses asked without an override are the Nexus ones', () => {
  for (const { block } of NPM_CALLERS) assert.ok(block.includes(`\${NEXUS_NPM_REGISTRY:-${NEXUS}/npm/}`));
  assert.ok(readFileSync(join(HERE, 'cargo-publish-epr.sh'), 'utf8').includes(`\${NEXUS_CARGO_INDEX:-${NEXUS}/cargo-internal}`));
  for (const script of ['registry-has.sh', 'cargo-publish-epr.sh']) assert.equal(spawnSync('bash', ['-n', join(HERE, script)]).status, 0);
});
