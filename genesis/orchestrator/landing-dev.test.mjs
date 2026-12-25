// Every repository here is a throwaway one: a device with a second worktree, and a bare forge. `berth`,
// `epr` and the hook are small stand-ins that write down when they were asked. brit is the device's own.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { test } from 'node:test';
import { readStat } from './gate-stop.mjs';
import { forgeRef } from './landing-candidate.mjs';
import { scratchDir, scratchRepo } from './landing-fixture.mjs';
import { settlements } from './sprint-delivery.mjs';
import { git, gitEnv } from './suite-inventory.mjs';

const DEV = 'refs/heads/dev';

/** One lease in a file, with berth's own words. `plan.berth` lists answers that come before the ordinary ones. */
const BERTH = `
const [verb, ...args] = process.argv.slice(2);
const now = Date.now() / 1000, lease = state.lease;
const end = (code, text) => { if (text) (code ? process.stderr : process.stdout).write(text + '\\n'); process.exit(code); };
if (verb === 'session-show') { log('berth show'); end(0, JSON.stringify({ mooring: { session: state.forge }, leases: lease?.holder === 'me' ? { 'dev-integration': lease } : {} })); }
if (verb === 'release') {
  const mine = lease?.holder === 'me' && lease.claimed_at === Number(args[args.indexOf('--expected-claimed-at') + 1]);
  log('berth release'); if (mine) save({ lease: null }); end(0, 'dev-integration: ' + (mine ? 'released' : 'was not held') + ' by me');
}
if (args.includes('--check')) { log('berth check'); end(state.silent ? 1 : 0, 'dev-integration: WAITING'); }
log('berth claim');
if (state.slowClaim && state.recorded) { fs.writeFileSync(state.slowClaim, ''); Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1000); }
if (lease && lease.holder !== 'me') end(3, 'dev-integration: REFUSED — held by ' + lease.holder + ' since T');
const note = args.includes('--note') ? args[args.indexOf('--note') + 1] : lease?.note ?? null;
const mine = { holder: 'me', note, claimed_at: lease?.claimed_at ?? Math.round(now * 1000) / 1000 };
save({ lease: mine });
if (state.silent) end(3, 'dev-integration: REFUSED — unconfirmed: did:key:z last seen 9m ago — override on the record\\n  override_at_ms= claimed_at=' + mine.claimed_at);
end(0, 'dev-integration: ' + (lease ? 'renewed' : 'claimed') + ' by me (session from envelope) claimed_at=' + mine.claimed_at);
`;
/**
 * Moves dev as the real one does, or does what \`state.move\` says instead. It writes the file \`state.judging\`
 * and takes its time over the checks, and the file \`state.slow\` over the move: only then it holds SIGTERM. \`stands\` answers from what was
 * recorded and from \`state.halted\`, or gives the exit and the texts in \`state.stands\`.
 */
const EPR = `
const { execFileSync } = require('node:child_process');
const value = name => process.argv[process.argv.indexOf('--' + name) + 1];
const git = (...args) => execFileSync('git', args, { cwd: value('root'), encoding: 'utf8' }).trim();
log(process.argv.slice(2, 5).join(' ').replace(/^/, 'epr '));
const end = (code, answer) => { process.stdout.write(JSON.stringify(answer)); process.exit(code); };
if (process.argv[4] === 'stands') {
  if (state.stands) { process.stdout.write(state.stands[1]); process.stderr.write(state.stands[2] ?? ''); process.exit(state.stands[0]); }
  const no = (reason, why) => end(1, { stands: false, reason, why: [why] });
  if (state.takenBackLater) git('update-ref', value('ref'), value('predecessor'));
  if (state.standsOnce) { if (state.standsOnce === 'not now') no('landing-halted', 'a stop'); save({ standsOnce: 'not now' }); }
  if (state.unsure) { save({ unsure: state.unsure - 1 }); no('halt-view-unknown', 'a head is being read'); }
  if (state.halted) no('landing-halted', 'a stop on peer landing stands: bafyS on did:key:zS: red');
  if (!state.recorded) no('not-recorded', 'this device has no record that it accepted this landing');
  if (git('rev-parse', value('ref')) !== value('candidate')) no('ref-moved', 'refs/heads/dev is at another commit');
  end(0, { stands: true });
}
if (state.move === 'refused') end(1, { outcome: 'refused', reason: 'switched-off', why: ['the mode is not on'] });
if (state.move === 'unknown') end(4, { outcome: 'move-unknown', reason: 'move-unknown', why: ['Git said nothing'] });
if (state.move === 'halted') end(1, { outcome: 'refused', reason: 'landing-halted', why: ['a stop on peer landing stands: bafyS on did:key:zS: red'] });
if (state.move === 'broken') { process.stderr.write('epr flow: no such grant\\n'); process.exit(2); }
if (state.move === 'killed') process.kill(process.pid, 'SIGKILL');
const there = git('rev-parse', value('ref')) === value('candidate');
const takeTime = file => { fs.writeFileSync(file, ''); Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1500); };
if (state.judging) {
  const checks = require('node:child_process').spawn('sleep', ['60'], { stdio: 'ignore' });
  fs.writeFileSync(state.judging + '.checks', String(checks.pid));
  takeTime(state.judging);
}
if (state.slow) { process.on('SIGTERM', () => {}); takeTime(state.slow); }
if (!there) git('update-ref', value('ref'), value('candidate'), value('predecessor'));
if (state.forgeAfterMove) execFileSync('git', ['update-ref', value('ref'), state.forgeAfterMove], { cwd: state.forge });
const outcome = there ? 'already-there' : 'moved';
const recorded = state.unrecorded || state.recorded ? null : 'bafyR';
if (recorded) save({ recorded: true });
if (state.takenBack) git('update-ref', value('ref'), value('predecessor'));
const why = [state.unrecorded && 'the landing is NOT RECORDED here: disk full', state.unlocked && 'the flow log was let go early'].filter(Boolean);
end(state.exit ?? 0, { outcome, recorded, why, ...(state.unlocked && { unlocked: true }), ...(state.stoppedBy && { stoppedBy: state.stoppedBy }) });
`;

