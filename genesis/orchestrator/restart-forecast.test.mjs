// restart-forecast.mjs: on a push to dev, one line per alpha workload saying whether the landing
// restarts it, compared with what the last deploying Edge run published. Warn only. Jenkins is
// never asked here: every test hands the reader in.
import test from 'node:test';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { IMAGES, checkRestarts, deployedRecord, forecast, imageKeys, parseBuildEnv } from './restart-forecast.mjs';
import { restartRows } from './gate-preflight.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const DIGEST = 'scripts/ci/closure-input-digest.sh';
const env = { ...Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_'))), GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' };
const json = value => `${JSON.stringify(value, null, 2)}\n`;
const levels = rows => Object.fromEntries(rows.map(r => [r.why.split(':')[0], r.why.includes(': may restart') ? 'may' : r.level === 'WARN' ? 'restart' : 'stays']));

// ── What alpha runs ─────────────────────────────────────────────────────────

const sha = c => c.repeat(40);
const buildEnv = (commit, keys) => [`GIT_COMMIT_HASH=${commit}`, 'BRANCH_NAME=dev', ...Object.entries(IMAGES).map(([image, name]) => `${name}=${keys[image] ?? ''}`)].join('\n');
const run = (number, result, deploys = true, building = false) => ({ number, result, building, artifacts: [{ fileName: deploys ? 'build.env' : 'a.json' }] });
const jenkins = (builds, envs) => url => {
  if (url.includes('/api/json?')) return json({ builds });
  const number = /\/(\d+)\/artifact\/build\.env$/.exec(url)?.[1];
  if (!envs[number]) throw new Error(`unexpected read ${url}`);
  return envs[number];
};
const KEYS = Object.fromEntries(Object.keys(IMAGES).map((image, i) => [image, `sha256:${String(i).repeat(64)}`]));

test('the deployed record is the newest finished run that published build.env, past runs that only validate', () => {
  const record = deployedRecord(jenkins([run(9, 'SUCCESS', false), run(8, 'SUCCESS'), run(7, 'SUCCESS')], { 8: buildEnv(sha('a'), KEYS) }));
  assert.deepEqual(record, { number: 8, note: '', commit: sha('a'), keys: KEYS });
});

