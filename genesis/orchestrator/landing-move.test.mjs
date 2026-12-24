// Real Git in throwaway repositories, with a stand-in epr first on PATH. The push's own checks are a
// stand-in too, except where a test is about them: their own tests are landing-checks.test.mjs.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { setTimeout as pause } from 'node:timers/promises';
import { ownPrograms, sharedRepo } from './landing-fixture.mjs';
import { move } from './landing-move.mjs';

const HERE = import.meta.dirname;
const REF = 'refs/heads/trial';
const WHO = { receiver: 'did:key:me', device: 'did:key:signer', grant: 'bafygrant', project: 'small', closure: 'closure-a' };
const program = body => `#!${process.execPath}
const { execFileSync, spawnSync } = require('node:child_process');
const fs = require('node:fs');
let code = 0;
${body}
process.stdout.write(typeof answer === 'string' ? answer : JSON.stringify(answer));
process.exitCode = code;
`;

/** A line A, B, C of commits that hold this checkout's programs. */
const line = sharedRepo(repo => {
  const A = repo.commit(null, { ...ownPrograms(), 'README.md': '1' });
  const B = repo.commit(A, { 'README.md': '2' });
  return { A, B, C: repo.commit(B, { 'README.md': '3' }) };
});

/** A copy of that repository, with the branch at A. */
function world(t) {
  const { dir, repo, made: { A, B, C } } = line(t);
  mkdirSync(join(dir, 'bin'));
  const at = (oid, ref = REF) => repo.run(['-c', 'core.hooksPath=/dev/null', 'update-ref', '--no-deref', ref, oid]);
  at(A);
  const [checks, log, lock] = [join(dir, 'checks.cjs'), join(dir, 'asked'), join(repo.dir, '.git', `${REF}.lock`)];
  /** The stand-in epr says yes to the question it was asked, unless `body` changes `answer` or `code`. */
  const epr = (body = '') => writeFileSync(join(dir, 'bin/epr'), program(`const [log, argv] = [${JSON.stringify(log)}, process.argv.slice(2)];
const given = name => argv[argv.indexOf(name) + 1];
fs.appendFileSync(log, JSON.stringify({ argv, cwd: process.cwd(), git: Object.keys(process.env).filter(name => name.startsWith('GIT_') || name === 'EPR_BIN') }) + '\\n');
const turn = fs.readFileSync(log, 'utf8').split('\\n').length - 1;
let answer = { admit: true, reason: 'admitted', receiver: 'did:key:me', signer: given('--device'), grant: given('--grant'), project: given('--project'), closure: given('--closure'),
  commit: given('--commit'), ref: given('--ref'), asOf: new Date().toISOString(), basis: 'computed', checks: [], halts: 'clear', notHeard: ['did:key:asleep'] };
const refuse = (reason, ...checks) => { code = 1; answer = { ...answer, admit: false, reason, basis: null, checks, halts: undefined }; };
${body}`), { mode: 0o755 });
  /** The stand-in checks pass for the pair they were given, unless `body` changes `answer` or `code`. */
  const pushChecks = (body = '') => writeFileSync(checks, program(`const [predecessor, candidate] = process.argv.slice(-2);
let answer = { predecessor, candidate, ok: true, rows: [{ check: 'doc-cut', status: 'pass', cause: '' }] };
${body}`));
  epr();
  pushChecks();
  const path = process.env.PATH;
  process.env.PATH = `${join(dir, 'bin')}:${path}`;
  t.after(() => { process.env.PATH = path; });
  const asked = () => (existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n').map(line => JSON.parse(line)) : []);
  const tip = (ref = REF) => repo.run(['for-each-ref', '--format=%(objectname)', ref]);
  const input = { root: repo.dir, ref: REF, predecessor: A, candidate: B, checksForTests: checks, ...WHO };
  /** Lands, and holds the answer to the tip that is there afterwards. */
  const land = async (options = {}) => {
    const answer = await move({ ...input, ...options });
    if (answer.tip) assert.equal(answer.tip, tip(answer.ref));
    assert.equal(answer.moved, answer.state === 'unknown' || (answer.state === 'already-there' && answer.why) ? null : answer.state === 'moved');
    return answer;
  };
  /** Lands, and expects a refusal that moved nothing and left no lock. */
  const refused = async (why, options) => {
    const before = repo.run(['for-each-ref']);
    const answer = await land(options);
    assert.deepEqual([answer.state, answer.moved], ['refused', false]);
    assert.match(answer.why, why);
    assert.equal(repo.run(['for-each-ref']), before);
    assert.equal(existsSync(lock), false, 'no lock is left');
    return answer;
  };
  return { dir, repo, A, B, C, at, epr, pushChecks, input, lock, asked, tip, land, refused };
}

test('an admitted candidate moves the branch, and the answer says how long it was open', async t => {
  const { repo, A, B, land, asked, tip, lock } = world(t);
  Object.assign(process.env, { GIT_DIR: '/nowhere', EPR_BIN: '/nowhere/epr' });
  t.after(() => { delete process.env.GIT_DIR; delete process.env.EPR_BIN; });
  const answer = await land();
  assert.deepEqual([answer.state, answer.predecessor, answer.candidate, answer.tip, answer.asked, answer.why], ['moved', A, B, B, 1, undefined]);
  assert.deepEqual([answer.notHeard, answer.answer.halts, tip()], [['did:key:asleep'], 'clear', B]);
  assert.ok(answer.gapMs > 0 && answer.gapMs < answer.openMs, `${answer.gapMs} of ${answer.openMs}`);
  assert.equal(existsSync(lock), false);
  assert.deepEqual(asked(), [{ cwd: repo.dir, git: ['GIT_NO_REPLACE_OBJECTS'], argv: ['flow', 'carry', 'admit-update', '--device', WHO.device, '--grant', WHO.grant,
    '--project', WHO.project, '--closure', WHO.closure, '--commit', B, '--ref', REF, '--root', repo.dir, '--json'] }]);
});

test('two landings one after the other need no remote', async t => {
  const { repo, A, B, C, at, land, tip } = world(t);
  repo.run(['remote', 'add', 'origin', '/nowhere/forge.git']);
  at(A, 'refs/remotes/origin/trial');
  assert.throws(() => repo.run(['ls-remote', 'origin']));
  assert.equal((await land()).state, 'moved');
  assert.equal((await land({ predecessor: B, candidate: C })).state, 'moved');
  assert.deepEqual([tip(), tip('refs/remotes/origin/trial')], [C, A]);
});

test('dev, main and anything but one plain branch at the predecessor are refused, and nobody is asked', async t => {
  const { A, B, C, repo, at, pushChecks, asked, refused } = world(t);
  pushChecks('answer.ok = false;'); // A refusal here comes before the checks.
  for (const name of ['dev', 'main', 'Dev', 'MAIN']) {
    at(A, `refs/heads/${name}`);
    await refused(/steward's act/, { ref: `refs/heads/${name}` });
    repo.run(['update-ref', '-d', `refs/heads/${name}`]);
  }
  for (const ref of ['trial', 'refs/tags/trial', 'refs/heads/', 'refs/heads/tri*', 'refs/heads/trial dev']) await refused(/one full branch ref/, { ref });
  await refused(/not there/, { ref: 'refs/heads/absent' });
  at(A, 'refs/heads/below/one');
  await refused(/not there/, { ref: 'refs/heads/below/' });
  for (const pair of [{ candidate: A }, { candidate: B.slice(0, 12) }, { predecessor: 'HEAD' }]) await refused(/two different commits/, pair);
  for (const receiver of [WHO.device, undefined, '']) await refused(/which device this is/, { receiver });
  at(C);
  assert.equal((await refused(/not at the predecessor/)).tip, C);
  for (const target of [A, B]) {
    at(target, 'refs/heads/dev');
    repo.run(['symbolic-ref', REF, 'refs/heads/dev']);
    await refused(/symbolic ref to refs\/heads\/dev/);
  }
  assert.deepEqual(asked(), []);
});

test("the push's own checks must pass for exactly this pair, or nobody is asked", async t => {
  const { A, pushChecks, asked, refused } = world(t);
  for (const [body, why] of [
    ["answer.ok = false; answer.rows.push({ check: 'fleet-roll', status: 'refuse', cause: 'no tag' }); code = 3;", /did not pass: fleet-roll: no tag$/],
    ['answer.ok = false;', /did not pass/],
    ["answer.ok = 'true';", /did not pass/],
    // It says that all is well, and its rows do not.
    ["answer.rows.push({ check: 'fleet-roll', status: 'refuse', cause: 'no tag' });", /did not pass: fleet-roll: no tag$/],
    ['answer.rows.push(null);', /did not pass/],
    ['answer.rows = [];', /did not pass/],
    ['delete answer.rows;', /did not pass/],
    ['code = 3;', /did not pass: exit 3/],
    [`answer.candidate = '${A}';`, /did not pass/],
    ['answer.predecessor = answer.candidate;', /did not pass/],
    ["answer = '';", /did not pass/],
    ["answer = 'null';", /did not pass/],
    ["answer = { ok: false, error: 'other programs' }; code = 2;", /did not pass: other programs/],
    ["process.kill(process.pid, 'SIGKILL');", /did not pass: exit SIGKILL/],
  ]) {
    pushChecks(body);
    await refused(why);
  }
  assert.deepEqual(asked(), []);
});

test("the real checks are the ones that run, and only when they are the predecessor's", async t => {
  const { repo, A, B, asked, refused, at } = world(t);
  await refused(/documents-only: README\.md/, { checksForTests: undefined });
  for (const content of ['console.log("yes")', null]) {
    const other = repo.commit(A, { 'genesis/orchestrator/landing-checks.mjs': content });
    at(other);
    await refused(/not the predecessor's/, { predecessor: other, candidate: repo.commit(other, { 'README.md': '4' }) });
  }
  // By hand: the same refusal, a finished landing, and the usage. No argument names other checks.
  at(A);
  const cli = (...args) => {
    const r = spawnSync(process.execPath, [join(HERE, 'landing-move.mjs'), '--root', repo.dir, ...args], { encoding: 'utf8' });
    return [r.status, JSON.parse(r.stdout)];
  };
  const full = Object.entries({ ref: REF, predecessor: A, candidate: B, ...WHO }).flatMap(([name, value]) => [`--${name}`, value]);
  const [status, answer] = cli(...full);
  assert.deepEqual([status, answer.state, answer.tip], [3, 'refused', A]);
  assert.match(answer.why, /documents-only: README\.md/);
  at(B);
  const [done, there] = cli(...full);
  assert.deepEqual([done, there.state], [0, 'already-there']);
  for (const [args, error] of [[full.slice(2), /not given: ref/], [[...full, '--checksForTests', 'x'], /checksForTests/]]) {
    const [code, said] = cli(...args);
    assert.deepEqual([code, said.state], [2, 'refused']);
    assert.match(said.error, error);
  }
  assert.deepEqual(asked(), []);
});

test('anything but a clear yes to this question refuses, and is not asked again', async t => {
  const { epr, refused, asked } = world(t);
  const cases = [
    // What the installed epr says today: no field about a stop.
    ['delete answer.halts;', /not a clear yes: halts$/],
    ["answer.halts = 'Clear';", /halts/], ["answer.halts = ['clear'];", /halts/],
    ["answer.admit = 'true';", /admit/], ['delete answer.admit;', /admit/],
    ["answer.reason = 'fine';", /reason/], ['delete answer.reason;', /reason/],
    ["answer.checks = ['x'];", /checks/], ['delete answer.checks;', /checks/], ["answer.checks = '';", /checks/],
    ['delete answer.receiver;', /receiver/], ["answer.receiver = 'did:key:other';", /not for this question: receiver$/], ['answer.receiver = answer.signer;', /receiver$/],
    // Only a signed result counts. `channel` is no more than the signer's word.
    ['answer.basis = null;', /basis/], ["answer.basis = 'channel';", /not a clear yes: basis$/], ["answer.basis = 'unknown';", /basis$/], ["answer.basis = ['computed'];", /basis$/],
    ['delete answer.asOf;', /asOf/], ['answer.asOf = [answer.asOf];', /not a clear yes: asOf$/], ["answer.asOf = '2020-01-01T00:00:00Z';", /asOf/], ["answer.asOf = '2099-01-01T00:00:00Z';", /asOf/],
    ['code = 1;', /not a clear yes: exit status/], ['answer.admit = false;', /not a clear yes: admit/],
    ...['signer', 'grant', 'project', 'closure', 'commit', 'ref'].map(name => [`answer.${name} += 'x';`, new RegExp(`not for this question: ${name}$`)]),
    ["answer = '{';", /no answer/], ["answer = 'null';", /no answer/], ["answer = '[]';", /not for this question/],
    ['code = 2;', /no answer: exit 2/], ["process.kill(process.pid, 'SIGKILL');", /no answer/],
    ["refuse('candidate-red', 'every verdict states success');", /epr refused: candidate-red: every verdict states success/],
    ["refuse('landing-halted', 'bafyhalt');", /landing-halted: bafyhalt/],
    ["refuse('no-such-reason');", /no-such-reason/],
  ];
  for (const [body, why] of cases) { epr(body); await refused(why); }
  assert.equal(asked().length, cases.length);
  epr("refuse('candidate-red');");
  assert.deepEqual((await refused(/candidate-red/)).notHeard, ['did:key:asleep'], 'who was not heard is shown and decides nothing');
});

test('an epr that cannot be started refuses', async t => {
  const { dir, refused } = world(t);
  writeFileSync(join(dir, 'bin/epr'), '#!/nowhere/node\n', { mode: 0o755 });
  await refused(/no answer/);
});

test('only an unknown view is asked again, and another writer gets the branch meanwhile', async t => {
  const { dir, repo, epr, land, asked, at, A, C, tip } = world(t);
  // Each question notes when it starts, by the clock that all processes share and nobody can set.
  const starts = join(dir, 'starts');
  epr(`fs.appendFileSync(${JSON.stringify(starts)}, process.hrtime.bigint() + '\\n');
if (turn < 3) refuse('halt-view-unknown', 'did:key:other');`);
  const answer = await land();
  assert.deepEqual([answer.state, answer.asked, asked().length], ['moved', 3, 3]);
  const [first, second, third] = readFileSync(starts, 'utf8').trim().split('\n').map(at => Number(BigInt(at) / 1_000_000n));
  for (const waited of [second - first, third - second]) assert.ok(waited >= 500, `only ${waited} ms between two questions`);
  // Git's hook says when the lock was let go. 200 ms later the other writer tries once, and does not wait.
  at(A);
  epr("refuse('halt-view-unknown', 'did:key:other');");
  const freed = join(dir, 'freed');
  mkdirSync(join(repo.dir, '.git/hooks'), { recursive: true });
  writeFileSync(join(repo.dir, '.git/hooks/reference-transaction'), `#!/bin/sh\n[ "$1" != aborted ] || echo >> '${freed}'\n`, { mode: 0o755 });
  const times = () => (existsSync(freed) ? readFileSync(freed, 'utf8').length : 0);
  let [late, wrote, seen] = [null, false, 0];
  const landing = land().then(answer => { late = answer; });
  while (!late && !wrote) {
    await pause(10);
    if (times() === seen) continue;
    seen = times();
    await pause(200);
    wrote = spawnSync('git', ['-c', 'core.filesRefLockTimeout=0', 'update-ref', REF, C, A], { cwd: repo.dir }).status === 0;
  }
  await landing;
  assert.deepEqual([wrote, late.state, tip()], [true, 'refused', C]);
  assert.match(late.why, /did not lock the branch at the predecessor/);
});

/** A clock that stands still until epr has answered once. How long anything takes to start decides nothing. */
const slowClock = (t, answered, after) => t.mock.method(performance, 'now', () => (existsSync(answered) ? after() : 0));

test('all questions together end within 15 seconds', async t => {
  const { dir, epr, refused } = world(t);
  const answered = join(dir, 'answered');
  let spent = 13_400;
  slowClock(t, answered, () => spent);
  // The second answer is a yes, but it takes longer than the 1.6 seconds that are left, and less than 15.
  epr(`if (fs.existsSync(${JSON.stringify(answered)})) setTimeout(() => {}, 5_000);
else { refuse('halt-view-unknown', 'x'); fs.writeFileSync(${JSON.stringify(answered)}, ''); }`);
  assert.equal((await refused(/no answer: .*ETIMEDOUT/)).asked, 2, 'the second question gets only what is left');
  rmSync(answered);
  spent = 13_600;
  assert.equal((await refused(/halt-view-unknown/)).asked, 1, 'after the pause less than a second is left for another');
});

test('a yes that comes after the 15 seconds moves nothing', async t => {
  const { dir, epr, refused, land } = world(t);
  const answered = join(dir, 'answered');
  let spent = 15_001;
  slowClock(t, answered, () => spent);
  epr(`fs.writeFileSync(${JSON.stringify(answered)}, '');`);
  assert.equal((await refused(/^the yes came too late: .*15 seconds/)).answer.admit, true);
  rmSync(answered);
  spent = 15_000;
  assert.equal((await land()).state, 'moved');
});

test('a yes that slept with the device moves nothing', async t => {
  const { dir, epr, refused, land } = world(t);
  const answered = join(dir, 'answered');
  const wall = Date.now;
  let slept = 15_000;
  // Asleep, only the wall clock goes on. The little that epr itself takes is the rest.
  t.mock.method(Date, 'now', () => wall() + (existsSync(answered) ? slept : 0));
  epr(`fs.writeFileSync(${JSON.stringify(answered)}, '');`);
  assert.equal((await refused(/^the yes came too late: .*wall clock/)).asked, 1);
  rmSync(answered);
  slept = 0;
  assert.equal((await land()).state, 'moved');
});

test('no question starts when the lock took all but the last second', async t => {
  const { dir, repo, epr, refused } = world(t);
  const [answered, locked] = [join(dir, 'answered'), join(dir, 'locked')];
  // Git's hook says that the lock is held a second time. Then 14.6 seconds are gone.
  slowClock(t, answered, () => (existsSync(locked) ? 14_600 : 13_000));
  mkdirSync(join(repo.dir, '.git/hooks'), { recursive: true });
  writeFileSync(join(repo.dir, '.git/hooks/reference-transaction'), `#!/bin/sh\nif [ "$1" = prepared ] && [ -e '${answered}' ]; then : > '${locked}'; fi\n`, { mode: 0o755 });
  epr(`refuse('halt-view-unknown', 'x'); fs.writeFileSync(${JSON.stringify(answered)}, '');`);
  assert.equal((await refused(/^no time is left for a question: .*15 seconds.*halt-view-unknown/)).asked, 1);
  assert.equal(existsSync(locked), true);
});

test('nothing moves the branch between the question and the move', async t => {
  const { dir, repo, B, C, epr, land, tip } = world(t);
  const said = join(dir, 'other');
  epr(`fs.writeFileSync(${JSON.stringify(said)}, spawnSync('git', ['update-ref', '${REF}', '${C}'], { encoding: 'utf8' }).stderr);`);
  assert.equal((await land()).state, 'moved');
  assert.match(readFileSync(said, 'utf8'), /cannot lock ref/);
  assert.equal(tip(), B);
  assert.equal(repo.run(['reflog', 'show', '--format=%gs', REF]).split('\n')[0], 'landing-move');
});

test('a branch that a worktree has checked out is not moved', async t => {
  const { dir, repo, A, B, at, pushChecks, land, asked, refused } = world(t);
  const other = join(dir, 'other tree');
  repo.run(['worktree', 'add', '-q', '--detach', '--no-checkout', other, A]);
  const open = ref => repo.run(['-C', other, 'symbolic-ref', 'HEAD', ref]);
  open(REF);
  pushChecks('answer.ok = false;');
  await refused(/a worktree has the branch checked out: .*\/other tree$/); // Before the checks.
  // It is opened while the checks run.
  open('refs/heads/elsewhere');
  pushChecks(`execFileSync('git', ${JSON.stringify(['-C', other, 'symbolic-ref', 'HEAD', REF])});`);
  await refused(/a worktree has the branch checked out: .*\/other tree$/);
  assert.deepEqual(asked(), []);
  at(B);
  assert.equal((await land()).state, 'already-there', 'a landing that is done is still found');
});

test('a landing that another run finishes while the checks run is found, and nobody is asked', async t => {
  const { repo, A, B, at, pushChecks, land, asked, lock } = world(t);
  for (const checks of ['', 'answer.ok = false;']) {
    at(A);
    pushChecks(`execFileSync('git', ${JSON.stringify(['-C', repo.dir, 'update-ref', REF, B])});${checks}`);
    const done = await land();
    assert.deepEqual([done.state, done.moved, done.tip, done.why], ['already-there', false, B, undefined], checks);
  }
  assert.deepEqual([asked(), existsSync(lock)], [[], false]);
});

test('a branch that changed before the question refuses, and nobody is asked', async t => {
  const { repo, A, C, at, pushChecks, land, asked, tip, lock } = world(t);
  const whileChecking = (...args) => pushChecks(`execFileSync('git', ${JSON.stringify(['-C', repo.dir, ...args])});`);
  whileChecking('update-ref', REF, C);
  const moved = await land();
  assert.deepEqual([moved.state, tip()], ['refused', C]);
  assert.match(moved.why, /did not lock the branch at the predecessor: .*expected/);
  at(A);
  whileChecking('update-ref', '-d', REF);
  const gone = await land();
  assert.deepEqual([gone.state, gone.tip, tip()], ['refused', null, '']);
  // It becomes a symbolic ref to a branch at the same commit, which Git's own check lets through.
  at(A);
  at(A, 'refs/heads/dev');
  whileChecking('symbolic-ref', REF, 'refs/heads/dev');
  const symbolic = await land();
  assert.deepEqual([symbolic.state, tip('refs/heads/dev'), repo.run(['symbolic-ref', REF])], ['refused', A, 'refs/heads/dev']);
  assert.match(symbolic.why, /symbolic ref to refs\/heads\/dev/);
  assert.deepEqual([asked(), existsSync(lock)], [[], false]);
});

test('an interrupt before the commit leaves the branch and no lock, and the next run lands', async t => {
  const { dir, A, epr, input, lock, land, tip } = world(t);
  const pid = join(dir, 'pid');
  epr(`fs.writeFileSync('${pid}.new', String(process.pid)); fs.renameSync('${pid}.new', '${pid}'); setTimeout(() => {}, 60_000);`);
  const until = async (what, done) => { for (let i = 0; !done(); i++) { assert.ok(i < 500, what); await pause(20); } };
  for (const signal of ['SIGKILL', 'SIGTERM', 'SIGINT']) {
    const child = spawn(process.execPath, ['--input-type=module', '-e',
      `import { move } from ${JSON.stringify(join(HERE, 'landing-move.mjs'))}; await move(${JSON.stringify(input)});`], { stdio: 'ignore' });
    await until('the question is out', () => existsSync(pid));
    assert.equal(existsSync(lock), true, 'the question is put under the lock');
    child.kill(signal);
    await until('the lock is gone', () => !existsSync(lock));
    assert.equal(tip(), A);
    process.kill(Number(readFileSync(pid, 'utf8')), 'SIGKILL');
    rmSync(pid);
  }
  epr();
  assert.equal((await land()).state, 'moved');
});

/** Git's own hook runs `body` when a move is through, before Git says so. $PPID is that Git. */
const whenThrough = (repo, body) => {
  mkdirSync(join(repo.dir, '.git/hooks'), { recursive: true });
  writeFileSync(join(repo.dir, '.git/hooks/reference-transaction'), `#!/bin/sh
[ "$1" = committed ] && [ -z "$INNER" ] || exit 0
export INNER=1
${body}
`, { mode: 0o755 });
};
const LOSE = 'kill -9 $PPID';

test('without a word from Git, only the branch at the candidate says that the landing is there', async t => {
  const { repo, A, B, C, at, land, tip, asked } = world(t);
  whenThrough(repo, LOSE);
  const lost = await land();
  assert.deepEqual([lost.state, lost.moved, tip()], ['already-there', null, B]);
  assert.match(lost.why, /did not say that the move is done/);
  // The move happened, and the branch does not show it: somebody went on, took it back or removed it.
  for (const [then, there] of [[`update-ref ${REF} ${C}`, C], [`update-ref ${REF} ${A}`, A], [`update-ref -d ${REF}`, null]]) {
    at(A);
    whenThrough(repo, `git ${then}\n${LOSE}`);
    const unknown = await land();
    assert.deepEqual([unknown.state, unknown.moved, unknown.tip], ['unknown', null, there], then);
    assert.match(unknown.why, /did not say that the move is done: .*SIGKILL.*may have happened/);
  }
  rmSync(join(repo.dir, '.git/hooks'), { recursive: true });
  const before = asked().length;
  at(B);
  const again = await land();
  assert.deepEqual([again.state, again.moved, again.tip, again.why, asked().length], ['already-there', false, B, undefined, before]);
  assert.equal((await land({ candidate: C })).state, 'refused');
});

test('a move that Git confirmed is this run\'s, wherever the branch has gone since', async t => {
  const { repo, A, C, at, land } = world(t);
  for (const [then, there] of [[`update-ref ${REF} ${C}`, C], [`update-ref -d ${REF}`, null]]) {
    at(A);
    whenThrough(repo, `git ${then}`);
    const moved = await land();
    assert.deepEqual([moved.state, moved.moved, moved.tip, moved.why], ['moved', true, there, undefined], then);
  }
});

test('a failure that Git reports, with the branch at the predecessor, is a refusal', async t => {
  const { C, epr, lock, refused, land } = world(t);
  const unlock = `fs.rmSync(${JSON.stringify(lock)});`; // Git cannot put a lock file in place that is gone.
  epr(unlock);
  await refused(/did not say that the move is done: .*fatal/);
  // The same failure, but somebody else has moved the branch meanwhile.
  epr(`${unlock} execFileSync('git', ['update-ref', '${REF}', '${C}']);`);
  const elsewhere = await land();
  assert.deepEqual([elsewhere.state, elsewhere.moved, elsewhere.tip], ['unknown', null, C]);
  assert.match(elsewhere.why, /did not say that the move is done: .*fatal.*may have happened/);
});

test('a killed Git is not guessed at, and its lock file stays for a person', async t => {
  const { A, epr, land, lock, tip } = world(t);
  epr(`for (const kid of fs.readFileSync(\`/proc/\${process.ppid}/task/\${process.ppid}/children\`, 'utf8').trim().split(' ')) {
  if (fs.readFileSync(\`/proc/\${kid}/comm\`, 'utf8') === 'git\\n') process.kill(Number(kid), 'SIGKILL');
}`);
  const killed = await land();
  assert.deepEqual([killed.state, killed.moved, killed.tip, existsSync(lock)], ['unknown', null, A, true]);
  epr();
  const blocked = await land();
  assert.deepEqual([blocked.state, tip(), existsSync(lock)], ['refused', A, true]);
  assert.match(blocked.why, /trial\.lock/);
});

test('by hand, the exit code tells the outcomes apart', async t => {
  const { dir, repo, A, at, epr } = world(t);
  // A copy of the program beside checks that always pass, and a predecessor that holds those checks.
  const checks = `const [predecessor, candidate] = process.argv.slice(-2);\nconsole.log(JSON.stringify({ predecessor, candidate, ok: true, rows: [{ check: 'doc-cut', status: 'pass' }] }));\n`;
  mkdirSync(join(dir, 'copy'));
  writeFileSync(join(dir, 'copy/landing-checks.mjs'), checks);
  writeFileSync(join(dir, 'copy/landing-move.mjs'), readFileSync(join(HERE, 'landing-move.mjs')));
  const predecessor = repo.commit(A, { 'genesis/orchestrator/landing-checks.mjs': checks });
  const candidate = repo.commit(predecessor, { 'README.md': '4' });
  symlinkSync(join(dir, 'copy'), join(dir, 'linked'));
  const cli = (from = 'copy') => {
    at(predecessor);
    const full = Object.entries({ root: repo.dir, ref: REF, predecessor, candidate, ...WHO }).flatMap(([name, value]) => [`--${name}`, value]);
    const r = spawnSync(process.execPath, [join(dir, from, 'landing-move.mjs'), ...full], { encoding: 'utf8' });
    const answer = JSON.parse(r.stdout);
    return [r.status, answer.state, answer.moved];
  };
  assert.deepEqual(cli(), [0, 'moved', true]);
  assert.deepEqual(cli('linked'), [0, 'moved', true], 'through a linked directory it runs too');
  whenThrough(repo, LOSE);
  assert.deepEqual(cli(), [0, 'already-there', null]);
  whenThrough(repo, `git update-ref ${REF} ${A}\n${LOSE}`);
  assert.deepEqual(cli(), [4, 'unknown', null]);
  epr("refuse('candidate-red');");
  assert.deepEqual(cli(), [3, 'refused', false]);
});