/** A is dev everywhere. C follows B on it, is published for this device, and is checked out in \`tree\`. */
function world(t) {
  const dir = scratchDir(t);
  const [root, tree, forge, bin, log, file] = ['root', 'tree', 'forge.git', 'bin', 'log', 'state.json'].map(name => join(dir, name));
  for (const made of [root, bin]) mkdirSync(made);
  const repo = scratchRepo(root);
  const A = repo.commit(null, { a: '1', '.gitignore': '.husky/_\n' });
  const B = repo.commit(A, { a: '2' });
  const C = repo.commit(B, { a: '3' });
  const S = repo.commit(A, { b: '1' });
  repo.run(['update-ref', DEV, A]);
  repo.run(['update-ref', '--no-deref', 'HEAD', A]); // Or this worktree would have dev checked out.
  git(['init', '-q', '--bare', '--template=', '-b', 'dev', forge], { cwd: dir });
  repo.run(['remote', 'add', 'origin', forge]);
  repo.run(['push', '-q', 'origin', `${A}:${DEV}`, `${C}:${forgeRef(C)}`, `${S}:refs/heads/side`]);
  git(['worktree', 'add', '-q', '--detach', tree, C], { cwd: root });

  const read = () => JSON.parse(readFileSync(file, 'utf8'));
  // In one step, because the programs read it at any time.
  const set = changes => { writeFileSync(`${file}.new`, JSON.stringify({ ...(existsSync(file) ? read() : {}), ...changes })); renameSync(`${file}.new`, file); };
  set({ forge });
  writeFileSync(log, '');
  const program = (path, text) => { writeFileSync(path, text); chmodSync(path, 0o755); };
  const common = `#!${process.execPath}\nconst fs = require('node:fs');\nconst state = JSON.parse(fs.readFileSync('${file}', 'utf8'));\n`
    + `const save = changes => { fs.writeFileSync('${file}.' + process.pid, JSON.stringify({ ...JSON.parse(fs.readFileSync('${file}', 'utf8')), ...changes })); fs.renameSync('${file}.' + process.pid, '${file}'); };\nconst log = text => fs.appendFileSync('${log}', text + '\\n');\n`;
  program(join(bin, 'berth'), common + BERTH);
  program(join(bin, 'epr'), common + EPR);
  const hook = (body = '', line = '[pre-push] a check') => {
    mkdirSync(join(tree, '.husky/_'), { recursive: true });
    program(join(tree, '.husky/_/pre-push'), `#!/bin/bash\nread -r _ sent to _\necho "hook $sent $to" >> '${log}'\necho '${line}'\n${body}\n`);
  };
  hook();

  /** Starts the program as a person does. `during(child)` runs beside it. */
  const go = async ({ args = {}, env = {}, during } = {}) => {
    writeFileSync(log, '');
    const given = { root, worktree: tree, remote: 'origin', lander: 'did:key:zL', grant: 'bafyG', predecessor: A, candidate: C, ...args };
    const child = spawn(process.execPath, [resolve(import.meta.dirname, 'landing-dev.mjs'), ...Object.entries(given).flatMap(([name, value]) => [`--${name}`, value])], {
      // No bin store there, so the epr that is asked is the one on this PATH.
      env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, EPR_STORE: join(dir, 'none'), EPR_BIN: '', HUSKY: '0', ...env }, stdio: ['ignore', 'pipe', 'pipe'],
    });
    let [out, err] = ['', ''];
    child.stdout.on('data', text => { out += text; });
    child.stderr.on('data', text => { err += text; });
    const ended = new Promise(done => { child.on('close', done); });
    await during?.(child);
    const code = await ended;
    return { code, err, ...(out && JSON.parse(out)), log: readFileSync(log, 'utf8').trim().split('\n').filter(Boolean) };
  };
  const at = where => git(['rev-parse', DEV], { cwd: where }).trim();
  return { A, B, C, S, dir, root, tree, forge, log, hook, go, set, read, tips: () => [at(root), at(forge)], setForge: oid => git(['update-ref', DEV, oid], { cwd: forge }) };
}
const until = async (what, ms = 20_000) => { for (const end = Date.now() + ms; !what();) { assert.ok(Date.now() < end, 'waited in vain'); await pause(20); } };
const asked = (w, name) => w.log.filter(entry => entry.startsWith(name)).length;

