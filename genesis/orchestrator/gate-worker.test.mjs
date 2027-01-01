// The gate worker's core (gate-worker/worker.mjs) over a fixture forge, with a stand-in gate runner.
// Here the candidate runs as this user: the separate user, the dropped capabilities and the pod are not
// proven by this file. Nothing is compiled and nothing outside the fixture is fetched.
import assert from 'node:assert/strict';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import test from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import {
  judge, makeRecord, outputCopier, OUTCOMES, readReport, REASONS, readRequest, recordLost, renderPage,
  replaceable, runWorker, validRef,
} from './gate-worker/worker.mjs';

const WORKER = fileURLToPath(new URL('./gate-worker/worker.mjs', import.meta.url));
const READ_KEY = fileURLToPath(new URL('./gate-worker/read-key.mjs', import.meta.url));
const KEY = 'c'.repeat(64);
const FIELDS = ['type', 'project', 'commit', 'ref', 'closureExpected', 'closureComputed', 'outcome', 'reason', 'exit',
  'recipeExit', 'provider', 'sponsor', 'run', 'definition', 'startedAt', 'gateStartedAt', 'finishedAt', 'signed', 'counts', 'statement'];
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
  writeFileSync(key, `console.log(${JSON.stringify(KEY)})`);
  let count = 0;
  /** One branch whose gate runner is `body`; the request that names it. */
  const candidate = (body, files = {}) => {
    const name = 'self/work-' + ++count;
    git(repo, 'checkout', '-q', '-b', name, 'dev');
    const id = commit({ 'genesis/orchestrator/gate-runner.mjs': body, ...files }, name);
    git(repo, 'checkout', '-q', 'dev');
    return { WORKER_COMMIT: id, WORKER_REF: 'refs/heads/' + name };
  };
  const options = (request, extra = {}) => {
    const dir = join(cwd, 'run-' + ++count);
    mkdirSync(dir);
    mkdirSync(join(dir, 'work'));
    return {
      env: { WORKER_PROJECT: 'standin', WORKER_CLOSURE: KEY, WORKER_PROVIDER: 'laptop', WORKER_SPONSOR: 'human:matthew',
        WORKER_RUN: 'fixture#1', WORKER_DEFINITION: base, WORKER_OUT: join(dir, 'out'), ...request },
      work: join(dir, 'work'), tools: join(dir, 'tools'), trusted: cwd, forge: 'file://' + repo,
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
    return { record, console, ...set };
  };
  return { cwd, repo, base, commit, candidate, options, run };
}

/** Exactly two files, every field, a known outcome, at most 4 KiB, and a page of the same record. */
function valid(out) {
  assert.deepEqual(readdirSync(out).sort(), ['index.html', 'result.json']);
  const text = readFileSync(join(out, 'result.json'), 'utf8');
  assert.ok(text.length <= 4096, `${text.length} bytes`);
  const record = JSON.parse(text);
  assert.deepEqual(Object.keys(record), FIELDS);
  assert.ok(Object.hasOwn(OUTCOMES, record.outcome), record.outcome);
  assert.ok(record.reason === null || Object.hasOwn(REASONS, record.reason), record.reason);
  assert.deepEqual([record.signed, record.counts], [false, 0]);
  assert.match(record.statement, /Unsigned.*counts for nothing/);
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
});

