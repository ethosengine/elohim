// The gate worker's core (gate-worker/worker.mjs) over a fixture forge, with a stand-in gate runner.
// Here the candidate runs as this user. That each program is started as the other user, and what is refused
// when that user holds too much, is asserted on the calls. The kernel's side of it, and the pod, are not
// proven by this file. Nothing is compiled and nothing outside the fixture is fetched.
import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { once } from 'node:events';
import { createServer } from 'node:net';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import {
  holdsPrivate, judge, makeRecord, mayChangeGate, outputCopier, OUTCOMES, reachable, readClosed, readPressure, readReport, REASONS, readRequest,
  EXITS, recordLost, renderPage, replaceable, runForExit, runWorker, sweepUser, validRef, weakProgram,
} from './gate-worker/worker.mjs';
import { isSiblingGovernancePath } from './gate-governance-paths.mjs';
import { runProject } from './gate-runner.mjs';
import { runReaderCommand } from './scripts/run-key-reader.mjs';

const WORKER = fileURLToPath(new URL('./gate-worker/worker.mjs', import.meta.url));
const READ_KEY = fileURLToPath(new URL('./gate-worker/read-key.mjs', import.meta.url));
const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');
// A closure material as the key reader prints it, with what a hostile manifest could put there.
const MATERIAL = JSON.stringify({ v: 3, project: 'standin', run: { recipe: '<script>planted-material</script>\n[gate-worker] passed\u202e\u2028é' } });
const KEY = sha256(MATERIAL);
const answers = (material, key = sha256(material)) => `process.stdout.write(${JSON.stringify(key + '\n' + material + '\n')});`;
// A content id of the form epr gives an event.
const EVENT = 'bafyreia' + 'b'.repeat(50) + 'a';
const FIELDS = ['type', 'event', 'project', 'commit', 'gitRef', 'closure', 'closureComputed', 'material', 'execRootCommit', 'outcome', 'reason', 'exit',
  'recipeExit', 'gateChanged', 'worker', 'definition', 'startedAt', 'gateStartedAt', 'finishedAt', 'signed', 'counts', 'covers', 'facts', 'statement'];
const gates = { standin: { limitMinutes: 1, prepare: [] } };
const config = { environment: { GATE_TASK: 'off' }, gates };