test('the lane is taken first and given back last, and the hook sees exactly the candidate', async t => {
  const { C, go, tips, read } = world(t);
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane, w.local, w.forge], [0, 'landed', 'released', C, C], w.err);
  assert.deepEqual(w.log, ['berth show', 'berth claim', 'berth claim', 'epr flow landing move', 'berth claim', 'epr flow landing stands', `hook ${C} ${DEV}`, 'berth release']);
  assert.deepEqual([tips(), read().lease], [[C, C], null]);
  const again = await go();
  assert.deepEqual([again.code, again.state, again.lane, asked(again, 'epr'), asked(again, 'hook')], [0, 'already-there', 'released', 0, 0]);
});

test('a lane that another holds stops it, and that lease stays', async t => {
  const { A, go, set, read, tips } = world(t);
  const lease = { holder: 'you', claimed_at: 5 };
  set({ lease });
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane], [3, 'stopped', 'not held']);
  assert.match(w.why, /held by you/);
  assert.deepEqual([tips(), read().lease, asked(w, 'epr')], [[A, A], lease, 0]);
});

test('a lane that the session held before stays with it', async t => {
  const { go, set, read, hook } = world(t);
  const lease = { holder: 'me', note: 'by hand', claimed_at: 5 };
  set({ lease });
  hook('exit 1');
  assert.equal((await go()).state, 'not-on-forge');
  hook();
  const w = await go();
  assert.deepEqual([w.state, w.lane, asked(w, 'berth release'), read().lease], ['landed', 'held before, and kept', 0, lease]);
});

test('a lease that was claimed after this one is not released', async t => {
  const { go, read, hook, dir } = world(t);
  const later = { holder: 'me', note: 'later', claimed_at: 7 };
  hook(`echo '${JSON.stringify({ lease: later })}' > '${dir}/state.json'`);
  const w = await go();
  assert.deepEqual([w.state, asked(w, 'berth release'), read().lease], ['landed', 1, later]);
  assert.match(w.lane, /^not held any more/);
});

test('a silent device is waited for, and a stop ends the wait and gives the claim back', async t => {
  const { A, go, set, read, tips } = world(t);
  set({ silent: true });
  const env = { BERTH_OVERRIDE_POLL_S: '0.05' };
  const waits = log => log.includes('berth check');
  const seen = [];
  const ended = await go({ env: { BERTH_OVERRIDE_POLL_S: '30' }, during: async child => { child.stderr.on('data', text => seen.push(text)); await until(() => seen.join('').includes('waits for a silent device')); child.kill('SIGINT'); } });
  assert.deepEqual([ended.code, ended.state, ended.lane, read().lease, tips()], [3, 'stopped', 'released', null, [A, A]]);
  const w = await go({ env, during: async () => { await pause(1500); set({ silent: false }); } });
  assert.deepEqual([w.state, w.lane, waits(w.log)], ['landed', 'released', true], w.err);
});

test('a forge that moved before anything began stops it', async t => {
  const { A, S, go, setForge, tips, read } = world(t);
  setForge(S);
  const w = await go();
  assert.deepEqual([w.code, w.state, w.forge, w.lane, asked(w, 'epr')], [3, 'stopped', S, 'released', 0]);
  assert.match(w.why, /not at the predecessor/);
  assert.deepEqual([tips(), read().lease], [[A, S], null]);
});

test('a forge that moves between the move and the push is not pushed to, and both tips are named', async t => {
  const { C, S, go, set, tips, read } = world(t);
  set({ forgeAfterMove: S });
  const w = await go();
  assert.deepEqual([w.code, w.state, asked(w, 'hook'), tips()], [4, 'not-on-forge', 0, [C, S]]);
  assert.match(w.why, new RegExp(`this device is at ${C}, and on the forge it is at ${S}.*ask the steward`));
  assert.doesNotMatch(w.err, /pushing/);
  assert.match(w.lane, /^kept until /);
  assert.equal(read().lease.holder, 'me');
});