test('a run records what the gate did, from its own exit', async t => {
  const fx = forge(t);
  const pass = fx.candidate(reports(0));
  const { record, console } = await fx.run(pass);
  assert.deepEqual(ends(record), ['passed', null, 0, 0]);
  assert.deepEqual([record.project, record.commit, record.ref], ['standin', pass.WORKER_COMMIT, pass.WORKER_REF]);
  assert.deepEqual([record.closureExpected, record.closureComputed], [KEY, KEY]);
  assert.deepEqual([record.provider, record.sponsor, record.run, record.definition], ['laptop', 'human:matthew', 'fixture#1', fx.base]);
  assert.ok(record.startedAt <= record.gateStartedAt && record.gateStartedAt <= record.finishedAt);
  assert.match(console, /\[gate-worker\] passed\n$/);

  assert.deepEqual(ends((await fx.run(fx.candidate(reports(101) + 'process.exit(1)'))).record), ['failed', null, 1, 101]);
  assert.deepEqual(ends((await fx.run(fx.candidate('process.exit(73)'))).record), ['not-started', 'GATE_BUSY', 73, null]);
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

test('another closure stops the run before the gate, and nothing is prepared for it', async t => {
  const fx = forge(t);
  const marker = join(fx.cwd, 'started');
  const mark = `import { writeFileSync } from 'node:fs'; writeFileSync(${JSON.stringify(marker)}, '');`;
  const prepared = { environment: {}, gates: { standin: { limitMinutes: 1, prepare: [{ reason: 'CRATES_UNAVAILABLE', command: ['touch', marker] }] } } };
  const { record } = await fx.run({ ...fx.candidate(mark), WORKER_CLOSURE: 'd'.repeat(64) }, { config: prepared });
  assert.deepEqual(ends(record), ['closure-differs', null, null, null]);
  assert.deepEqual([record.closureExpected, record.closureComputed, record.gateStartedAt], ['d'.repeat(64), KEY, null]);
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
  assert.equal(await why({ WORKER_REF: 'refs/heads/self/none' }), 'REF_UNAVAILABLE');
  assert.equal(await why({ WORKER_DEFINITION: good.WORKER_COMMIT }), 'DEFINITION_NOT_ON_DEV');
  assert.equal(await why({}, { forge: 'file://' + join(fx.cwd, 'absent') }), 'DEV_UNAVAILABLE');
  const broken = join(fx.cwd, 'broken.mjs');
  for (const text of ['process.exit(1)', 'console.log("no key")', `console.log(${JSON.stringify(KEY)}); console.log("more")`]) {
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
  assert.equal(await why({ WORKER_COMMIT: alone, WORKER_REF: 'refs/heads/self/alone' }), 'BASE_UNAVAILABLE');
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
  }
  for (const value of Object.values(real.environment)) assert.equal(value, 'off');
  for (const name of ['GATE_RECORD', 'GATE_EVIDENCE', 'GATE_TASK', 'GATE_CARRY_WAIT']) assert.ok(Object.hasOwn(real.environment, name), name);
});

test('a bad request is refused by name, and its text reaches neither the record nor the page', async t => {
  const fx = forge(t);
  const hostile = '<script>alert(1)</script>"; touch /tmp/x; \u001b[2J' + 'A'.repeat(9000);
  const good = fx.candidate(reports(0));
  for (const [name, field, reason] of [['WORKER_PROJECT', 'project', 'GATE_NOT_OFFERED'], ['WORKER_COMMIT', 'commit', 'COMMIT_INVALID'],
    ['WORKER_CLOSURE', 'closureExpected', 'CLOSURE_INVALID'], ['WORKER_REF', 'ref', 'REF_INVALID'],
    ['WORKER_SPONSOR', 'sponsor', 'ADAPTER_INVALID'], ['WORKER_PROVIDER', 'provider', 'ADAPTER_INVALID'],
    ['WORKER_RUN', 'run', 'ADAPTER_INVALID'], ['WORKER_DEFINITION', 'definition', 'ADAPTER_INVALID']]) {
    for (const value of [hostile, '', undefined]) {
      const { record, console, env } = await fx.run({ ...good, [name]: value });
      assert.deepEqual([record[field], record.outcome, record.reason], [null, 'not-started', reason]);
      const all = JSON.stringify(record) + console + readFileSync(join(env.WORKER_OUT, 'index.html'), 'utf8');
      assert.doesNotMatch(all, /alert|touch|AAAA|\u001b/);
    }
  }
  for (const project of ['eprfs', '__proto__', 'constructor', 'toString']) {
    assert.equal(readRequest({ WORKER_PROJECT: project }, gates).fields.project, null, project);
  }
  assert.equal(readRequest({ WORKER_COMMIT: 'a'.repeat(40) + '\n' }, gates).fields.commit, null);
});

test('a ref is a plain branch ref', () => {
  for (const ref of ['refs/heads/dev', 'refs/heads/self/work-1', 'refs/heads/feat/a.b_c']) assert.equal(validRef(ref), ref);
  for (const ref of ['dev', 'refs/tags/x', 'refs/heads/', 'refs/heads/-x', 'refs/heads/a..b', 'refs/heads/a//b', 'refs/heads/a/',
    'refs/heads/a.lock', 'refs/heads/a.lock/b', 'refs/heads/.a', 'refs/heads/a/.b', 'refs/heads/a.', 'refs/heads/a b', 'refs/heads/a:b',
    'refs/heads/a\n', 'refs/heads/a^', 'refs/heads/$(x)', 'refs/heads/' + 'a'.repeat(160), 7, null]) assert.equal(validRef(ref), null, String(ref));
});

test('the page is the escaped record with no script and no style', () => {
  const page = renderPage(makeRecord({ outcome: 'failed', project: '<img src=x onerror=alert(1)>', ref: `"'&` }));
  assert.ok(page.includes('&#60;img src=x onerror=alert(1)&#62;') && page.includes('&#34;&#39;&#38;'));
  assert.doesNotMatch(page, /<(?:script|style|img|link|iframe)|style=/i);
  for (const name of ['Gate', 'Commit', 'Ref', 'Closure expected', 'Closure computed', 'Provider', 'Sponsor', 'Run', 'Started',
    'Finished', 'Gate runner exit', 'Recipe exit', 'Outcome']) assert.ok(page.includes(`>${name}</th>`), name);
  assert.match(page, /Unsigned\. This result counts for nothing/);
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

test('a run that left no record gets one, and only with the two outcomes that can be true', t => {
  const out = join(scratch(t), 'out');
  const env = { ...process.env, WORKER_PROJECT: 'doorway', WORKER_COMMIT: 'a'.repeat(40), WORKER_CLOSURE: KEY, WORKER_REF: 'refs/heads/dev',
    WORKER_PROVIDER: 'laptop', WORKER_SPONSOR: 'human:matthew', WORKER_RUN: 'x#1', WORKER_DEFINITION: 'b'.repeat(40), WORKER_OUT: out };
  for (const [outcome, reason] of [['not-started', 'WORKER_NEVER_STARTED'], ['interrupted', 'WORKER_LOST']]) {
    const ran = spawnSync(process.execPath, [WORKER, 'record', outcome], { env, encoding: 'utf8' });
    assert.equal(ran.status, 0, ran.stderr);
    const record = valid(out);
    assert.deepEqual([record.outcome, record.reason, record.project, record.commit], [outcome, reason, 'doorway', 'a'.repeat(40)]);
  }
  for (const outcome of ['passed', 'constructor', undefined]) assert.throws(() => recordLost({ env, outcome, gates }), /usage/);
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
