// miss-feed.mjs against a stand-in epr in a throwaway repository: no device store, berth or peer is read.
// The stand-in logs each call it gets, so a test can say what was asked and by whom.
import assert from 'node:assert/strict';
import test from 'node:test';
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseMisses, pause, readMisses } from './miss-feed.mjs';
import { gitEnv } from './suite-inventory.mjs';

const HERE = fileURLToPath(new URL('.', import.meta.url));
const FEED = join(HERE, 'miss-feed.mjs');
const WHO = ['--provider', 'some-ci', '--sponsor', 'human:someone'];

// A row as epr 0.3.3 prints it, with the optional parts that a shorter copy would lose.
const row = (project, more = {}) => ({
  intent: 'bafyreiaaaa', event: `bafyreibbbb${project.length}`, announcer: null, change: `I${'1'.repeat(40)}`,
  commit: 'c'.repeat(40), gitRef: 'refs/heads/self/one', project, closure: 'd'.repeat(64), p90S: 16,
  waitUntil: 1795656465, at: '1795652865.691', carriedBy: [], declined: [], siblingDeclines: [], ...more,
});
const answer = (misses, more = {}) => ({ standing: 'device', device: 'did:key:z6MkOne', store: '/store', intents: [], misses, settledMisses: [], error: null, ...more });