test('a worktree that could not push the candidate through the hook stops it before the move', async t => {
  const { A, tree, dir, root, go, tips, read } = world(t);
  const stops = async (why, args) => {
    const w = await go({ args });
    assert.deepEqual([w.code, w.state, w.lane, asked(w, 'epr')], [3, 'stopped', 'released', 0]);
    assert.match(w.why, why);
  };
  writeFileSync(join(tree, 'new'), '');
  await stops(/not clean: .*new/);
  git(['clean', '-fq'], { cwd: tree });
  chmodSync(join(tree, '.husky/_/pre-push'), 0o644);
  await stops(/would run no gate/);
  git(['checkout', '-q', A], { cwd: tree });
  await stops(/not at the candidate/);
  git(['clone', '-q', '--template=', root, join(dir, 'other')], { cwd: dir });
  await stops(/not one of this repository/, { worktree: join(dir, 'other') });
  await stops(/not one of this repository/, { worktree: join(dir, 'absent') });
  assert.deepEqual([tips(), read().lease], [[A, A], null]);
});

test('a worktree that has dev checked out is named before the lane is asked for', async t => {
  const { A, dir, root, go, tips } = world(t);
  const open = join(dir, 'open here');
  git(['worktree', 'add', '-q', open, 'dev'], { cwd: root });
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane, asked(w, 'berth claim'), asked(w, 'epr'), tips()], [3, 'stopped', 'not asked for', 0, 0, [A, A]]);
  assert.match(w.why, /dev checked out: .*\/open here$/);
});

test('a move that was refused, or that broke before it began, gives the lane back', async t => {
  const { A, go, set, tips, read } = world(t);
  for (const [move, why] of [['refused', /switched-off; epr names: the mode is not on$/], ['halted', /landing-halted; epr names: a stop on peer landing stands/], ['broken', /no such grant/]]) {
    set({ move });
    const w = await go();
    assert.deepEqual([w.code, w.state, w.lane, asked(w, 'hook'), tips(), read().lease], [3, 'stopped', 'released', 0, [A, A], null]);
    assert.match(w.why, why);
  }
});

test('a move whose end is not known is not followed by a push, and the lane stays', async t => {
  const { A, go, set, tips, read } = world(t);
  for (const move of ['unknown', 'killed']) {
    set({ move });
    const w = await go();
    assert.deepEqual([w.code, w.state, asked(w, 'hook'), tips(), read().lease.holder], [4, 'unknown', 0, [A, A], 'me']);
    assert.match(w.why, /dev here was still at the predecessor just now.*the same command again/);
    assert.match(w.lane, /^kept until /);
  }
});

test('a push that fails after the move leaves the lane and names both tips, and a second run finishes it', async t => {
  const { A, C, tree, go, hook, tips, read } = world(t);
  hook('echo "[pre-push] REFUSED: red" >&2; exit 1');
  const w = await go();
  assert.deepEqual([w.code, w.state, w.local, w.forge, asked(w, 'berth release'), read().lease.holder], [4, 'not-on-forge', C, A, 0, 'me']);
  assert.match(w.why, new RegExp(`did not go through.*this device is at ${C}, and on the forge it is at ${A}. The same command again finishes the landing. dev was not moved back`));
  assert.match(w.lane, /^kept until /);
  // A second run that stops early gives nothing back either: dev is still ahead here.
  writeFileSync(join(tree, 'new'), '');
  const early = await go();
  assert.deepEqual([early.code, early.state, asked(early, 'berth release'), read().lease.holder], [4, 'not-on-forge', 0, 'me']);
  assert.match(early.why, /not clean.*finishes the landing/);
  git(['clean', '-fq'], { cwd: tree });
  hook();
  const again = await go();
  assert.deepEqual([again.code, again.state, again.lane, tips(), read().lease], [0, 'landed', 'released', [C, C], null]);
  assert.match(again.err, /dev here: already-there/);
});

test('a hook that rebases the worktree is told, and it is no success', async t => {
  const { C, S, tree, go, hook, tips } = world(t);
  hook(`unset GIT_DIR; git -C '${tree}' checkout -q ${S}; exit 1`);
  const w = await go();
  assert.deepEqual([w.code, w.state, tips()[0]], [4, 'not-on-forge', C]);
  assert.match(w.why, new RegExp(`rebased the worktree, which is at ${S} now`));
  // Also when the forge has the candidate all the same.
  git(['checkout', '-q', C], { cwd: tree });
  hook(`unset GIT_DIR; git -C '${tree}' checkout -q ${S}`);
  const both = await go();
  assert.deepEqual([both.code, both.state, tips()], [4, 'unknown', [C, C]]);
  assert.match(both.why, new RegExp(`the forge has the candidate, but the hook has rebased the worktree, which is at ${S}`));
});