test('a later deploying run that is still going or failed is named, since it may have changed alpha', () => {
  const envs = { 7: buildEnv(sha('a'), KEYS) };
  assert.match(deployedRecord(jenkins([run(8, null, true, true), run(7, 'UNSTABLE')], envs)).note, /Edge #8 is running since then/);
  assert.match(deployedRecord(jenkins([run(8, 'FAILURE'), run(7, 'SUCCESS')], envs)).note, /Edge #8 ended FAILURE since then/);
  assert.throws(() => deployedRecord(jenkins([run(8, 'FAILURE')], envs)), /no recent Edge run/);
});

test('an image Edge could not key reads as no key, and a record without a commit is refused', () => {
  assert.equal(parseBuildEnv(buildEnv(sha('a'), { ...KEYS, 'build-agent-sdk': '' })).keys['build-agent-sdk'], null);
  assert.throws(() => parseBuildEnv('STORAGE_CLOSURE=x'), /names no commit/);
});

// ── The rules ───────────────────────────────────────────────────────────────

const facts = (over = {}) => ({
  since: 'Edge #1', selection: { selects: true, deployAsk: false }, tip: '', appRuns: false, dna: [], changed: [], ...over,
  images: Object.fromEntries(Object.keys(IMAGES).map(image => [image, { moved: !!over.moved?.includes(image), inputs: over.moved?.includes(image) ? ['in/put'] : [] }])),
});
const STAY = { storage: 'stays', doorways: 'stays', conductors: 'stays', website: 'stays' };

test('each workload follows its own rule', () => {
  for (const [name, over, want] of [
    ['nothing moved', {}, {}],
    ['storage key', { moved: ['build-storage'] }, { storage: 'restart' }],
    ['doorway key', { moved: ['build-doorway'] }, { doorways: 'restart' }],
    ['doorway pages', { moved: ['build-doorway-app'] }, { doorways: 'restart' }],
    ['agent SDK sidecar', { moved: ['build-agent-sdk'] }, { doorways: 'restart' }],
    ['coordinator code', { dna: ['elohim/holochain/dna/x/src/lib.rs'] }, { conductors: 'restart' }],
    ['conductor pin', { changed: ['elohim/holochain-conductor'] }, { conductors: 'restart' }],
    ['[storage-roll]', { tip: 'x [storage-roll]' }, { storage: 'restart' }],
    ['[conductor-roll]', { tip: 'x [conductor-roll]' }, { conductors: 'restart' }],
    ['the app pipeline', { appRuns: true }, { website: 'restart' }],
    ['deployments.json', { changed: ['genesis/orchestrator/data/deployments.json'] }, { storage: 'may', doorways: 'may', conductors: 'may' }],
    ['a storage template', { changed: ['genesis/orchestrator/manifests/humans/adam-firstman.yaml'] }, { storage: 'may' }],
    ['a conductor template', { changed: ['genesis/orchestrator/manifests/humans/_edgenode-conductor.template.yaml'] }, { conductors: 'may' }],
    ['an alpha doorway template', { changed: ['genesis/orchestrator/manifests/doorway/alpha-b.yaml'] }, { doorways: 'may' }],
    ['a prod doorway template', { changed: ['genesis/orchestrator/manifests/doorway/prod.yaml'] }, {}],
    ['[deploy-only] keeps the running images', { selection: { selects: true, deployAsk: true }, moved: Object.keys(IMAGES), dna: ['a.rs'] }, {}],
    ['no Edge deploy selected', { selection: { selects: false }, moved: Object.keys(IMAGES), appRuns: true }, { website: 'restart' }],
  ]) assert.deepEqual(levels(forecast(facts(over))), { ...STAY, ...want }, name);
});

test('always four lines, in one order, none of them red', () => {
  const rows = forecast(facts({ moved: Object.keys(IMAGES), dna: ['a', 'b', 'c', 'd'], appRuns: true }));
  assert.deepEqual(rows.map(r => r.why.split(':')[0]), ['storage', 'doorways', 'conductors', 'website']);
  assert.ok(rows.every(r => r.level === 'WARN'));
  assert.match(rows[2].why, /a, b, c and 1 more/);
});

// ── Against a repository ────────────────────────────────────────────────────

const HELPERS = ['runQualityGates', 'runStorageStageBody', 'runDoorwayStageBody', 'runDoorwayAppStageBody', 'runAgentSdkStageBody'];
const step = (sources, depends = []) => ({ inputs: { sources }, depends });
const EDGE = { pipeline: 'elohim-edge', jenkinsPath: 'elohim/holochain/Jenkinsfile', steps: {
  'cargo-build-storage': step(['storage/**']), 'cargo-build-doorway': step(['doorway/doorway-service/src/**', 'dna/coord/**']),
  'build-doorway-app': step(['doorway/doorway-app/**']), 'build-agent-sdk': step(['sdk/**']),
  'build-edge-image': step(['image/**'], ['cargo-build-doorway', 'cargo-build-storage', 'elohim-holochain:build-happ']),
} };
const FILES = {
  'elohim/holochain/build-manifest.json': json(EDGE),
  'dna/build-manifest.json': json({ pipeline: 'elohim-holochain', jenkinsPath: 'dna/Jenkinsfile', steps: {
    'build-dna-wasm': step(['dna/coord/**']), 'build-happ': step(['dna/happ.yaml'], ['build-dna-wasm']), 'schema-dna': step(['dna/**']),
  } }),
  'app/build-manifest.json': json({ pipeline: 'elohim', jenkinsPath: 'Jenkinsfile', steps: { 'build-angular': step(['app/src/**']) } }),
  'elohim/holochain/Jenkinsfile': HELPERS.map(h => `def ${h}() {\n    return true\n}\n`).join(''),
  [DIGEST]: readFileSync(join(ROOT, DIGEST), 'utf8'),
  ...Object.fromEntries(['build-storage-image', 'build-doorway-app-image', 'build-agent-sdk-image', 'harbor-oracle', 'storage-input-digest'].map(n => [`scripts/ci/${n}.sh`, 'true\n'])),
  '.dockerignore': '*.log\n',
  'tools/steps.sh': 'true\n', // named by a Dockerfile only, and read by the source list
  'elohim/elohim-storage/Dockerfile': 'COPY storage/ /app/\nCOPY tools/steps.sh vendored/lib /app/\n',
  'doorway/doorway-service/Dockerfile': 'COPY doorway/doorway-service/src/ /app/\n',
  'doorway/doorway-app/Dockerfile': 'COPY nginx.conf /app/\n',
  'elohim/elohim-agent/elohim-agent-sdk/Dockerfile': 'COPY pkg/ /app/\n',
  'storage/lib.rs': '1', 'doorway/doorway-service/src/main.rs': '1', 'doorway/doorway-app/nginx.conf': '1', 'sdk/a': '1',
  'elohim/elohim-agent/elohim-agent-sdk/pkg/a': '1', 'dna/coord/lib.rs': '1', 'dna/happ.yaml': '1', 'app/src/main.ts': '1', 'image/a': '1', 'docs/a.md': '1',
};

function repo(t) {
  const dir = mkdtempSync(join(tmpdir(), 'restart-forecast-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const git = (...args) => {
    const r = spawnSync('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', ...args], { encoding: 'utf8', env });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  git('init', '--quiet', '-b', 'dev');
  const PINS = { vendored: '1'.repeat(40), 'elohim/holochain-conductor': '2'.repeat(40) };
  const commit = (files, message) => {
    for (const [path, body] of Object.entries(files)) {
      mkdirSync(dirname(join(dir, path)), { recursive: true });
      writeFileSync(join(dir, path), body);
    }
    git('add', '-A');
    for (const [path, oid] of Object.entries(PINS)) git('update-index', '--add', '--cacheinfo', `160000,${oid},${path}`);
    git('commit', '--quiet', '--allow-empty', '-m', message);
    return git('rev-parse', 'HEAD');
  };
  for (const path of Object.keys(PINS)) mkdirSync(join(dir, path), { recursive: true });
  const first = commit(FILES, 'first');
  const keysAt = at => Object.fromEntries(Object.entries(imageKeys({ root: dir, sha: at })).map(([image, v]) => [image, v.key]));
  const deployed = at => jenkins([run(1, 'SUCCESS')], { 1: buildEnv(at, keysAt(at)) });
  const push = (tip, base, read) => checkRestarts({ root: dir, env: { GATE_PUSH_REFS: `refs/heads/dev ${tip} ${base}` }, read });
  return { dir, commit, first, keysAt, deployed, push };
}

test('the keys equal what closure-input-digest.sh prints in a clean checkout, and no temporary directory is left', (t) => {
  const { dir, first, keysAt } = repo(t);
  const scratch = mkdtempSync(join(tmpdir(), 'restart-forecast-scratch-'));
  t.after(() => rmSync(scratch, { recursive: true, force: true }));
  const was = process.env.TMPDIR;
  process.env.TMPDIR = scratch;
  let keys;
  try { keys = keysAt(first); } finally { if (was === undefined) delete process.env.TMPDIR; else process.env.TMPDIR = was; }
  assert.deepEqual(readdirSync(scratch), []);
  for (const image of Object.keys(IMAGES)) {
    const r = spawnSync('bash', [DIGEST, image], { cwd: dir, encoding: 'utf8', env });
    assert.equal(r.status, 0, `${image}: ${r.stderr}`);
    assert.equal(keys[image], r.stdout.trim(), image);
  }
});

test('the landing of 6827ffd79c: a line in the Edge manifest beside doorway pages restarts storage too, and no conductor', (t) => {
  const { first, commit, deployed, push } = repo(t);
  const manifest = structuredClone(EDGE);
  manifest.steps['build-doorway-app'].inputs.sources.push('app/tokens/**');
  const tip = commit({ 'elohim/holochain/build-manifest.json': json(manifest), 'app/tokens/a': '1', 'doorway/doorway-app/nginx.conf': '2', 'app/src/main.ts': '2' }, 'pages');
  const rows = push(tip, first, deployed(first));
  assert.deepEqual(levels(rows), { storage: 'restart', doorways: 'restart', conductors: 'stays', website: 'restart' });
  assert.match(rows[0].why, /compared with Edge #1 \([0-9a-f]{10}\): the storage image key moved: elohim\/holochain\/build-manifest\.json$/);
});

test('the landing of 084158c2b8: coordinator code restarts the conductors as well as the doorways', (t) => {
  const { first, commit, deployed, push } = repo(t);
  const tip = commit({ 'dna/coord/lib.rs': '2' }, 'coordinator');
  const rows = push(tip, first, deployed(first));
  assert.deepEqual(levels(rows), { ...STAY, doorways: 'restart', conductors: 'restart' });
  assert.match(rows[2].why, /the hApp is rebuilt: dna\/coord\/lib\.rs/);
});

test('it compares with what alpha runs, not with the destination tip: a change dev holds and no Edge run deployed still restarts', (t) => {
  const { first, commit, deployed, push } = repo(t);
  const owed = commit({ 'storage/lib.rs': '2', 'dna/coord/lib.rs': '2' }, 'landed, never deployed');
  const tip = commit({ 'doorway/doorway-app/nginx.conf': '2' }, 'pages');
  assert.deepEqual(levels(push(tip, owed, deployed(first))), { ...STAY, storage: 'restart', doorways: 'restart', conductors: 'restart' });
  assert.deepEqual(levels(push(tip, owed, deployed(tip))), STAY);
});

test('a documents-only push prints nothing and asks Jenkins nothing; an app-only push asks nothing either', (t) => {
  const { first, commit, push } = repo(t);
  let asked = 0;
  const count = () => { asked += 1; throw new Error('asked'); };
  const docs = commit({ 'docs/a.md': '2' }, 'docs');
  assert.deepEqual(push(docs, first, count), []);
  const app = commit({ 'app/src/main.ts': '2' }, 'app');
  assert.deepEqual(levels(push(app, docs, count)), { ...STAY, website: 'restart' });
  assert.equal(asked, 0);
});

test('when Jenkins does not answer, or its commit is not here, the forecast says so and compares with dev', (t) => {
  const { first, commit, keysAt, push } = repo(t);
  const tip = commit({ 'storage/lib.rs': '2' }, 'storage');
  const silent = push(tip, first, () => { throw new Error('Jenkins did not answer (curl 28)'); });
  assert.match(silent[0].why, /what alpha runs could not be read: Jenkins did not answer/);
  assert.match(silent[1].why, /^storage: restart, compared with dev's tip /);
  const elsewhere = push(tip, first, jenkins([run(1, 'SUCCESS')], { 1: buildEnv(sha('9'), keysAt(tip)) }));
  assert.match(elsewhere[0].why, /is not in this clone/);
  assert.match(elsewhere[1].why, /^storage: no restart/, 'the published key still decides the image');
});

test('warn only: a tree it cannot judge is one WARN; main, a new ref and GATE_RESTART_FORECAST=off give nothing', (t) => {
  const { dir, first, commit, deployed, push } = repo(t);
  const tip = commit({ [DIGEST]: 'exit 0\n', 'storage/lib.rs': '2' }, 'another digest script');
  const rows = push(tip, first, deployed(first));
  assert.equal(rows.length, 1);
  assert.equal(rows[0].level, 'WARN');
  assert.match(rows[0].why, /could not be worked out: .*not the reviewed version/);
  const ask = (refs, extra = {}) => checkRestarts({ root: dir, env: { GATE_PUSH_REFS: refs, ...extra }, read: deployed(first) });
  assert.deepEqual(ask(`refs/heads/main ${tip} ${first}`), []);
  assert.deepEqual(ask(`refs/heads/dev ${tip} ${'0'.repeat(40)}`), []);
  assert.deepEqual(ask(`refs/heads/dev ${tip} ${first}`, { GATE_RESTART_FORECAST: 'off' }), []);
});

test('a forecast module that cannot load is one WARN, and none when it is off', () => {
  const rows = restartRows({}, null, new Error('boom\nstack'));
  assert.deepEqual(rows.map(r => [r.level, r.why]), [['WARN', 'the check could not load, so nothing is forecast: boom']]);
  assert.deepEqual(restartRows({ GATE_RESTART_FORECAST: 'off' }, null, new Error('boom')), []);
});

// ── The hook's project names ────────────────────────────────────────────────

test('the pre-push hook matches whole project names: eprfs-live-corpus alone does not read as eprfs', () => {
  const hook = readFileSync(join(ROOT, '.husky/pre-push.bash'), 'utf8');
  const body = /^has_project\(\) \{\n[\s\S]*?^\}\n/m.exec(hook)?.[0];
  assert.ok(body, 'has_project is in the hook');
  const has = (projects, name) => spawnSync('bash', ['-c', `set -euo pipefail\n${body}has_project "$1"`, 'x', name], { env: { ...env, PROJECTS: projects } }).status === 0;
  assert.equal(has('eprfs-live-corpus\ndoorway', 'eprfs'), false);
  assert.equal(has('doorway\neprfs', 'eprfs'), true);
  assert.equal(has('', 'eprfs'), false);
  assert.doesNotMatch(hook, /\$PROJECTS" \| grep -qw/);
});