/** A throwaway repository, one gate project, and a stand-in epr whose `peer intents` does `feed` (shell text). */
function fixture(t, feed) {
  const root = mkdtempSync(join(tmpdir(), 'miss-feed-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const put = (path, text, mode) => { mkdirSync(join(root, path, '..'), { recursive: true }); writeFileSync(join(root, path), text, { mode }); };
  const env = { ...gitEnv(), HOME: join(root, 'home'), XDG_CONFIG_HOME: join(root, 'home/config'), XDG_STATE_HOME: join(root, 'home/state'),
    TMPDIR: tmpdir(), BIN_STORE: join(root, 'bins'), EPR_BIN: join(root, 'bins/epr/current/epr') };
  put('home/.keep', '');
  put('repo/tool/build-manifest.json', JSON.stringify({ pipeline: 'tool', steps: {},
    gate: { projects: { tool: { dir: 'tool', steps: [], run: { kind: 'root-just', recipe: '_gate-tool' } } } } }));
  put('repo/genesis/orchestrator/run-local-gate.sh', `echo "GATE RAN"\n`);
  put('bins/epr/current/epr', `#!/bin/sh
echo "$*" >> '${root}/calls'
env > '${root}/seen-env'
case "$1 $2" in 'peer intents') ;; *) exit 1;; esac
case " $* " in *' --misses '*) cat '${root}/misses.json'; exit 0;; esac
${feed}
`, 0o755);
  const repo = join(root, 'repo');
  for (const args of [['init', '-q'], ['add', '.'], ['-c', 'user.name=t', '-c', 'user.email=t@invalid', 'commit', '-qm', 'one']]) {
    assert.equal(spawnSync('git', ['-C', repo, ...args], { env }).status, 0);
  }
  return {
    root, repo, env,
    say(value) { put('answer.json', JSON.stringify(value)); put('misses.json', JSON.stringify(value.misses)); },
    calls: () => (existsSync(join(root, 'calls')) ? readFileSync(join(root, 'calls'), 'utf8').trim().split('\n') : []),
    once: (args = WHO, more = {}) => spawnSync(process.execPath, [FEED, ...args, '--root', repo], { env: { ...env, ...more }, encoding: 'utf8', timeout: 20_000 }),
    /** A feed that keeps reading, in its own process group so that a stand-in it waits for ends with it. */
    follow(...args) {
      const child = spawn(process.execPath, [FEED, ...WHO, '--root', repo, '--follow', ...args], { env, detached: true, stdio: ['ignore', 'pipe', 'inherit'] });
      t.after(() => { try { process.kill(-child.pid, 'SIGKILL'); } catch { /* gone */ } });
      return child;
    },
    gate: () => spawnSync(process.execPath, [join(HERE, 'gate-runner.mjs'), '--target', 'tool'],
      { cwd: repo, env: { ...env, GATE_ROOT: repo, GATE_RUN_KIND: 'pre-push', GATE_PREFLIGHT_DONE: '1' }, encoding: 'utf8', timeout: 25_000 }),
  };
}
const PRINT = `cat "$(dirname "$0")/../../../answer.json"`;
async function until(what, ok) {
  for (let n = 0; n < 400; n++) { if (ok()) return; await new Promise(r => setTimeout(r, 25)); }
  assert.fail(`never saw: ${what}`);
}

test('the misses are the rows that epr peer intents --misses --json prints, whole and in order', t => {
  const f = fixture(t, PRINT);
  f.say(answer([row('zeta', { stations: [{ station: 'a/B' }], later: { field: [1] } }), row('alpha'), row('mid', { carriedBy: [{ device: 'x' }] })]));
  const printed = spawnSync(f.env.EPR_BIN, ['peer', 'intents', '--misses', '--json'], { env: f.env, encoding: 'utf8' });
  const run = f.once();
  assert.equal(run.status, 0, run.stderr);
  const line = JSON.parse(run.stdout);
  assert.equal(run.stdout.trim().split('\n').length, 1);
  assert.equal(line.state, 'read');
  assert.equal(JSON.stringify(line.misses), JSON.stringify(JSON.parse(printed.stdout)));
});

test('a feed that cannot be read says so and is never an empty list', async t => {
  const why = async (feed, options) => {
    const f = fixture(t, feed);
    f.say(answer([], options?.answer));
    return readMisses({ root: f.repo, env: f.env, ...(options?.timeout && { timeout: options.timeout }) });
  };
  const empty = await why(PRINT);
  assert.deepEqual([empty.state, empty.misses], ['read', []]);
  for (const [reading, reason] of [
    [await why('exit 3'), /^epr exited 3$/],
    [await why('echo not json'), /no JSON/],
    [await why('exec sleep 30', { timeout: 300 }), /did not answer in 0.3 s/],
    [await why(PRINT, { answer: { error: 'this device has no flow store at /x' } }), /no flow store/],
    [await why(PRINT, { answer: { store: null } }), /no flow store/],
  ]) {
    assert.equal(reading.state, 'unreadable');
    assert.match(reading.why, reason);
    assert.equal('misses' in reading, false);
  }
  assert.match(parseMisses(JSON.stringify(answer([row('a'), { ...row('b'), closure: undefined }]))).why, /form not known/);
  const failed = fixture(t, 'exit 3').once();
  assert.equal(failed.status, 1, 'one reading that failed has its own exit status');
});

test('a requester runs its gate locally while the feed hangs, and never asks for it', async t => {
  const f = fixture(t, 'exec sleep 60');
  const feed = f.follow();
  await until('the feed waiting for epr', () => f.calls().some(call => call.startsWith('peer intents')));
  const before = f.calls().filter(call => call.startsWith('peer intents')).length;
  const gate = f.gate();
  assert.equal(gate.status, 0, gate.stdout + gate.stderr);
  assert.match(gate.stdout, /GATE RAN/);
  assert.equal(feed.exitCode, null, 'the feed was still waiting when the gate was done');
  assert.equal(f.calls().filter(call => call.startsWith('peer intents')).length, before, 'the gate asked for no miss');
});

test('a requester runs its gate locally while a runner is busy, and the runner then reads what is open now', async t => {
  const f = fixture(t, PRINT);
  // More than a pipe holds, so the feed stands still with a line that its busy runner has not taken.
  f.say(answer(Array.from({ length: 600 }, (_, n) => row(`p${n}`))));
  const feed = f.follow('--every', '0.01');
  const began = performance.now();
  await until('the first reading', () => f.calls().length > 0);
  const gate = f.gate();
  assert.equal(gate.status, 0, gate.stdout + gate.stderr);
  assert.match(gate.stdout, /GATE RAN/);
  assert.equal(feed.exitCode, null);
  assert.equal(f.calls().filter(call => call.startsWith('peer intents')).length, 1, 'the feed stood still: one reading, not taken');
  f.say(answer([row('still-open')]));
  assert.deepEqual(JSON.parse(f.once().stdout).misses.map(miss => miss.project), ['still-open']);
  const free = performance.now();
  let out = '';
  feed.stdout.on('data', data => { out += data; });
  await until('a new reading once the runner is free', () => out.includes('still-open'));
  assert.ok(performance.now() - free < free - began, 'the time it was busy is not added to the pause');
});

test('no requester program names the feed', () => {
  const programs = readdirSync(HERE).filter(name => /\.(mjs|sh|groovy)$|^Jenkinsfile$|^justfile$/.test(name) && !name.startsWith('miss-feed.'));
  assert.ok(programs.includes('gate-runner.mjs') && programs.includes('landing-intent.mjs'));
  for (const name of programs) assert.doesNotMatch(readFileSync(join(HERE, name), 'utf8'), /miss-feed\.mjs/, name);
  assert.doesNotMatch(readFileSync(join(HERE, '../../.husky/pre-push.bash'), 'utf8'), /miss-feed\.mjs/);
});

test('it follows by reading again, paced by what a reading costs, and ends with its reader', async t => {
  assert.equal(pause(120_000, 18_000), 120_000);
  assert.equal(pause(120_000, 50_000), 200_000);
  const f = fixture(t, PRINT);
  f.say(answer([row('first')]));
  const feed = f.follow('--every', '0.05');
  let out = '';
  feed.stdout.on('data', data => { out += data; });
  await until('a first reading', () => out.includes('"first"'));
  f.say(answer([row('second')]));
  await until('the next reading', () => out.includes('"second"'));
  feed.stdout.destroy();
  await until('its end', () => feed.exitCode !== null);
});

test('it writes nothing, and its one epr command is the read', t => {
  const f = fixture(t, PRINT);
  f.say(answer([row('a')]));
  const files = () => spawnSync('find', [f.root, '-type', 'f', '-not', '-name', 'calls', '-not', '-name', 'seen-env', '-printf', '%P %s %T@\n'], { encoding: 'utf8' }).stdout.split('\n').sort();
  const before = files();
  assert.ok(before.length > 5);
  assert.equal(f.once().status, 0);
  assert.deepEqual(files(), before);
  assert.deepEqual(f.calls(), [`peer intents --json --root ${f.repo}`]);
});

test('a credential in the environment reaches neither epr nor the output, and epr\'s stderr is not repeated', t => {
  const canary = 'canary-5f1c';
  const more = { SOME_CI_TOKEN: canary, GITHUB_TOKEN: canary, EPR_SIGNING_SEED: canary };
  for (const feed of [PRINT, `echo ${canary} >&2; exit 4`]) {
    const f = fixture(t, feed);
    f.say(answer([row('a')]));
    const run = f.once(WHO, more);
    assert.doesNotMatch(run.stdout + run.stderr, new RegExp(canary));
    assert.doesNotMatch(readFileSync(join(f.root, 'seen-env'), 'utf8'), new RegExp(canary));
  }
});

test('provider, sponsor, run id and source ref are the caller\'s, and no provider is named in the code', t => {
  const f = fixture(t, PRINT);
  f.say(answer([row('a')]));
  assert.deepEqual(JSON.parse(f.once().stdout).worker, { provider: 'some-ci', sponsor: 'human:someone', runId: null, sourceRef: null });
  const named = f.once(['--provider', 'other', '--sponsor', 'collective:pool', '--run-id', 'r/7', '--source-ref', 'refs/pull/9/head']);
  assert.deepEqual(JSON.parse(named.stdout).worker, { provider: 'other', sponsor: 'collective:pool', runId: 'r/7', sourceRef: 'refs/pull/9/head' });
  for (const args of [['--provider', 'other'], ['--sponsor', 'human:someone'], [...WHO, '--every', 'soon']]) {
    const refused = f.once(args);
    assert.deepEqual([refused.status, refused.stdout], [2, '']);
  }
  // The station's own name is the one place a provider may be named.
  const code = readFileSync(FEED, 'utf8').replace('push-gate-pays-once/Jenkins-miss-feed', '');
  assert.doesNotMatch(code, /jenkins|github|\bPR-/i);
});