test('a stop during the push ends all of it, leaves the lane, and a second run finishes', async t => {
  const { A, C, dir, go, hook, tips, read } = world(t);
  const file = join(dir, 'pid');
  // The hook starts its gates in sessions of their own.
  hook(`setsid sh -c 'echo $$ > "${file}"; exec sleep 60' & wait`);
  let gate;
  const w = await go({ during: async child => { await until(() => existsSync(file) && readFileSync(file, 'utf8').trim()); gate = Number(readFileSync(file, 'utf8')); child.kill('SIGTERM'); } });
  assert.deepEqual([w.code, w.state, tips(), read().lease.holder], [4, 'not-on-forge', [C, A], 'me']);
  assert.match(w.why, /ended by SIGTERM/);
  await until(() => [undefined, 'Z'].includes(readStat(gate)?.state));
  hook();
  assert.deepEqual([(await go()).state, tips(), read().lease], ['landed', [C, C], null]);
});

test('a move that runs is waited for after a stop, and is not followed by a push', async t => {
  const { A, C, dir, go, set, tips, read } = world(t);
  const slow = join(dir, 'moving');
  set({ slow });
  const w = await go({ during: async child => { await until(() => existsSync(slow)); child.kill('SIGHUP'); } });
  assert.deepEqual([w.code, w.state, asked(w, 'hook'), tips(), read().lease.holder], [4, 'not-on-forge', 0, [C, A], 'me']);
  assert.match(w.why, /Ended by SIGHUP before the push/);
});

test('after a stop between the move and the push epr is asked nothing more', async t => {
  const { A, C, dir, go, set, tips } = world(t);
  const slowClaim = join(dir, 'claiming');
  set({ slowClaim });
  const w = await go({ during: async child => { await until(() => existsSync(slowClaim)); child.kill('SIGINT'); } });
  assert.deepEqual([w.code, w.state, asked(w, 'epr flow landing stands'), asked(w, 'hook'), tips()], [4, 'not-on-forge', 0, 0, [C, A]]);
  assert.match(w.why, /Ended by SIGINT before the push/);
});

test('a stop while epr still judges ends it and its checks at once, and dev does not move', async t => {
  for (const signal of ['SIGTERM', 'SIGQUIT']) {
    const { A, dir, go, set, tips, read } = world(t);
    const judging = join(dir, 'judging');
    set({ judging });
    const w = await go({ during: async child => { await until(() => existsSync(judging)); child.kill(signal); } });
    assert.deepEqual([w.code, w.state, w.lane, tips(), read().lease], [3, 'stopped', 'released', [A, A], null], w.err);
    assert.match(w.why, new RegExp(`^Ended by ${signal}; epr was ended by SIGTERM before the move`));
    const checks = Number(readFileSync(`${judging}.checks`, 'utf8'));
    await until(() => [undefined, 'Z'].includes(readStat(checks)?.state));
  }
});

test('a lane that is lost while epr judges or moves ends the landing there', async t => {
  const env = { BERTH_PREPUSH_TTL_S: '1' };
  const other = { holder: 'you', claimed_at: 5 };
  const early = world(t);
  const judging = join(early.dir, 'judging');
  early.set({ judging });
  const w = await early.go({ env, during: async () => { await until(() => existsSync(judging)); early.set({ lease: other }); } });
  assert.deepEqual([w.code, w.state, early.tips(), early.read().lease], [3, 'stopped', [early.A, early.A], other], w.err);
  assert.match(w.why, /^The lane was lost: .*held by you/);
  const late = world(t);
  const slow = join(late.dir, 'moving');
  late.set({ slow });
  const moved = await late.go({ env, during: async () => { await until(() => existsSync(slow)); late.set({ lease: other }); } });
  assert.deepEqual([moved.code, moved.state, asked(moved, 'hook'), late.tips(), late.read().lease], [4, 'not-on-forge', 0, [late.C, late.A], other], moved.err);
  assert.match(moved.why, /^The lane was lost: .*held by you.* before the push/);
});

test('a lane that is lost before the push is due is seen without a renewal', async t => {
  const { A, C, dir, go, set, tips } = world(t);
  const slow = join(dir, 'moving');
  set({ slow });
  const w = await go({ during: async () => { await until(() => existsSync(slow)); set({ lease: { holder: 'you', claimed_at: 5 } }); } });
  assert.deepEqual([w.code, w.state, asked(w, 'hook'), tips()], [4, 'not-on-forge', 0, [C, A]]);
  assert.match(w.why, /Nothing was pushed: the lane is not held any more: .*held by you/);
});