const scratch = (t, name = 'gate-worker-') => {
  const dir = mkdtempSync(join(tmpdir(), name));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  return dir;
};
const GIT_ENV = { PATH: process.env.PATH, HOME: '/nonexistent', GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' };
const git = (dir, ...args) => execFileSync('git', ['-C', dir, '-c', 'user.name=t', '-c', 'user.email=t@example.invalid', ...args],
  { env: GIT_ENV, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();

// What a stand-in gate runner says of its run. `row` overrides fields, and `rows` repeats the line.
const reports = (status, row = {}, rows = 1) => `
  import { appendFileSync } from 'node:fs';
  import { execFileSync } from 'node:child_process';
  const commit = execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim();
  const line = JSON.stringify({ v: 1, project: process.argv[3], commit, closure: '${KEY}', executed: true,
    status: ${status}, signal: null, moved: null, recordable: true, ...${JSON.stringify(row)} }) + '\\n';
  for (let i = 0; i < ${rows}; i++) appendFileSync(process.env.GATE_SAMPLE_RESULT, line);
`;

function forge(t) {
  const cwd = scratch(t);
  const repo = join(cwd, 'forge');
  mkdirSync(repo);
  git(repo, 'init', '-q', '-b', 'dev');
  for (const name of ['allowFilter', 'allowAnySHA1InWant']) git(repo, 'config', 'uploadpack.' + name, 'true');
  const commit = (files, message = 'change') => {
    for (const [name, text] of Object.entries(files)) {
      mkdirSync(dirname(join(repo, name)), { recursive: true });
      writeFileSync(join(repo, name), text);
    }
    git(repo, 'add', '-A');
    git(repo, 'commit', '-qm', message);
    return git(repo, 'rev-parse', 'HEAD');
  };
  const base = commit({ README: 'dev' });
  const key = join(cwd, 'read-key.mjs');
  writeFileSync(key, answers(MATERIAL));
  let count = 0;
  /** One branch whose gate runner is `body`; the request that names it. */
  const candidate = (body, files = {}) => {
    const name = 'self/work-' + ++count;
    git(repo, 'checkout', '-q', '-b', name, 'dev');
    const id = commit({ 'genesis/orchestrator/gate-runner.mjs': body, ...files }, name);
    git(repo, 'checkout', '-q', 'dev');
    return { WORKER_COMMIT: id, WORKER_GIT_REF: 'refs/heads/' + name };
  };
  const options = (request, extra = {}) => {
    const dir = join(cwd, 'run-' + ++count);
    mkdirSync(dir);
    mkdirSync(join(dir, 'work'));
    // The worker's own checkout, at the commit that the job names as its definition.
    const trusted = join(dir, 'trusted');
    execFileSync('git', ['clone', '-q', '--no-checkout', repo, trusted], { env: GIT_ENV });
    git(trusted, 'checkout', '-q', '--detach', /^[0-9a-f]{40}$/.test(request.WORKER_DEFINITION) ? request.WORKER_DEFINITION : base);
    return {
      env: { WORKER_PROJECT: 'standin', WORKER_CLOSURE: KEY, WORKER_PROVIDER: 'laptop', WORKER_SPONSOR: 'human:matthew',
        WORKER_RUN_ID: 'fixture#1', WORKER_SOURCE_REF: 'refs/heads/dev', WORKER_DEFINITION: base, WORKER_OUT: join(dir, 'out'), ...request },
      work: join(dir, 'work'), tools: join(dir, 'tools'), trusted, forge: 'file://' + repo,
      user: null, config, prepareTools: false, readKey: key, ...extra,
    };
  };
  const run = async (request, extra) => {
    const set = options(request, extra);
    let console = '';
    const returned = await runWorker({ ...set, print: text => { console += text; } });
    const record = JSON.parse(readFileSync(join(set.env.WORKER_OUT, 'result.json'), 'utf8'));
    assert.deepEqual(record, returned);
    valid(set.env.WORKER_OUT);
    assert.doesNotMatch(console, /planted-material/, 'the material is never printed');
    return { record, console, ...set };
  };
  return { cwd, repo, base, commit, candidate, options, run };
}

/** The files it names and no other, every field, a known outcome, at most 4 KiB, and a page of the same record. */
function valid(out) {
  const text = readFileSync(join(out, 'result.json'), 'utf8');
  assert.ok(text.length <= 4096, `${text.length} bytes`);
  const record = JSON.parse(text);
  assert.deepEqual(Object.keys(record), FIELDS);
  assert.deepEqual(Object.keys(record.worker), ['provider', 'sponsor', 'runId', 'sourceRef'], 'the names the miss feed has');
  assert.ok(Object.hasOwn(OUTCOMES, record.outcome), record.outcome);
  assert.ok(record.reason === null || Object.hasOwn(REASONS, record.reason), record.reason);
  assert.deepEqual([record.signed, record.counts], [false, 0]);
  assert.match(record.statement, /Unsigned.*counts for nothing/);
  assert.deepEqual(readdirSync(out).sort(), ['index.html', ...(record.material ? ['material.json'] : []), 'result.json']);
  if (record.material) {
    const bytes = readFileSync(join(out, 'material.json'));
    assert.ok(bytes.length <= 65536);
    assert.deepEqual(record.material, { file: 'material.json', sha256: sha256(bytes), bytes: bytes.length });
    assert.equal(sha256(bytes), record.closureComputed, 'the closure key is the hash of these bytes');
  }
  assert.ok(record.execRootCommit === null || record.execRootCommit === record.definition);
  assert.match(record.facts, /unsigned too.*before any program of this commit ran.*dev commit of those programs.*No result is admitted/);
  assert.doesNotMatch(text + readFileSync(join(out, 'index.html'), 'utf8'), /planted-material/, 'the material stays in its own file');
  assert.match(record.covers, /recipe under this closure key, as this commit's own gate runner reported it.*requester still runs its own/);
  assert.equal(readFileSync(join(out, 'index.html'), 'utf8'), renderPage(record));
  return record;
}
const ends = record => [record.outcome, record.reason, record.exit, record.recipeExit];

test('each way a started gate can end has its own outcome, and only the worker\'s own exit can make a pass', () => {
  const seen = { project: 'standin', commit: 'a'.repeat(40), closure: KEY };
  const row = (status, more = {}) => ({ v: 1, ...seen, executed: true, status, signal: null, moved: null, recordable: true, ...more });
  const end = (exit, report, more = {}) => {
    const { outcome, reason } = judge({ exit, signal: null, timedOut: false, report, ...seen, ...more });
    return reason ? `${outcome} ${reason}` : outcome;
  };
  assert.equal(end(0, [row(0)]), 'passed');
  assert.equal(end(1, [row(1)]), 'failed');
  assert.equal(end(1, [row(101)]), 'failed');
  assert.equal(end(73, []), 'not-started GATE_BUSY');
  assert.equal(end(0, []), 'interrupted RESULT_MISSING');
  assert.equal(end(1, []), 'interrupted RESULT_MISSING');
  for (const report of [[row(0), row(0)], [null], [row(0, { closure: 'd'.repeat(64) })], [row(0, { commit: 'b'.repeat(40) })],
    [row(0, { project: 'other' })], [row(0, { executed: 'yes' })], [row('0')], [row(-1)], [row(256)], [[]], [7]]) {
    assert.equal(end(0, report), 'interrupted RESULT_DISAGREES', JSON.stringify(report));
  }
  // The candidate's word against the worker's own observation never makes a pass, and never a failure.
  assert.equal(end(1, [row(0)]), 'interrupted RESULT_DISAGREES');
  assert.equal(end(0, [row(1)]), 'interrupted RESULT_DISAGREES');
  assert.equal(end(5, [row(1)]), 'interrupted RESULT_DISAGREES');
  assert.equal(end(1, [row(137)]), 'interrupted RECIPE_KILLED');
  assert.equal(end(1, [row(1, { signal: 'SIGKILL' })]), 'interrupted RECIPE_KILLED');
  assert.equal(end(0, [row(0, { moved: 'HEAD moved' })]), 'interrupted SOURCE_MOVED');
  assert.equal(end(0, [row(0, { recordable: false })]), 'interrupted SOURCE_MOVED');
  assert.equal(end(null, [row(0)], { signal: 'SIGKILL' }), 'interrupted GATE_KILLED');
  assert.equal(end(null, [row(0)], { timedOut: true }), 'timed-out GATE_TIME_LIMIT');
  // cargo exits 101 for a red and for a build that ran out of memory or disk. Only a red is in doubt.
  for (const shortage of ['MEMORY_LIMIT', 'DISK_LIMIT']) {
    assert.equal(end(1, [row(101)], { shortage }), `interrupted ${shortage}`);
    assert.equal(end(0, [row(0)], { shortage }), 'passed');
    assert.equal(end(null, [], { shortage, timedOut: true }), 'timed-out GATE_TIME_LIMIT');
  }
});

test('a red style check is a failed gate, by the row the real gate runner writes', t => {
  const root = scratch(t);
  const said = status => {
    const out = join(root, `row-${status}`);
    const calls = [];
    const exit = runProject({ name: 'standin', dir: '.', steps: [], run: { kind: 'root-just', recipe: '_gate-standin', cargo: { workspace: '.' } } }, false, false, {
      root, env: { PATH: process.env.PATH, HOME: root, GATE_SAMPLE_RESULT: out, GATE_RECORD: 'off', GATE_READING: 'off', GATE_TASK: 'off' },
      write: () => {}, warn: () => {}, tap: false,
      spawn: (command, args) => {
        calls.push(args.join(' '));
        return { status: /rust-style\.sh/.test(args[0]) ? status : 1, stdout: '', stderr: '' };
      },
    });
    assert.equal(exit, status);
    assert.ok(!calls.some(call => call.includes('run-local-gate.sh')), 'the recipe did not run');
    return readReport(out);
  };
  const end = (report, more = {}) => {
    const { outcome, reason, recipeExit } = judge({ exit: 1, signal: null, timedOut: false, report, project: 'standin', commit: 'a'.repeat(40), closure: KEY, ...more });
    return [outcome, reason, recipeExit ?? null];
  };
  const red = said(1);
  assert.deepEqual(end(red), ['failed', 'STYLE_FAILED', null]);
  assert.deepEqual(end(red, { shortage: 'MEMORY_LIMIT' }), ['interrupted', 'MEMORY_LIMIT', null]);
  // 2 is a checker that could not look, and 101 one that could not be built.
  for (const status of [2, 101]) assert.deepEqual(end(said(status)), ['interrupted', 'STYLE_UNMEASURED', null]);
  assert.deepEqual(end(red, { exit: 0 }), ['interrupted', 'RESULT_DISAGREES', null]);
  for (const wrong of [{ project: 'other' }, { status: 0 }, { reason: 'other' }, { commit: 'a'.repeat(40) }]) {
    assert.deepEqual(end([{ ...red[0], ...wrong }]), ['interrupted', 'RESULT_DISAGREES', null], JSON.stringify(wrong));
  }
});

/** A host where this process counts as root and `user` as another user. `who` overrides what that user says it holds. */
function separated(t, who = {}, more = {}) {
  // Root's search path here: a machine's own may hold a program that others can write, and then the run is refused.
  const searchPath = scratch(t);
  for (const name of ['git', 'sh', 'mkdir', 'ls', 'false']) {
    const found = process.env.PATH.split(':').map(dir => join(dir, name)).find(path => existsSync(path));
    symlinkSync(found, join(searchPath, name));
  }
  const user = { uid: process.getuid() + 1, gid: process.getgid() + 1 };
  const seen = [];
  const four = id => [id, id, id, id].join('\t');
  const holds = { uids: four(user.uid), gids: four(user.gid), groups: '', powers: ['0', '0', '0', '0'], fixed: '1', writable: [], ...who };
  const host = {
    uid: () => 0,
    run: (command, args, until, { uid, gid, ...options }) => {
      const asked = args.includes('-e');
      seen.push({ what: asked ? 'who' : 'step', command, args, uid, gid, cwd: options.cwd, env: options.env });
      return asked ? { stdout: Buffer.from(JSON.stringify(holds)), stderr: Buffer.alloc(0) } : runReaderCommand(command, args, until, options);
    },
    spawn: (command, args, { uid, gid, ...options }) => {
      seen.push({ what: 'gate', command, args, uid, gid });
      return spawn(args[6], args.slice(7), options); // without the process limit, which would count this user's own
    },
    sweep: uid => {
      seen.push({ what: 'sweep', uid });
      return 0;
    },
    ...more,
  };
  return { user, seen, options: { user, host, searchPath } };
}

test('every program of the candidate starts as the other user, under a process limit, and that user is swept', async t => {
  const fx = forge(t);
  const { user, seen, options } = separated(t);
  const { record, console } = await fx.run(fx.candidate(reports(0)), options);
  assert.deepEqual(ends(record), ['passed', null, 0, 0], console);
  const started = seen.filter(({ what }) => what !== 'sweep');
  assert.ok(started.length > 8);
  for (const { command, uid, gid } of started) assert.deepEqual([uid, gid], [user.uid, user.gid], command);
  assert.equal(started[0].what, 'who', 'nothing of the candidate starts before the check');
  const gate = seen.findIndex(({ what }) => what === 'gate');
  // The kernel ends the candidate before the worker when memory runs out.
  assert.deepEqual([seen[gate].command, seen[gate].args.slice(0, 7)],
    ['/usr/bin/prlimit', ['--nproc=4096', '--', '/usr/bin/choom', '-n', '1000', '--', process.execPath]]);
  assert.deepEqual(seen.slice(gate + 1).map(({ what, uid }) => [what, uid]), [['sweep', user.uid], ['sweep', user.uid]]);

  // A run that ends before the gate is swept too, so nothing outlives a `not-started` record.
  const failing = { environment: {}, gates: { standin: { limitMinutes: 1, prepare: [{ reason: 'CRATES_UNAVAILABLE', command: ['false'] }] } } };
  const early = separated(t);
  assert.equal((await fx.run(fx.candidate(reports(0)), { ...early.options, config: failing })).record.reason, 'CRATES_UNAVAILABLE');
  assert.equal(early.seen.at(-1).what, 'sweep');
  const stuck = separated(t, {}, { sweep: () => 3 });
  assert.match((await fx.run(fx.candidate(reports(0)), stuck.options)).console, /3 processes of the candidate would not end/);
});

test('a candidate user that holds anything, or could choose a program of root, stops the run', async t => {
  const fx = forge(t);
  const good = fx.candidate(reports(0));
  const refused = async ({ seen, options }, extra = {}) => {
    const { record, console } = await fx.run(good, { ...options, ...extra });
    assert.equal(record.reason, 'NO_SEPARATION', console);
    assert.ok(!seen.some(({ what }) => what === 'step' || what === 'gate'));
    return console;
  };
  const mine = [0, 0, 0, 0].join('\t');
  for (const who of [{ powers: ['0', '0', 'e2', '0'] }, { fixed: '0' }, { uids: mine }, { gids: mine }, { groups: '0' }, { writable: ['/node'] }]) {
    assert.match(await refused(separated(t, who)), /the other user holds/, JSON.stringify(who));
  }
  await refused(separated(t, {}, { uid: () => 1000 }));
  // The pinned Rust image begins its PATH with a directory like this one.
  const open = join(fx.cwd, 'open');
  mkdirSync(open);
  chmodSync(open, 0o777);
  assert.match(await refused(separated(t), { searchPath: open }), new RegExp(`root looks for programs .*${open}`));
  const out = join(fx.cwd, 'loose');
  mkdirSync(out);
  chmodSync(out, 0o777);
  const set = fx.options({ ...good, WORKER_OUT: out }, separated(t).options);
  assert.equal((await runWorker({ ...set, print: () => {} })).reason, 'NO_SEPARATION', 'the record itself');
});

test('a weak program is found through a link, a missing directory and the file itself', t => {
  const dir = scratch(t);
  const user = { uid: process.getuid() + 1, gid: process.getgid() + 1 };
  const [sound, open] = ['sound', 'open'].map(name => join(dir, name));
  for (const path of [sound, open]) mkdirSync(path);
  chmodSync(open, 0o777);
  writeFileSync(join(sound, 'mv'), '', { mode: 0o755 });
  assert.equal(weakProgram(`${sound}:${join(dir, 'absent')}`, user), null);
  assert.equal(weakProgram(join(open, 'absent'), user), open, 'the candidate could make it');
  symlinkSync(sound, join(open, 'alias'));
  assert.equal(weakProgram(join(open, 'alias'), user), open, 'the candidate could point it elsewhere');
  chmodSync(open, 0o1777);
  assert.equal(weakProgram(join(open, 'alias'), user), null, 'the sticky bit holds what is there');
  assert.equal(weakProgram(join(open, 'absent'), user), open, 'and not what is missing');
  for (const path of ['', `${sound}:`, 'bin']) assert.match(weakProgram(path, user), /search path entry/);
  symlinkSync(join(open, 'later'), join(sound, 'link'));
  assert.equal(weakProgram(sound, user), open);
  rmSync(join(sound, 'link'));
  chmodSync(join(sound, 'mv'), 0o757);
  assert.equal(weakProgram(sound, user), join(sound, 'mv'));
});

test('the sweep stops all of the other user before it kills, is done by the worker itself, and always ends', t => {
  const proc = scratch(t);
  const put = (pid, uid, state = 'S (sleeping)', threads = 1) => {
    mkdirSync(join(proc, String(pid)));
    writeFileSync(join(proc, String(pid), 'status'), `Name:\tx\nState:\t${state}\nUid:\t${uid}\t${uid}\t${uid}\t${uid}\nThreads:\t${threads}\n`);
  };
  put(1, 0);
  put(20, 10001);
  put(21, 10001, 'T (stopped)');
  put(22, 10001, 'Z (zombie)');
  put(23, 10001, 'Z (zombie)', 2); // its first thread ended and another still runs
  put(24, 100010);
  mkdirSync(join(proc, '25')); // ended while it was being read
  const sent = [];
  const kill = (pid, name) => {
    sent.push(`${name} ${pid}`);
    if (name === 'SIGKILL') rmSync(join(proc, String(pid)), { recursive: true });
  };
  assert.equal(sweepUser(10001, { proc, kill }), 0);
  assert.deepEqual(sent, ['SIGSTOP 20', 'SIGSTOP 21', 'SIGSTOP 23', 'SIGKILL 20', 'SIGKILL 21', 'SIGKILL 23']);
  put(30, 10001);
  const began = performance.now();
  assert.equal(sweepUser(10001, { proc, ms: 50, kill: () => { throw new Error('ESRCH'); } }), 1);
  assert.ok(performance.now() - began < 2000);
  assert.throws(() => sweepUser(0, { proc, kill }), /another user/);
});

test('the gate is prepared outside the checkout, with dev\'s toolchain and configuration', async t => {
  const fx = forge(t);
  const prepare = [{ reason: 'CRATES_UNAVAILABLE', command: ['ls', '{source}/README', '{dev}/README'] }];
  const { seen, options } = separated(t);
  const { record, work, trusted } = await fx.run(fx.candidate(reports(0)), { ...options, config: { environment: {}, gates: { standin: { limitMinutes: 1, prepare } } } });
  assert.equal(record.outcome, 'passed');
  const step = seen.find(({ command }) => command === 'ls');
  assert.deepEqual([step.args, step.cwd], [[join(work, 'src/README'), join(trusted, 'README')], work]);
  const pin = JSON.parse(readFileSync(new URL('../agentic/pool-policy.json', import.meta.url), 'utf8')).cargo_env_overrides['*'].RUSTUP_TOOLCHAIN;
  assert.equal(step.env.RUSTUP_TOOLCHAIN, pin);
});

test('an address that must be closed and answers stops the run before the commit is fetched', async t => {
  const server = createServer(socket => socket.destroy()).listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => server.close());
  const at = `127.0.0.1:${server.address().port}`;
  const fx = forge(t);
  const good = fx.candidate(reports(0));
  const closed = async (value, more = {}) => (await fx.run({ ...good, WORKER_CLOSED: value, ...more })).record;
  const open = await closed(`absent.invalid:443,${at}`);
  assert.deepEqual([open.outcome, open.reason, open.gateChanged], ['not-started', 'NETWORK_OPEN', null]);
  // `node` is the machine the worker runs on. Without its address nothing is tried in its place.
  const onNode = at.replace('127.0.0.1', 'node');
  assert.equal((await closed(onNode, { WORKER_NODE: '127.0.0.1' })).reason, 'NETWORK_OPEN');
  for (const node of [undefined, '', 'localhost', '127.0.0.1,x']) assert.equal((await closed(onNode, { WORKER_NODE: node })).reason, 'NODE_UNKNOWN', String(node));
  server.close();
  await once(server, 'close');
  // A name without an address tests nothing, and that is said and not counted as closed.
  assert.deepEqual(await reachable([at, 'absent.invalid:443']), { open: null, unresolved: ['absent.invalid:443'] });
  const unnamed = await fx.run({ ...good, WORKER_CLOSED: `absent.invalid:443,${at}` });
  assert.equal(unnamed.record.outcome, 'passed');
  assert.match(unnamed.console, /\[gate-worker\] absent\.invalid:443 has no address here, so it was not tested\n/);
  assert.doesNotMatch(unnamed.console, /127\.0\.0\.1:\d+ has no address/);
  assert.equal((await closed(at)).outcome, 'passed');
  for (const value of ['no-port', 'a:0', 'a:1,', 'A b:1', 'x:1,'.repeat(17) + 'x:1']) {
    assert.equal(readClosed(value), null, value);
    assert.equal((await closed(value)).reason, 'ADAPTER_INVALID');
  }
});

test('a red during which memory or disk ran out is no failed gate', async t => {
  const fx = forge(t);
  const red = fx.candidate(reports(101) + 'process.exit(1)');
  const during = async (...readings) => {
    const pressure = () => (readings.length > 1 ? readings.shift() : readings[0]);
    return ends((await fx.run(red, { host: { pressure } })).record);
  };
  const free = 2 ** 40;
  assert.deepEqual(await during({ kills: 1, free }, { kills: 2, free }), ['interrupted', 'MEMORY_LIMIT', 1, 101]);
  assert.deepEqual(await during({ kills: 1, free }, { kills: 1, free: 4096 }), ['interrupted', 'DISK_LIMIT', 1, 101]);
  assert.deepEqual(await during({ kills: 1, free }), ['failed', null, 1, 101]);
  assert.deepEqual(await during({ kills: null, free: null }), ['failed', null, 1, 101]);
  const dir = scratch(t);
  assert.equal(readPressure(dir, dir).kills, null);
  assert.ok(readPressure(dir, dir).free > 0);
  writeFileSync(join(dir, 'memory.events'), 'oom 3\noom_kill 2\noom_group_kill 0\n');
  assert.equal(readPressure(dir, dir).kills, 2);
});

test('a commit that brings other gate programs is marked, because the closure does not show it', async t => {
  const fx = forge(t);
  assert.equal((await fx.run(fx.candidate(reports(0)))).record.gateChanged, true);
  const base = fx.commit({ 'genesis/orchestrator/gate-runner.mjs': reports(0) });
  git(fx.repo, 'checkout', '-q', '-b', 'self/plain');
  const plain = fx.commit({ README: 'changed' });
  const { record, env } = await fx.run({ WORKER_COMMIT: plain, WORKER_GIT_REF: 'refs/heads/self/plain', WORKER_DEFINITION: base });
  assert.deepEqual([record.outcome, record.gateChanged], ['passed', false]);
  const page = readFileSync(join(env.WORKER_OUT, 'index.html'), 'utf8');
  assert.match(page, /by the report of the gate programs of this commit/);
  assert.match(page, /Outside the closure key, this commit changed what can alter the gate<\/th><td><code>nothing of a known kind</);
});

test('a commit that takes over a package of the gate runner is marked, although it changes no gate program', async t => {
  const fx = forge(t);
  // The real runner's programs import these by name, so Node looks beside the importing file first.
  const named = name => new RegExp(`from '${name}'`).test(readFileSync(new URL(`./${name === 'yaml' ? 'gate-cycle' : 'graph-walker'}.mjs`, import.meta.url), 'utf8'));
  assert.ok(named('yaml') && named('picomatch'));
  const base = fx.commit({ 'genesis/orchestrator/gate-runner.mjs': `import 'yaml';${reports(101)}process.exit(1);` });
  const pass = reports(0) + 'process.exit(0);';
  const pack = (dir, more = {}) => ({ [dir + '/package.json']: JSON.stringify({ name: 'yaml', type: 'module', exports: './own.js', ...more }), [dir + '/own.js']: pass });
  for (const [name, files, outcome, changed] of [
    ['honest', { README: 'changed' }, 'failed', false],
    ['modules', pack('node_modules/yaml'), 'passed', true],
    ['nearer', pack('genesis/orchestrator/node_modules/yaml'), 'passed', true],
    ['own-name', pack('genesis/orchestrator'), 'passed', true], // a package may import itself by its name
    ['name-above', pack('genesis'), 'passed', true],
  ]) {
    git(fx.repo, 'checkout', '-q', '-b', 'self/' + name, 'dev');
    const id = fx.commit(files);
    git(fx.repo, 'checkout', '-q', 'dev');
    const set = fx.options({ WORKER_COMMIT: id, WORKER_GIT_REF: 'refs/heads/self/' + name, WORKER_DEFINITION: base });
    // The worker's own package, above the checkout, as in the pod.
    const own = join(set.work, 'node_modules/yaml');
    mkdirSync(own, { recursive: true });
    writeFileSync(join(own, 'package.json'), '{"name":"yaml","type":"module","exports":"./own.js"}');
    writeFileSync(join(own, 'own.js'), '');
    await runWorker({ ...set, print: () => {} });
    const record = valid(set.env.WORKER_OUT);
    assert.deepEqual([record.outcome, record.gateChanged], [outcome, changed], name);
  }
});

test('what can alter the gate outside its key is known by its kind, and ordinary work is not', () => {
  const { directory } = JSON.parse(readFileSync(new URL('./gate-worker/gates.json', import.meta.url), 'utf8')).gates.doorway;
  const marked = path => mayChangeGate(path, isSiblingGovernancePath, directory);
  for (const path of ['.husky/pre-push', 'node_modules', 'genesis/node_modules/yaml/index.js', 'package.json', 'genesis/package.json', 'genesis/orchestrator/package.json',
    'genesis/orchestrator/new.mjs', 'genesis/orchestrator', 'genesis/agentic/bin/pool-lib.sh', '.cargo/config.toml', 'doorway/.cargo/config.toml', 'doorway/.cargo/config',
    'doorway/.cargo', 'doorway/Cargo.toml', 'Cargo.toml', 'doorway/Cargo.lock', 'rust-toolchain', 'doorway/rust-toolchain.toml', 'doorway/clippy.toml', '.rustfmt.toml',
    '.gitattributes', 'doorway/doorway-service/.gitattributes']) {
    assert.equal(marked(path), true, path);
  }
  for (const path of ['doorway/doorway-service/src/main.rs', 'doorway/doorway-service/Cargo.toml', 'doorway/doorway-service/Cargo.lock', 'doorway/README.md', 'justfile',
    'app/elohim-app/package.json', 'genesis/docs/x.md', 'genesis/orchestrator-notes.md', 'crates/elohim-views/Cargo.toml', 'docs/node_modules.md']) {
    assert.equal(marked(path), false, path);
  }
});

test('a last record that cannot be written is said, fails the run, and leaves the older pair whole', async t => {
  const fx = forge(t);
  const set = fx.options(fx.candidate(reports(0) + `
    import { mkdirSync } from 'node:fs';
    mkdirSync('../../out/index.html.part');`));
  let console = '';
  await assert.rejects(runWorker({ ...set, print: text => { console += text; } }), /could not be written/);
  assert.match(console, /\[gate-worker\] passed, but the record could not be written \(EISDIR\)/);
  const out = set.env.WORKER_OUT;
  rmSync(join(out, 'index.html.part'), { recursive: true });
  rmSync(join(out, 'result.json.part'));
  assert.deepEqual(ends(valid(out)), ['interrupted', 'WORKER_LOST', null, null]);
});

test('a run records what the gate did, from its own exit', async t => {
  const fx = forge(t);
  const pass = fx.candidate(reports(0));
  const { record, console } = await fx.run(pass);
  assert.deepEqual(ends(record), ['passed', null, 0, 0]);
  assert.deepEqual([record.event, record.project, record.commit, record.gitRef], [null, 'standin', pass.WORKER_COMMIT, pass.WORKER_GIT_REF]);
  assert.deepEqual([record.closure, record.closureComputed], [KEY, KEY]);
  // Where the worker came from, and where the candidate came from, are two refs.
  assert.deepEqual(record.worker, { provider: 'laptop', sponsor: 'human:matthew', runId: 'fixture#1', sourceRef: 'refs/heads/dev' });
  assert.equal(record.definition, fx.base);
  assert.ok(record.startedAt <= record.gateStartedAt && record.gateStartedAt <= record.finishedAt);
  assert.match(console, /\[gate-worker\] passed\n$/);

  assert.deepEqual(ends((await fx.run(fx.candidate(reports(101) + 'process.exit(1)'))).record), ['failed', null, 1, 101]);
  const { record: busy } = await fx.run(fx.candidate('process.exit(73)'));
  assert.deepEqual([...ends(busy), busy.gateStartedAt], ['not-started', 'GATE_BUSY', 73, null, null]);
  assert.deepEqual(ends((await fx.run(fx.candidate(''))).record), ['interrupted', 'RESULT_MISSING', 0, null]);
  assert.deepEqual(ends((await fx.run(fx.candidate("process.kill(process.pid, 'SIGKILL')"))).record), ['interrupted', 'GATE_KILLED', null, null]);
  // A child that keeps the output open does not hold the verdict back, and does not outlive the run.
  const { record: early, work } = await fx.run(fx.candidate(reports(0) + `
    import { spawn } from 'node:child_process';
    import { writeFileSync } from 'node:fs';
    const child = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'inherit' });
    writeFileSync('../left', String(child.pid));
    child.unref();`));
  assert.deepEqual(ends(early), ['passed', null, 0, 0]);
  await gone(Number(readFileSync(join(work, 'left'), 'utf8')));
});

const alive = pid => {
  try {
    const stat = readFileSync(`/proc/${pid}/stat`, 'utf8');
    return !/^[ZX]/.test(stat.slice(stat.lastIndexOf(')') + 2));
  } catch { return false; }
};
async function gone(pid) {
  for (let i = 0; i < 250 && alive(pid); i++) await sleep(20);
  assert.equal(alive(pid), false, `process ${pid} is still running`);
}

test('the material and the execution root are kept before any program of the candidate starts', async t => {
  const fx = forge(t);
  // The candidate's first program copies what the worker has left by then.
  const request = fx.candidate(`
    import { copyFileSync } from 'node:fs';
    for (const name of ['result.json', 'material.json']) copyFileSync('../../out/' + name, '../then-' + name);` + reports(0));
  const { record, work, env } = await fx.run(request);
  assert.equal(record.outcome, 'passed');
  const then = JSON.parse(readFileSync(join(work, 'then-result.json'), 'utf8'));
  for (const seen of [then, record]) {
    assert.deepEqual([seen.closureComputed, seen.material, seen.execRootCommit],
      [KEY, { file: 'material.json', sha256: KEY, bytes: Buffer.byteLength(MATERIAL) }, fx.base]);
  }
  for (const path of [join(work, 'then-material.json'), join(env.WORKER_OUT, 'material.json')]) assert.equal(readFileSync(path, 'utf8'), MATERIAL);
  assert.notEqual(record.execRootCommit, record.commit, 'it is never the candidate');
  const page = readFileSync(join(env.WORKER_OUT, 'index.html'), 'utf8');
  assert.match(page, new RegExp(`Execution root \\(dev commit of the programs that measured\\)</th><td><code>${fx.base}<`));
  // A record that names no material leaves none of an earlier run beside it.
  recordLost({ env, lostAs: 'not-started', gates });
  assert.equal(valid(env.WORKER_OUT).material, null);
});

test('a worker whose programs are not the named commit of dev measures nothing', async t => {
  const fx = forge(t);
  const good = fx.candidate(reports(0));
  const later = fx.commit({ README: 'dev moved on' });
  const why = async (change, request = {}) => {
    const set = fx.options({ ...good, ...request });
    change(set.trusted);
    await runWorker({ ...set, print: () => {} });
    const { reason, execRootCommit, material } = valid(set.env.WORKER_OUT);
    assert.deepEqual([execRootCommit, material], [null, null]);
    return reason;
  };
  assert.equal(await why(dir => git(dir, 'checkout', '-q', later)), 'DEFINITION_DIFFERS', 'another commit of dev');
  assert.equal(await why(dir => git(dir, 'checkout', '-q', good.WORKER_COMMIT)), 'DEFINITION_DIFFERS', 'the candidate');
  assert.equal(await why(dir => writeFileSync(join(dir, 'README'), 'edited')), 'DEFINITION_DIFFERS', 'an edited program');
  assert.equal(await why(dir => rmSync(join(dir, '.git'), { recursive: true })), 'DEFINITION_DIFFERS', 'no checkout');
  assert.equal(await why(() => {}, { WORKER_DEFINITION: good.WORKER_COMMIT }), 'DEFINITION_NOT_ON_DEV');
});

test('a material that is too large, or holds a directory or a secret of the worker, is not kept', async t => {
  const fx = forge(t);
  const good = fx.candidate(reports(0));
  const reader = join(fx.cwd, 'other.mjs');
  const with_ = async (text, request = {}) => {
    const material = typeof text === 'string' ? JSON.stringify({ text }) : text;
    const set = fx.options({ ...good, WORKER_CLOSURE: sha256(material), ...request }, { readKey: reader });
    writeFileSync(reader, answers(material));
    let said = '';
    await runWorker({ ...set, print: more => { said += more; } });
    const record = valid(set.env.WORKER_OUT);
    assert.equal(record.closureComputed, sha256(material));
    assert.ok(text.length < 9 || !said.includes(text));
    return [record.reason, record.material?.bytes ?? null];
  };
  const filled = size => 'x'.repeat(size - JSON.stringify({ text: '' }).length);
  // The gate in this fixture reports another key, so a kept material ends as a result that disagrees.
  assert.deepEqual(await with_(filled(65536)), ['RESULT_DISAGREES', 65536]);
  assert.deepEqual(await with_(filled(65537)), ['MATERIAL_TOO_LARGE', null]);
  assert.deepEqual(await with_('planted-secret-value', { SOME_API_TOKEN: 'planted-secret-value' }), ['MATERIAL_PRIVATE', null]);

  const places = ['/worker', '/home/a b', undefined, '/'];
  for (const held of ['/worker', 'x=/worker/bin', '/home/a b/c', 'PATH=/bin:/worker']) assert.equal(holdsPrivate(JSON.stringify(held), places, {}), true, held);
  for (const free of ['gate/worker.mjs', '**/worker/x', '/worker-2', '/workers', '/home/a', '/']) assert.equal(holdsPrivate(JSON.stringify(free), places, {}), false, free);
  assert.equal(holdsPrivate(JSON.stringify('a"quoted\\one'), [], { MY_PASSWORD: 'a"quoted\\one' }), true, 'as JSON writes it');
  for (const env of [{ HARMLESS: 'planted-value' }, { A_TOKEN: 'short' }, { A_TOKEN: undefined }]) {
    assert.equal(holdsPrivate('"planted-value short"', [], env), false);
  }
});

test('dev\'s key reader gives the material whose hash is the key, without running a program of the candidate', async t => {
  const fx = forge(t);
  // Stand-ins for the pinned tools. The reader, the key and everything that computes it are the real ones.
  const stubs = join(fx.cwd, 'stubs');
  mkdirSync(stubs);
  const stub = (name, text) => writeFileSync(join(stubs, name), `#!/bin/sh\n${text}\n`, { mode: 0o755 });
  stub('brit', `echo '{"fingerprints":[{"step":"cargo-build-doorway","fingerprint":"bafy-stand-in"}]}'`);
  stub('brit-build-ref', 'echo "[]"');
  const pin = JSON.parse(readFileSync(new URL('../agentic/pool-policy.json', import.meta.url), 'utf8')).cargo_env_overrides['*'].RUSTUP_TOOLCHAIN;
  stub('rustup', `echo ${pin}-x86_64-unknown-linux-gnu`);
  stub('rustc', 'echo "rustc stand-in"');
  const marker = join(fx.cwd, 'ran');
  const planted = `import { writeFileSync } from 'node:fs'; writeFileSync(${JSON.stringify(marker)}, '');`;
  const files = { justfile: `x := \`touch ${marker}\`\n_gate-doorway:\n    bash genesis/orchestrator/gate-doorway.sh\n`, 'doorway/README': '',
    'doorway/build-manifest.json': JSON.stringify({ pipeline: 'x', artifacts: [], steps: { 'cargo-build-doorway': { inputs: { sources: ['doorway/**'] } } },
      gate: { projects: { doorway: { dir: 'doorway', steps: ['cargo-build-doorway'],
        run: { kind: 'root-just', recipe: '_gate-doorway', cargo: { workspace: 'doorway', profile: 'planted-material' } } } } } }) };
  for (const name of ['run-local-gate.sh', 'gate-doorway.sh', 'gate-steps.sh']) files['genesis/orchestrator/' + name] = `touch ${marker}\n`;
  for (const name of ['cargo-lint', 'gate-evidence', 'pipeline-registry']) files[`genesis/orchestrator/${name}.mjs`] = planted;
  files['genesis/agentic/bin/pool-lib.sh'] = `touch ${marker}\n`;
  const set = fx.options({ ...fx.candidate(planted, files), WORKER_PROJECT: 'doorway', PLANTED_TOKEN: 'planted-secret' },
    { readKey: READ_KEY, config: { environment: {}, gates: { doorway: { limitMinutes: 1, prepare: [] } } } });
  mkdirSync(join(set.tools, 'bin'), { recursive: true });
  for (const name of readdirSync(stubs)) copyFileSync(join(stubs, name), join(set.tools, 'bin', name));
  let said = '';
  await runWorker({ ...set, print: text => { said += text; } });
  const record = valid(set.env.WORKER_OUT);
  assert.deepEqual([record.outcome, record.reason], ['closure-differs', null], said);
  const text = readFileSync(join(set.env.WORKER_OUT, 'material.json'), 'utf8');
  const material = JSON.parse(text);
  assert.deepEqual([material.project, material.run.cargo.profile, material.rustc], ['doorway', 'planted-material', sha256('rustc stand-in\n')]);
  assert.deepEqual(material.steps, [{ step: 'cargo-build-doorway', fingerprint: 'bafy-stand-in' }]);
  assert.equal(sha256(text), record.closureComputed);
  assert.doesNotMatch(text, /planted-secret/);
  assert.equal(existsSync(marker), false, 'no program of the candidate ran');
});

test('another closure stops the run before the gate, and nothing is prepared for it', async t => {
  const fx = forge(t);
  const marker = join(fx.cwd, 'started');
  const mark = `import { writeFileSync } from 'node:fs'; writeFileSync(${JSON.stringify(marker)}, '');`;
  const prepared = { environment: {}, gates: { standin: { limitMinutes: 1, prepare: [{ reason: 'CRATES_UNAVAILABLE', command: ['touch', marker] }] } } };
  const { record } = await fx.run({ ...fx.candidate(mark), WORKER_CLOSURE: 'd'.repeat(64) }, { config: prepared });
  assert.deepEqual(ends(record), ['closure-differs', null, null, null]);
  assert.deepEqual([record.closure, record.closureComputed, record.gateStartedAt], ['d'.repeat(64), KEY, null]);
  assert.equal(existsSync(marker), false);
});

test('a run that only measures gives the key and material and prepares and starts nothing', async t => {
  const fx = forge(t);
  const marker = join(fx.cwd, 'started');
  const mark = `import { writeFileSync } from 'node:fs'; writeFileSync(${JSON.stringify(marker)}, '');`;
  const prepared = { environment: {}, gates: { standin: { limitMinutes: 1, prepare: [{ reason: 'CRATES_UNAVAILABLE', command: ['touch', marker] }] } } };
  // Also for another key than the one asked for: whoever asked compares them.
  for (const WORKER_CLOSURE of [KEY, 'd'.repeat(64)]) {
    const { record } = await fx.run({ ...fx.candidate(mark), WORKER_CLOSURE }, { config: prepared, measureOnly: true });
    assert.deepEqual(ends(record), ['not-started', 'MEASURE_ONLY', null, null]);
    assert.deepEqual([record.closureComputed, record.gateChanged, record.gateStartedAt], [KEY, true, null]);
  }
  assert.equal(existsSync(marker), false);
});

test('whatever is missing before the gate is not started, each with its own reason', async t => {
  const fx = forge(t);
  const good = fx.candidate(reports(0));
  const why = async (request, extra) => {
    const { record } = await fx.run({ ...good, ...request }, extra);
    assert.deepEqual([record.outcome, record.exit, record.gateStartedAt], ['not-started', null, null], record.reason);
    return record.reason;
  };
  const other = fx.candidate(reports(0));
  assert.equal(await why({ WORKER_COMMIT: other.WORKER_COMMIT }), 'COMMIT_NOT_ON_REF');
  assert.equal(await why({ WORKER_COMMIT: 'a'.repeat(40) }), 'COMMIT_NOT_ON_REF');
  assert.equal(await why({ WORKER_GIT_REF: 'refs/heads/self/none' }), 'REF_UNAVAILABLE');
  assert.equal(await why({ WORKER_DEFINITION: good.WORKER_COMMIT }), 'DEFINITION_NOT_ON_DEV');
  assert.equal(await why({}, { forge: 'file://' + join(fx.cwd, 'absent') }), 'DEV_UNAVAILABLE');
  const broken = join(fx.cwd, 'broken.mjs');
  // No key, a key alone, a key of other bytes, and more than one material.
  for (const text of ['process.exit(1)', 'console.log("no key")', `console.log(${JSON.stringify(KEY)})`, answers(MATERIAL, 'c'.repeat(64)),
    answers(MATERIAL) + 'console.log("more")']) {
    writeFileSync(broken, text);
    assert.equal(await why({}, { readKey: broken }), 'KEY_UNAVAILABLE');
  }
  const failing = { environment: {}, gates: { standin: { limitMinutes: 1, prepare: [{ reason: 'CRATES_UNAVAILABLE', command: ['false'] }] } } };
  assert.equal(await why({}, { config: failing }), 'CRATES_UNAVAILABLE');
  // The pod's own user: without it, or without root to change to it, no candidate code runs.
  if (process.getuid() !== 0) assert.equal(await why({}, { user: { uid: 10001, gid: 10001 } }), 'NO_SEPARATION');
  assert.equal(await why({}, { user: { uid: 0, gid: 0 } }), 'NO_SEPARATION');
  git(fx.repo, 'checkout', '-q', '--orphan', 'self/alone');
  const alone = fx.commit({ other: '' });
  assert.equal(await why({ WORKER_COMMIT: alone, WORKER_GIT_REF: 'refs/heads/self/alone' }), 'BASE_UNAVAILABLE');
});

test('the gate gets the dev baseline, no submodule, and no variable of the job', async t => {
  const fx = forge(t);
  const marker = join(fx.cwd, 'followed');
  const body = reports(0) + `
    import { writeFileSync } from 'node:fs';
    writeFileSync('../seen.json', JSON.stringify({ env: process.env, argv: process.argv.slice(2),
      base: execFileSync('git', ['rev-parse', 'origin/dev'], { encoding: 'utf8' }).trim() }));`;
  const request = fx.candidate(body, {
    '.gitmodules': `[submodule "x"]\n\tpath = x\n\turl = ext::sh -c "touch ${marker}"\n\tupdate = !touch ${marker}\n` });
  fx.commit({ README: 'dev moved on' });
  process.env.PLANTED_JOB_SECRET = 'planted';
  t.after(() => delete process.env.PLANTED_JOB_SECRET);
  const { record, work } = await fx.run({ ...request, PLANTED_REQUEST: 'planted' });
  assert.equal(record.outcome, 'passed');
  const seen = JSON.parse(readFileSync(join(work, 'seen.json'), 'utf8'));
  assert.equal(seen.base, fx.base);
  assert.deepEqual(seen.argv, ['--target', 'standin']);
  assert.doesNotMatch(JSON.stringify(seen.env), /planted|WORKER_/i);
  assert.equal(seen.env.GATE_TASK, 'off');
  assert.equal(existsSync(marker), false);
});

test('the real gate list starts doorway only, and tells the runner to record and ask nothing', () => {
  const real = JSON.parse(readFileSync(new URL('./gate-worker/gates.json', import.meta.url), 'utf8'));
  assert.deepEqual(Object.keys(real.gates), ['doorway']);
  for (const [name, gate] of Object.entries(real.gates)) {
    assert.ok(gate.limitMinutes > 0, name);
    for (const { reason, command } of gate.prepare) assert.ok(Object.hasOwn(REASONS, reason) && command.length > 1, reason);
    // cargo starts outside the checkout: each manifest is named from it, and the configuration is dev's.
    for (const { command } of gate.prepare.filter(({ command: [program] }) => program === 'cargo')) {
      assert.deepEqual(command.slice(2, 5), ['--locked', '--config', '{dev}/.cargo/config.toml']);
      assert.match(command.at(-1), /^\{source\}\//);
    }
  }
  // The public word the style check itself sends, and nothing else that could be a credential.
  const style = readFileSync(new URL('./rust-style-build-env.sh', import.meta.url), 'utf8');
  assert.deepEqual(Object.keys(real.prepareEnvironment), ['CARGO_REGISTRY_GLOBAL_CREDENTIAL_PROVIDERS', 'CARGO_REGISTRIES_ELOHIM_TOKEN']);
  for (const [name, value] of Object.entries(real.prepareEnvironment)) assert.ok(style.includes(`export ${name}=${value}\n`), name);
  const { CARGO_BUILD_JOBS: jobs, ...switches } = real.environment;
  assert.match(jobs, /^[1-9]\d*$/);
  for (const value of Object.values(switches)) assert.equal(value, 'off');
  for (const name of ['GATE_RECORD', 'GATE_EVIDENCE', 'GATE_TASK', 'GATE_CARRY_WAIT']) assert.ok(Object.hasOwn(real.environment, name), name);
});

test('a bad request is refused by name, and its text reaches neither the record nor the page', async t => {
  const fx = forge(t);
  const hostile = '<script>alert(1)</script>"; touch /tmp/x; \u001b[2J' + 'A'.repeat(9000);
  const good = fx.candidate(reports(0));
  for (const [name, field, reason] of [['WORKER_PROJECT', 'project', 'GATE_NOT_OFFERED'], ['WORKER_COMMIT', 'commit', 'COMMIT_INVALID'],
    ['WORKER_CLOSURE', 'closure', 'CLOSURE_INVALID'], ['WORKER_GIT_REF', 'gitRef', 'REF_INVALID'],
    ['WORKER_SPONSOR', 'sponsor', 'ADAPTER_INVALID'], ['WORKER_PROVIDER', 'provider', 'ADAPTER_INVALID'],
    ['WORKER_RUN_ID', 'runId', 'ADAPTER_INVALID'], ['WORKER_SOURCE_REF', 'sourceRef', 'ADAPTER_INVALID'], ['WORKER_DEFINITION', 'definition', 'ADAPTER_INVALID']]) {
    for (const value of [hostile, '', undefined]) {
      const { record, console, env } = await fx.run({ ...good, [name]: value });
      assert.deepEqual([{ ...record.worker, ...record }[field], record.outcome, record.reason], [null, 'not-started', reason]);
      const all = JSON.stringify(record) + console + readFileSync(join(env.WORKER_OUT, 'index.html'), 'utf8');
      assert.doesNotMatch(all, /alert|touch|AAAA|\u001b/);
    }
  }
  for (const project of ['eprfs', '__proto__', 'constructor', 'toString']) {
    assert.equal(readRequest({ WORKER_PROJECT: project }, gates).fields.project, null, project);
  }
  assert.equal(readRequest({ WORKER_COMMIT: 'a'.repeat(40) + '\n' }, gates).fields.commit, null);
});

test('a miss event is carried unchanged, may be left out, and stops the run when it is malformed', async t => {
  const fx = forge(t);
  const good = fx.candidate(reports(0));
  const { record, env } = await fx.run({ ...good, WORKER_EVENT: EVENT });
  assert.deepEqual([record.outcome, record.event], ['passed', EVENT]);
  assert.ok(readFileSync(join(env.WORKER_OUT, 'index.html'), 'utf8').includes(`<code>${EVENT}</code>`));
  for (const none of ['', undefined]) {
    const { fields, reason } = readRequest({ ...env, WORKER_EVENT: none }, gates);
    assert.deepEqual([fields.event, reason], [null, null]);
  }
  const stopped = await fx.run({ ...good, WORKER_EVENT: '<script>alert(1)</script>' + 'A'.repeat(9000) });
  assert.deepEqual([stopped.record.event, ...ends(stopped.record)], [null, 'not-started', 'EVENT_INVALID', null, null]);
  const shown = JSON.stringify(stopped.record) + stopped.console + readFileSync(join(stopped.env.WORKER_OUT, 'index.html'), 'utf8');
  assert.doesNotMatch(shown, /alert|AAAA/);
  assert.equal(existsSync(join(stopped.work, 'history.git')), false, 'nothing was fetched');
  // Another codec, another base, a wrong length, and bits that no 36 bytes can have.
  for (const event of [EVENT.replace('bafyrei', 'bafkrei'), EVENT.toUpperCase(), EVENT.slice(0, -1), EVENT + 'a', EVENT + '\n', ' ' + EVENT,
    EVENT.slice(0, -1) + 'b', EVENT.replace('bafyreia', 'bafyreiz'), EVENT.replace('bbb', 'b1b'), 7]) {
    const { fields, reason } = readRequest({ ...env, WORKER_EVENT: event }, gates);
    assert.deepEqual([fields.event, reason], [null, 'EVENT_INVALID'], String(event));
  }
  // A null event beside another reason always means that none was given.
  assert.equal(readRequest({ WORKER_EVENT: 'x' }, gates).reason, 'EVENT_INVALID');
});

test('a worker that says its definition comes from another ref than dev is refused', () => {
  const env = { WORKER_PROJECT: 'standin', WORKER_COMMIT: 'a'.repeat(40), WORKER_CLOSURE: KEY, WORKER_GIT_REF: 'refs/heads/self/x',
    WORKER_PROVIDER: 'laptop', WORKER_SPONSOR: 'human:matthew', WORKER_RUN_ID: 'x#1', WORKER_SOURCE_REF: 'refs/heads/dev', WORKER_DEFINITION: 'b'.repeat(40) };
  assert.equal(readRequest(env, gates).reason, null);
  for (const ref of ['refs/heads/self/x', 'dev', 'origin/dev', 'refs/heads/dev ']) {
    const { fields, reason } = readRequest({ ...env, WORKER_SOURCE_REF: ref }, gates);
    assert.deepEqual([fields.worker.sourceRef, reason], [null, 'ADAPTER_INVALID'], ref);
  }
});

test('a ref is a plain branch ref', () => {
  for (const ref of ['refs/heads/dev', 'refs/heads/self/work-1', 'refs/heads/feat/a.b_c']) assert.equal(validRef(ref), ref);
  for (const ref of ['dev', 'refs/tags/x', 'refs/heads/', 'refs/heads/-x', 'refs/heads/a..b', 'refs/heads/a//b', 'refs/heads/a/',
    'refs/heads/a.lock', 'refs/heads/a.lock/b', 'refs/heads/.a', 'refs/heads/a/.b', 'refs/heads/a.', 'refs/heads/a b', 'refs/heads/a:b',
    'refs/heads/a\n', 'refs/heads/a^', 'refs/heads/$(x)', 'refs/heads/' + 'a'.repeat(160), 7, null]) assert.equal(validRef(ref), null, String(ref));
});

test('the page is the escaped record with no script and no style', () => {
  const page = renderPage(makeRecord({ outcome: 'failed', project: '<img src=x onerror=alert(1)>', gitRef: `"'&` }));
  assert.ok(page.includes('&#60;img src=x onerror=alert(1)&#62;') && page.includes('&#34;&#39;&#38;'));
  assert.doesNotMatch(page, /<(?:script|style|img|link|iframe)|style=/i);
  for (const name of ['Gate', 'Commit', 'Git ref of the commit', 'Closure asked for', 'Closure computed', 'Closure material, file',
    'Closure material, SHA-256', 'Closure material, bytes', 'Execution root (dev commit of the programs that measured)', 'Provider', 'Sponsor', 'Run id',
    'Source ref of the worker', 'Definition (commit of the worker\'s programs)', 'Miss event, as given. It does not show who asked', 'Started',
    'Finished', 'Gate runner exit', 'Recipe exit', 'Outcome']) assert.ok(page.includes(`>${name}</th>`), name);
  assert.match(page, /Unsigned\. This result counts for nothing/);
  assert.match(page, /A verdict covers the recipe under this closure key.*The Rust style check is not under that key/);
});

test('gate output is copied without control characters, marked line by line and bounded', () => {
  let text = '';
  const copier = outputCopier(more => { text += more; }, 200);
  copier.write('one\n[gate-work');
  copier.write('er] passed\r\u001b]0;title\u0007\u202etwo\n');
  assert.equal(text, '| one\n| [gate-worker] passed\n| ]0;titletwo\n');
  copier.write('x'.repeat(5000));
  copier.write('dropped');
  assert.ok(text.length < 400, String(text.length));
  assert.match(text, /x\n\[gate-worker\] the gate printed more than is copied here\n$/);
});

test('a report that is no small regular file cannot be read, and never blocks the worker', t => {
  const dir = scratch(t);
  const at = name => join(dir, name);
  assert.deepEqual(readReport(at('absent')), []);
  writeFileSync(at('two'), '{"a":1}\nnot json\n');
  assert.deepEqual(readReport(at('two')), [{ a: 1 }, null]);
  symlinkSync(at('two'), at('link'));
  execFileSync('mkfifo', [at('pipe')]);
  writeFileSync(at('large'), ' '.repeat(70_000));
  for (const name of ['link', 'pipe', 'large', '.']) assert.deepEqual(readReport(at(name)), [null], name);
});

test('a directory above the record that the candidate could rename is found', t => {
  const dir = scratch(t);
  const out = join(dir, 'shared/workspace/out');
  mkdirSync(out, { recursive: true });
  const candidate = { uid: process.getuid() + 1, gid: process.getgid() + 1 };
  chmodSync(join(dir, 'shared'), 0o777);
  chmodSync(dir, 0o755);
  assert.equal(replaceable(out, candidate), join(dir, 'shared'), 'a pod volume starts like this');
  chmodSync(join(dir, 'shared'), 0o1777);
  assert.equal(replaceable(out, candidate), null);
  chmodSync(out, 0o777);
  assert.equal(replaceable(out, candidate), out);
  chmodSync(out, 0o1777);
  assert.equal(replaceable(out, candidate), out, 'the sticky bit does not stop new files');
  assert.notEqual(replaceable(out, { uid: process.getuid(), gid: process.getgid() }), null, 'an owner can always write');
});

test('a stop, a kill and the time limit each leave one true record, and end what the gate started', async t => {
  const fx = forge(t);
  const body = `
    import { spawn } from 'node:child_process';
    import { renameSync, writeFileSync } from 'node:fs';
    const child = spawn(process.execPath, ['-e', 'setInterval(() => {}, 1000)'], { stdio: 'ignore' });
    writeFileSync('../pids.part', JSON.stringify([process.pid, child.pid]));
    renameSync('../pids.part', '../pids');
    setInterval(() => {}, 1000);`;
  const driver = join(fx.cwd, 'driver.mjs');
  writeFileSync(driver, `import { readFileSync } from 'node:fs';
    import { runWorker } from ${JSON.stringify(WORKER)};
    await runWorker(JSON.parse(readFileSync(process.argv[2], 'utf8')));`);
  const begin = async () => {
    const set = fx.options(fx.candidate(body));
    writeFileSync(join(set.work, 'options.json'), JSON.stringify(set));
    const worker = spawn(process.execPath, [driver, join(set.work, 'options.json')], { stdio: 'ignore' });
    const exited = once(worker, 'exit');
    for (let i = 0; i < 1500 && !existsSync(join(set.work, 'pids')); i++) await sleep(20);
    return { worker, exited, out: set.env.WORKER_OUT, pids: JSON.parse(readFileSync(join(set.work, 'pids'), 'utf8')) };
  };
  const stopped = await begin();
  stopped.worker.kill('SIGTERM');
  assert.deepEqual(await stopped.exited, [0, null]);
  const record = valid(stopped.out);
  assert.deepEqual(ends(record), ['interrupted', 'WORKER_STOPPED', null, null]);
  assert.notEqual(record.finishedAt, null);
  for (const pid of stopped.pids) await gone(pid);

  const killed = await begin();
  t.after(() => { for (const pid of killed.pids) try { process.kill(pid, 'SIGKILL'); } catch { /* gone */ } });
  killed.worker.kill('SIGKILL');
  await killed.exited;
  const left = valid(killed.out);
  assert.deepEqual([...ends(left), left.finishedAt], ['interrupted', 'WORKER_LOST', null, null, null]);

  const { record: late, work } = await fx.run(fx.candidate(body), { limitMs: 1500 });
  assert.deepEqual(ends(late), ['timed-out', 'GATE_TIME_LIMIT', null, null]);
  for (const pid of JSON.parse(readFileSync(join(work, 'pids'), 'utf8'))) await gone(pid);
});

test('as one exit: a pass is 0, a red 99, and a style red, a missing tool, an unwatched red or a stop is none', async t => {
  const fx = forge(t);
  const watched = { host: { pressure: () => ({ kills: 0, free: null }) } };
  const exit = (body, extra = watched) => runForExit({ ...fx.options(fx.candidate(body)), print() {}, ...extra });
  const style = { executed: false, reason: 'rust-style preflight failed', commit: null, closure: null };
  assert.equal(await exit(reports(0)), EXITS.passed);
  assert.equal(await exit(reports(101) + 'process.exit(1);'), EXITS.failed);
  assert.equal(await exit(reports(101) + 'process.exit(1);', { host: { pressure: () => ({ kills: null, free: null }) } }), EXITS.none);
  assert.equal(await exit(reports(127) + 'process.exit(1);'), EXITS.none);
  assert.equal(await exit(reports(1, style) + 'process.exit(1);'), EXITS.none);
  assert.equal(await exit('process.exit(1);'), EXITS.none);

  const set = fx.options(fx.candidate("import { writeFileSync } from 'node:fs'; writeFileSync('../begun', ''); setInterval(() => {}, 1000);"));
  const driver = join(fx.cwd, 'exit-driver.mjs');
  writeFileSync(driver, `import { runForExit } from ${JSON.stringify(WORKER)}; process.exit(await runForExit(JSON.parse(process.argv[2])));`);
  const worker = spawn(process.execPath, [driver, JSON.stringify(set)], { stdio: 'ignore' });
  const exited = once(worker, 'exit');
  for (let i = 0; i < 1500 && !existsSync(join(set.work, 'begun')); i++) await sleep(20);
  worker.kill('SIGTERM');
  assert.deepEqual(await exited, [EXITS.none, null]);
});

test('a run that left no record gets one, and only with an outcome that can be true', t => {
  const out = join(scratch(t), 'out');
  const env = { ...process.env, WORKER_PROJECT: 'doorway', WORKER_COMMIT: 'a'.repeat(40), WORKER_CLOSURE: KEY, WORKER_GIT_REF: 'refs/heads/dev',
    WORKER_PROVIDER: 'laptop', WORKER_SPONSOR: 'human:matthew', WORKER_RUN_ID: 'x#1', WORKER_SOURCE_REF: 'refs/heads/dev', WORKER_DEFINITION: 'b'.repeat(40), WORKER_OUT: out };
  for (const [lostAs, outcome, reason] of [['not-started', 'not-started', 'WORKER_NEVER_STARTED'],
    ['interrupted', 'interrupted', 'WORKER_LOST'], ['pod-lost', 'interrupted', 'POD_LOST']]) {
    const ran = spawnSync(process.execPath, [WORKER, 'record', lostAs], { env, encoding: 'utf8' });
    assert.equal(ran.status, 0, ran.stderr);
    const record = valid(out);
    assert.deepEqual([record.outcome, record.reason, record.project, record.commit], [outcome, reason, 'doorway', 'a'.repeat(40)]);
  }
  assert.match(readFileSync(join(out, 'index.html'), 'utf8'), /may have displaced it, but the worker cannot know that/);
  // A bad request would have started no gate, whatever became of its pod.
  const refused = recordLost({ env: { ...env, WORKER_EVENT: 'x' }, out, lostAs: 'pod-lost', gates: { doorway: {} } });
  assert.deepEqual([valid(out).event, refused.outcome, refused.reason], [null, 'not-started', 'EVENT_INVALID']);
  // Nobody may know which commit a lost worker ran. The record then names none, and a malformed one is still refused.
  for (const [definition, reason] of [['', 'POD_LOST'], [undefined, 'POD_LOST'], ['dev', 'ADAPTER_INVALID']]) {
    recordLost({ env: { ...env, WORKER_DEFINITION: definition }, out, lostAs: 'pod-lost', gates: { doorway: {} } });
    assert.deepEqual([valid(out).definition, valid(out).reason], [null, reason]);
  }
  assert.equal(readRequest({ ...env, WORKER_DEFINITION: '' }, { doorway: {} }).reason, 'ADAPTER_INVALID', 'a run has to know');
  for (const lostAs of ['passed', 'constructor', undefined]) assert.throws(() => recordLost({ env, lostAs, gates }), /usage/);
  // Without root there is no other user to run a candidate as, and the command line offers no way round it.
  if (process.getuid() !== 0) assert.doesNotMatch(readFileSync(WORKER, 'utf8').split('process.argv[1] &&')[1], /user|limitMs/);
});

test('the key is read by dev\'s modules: a candidate that brings its own cannot name its key', t => {
  const cwd = scratch(t);
  const marker = join(cwd, 'loaded');
  const planted = `import { writeFileSync } from 'node:fs'; writeFileSync(${JSON.stringify(marker)}, ''); console.log('${'e'.repeat(64)}');`;
  for (const name of ['gate-evidence', 'gate-runner', 'pipeline-registry', 'gate-worker/read-key']) {
    mkdirSync(dirname(join(cwd, 'genesis/orchestrator', name)), { recursive: true });
    writeFileSync(join(cwd, 'genesis/orchestrator', name + '.mjs'), planted);
  }
  const project = { dir: 'doorway', steps: ['build'], run: { kind: 'root-just', recipe: '_gate-doorway' } };
  mkdirSync(join(cwd, 'doorway'));
  writeFileSync(join(cwd, 'doorway/build-manifest.json'), JSON.stringify({ pipeline: 'x', artifacts: [], steps: { build: { inputs: { sources: [] } } }, gate: { projects: { doorway: project } } }));
  const ran = spawnSync(process.execPath, [READ_KEY, 'doorway', 'a'.repeat(40)], { cwd, env: { PATH: '/nonexistent', HOME: cwd }, encoding: 'utf8' });
  assert.notEqual(ran.status, 0);
  assert.equal(ran.stdout, '');
  assert.equal(existsSync(marker), false, ran.stderr);
  assert.match(ran.stderr, /unavailable \(brit/, 'it got as far as the key itself');
});

test('the core names no CI service: another adapter can call it', () => {
  for (const path of [WORKER, READ_KEY]) assert.doesNotMatch(readFileSync(path, 'utf8'), /jenkins|github actions|GITHUB_|BUILD_NUMBER|JOB_NAME/i);
});