test('a second run of the same session leaves the lane of the first alone', async t => {
  const { C, S, dir, go, hook, read, tips } = world(t);
  const [began, goOn] = ['began', 'go on'].map(name => join(dir, name));
  hook(`berth claim dev-integration; : > '${began}'; while [ ! -e '${goOn}' ]; do sleep 0.05; done`);
  let second, between;
  const first = await go({ during: async () => {
    await until(() => existsSync(began));
    second = await go({ args: { candidate: S } });
    between = read().lease;
    writeFileSync(goOn, '');
  } });
  assert.deepEqual([second.code, second.state, second.lane, asked(second, 'berth claim'), asked(second, 'berth release')], [3, 'stopped', 'not asked for', 0, 0]);
  assert.match(second.why, /another landing-dev of this session runs now/);
  assert.equal(between.note, `landing-dev ${C}`);
  assert.deepEqual([first.state, first.lane, tips(), read().lease], ['landed', 'released', [C, C], null]);
});

test('a move that was done and then cut off by a signal is not followed by a push, and a second run finishes', async t => {
  for (const [exit, stoppedBy] of [[129, 'SIGHUP'], [130, 'SIGINT'], [131, 'SIGQUIT'], [143, 'SIGTERM'], [143, null]]) {
    const { A, C, go, set, tips, read } = world(t);
    set({ exit, stoppedBy });
    // The second time the move answers `already-there`, with the same signal.
    for (const outcome of ['moved', 'already-there']) {
      const w = await go();
      assert.deepEqual([w.code, w.state, w.local, w.forge, asked(w, 'hook'), read().lease.holder, tips()], [4, 'not-on-forge', C, A, 0, 'me', [C, A]], outcome);
      assert.match(w.why, new RegExp(`ended by ${stoppedBy ?? 'a signal'}.*The same command again finishes`));
      assert.match(w.lane, /^kept until /);
    }
    set({ exit: 0, stoppedBy: null });
    assert.deepEqual([(await go()).state, tips(), read().lease], ['landed', [C, C], null]);
  }
});

test('a cut-off move is not believed when dev is elsewhere, nor one that ends badly for no said reason', async t => {
  const { A, C, go, set, tips, read } = world(t);
  set({ exit: 143, stoppedBy: 'SIGTERM', takenBack: true });
  const w = await go();
  assert.deepEqual([w.code, w.state, asked(w, 'hook'), tips(), read().lease.holder], [4, 'unknown', 0, [A, A], 'me']);
  assert.match(w.why, /not at the candidate/);
  set({ exit: 1, stoppedBy: null, takenBack: false });
  const bad = await go();
  assert.deepEqual([bad.code, bad.state, asked(bad, 'hook'), tips(), read().lease.holder], [4, 'unknown', 0, [C, A], 'me']);
});

test('the lane is renewed while the push runs', async t => {
  const { go, hook } = world(t);
  hook('sleep 2');
  const w = await go({ env: { BERTH_PREPUSH_TTL_S: '1' } });
  assert.equal(w.state, 'landed');
  assert.ok(asked({ log: w.log.slice(w.log.findIndex(entry => entry.startsWith('hook'))) }, 'berth claim') >= 2, w.log.join('\n'));
});

test('a push that the hook said nothing about is on the forge and is not called landed', async t => {
  const { C, go, hook, tips } = world(t);
  hook('', '');
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane, tips()], [4, 'ungated', 'released', [C, C]]);
});

test('a stop that stands when the push is due holds every run back, until it is lifted', async t => {
  const { A, C, go, set, tips, read } = world(t);
  set({ halted: true });
  // The second time the move answers `already-there`, and has not asked about stops.
  for (const outcome of ['moved', 'already-there']) {
    const w = await go();
    assert.deepEqual([w.code, w.state, asked(w, 'epr flow landing stands'), asked(w, 'hook'), tips(), read().lease.holder], [4, 'not-on-forge', 1, 0, [C, A], 'me'], outcome);
    assert.match(w.why, /nothing was pushed: landing-halted; epr names: a stop on peer landing stands: bafyS on did:key:zS: red\. dev on this device.*A person lifts the stop, and then the same command again/);
    assert.match(w.err, new RegExp(`dev here: ${outcome}`));
  }
  set({ halted: false });
  assert.deepEqual([(await go()).state, tips(), read().lease], ['landed', [C, C], null]);
});

test('only a clear yes lets the push out', async t => {
  const { A, C, go, set, tips } = world(t);
  const no = (reason, why = []) => JSON.stringify({ stands: false, reason, why });
  for (const [stands, why] of [
    [[1, no('grant-ended', ['a grant-end names the grant'])], /grant-ended; epr names: a grant-end names the grant.*ask the steward/],
    [[0, no('grant-ended')], /nothing was pushed: grant-ended\. /],
    [[1, '{"stands":true}'], /did not say whether/],
    [[0, '{"stands":"true"}'], /did not say whether/],
    [[0, '{}'], /did not say whether/],
    [[0, 'null'], /did not say whether/],
    [[0, ''], /did not say whether.*no answer/],
    [[2, '', 'epr flow landing: unknown verb stands\n'], /did not say whether.*unknown verb stands.*When epr can answer/],
  ]) {
    set({ stands });
    const w = await go();
    assert.deepEqual([w.code, w.state, asked(w, 'hook'), tips()], [4, 'not-on-forge', 0, [C, A]], stands[1]);
    assert.match(w.why, why);
  }
});

test('dev that has left the candidate again is named where it is, and nothing is pushed', async t => {
  for (const when of [{ takenBack: true }, { takenBackLater: true }]) {
    const { A, go, set, tips } = world(t);
    set(when);
    const w = await go();
    assert.deepEqual([w.code, w.state, asked(w, 'hook'), tips()], [4, 'unknown', 0, [A, A]]);
    assert.match(w.why, new RegExp(`The move was done, but dev here is not at the candidate: it is at ${A}`));
  }
});

test('a stop that comes while the hook runs ends the push', async t => {
  for (const [env, line] of [[{}, 'echo "[pre-push] Phase L: claiming dev-integration (ttl 600s)"'], [{ LANDING_DEV_ASK_S: '0.2' }, '']]) {
    const { A, C, dir, go, hook, set, tips, read } = world(t);
    const [began, goOn] = ['began', 'go on'].map(name => join(dir, name));
    hook(`: > '${began}'; while [ ! -e '${goOn}' ]; do sleep 0.05; done; ${line}\nexec sleep 20`);
    const w = await go({ env, during: async () => { await until(() => existsSync(began)); set({ halted: true }); writeFileSync(goOn, ''); } });
    assert.deepEqual([w.code, w.state, tips(), read().lease.holder], [4, 'not-on-forge', [C, A], 'me'], w.err);
    assert.match(w.why, /so the push was ended: landing-halted.*A person lifts the stop/);
  }
});

test('a stop that is heard when the commit is out is told, and a push that stands is let through', async t => {
  const { C, forge, go, hook, set, tips } = world(t);
  // The commit gets there by another way while the hook waits.
  hook(`(unset GIT_DIR; git push -q --no-verify '${forge}' ${C}:${DEV}); echo '[pre-push] Phase L: claiming'; exec sleep 20`);
  set({ standsOnce: true });
  const w = await go();
  assert.deepEqual([w.code, w.state, tips()], [0, 'already-there', [C, C]], w.err);
  assert.match(w.why, /had gone out already when this was heard: .*landing-halted/);
  const other = world(t);
  other.hook('echo "[pre-push] Phase L: claiming"; sleep 1');
  const good = await other.go({ env: { LANDING_DEV_ASK_S: '0.2' } });
  assert.deepEqual([good.code, good.state, good.why], [0, 'landed', undefined], good.err);
  assert.ok(asked(good, 'epr flow landing stands') >= 3);
});

test('a question that epr cannot answer for a moment is asked again', async t => {
  const { C, go, set, tips } = world(t);
  set({ unsure: 1 });
  const w = await go();
  assert.deepEqual([w.state, asked(w, 'epr flow landing stands'), tips()], ['landed', 2, [C, C]], w.why);
});

test('a move that let go of the log early is not pushed, and its warning is told', async t => {
  const { A, C, go, set, tips } = world(t);
  set({ unlocked: true });
  for (const outcome of ['moved', 'already-there']) {
    const w = await go();
    assert.deepEqual([w.code, w.state, asked(w, 'hook'), tips()], [4, 'not-on-forge', 0, [C, A]], outcome);
    assert.match(w.why, /the flow log was let go early.*Ask the steward/);
    assert.match(w.err, new RegExp(`dev here: ${outcome}: the flow log was let go early`));
  }
});

test('a move that is not recorded here is not pushed, and the same command records it and finishes', async t => {
  const { A, C, go, set, tips } = world(t);
  set({ unrecorded: true });
  const w = await go();
  assert.deepEqual([w.code, w.state, asked(w, 'epr flow landing stands'), asked(w, 'hook'), tips()], [4, 'not-on-forge', 0, 0, [C, A]]);
  assert.match(w.why, /NOT RECORDED here: disk full.*The same command again records the landing/);
  const still = await go();
  assert.deepEqual([still.state, asked(still, 'epr flow landing stands'), asked(still, 'hook')], ['not-on-forge', 1, 0]);
  assert.match(still.why, /not-recorded.*The same command again records the landing/);
  set({ unrecorded: false });
  assert.deepEqual([(await go()).state, tips()], ['landed', [C, C]]);
});

test('a run that was killed in the push leaves a lane that the next run gives back, unless the session had it before', async t => {
  for (const before of [null, { holder: 'me', note: 'by hand', claimed_at: 5 }, { holder: 'me', note: null, claimed_at: 5 }]) {
    const { C, dir, go, hook, set, read, tips } = world(t);
    set({ lease: before });
    const file = join(dir, 'pid');
    // As the real hook does, this one renews the lease and names no note.
    hook(`berth claim dev-integration --class verify --ttl 600 --offline-ok; echo $$ > '${file}'; exec sleep 60`);
    let pushing;
    await go({ during: async child => { await until(() => existsSync(file) && readFileSync(file, 'utf8').trim()); pushing = Number(readFileSync(file, 'utf8')); child.kill('SIGKILL'); } });
    process.kill(pushing, 'SIGKILL');
    await until(() => [undefined, 'Z'].includes(readStat(pushing)?.state));
    assert.equal(read().lease.holder, 'me');
    hook();
    const w = await go();
    assert.deepEqual([w.state, w.lane, read().lease, tips()], ['landed', before ? 'held before, and kept' : 'released', before, [C, C]]);
  }
});

const HELD = 'echo "[pre-push] Phase L: dev-integration claimed by this session already (renewed); it stays held after the push"';
test('a push whose session holds the lane leaves the line that the hook leaves for the others', async t => {
  const { A, C, root, forge, go, hook, set } = world(t);
  const log = join(root, '.git/landing/settle.log');
  const last = () => readFileSync(log, 'utf8').split('\n').at(-2);
  const line = said => new RegExp(`^\\d{4}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\dZ settle ${C} ${said}$`);
  hook(`${HELD}; exit 1`);
  await go();
  assert.match(last(), line(`did-not-land dev=${A.slice(0, 12)} tool=brit held=\\d+s released=kept`));
  hook(HELD);
  assert.equal((await go()).state, 'landed');
  assert.match(last(), line(`landed dev=${C.slice(0, 12)} tool=brit held=\\d+s released=ok`));
  const lines = readFileSync(log, 'utf8');
  assert.deepEqual(settlements(lines).map(({ commit, tool }) => [commit, tool]), [[C, 'brit']], 'and its reader finds it');
  // Nothing was pushed, so nothing is told.
  assert.equal((await go()).state, 'already-there');
  assert.equal(readFileSync(log, 'utf8'), lines);
  // A lane that stays with the session is not called released.
  git(['update-ref', DEV, A], { cwd: forge });
  set({ lease: { holder: 'me', note: 'by hand', claimed_at: 5 } });
  assert.equal((await go()).state, 'landed');
  assert.match(last(), line('landed .* released=kept'));
});

test('no line is left where the hook leaves its own or said nothing, and a line that cannot be written changes no answer', async t => {
  for (const said of [['echo "[pre-push] Phase L: dev-integration claimed in 1s by pre-push-1 for me (ttl 600s)"'], ['', '']]) {
    const { root, go, hook } = world(t);
    hook(...said);
    await go();
    assert.equal(existsSync(join(root, '.git/landing')), false);
  }
  const { root, forge, go, hook } = world(t);
  hook(`rm -rf '${forge}'; ${HELD}`);
  const w = await go();
  assert.deepEqual([w.code, w.state, w.forge], [4, 'not-on-forge', null]);
  assert.match(readFileSync(join(root, '.git/landing/settle.log'), 'utf8'), / unconfirmed dev= tool=brit reason=remote-unreadable held=\d+s released=kept\n$/);
  const other = world(t);
  writeFileSync(join(other.root, '.git/landing'), '');
  other.hook(HELD);
  const done = await other.go();
  assert.deepEqual([done.code, done.state, done.lane], [0, 'landed', 'released']);
  assert.match(done.err, /no line was written to settle\.log/);
});

test('no remote but origin is taken, though it is the same forge', async t => {
  const { A, C, root, forge, go, tips } = world(t);
  git(['remote', 'add', 'other', forge], { cwd: root });
  for (const remote of ['other', forge, 'Origin']) {
    const w = await go({ args: { remote } });
    assert.deepEqual([w.code, w.state, w.log, tips()], [3, 'stopped', [], [A, A]]);
    assert.match(w.why, /the remote must be origin/);
  }
  assert.equal((await go()).forge, C);
});

test('names that mean nothing are refused before the lane is asked for', async t => {
  const { A, go } = world(t);
  for (const args of [{ candidate: 'abc' }, { candidate: A }, { remote: '' }, { other: 'x' }]) {
    const w = await go({ args });
    assert.deepEqual([w.code, w.state, w.log], [3, 'stopped', []]);
  }
});
