// Every repository here is a throwaway one: a device with a second worktree, and a bare forge. `berth`,
// `epr` and the hook are small stand-ins that write down when they were asked. brit is the device's own.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs, { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { syncBuiltinESMExports } from 'node:module';
import { dirname, join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { test } from 'node:test';
import { readStat, snapshot } from './gate-stop.mjs';
import { forgeRef, heldRef } from './landing-candidate.mjs';
import { ownPrograms, scratchDir, scratchRepo } from './landing-fixture.mjs';
import { settlements } from './sprint-delivery.mjs';
import { git, gitEnv } from './suite-inventory.mjs';
import { endAll, start, treeOf } from './landing-dev.mjs';

const DEV = 'refs/heads/dev';
const HELD = 'echo "[pre-push] Phase L: dev-integration claimed by this session already (renewed); it stays held after the push"';

/**
 * Changes the state file by what `how` answers for the state as it is then, or not at all for no answer. The test and
 * its stand-ins write it from several processes: reading and writing are one step, or one would undo the other's change.
 */
function change(file, how) {
  const [own, lock] = [`${file}.${process.pid}`, `${file}.lock`];
  fs.writeFileSync(own, String(process.pid));
  for (const end = Date.now() + 60_000; ;) {
    try { fs.linkSync(own, lock); break; } catch (error) { if (error.code !== 'EEXIST') throw error; }
    // A stand-in that was ended while it held the lock leaves it, and then this test fails. Nobody takes a lock away:
    // between seeing that its owner has gone and removing it, another one can have it.
    if (Date.now() > end) throw new Error(`the state file stays locked: ${lock}`);
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 5);
  }
  try {
    const state = fs.existsSync(file) ? JSON.parse(fs.readFileSync(file, 'utf8')) : {};
    const changes = how(state);
    // By a new name, because the programs read it at any time.
    if (changes) { fs.writeFileSync(`${own}.new`, JSON.stringify({ ...state, ...changes })); fs.renameSync(`${own}.new`, file); }
  } finally { fs.rmSync(lock, { force: true }); fs.rmSync(own, { force: true }); }
}
/** One lease in a file, with berth's own words. `plan.berth` lists answers that come before the ordinary ones. */
const BERTH = `
const [verb, ...args] = process.argv.slice(2);
const now = Date.now() / 1000;
let lease = state.lease;
const end = (code, text) => { if (text) (code && !text.startsWith('{') ? process.stderr : process.stdout).write(text + '\\n'); process.exit(code); };
if (verb === 'capabilities' && state.broken) { process.stdout.write('verbs: claim claim-expect who\\n'); end(1, 'berth: it broke'); }
if (verb === 'capabilities') end(0, 'holder_kinds: grant session\\nverbs: claim ' + (state.old ? '' : 'claim-expect ') + 'who');
if (verb === 'session-show') { log('berth show'); if (state.slowShow) { save({ slowShow: 0 }); Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, state.slowShow); } if (state.blind) end(1, 'berth: the store did not answer'); end(state.fails ?? 0, JSON.stringify({ mooring: { session: state.forge }, leases: lease?.holder === 'me' ? { 'dev-integration': lease } : {} })); }
if (verb === 'release') {
  if (state.vanished) { log('berth release'); end(0, 'dev-integration: was not held by me'); }
  if (state.keeps) { log('berth release'); end(1, 'berth: the store did not answer'); }
  if (state.releaseRemoves) fs.rmSync(state.releaseRemoves, { recursive: true });
  log('berth release');
  let mine;
  change(file, ({ lease }) => { mine = lease?.holder === 'me' && lease.claimed_at === Number(args[args.indexOf('--expected-claimed-at') + 1]); return mine && { lease: null }; });
  end(0, 'dev-integration: ' + (mine ? 'released' : 'was not held') + ' by me');
}
if (args.includes('--check')) { log('berth check'); if (state.slowCheck && process.cwd().endsWith('/tree')) { const wait = state.slowCheck; save({ slowCheck: state.slowAgain ?? 0, slowAgain: 0 }); Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, wait); } if (state.checks?.length) { const [one, ...more] = state.checks; save({ checks: more }); end(...one); } if (state.jump === 'check') fs.writeFileSync(state.jumped, ''); end(state.silent ? 1 : 0, 'dev-integration: WAITING'); }
log('berth claim');
if (state.stood) require('node:child_process').execFileSync('git', ['update-ref', 'refs/heads/dev', state.stood]);
// Another process of the same session claims it by hand just before this claim, or just before a later one.
// A forced takeover belongs inside this claim, before --expect. A second
// writer racing save() could otherwise have its replacement overwritten.
const phase = state.judging || state.slow;
if (state.slip && (!phase || fs.existsSync(phase))) {
  if (state.slipAfter) save({ slipAfter: state.slipAfter - 1 });
  else { lease = state.slip; save({ slip: null, lease }); }
}
const unexpected = lease => {
  if (!args.includes('--expect')) return null;
  const want = args[args.indexOf('--expect') + 1];
  const live = lease?.holder === 'me' && (lease.ttl_s == null || lease.since + lease.ttl_s > now) ? lease.claimed_at : null;
  return (want === 'none' ? live !== null : Number(want) !== live) ? 'dev-integration: REFUSED — not the expected claim: expected ' + want + ', this session holds ' + (live ?? 'none') + '; nothing was changed' : null;
};
if (unexpected(lease)) end(3, unexpected(lease));
if (lease && state.back === lease.claimed_at) end(3, 'dev-integration: REFUSED — unconfirmed — override on the record; did:key:z is back, and only a new claim could withdraw it: the expected claim is kept as it is');
// A silent device is back: berth gives the lease back and claims it anew by itself.
if (state.anew) { lease = { ...lease, claimed_at: state.anew }; save({ anew: null, lease }); end(0, 'dev-integration: claimed by me claimed_at=' + lease.claimed_at); }
if (state.fencedOnce) { save({ fencedOnce: 0, slowShow: 6000, ...(state.fencedGone ? { lease: null } : {}) }); end(3, 'dev-integration: REFUSED — ' + (state.fencedAs ?? 'self-demoted: no head from did:key:z within 570s')); }
if (state.loses) { save({ loses: 0, lease: null }); end(3, 'dev-integration: REFUSED — held by did:key:z/you since T'); }
if (state.deaf) { fs.writeFileSync(state.deaf, String(process.pid)); process.on('SIGTERM', () => {}); setInterval(() => {}, 1000); return; }
if (state.stall) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, state.stall);
if (state.failing) { save({ failing: state.failing - 1 }); end(state.failingAs[0], state.failingAs[1]); }
if (lease && state.fenced === lease.claimed_at) end(3, 'dev-integration: REFUSED — self-demoted: no head from did:key:z within 570s');
if (state.slowClaim && state.recorded) { fs.writeFileSync(state.slowClaim, ''); Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1000); }
// The lease can have changed since this program began.
let no, mine;
change(file, state => {
  lease = state.lease;
  no = unexpected(lease) ?? (lease && lease.holder !== 'me' ? 'dev-integration: REFUSED — held by ' + lease.holder + ' since T' : null);
  if (no) return null;
  const note = args.includes('--note') ? args[args.indexOf('--note') + 1] : lease?.note ?? null;
  mine = { holder: 'me', note, claimed_at: lease?.claimed_at ?? Math.round(now * 1000) / 1000, since: now, ttl_s: 600 };
  return { lease: mine };
});
if (no) end(3, no);
// The lease is written, and the answer comes late. The claim after that one can stall.
if (state.late) { const wait = state.late; save({ late: 0, lateAt: now * 1000, stall: state.stallNext ?? 0 }); Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, wait); }
if (state.silent) end(3, 'dev-integration: REFUSED — unconfirmed: did:key:z last seen 9m ago — override on the record\\n  override_at_ms= claimed_at=' + mine.claimed_at);
if (state.jump === 'claim') fs.writeFileSync(state.jumped, '');
// Berth takes this word from what it had seen before the lease was written.
end(0, 'dev-integration: ' + (lease && !state.slipped ? 'renewed' : 'claimed') + ' by me (session from envelope) claimed_at=' + mine.claimed_at);
`;
/**
 * Moves dev as the real one does, or does what \`state.move\` says instead. It writes the file \`state.judging\`
 * and takes its time over the checks, and the file \`state.slow\` over the move: only then it holds SIGTERM. \`stands\` answers from what was
 * recorded and from \`state.halted\`, or gives the exit and the texts in \`state.stands\`.
 * \`forge-tip\` reads the forge, unless \`state.away\` says that it gives no answer, and is logged as \`tip\`.
 */
const EPR = `
const { execFileSync } = require('node:child_process');
const value = name => process.argv[process.argv.indexOf('--' + name) + 1];
const git = (...args) => execFileSync('git', args, { cwd: value('root'), encoding: 'utf8' }).trim();
const without = process.argv.includes('--forge-away');
log(process.argv[4] === 'forge-tip' ? 'tip' : process.argv.slice(2, 5).join(' ').replace(/^/, 'epr ') + (without ? ' --forge-away' : ''));
const end = (code, answer) => { process.stdout.write(JSON.stringify(answer)); process.exit(code); };
if (process.argv[4] === 'forge-tip') {
  if (state.tip) { process.stdout.write(state.tip[1]); process.exit(state.tip[0]); }
  if (state.away) { process.stderr.write('epr flow: the forge gave no answer: no route\\n'); process.exit(2); }
  end(0, { ref: value('ref'), tip: execFileSync('git', ['rev-parse', value('ref')], { cwd: state.forge, encoding: 'utf8' }).trim(), state: 'known' });
}
if (process.argv[4] === 'mode') { const [code, text] = state.mode ?? [0, '{"on":true}']; process.stdout.write(text); process.exit(code); }
if (process.argv[4] === 'stands') {
  if (state.stands) { process.stdout.write(state.stands[1]); process.stderr.write(state.stands[2] ?? ''); process.exit(state.stands[0]); }
  const no = (reason, why) => end(1, { stands: false, reason, why: [why] });
  if (state.slowStands) Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, state.slowStands);
  if (state.leaseAfter !== undefined && state.halfway) save({ lease: state.leaseAfter });
  if (state.takenBackLast) save({ stood: value('predecessor') });
  if (state.laneTakenLater) save({ lease: { holder: 'you', claimed_at: 5 } });
  if (state.takenBackLater) git('update-ref', value('ref'), value('predecessor'));
  if (state.standsOnce) { if (state.standsOnce === 'not now') no('landing-halted', 'a stop'); save({ standsOnce: 'not now' }); }
  if (state.unsure) { save({ unsure: state.unsure - 1 }); no(state.unsureOf, 'a head is being read'); }
  if (state.halted) no('landing-halted', 'a stop on peer landing stands: bafyS on did:key:zS: red');
  if (!state.recorded) no('not-recorded', 'this device has no record that it accepted this landing');
  if (git('rev-parse', value('ref')) !== value('candidate')) no('ref-moved', 'refs/heads/dev is at another commit');
  end(0, { stands: true });
}
if (state.moveUnsure) { save({ moveUnsure: state.moveUnsure - 1 }); end(1, { outcome: 'refused', reason: state.moveUnsureOf ?? 'halt-view-unknown', why: ['a head is being read'] }); }
if (without && !state.away) end(1, { outcome: 'refused', reason: 'baseline', why: ['the forge answers: its refs/heads/dev is at a commit'] });
if (state.move === 'baseline') end(1, { outcome: 'refused', reason: 'baseline', why: ['another landing on refs/heads/dev is on record'] });
if (state.move === 'refused') end(1, { outcome: 'refused', reason: 'switched-off', why: ['the mode is not on'] });
if (state.move === 'unknown') end(4, { outcome: 'move-unknown', reason: 'move-unknown', why: ['Git said nothing'] });
if (state.move === 'halted') end(1, { outcome: 'refused', reason: 'landing-halted', why: ['a stop on peer landing stands: bafyS on did:key:zS: red'] });
if (state.move === 'broken') { process.stderr.write('epr flow: no such grant\\n'); process.exit(2); }
if (state.move === 'killed') process.kill(process.pid, 'SIGKILL');
const there = git('rev-parse', value('ref')) === value('candidate');
// Hold the requested phase until the lander sees the lost claim. A move
// already in progress can still finish after SIGTERM. A judge must stop.
if (state.slip && (state.judging || state.slow)) {
  if (state.slow) process.once('SIGTERM', finishMove);
  fs.writeFileSync(state.judging || state.slow, '');
  setTimeout(() => end(1, { outcome: 'refused', why: ['no stop after takeover'] }), 20000);
  return;
}
const takeTime = file => { fs.writeFileSync(file, ''); Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1500); };
if (state.judging) {
  const checks = require('node:child_process').spawn('sleep', ['60'], { stdio: 'ignore' });
  fs.writeFileSync(state.judging + '.checks', String(checks.pid));
  takeTime(state.judging);
}
if (state.slow) { process.on('SIGTERM', () => {}); takeTime(state.slow); }
finishMove();
function finishMove() {
  if (!there) git('update-ref', value('ref'), value('candidate'), value('predecessor'));
  if (state.forgeAfterMove) execFileSync('git', ['update-ref', value('ref'), state.forgeAfterMove], { cwd: state.forge });
  const outcome = there ? 'already-there' : 'moved';
  const recorded = state.unrecorded || state.recorded ? null : 'bafyR';
  if (recorded) save({ recorded: true });
  if (state.takenOn) git('update-ref', value('ref'), state.takenOn);
  if (state.takenBack) git('update-ref', value('ref'), value('predecessor'));
  const why = [state.unrecorded && 'the landing is NOT RECORDED here: disk full', state.unlocked && 'the flow log was let go early', without && 'the forge was asked and gave no answer: no route'].filter(Boolean);
  end(state.exit ?? 0, { outcome, recorded, why, ...(state.unlocked && { unlocked: true }), ...(state.stoppedBy && { stoppedBy: state.stoppedBy }) });
}
`;

/** A is dev everywhere. C follows B on it, is published for this device, and is checked out in \`tree\`. */
function world(t) {
  const dir = scratchDir(t);
  const [root, tree, forge, bin, log, file] = ['root', 'tree', 'forge.git', 'bin', 'log', 'state.json'].map(name => join(dir, name));
  for (const made of [root, bin]) mkdirSync(made);
  const repo = scratchRepo(root);
  const A = repo.commit(null, { a: '1', '.gitignore': '.husky/_\n', ...ownPrograms() });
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
  const set = changes => change(file, () => changes);
  set({ forge });
  writeFileSync(log, '');
  const program = (path, text) => { writeFileSync(path, text); chmodSync(path, 0o755); };
  const common = `#!${process.execPath}\nconst fs = require('node:fs');\nconst file = '${file}';\nconst state = JSON.parse(fs.readFileSync(file, 'utf8'));\n`
    + `${change}\nconst save = changes => change(file, () => changes);\nconst log = text => fs.appendFileSync('${log}', text + '\\n');\n`;
  program(join(bin, 'berth'), common + BERTH);
  program(join(bin, 'epr'), common + EPR);
  const hook = (body = '', line = '[pre-push] a check') => {
    mkdirSync(join(tree, '.husky/_'), { recursive: true });
    program(join(tree, '.husky/_/pre-push'), `#!/bin/bash\nread -r _ sent to _\necho "hook $sent $to" >> '${log}'\necho '${line}'\n${body}\n`);
  };
  hook();

  /** Starts the program as a person does. `during(child)` runs beside it. */
  const go = async ({ args = {}, env = {}, during, program: file = resolve(import.meta.dirname, 'landing-dev.mjs') } = {}) => {
    writeFileSync(log, '');
    const given = { root, worktree: tree, remote: 'origin', lander: 'did:key:zL', grant: 'bafyG', predecessor: A, candidate: C, ...args };
    const child = spawn(process.execPath, [file, ...Object.entries(given).flatMap(([name, value]) => [`--${name}`, value])], {
      // No bin store there, so the epr that is asked is the one on this PATH.
      env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, EPR_STORE: join(dir, 'none'), EPR_BIN: '', XDG_CONFIG_HOME: join(dir, 'config'), HUSKY: '0', ...env }, stdio: ['ignore', 'pipe', 'pipe'],
    });
    let [out, err] = ['', ''];
    child.stdout.on('data', text => { out += text; });
    child.stderr.on('data', text => { err += text; });
    const ended = new Promise(done => { child.on('close', done); });
    // What waits for a word of a program that has ended would wait in vain.
    const over = ended.then(() => pause(10_000, null, { ref: false })).then(() => { throw new Error(`the program ended while the test still waited: ${out}${err}`); });
    await Promise.race([during?.(child), over]);
    const code = await ended;
    return { code, err, ...(out && JSON.parse(out)), log: readFileSync(log, 'utf8').trim().split('\n').filter(Boolean) };
  };
  const at = where => git(['rev-parse', DEV], { cwd: where }).trim();
  return { A, B, C, S, dir, root, tree, forge, bin, repo, log, hook, go, program, set, read, tips: () => [at(root), at(forge)], file, setForge: oid => git(['update-ref', DEV, oid], { cwd: forge }) };
}
const until = async (what, ms = 60_000) => { for (const end = Date.now() + ms; !what();) { assert.ok(Date.now() < end, 'waited in vain'); await pause(20); } };
/** Starts our own hook as the file does that brit is given. */
const ours = (args, options) => spawn(process.execPath, [resolve(import.meta.dirname, 'landing-push.mjs'), ...args], options);
/** Every program of this checkout, in one of its own. */
const copyOf = dir => {
  for (const [path, text] of Object.entries(ownPrograms())) { mkdirSync(dirname(join(dir, 'own', path)), { recursive: true }); writeFileSync(join(dir, 'own', path), text); }
  return join(dir, 'own/genesis/orchestrator');
};
/** The lease without what each renewal changes. */
const still = lease => { const { since, ttl_s, ...rest } = lease; return rest; };
const asked = (w, name) => w.log.filter(entry => entry.startsWith(name)).length;

test('the lane is taken first and given back last, and the hook sees exactly the candidate', async t => {
  const { C, go, tips, read } = world(t);
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane, w.local, w.forge], [0, 'landed', 'released', C, C], w.err);
  assert.deepEqual(w.log, ['epr flow landing mode', 'tip', 'berth show', 'berth claim', 'berth show', 'berth claim', 'epr flow landing move', 'berth show', 'berth claim', 'epr flow landing stands', `hook ${C} ${DEV}`, 'berth show', 'epr flow landing stands', 'berth check', 'berth show', 'epr flow landing stands', 'berth release', 'tip']);
  assert.deepEqual([tips(), read().lease], [[C, C], null]);
  const again = await go();
  assert.deepEqual([again.code, again.state, again.lane, asked(again, 'epr'), asked(again, 'hook')], [0, 'already-there', 'released', 1, 0]);
});

test('a lane that another holds stops it, and that lease stays', async t => {
  const { A, go, set, read, tips } = world(t);
  const lease = { holder: 'you', claimed_at: 5 };
  set({ lease });
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane], [3, 'stopped', 'not held']);
  assert.match(w.why, /held by you/);
  assert.deepEqual([tips(), read().lease, asked(w, 'epr')], [[A, A], lease, 1]);
});

test('a lane that the session held before stays with it', async t => {
  const { go, set, read, hook } = world(t);
  const lease = { holder: 'me', note: 'by hand', claimed_at: 5 };
  set({ lease });
  hook('exit 1');
  assert.equal((await go()).state, 'not-on-forge');
  hook();
  const w = await go();
  assert.deepEqual([w.state, w.lane, asked(w, 'berth release'), still(read().lease)], ['landed', 'held before, and kept', 0, lease]);
});

test('a lane that was lost and taken again holds the push back, and that lease is neither released nor renewed', async t => {
  const { A, C, go, read, hook, file, tips } = world(t);
  const later = { holder: 'me', note: 'later', claimed_at: 7, since: 4e9, ttl_s: 600 };
  hook(`printf '%s' "$(cat '${file}')" | sed 's/"lease":{[^}]*}/"lease":${JSON.stringify(later)}/' > '${file}.hook'; mv '${file}.hook' '${file}'`);
  const w = await go();
  assert.deepEqual([w.code, w.state, tips(), read().lease, asked({ log: w.log.slice(w.log.findIndex(entry => entry.startsWith('hook'))) }, 'berth claim')], [4, 'not-on-forge', [C, A], later, 0], w.err);
  assert.match(w.why, /Nothing was pushed: the lane was lost and then taken again/);
  assert.match(w.lane, /^not held any more: the lane was lost/);
});

test('a lane that is lost while the hook runs ends the push, and is not claimed again', async t => {
  // The second time it is free, and berth would give it anew.
  for (const lease of [{ holder: 'you', claimed_at: 5 }, null]) {
    const { A, C, dir, go, hook, read, set, tips } = world(t);
    const began = join(dir, 'began');
    hook(`: > '${began}'; exec sleep 60`);
    let lost;
    const w = await go({ env: { BERTH_PREPUSH_TTL_S: '9' }, during: async () => { await until(() => existsSync(began)); set({ lease }); lost = Date.now(); } });
    assert.deepEqual([w.code, w.state, tips(), read().lease], [4, 'not-on-forge', [C, A], lease], w.err);
    assert.match(w.why, /^The lane was lost, so the push was ended: .*(does not hold the lane any more|held by you|this session holds none).*same command again/);
    assert.match(w.lane, /^not held any more/);
    const took = Date.now() - lost;
    assert.ok(took < 20_000, `the push was ended ${took} ms after the lane was lost`);
  }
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
  assert.deepEqual([w.code, w.state, w.forge, w.lane, asked(w, 'epr')], [3, 'stopped', S, 'released', 1]);
  assert.match(w.why, /not at the predecessor/);
  assert.deepEqual([tips(), read().lease], [[A, S], null]);
  assert.equal(w.log.at(-1), 'tip', 'epr hears of it too');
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
    assert.deepEqual([w.code, w.state, w.lane, asked(w, 'epr')], [3, 'stopped', 'released', 1]);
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

test('the mode is asked before the lane, and only a clear yes goes on', async t => {
  const { A, C, repo, go, set, setForge, tips, read } = world(t);
  for (const [mode, why] of [
    [[1, '{"on":false}'], /^switched-off/],
    [[2, ''], /whether landings are switched on could not be read: no answer/],
    [[0, '{"on":"true"}'], /could not be read/],
    [[1, '{"on":true}'], /could not be read/],
    [[0, '{"on":false}'], /could not be read/],
    [[0, 'null'], /could not be read/],
  ]) {
    set({ mode });
    const w = await go();
    assert.deepEqual([w.code, w.state, w.lane, asked(w, 'berth claim'), asked(w, 'epr flow landing move'), asked(w, 'hook'), tips(), read().lease ?? null], [3, 'stopped', 'not asked for', 0, 0, 0, [A, A], null], mode[1]);
    assert.match(w.why, why);
  }
  // An earlier run moved dev here, and landings were switched off before the push.
  repo.run(['update-ref', DEV, C]);
  set({ mode: [1, '{"on":false}'] });
  const w = await go();
  assert.deepEqual([w.code, w.state, asked(w, 'berth claim'), asked(w, 'hook'), tips()], [4, 'not-on-forge', 0, 0, [C, A]]);
  assert.match(w.why, /switched-off.*this device is at .*Landings are switched off. Ask the steward/);
  // And here after it: the landing is done, whatever the mode is now.
  setForge(C);
  for (const mode of [[1, '{"on":false}'], [2, '']]) {
    set({ mode });
    const done = await go();
    assert.deepEqual([done.code, done.state, done.lane, asked(done, 'epr'), asked(done, 'hook'), tips(), read().lease], [0, 'already-there', 'released', 1, 0, [C, C], null], done.err);
  }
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
  hook('echo "[pre-push] REFUSED: the lane is held by you" >&2; exit 1');
  const w = await go();
  assert.deepEqual([w.code, w.state, w.local, w.forge, asked(w, 'berth release'), read().lease.holder], [4, 'not-on-forge', C, A, 0, 'me']);
  assert.match(w.why, new RegExp(`Nothing was pushed: the worktree's hook refused: the lane is held by you.*this device is at ${C}, and on the forge it is at ${A}. The same command again finishes the landing. dev was not moved back`));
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
  const { C, S, tree, forge, go, hook, tips } = world(t);
  hook(`unset GIT_DIR; git -C '${tree}' checkout -q ${S}; exit 1`);
  const w = await go();
  assert.deepEqual([w.code, w.state, tips()[0]], [4, 'not-on-forge', C]);
  assert.match(w.why, new RegExp(`rebased the worktree, which is at ${S} now`));
  // Also when the forge has the candidate all the same.
  git(['checkout', '-q', C], { cwd: tree });
  hook(`unset GIT_DIR; git -C '${tree}' checkout -q ${S}; git push -q --no-verify '${forge}' ${C}:${DEV}`);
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
  const env = { BERTH_PREPUSH_TTL_S: '6' };
  const other = { holder: 'you', claimed_at: 5 };
  const early = world(t);
  const judging = join(early.dir, 'judging');
  early.set({ judging, slip: other });
  const w = await early.go({ env });
  assert.ok(existsSync(judging), w.err || w.why);
  assert.deepEqual([w.code, w.state, early.tips(), early.read().lease], [3, 'stopped', [early.A, early.A], other], w.err);
  assert.match(w.why, /^The lane was lost: .*(does not hold the lane any more|held by you|this session holds none)/);
  const late = world(t);
  const slow = join(late.dir, 'moving');
  late.set({ slow, slip: other });
  const moved = await late.go({ env });
  assert.ok(existsSync(slow), moved.err || moved.why);
  assert.deepEqual([moved.code, moved.state, asked(moved, 'hook'), late.tips(), late.read().lease], [4, 'not-on-forge', 0, [late.C, late.A], other], moved.err);
  assert.match(moved.why, /^The lane was lost: .*(does not hold the lane any more|held by you|this session holds none).* before the push/);
});

test('a lane that is lost before the push is due is seen without a renewal', async t => {
  const { A, C, dir, go, set, tips } = world(t);
  const slow = join(dir, 'moving');
  set({ slow });
  const w = await go({ during: async () => { await until(() => existsSync(slow)); set({ lease: { holder: 'you', claimed_at: 5 } }); } });
  assert.deepEqual([w.code, w.state, asked(w, 'hook'), tips()], [4, 'not-on-forge', 0, [C, A]]);
  assert.match(w.why, /Nothing was pushed: the lane is not held any more: this session does not hold/);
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
  hook('sleep 10');
  const w = await go({ env: { BERTH_PREPUSH_TTL_S: '9' } });
  assert.equal(w.state, 'landed');
  assert.ok(asked({ log: w.log.slice(w.log.findIndex(entry => entry.startsWith('hook'))) }, 'berth claim') >= 2, w.log.join('\n'));
});

test('a push that the hook of the worktree said nothing about does not go out', async t => {
  const { A, C, go, hook, tips } = world(t);
  hook('', 'husky');
  const w = await go();
  assert.deepEqual([w.code, w.state, tips()], [4, 'not-on-forge', [C, A]]);
  assert.match(w.why, /Nothing was pushed: the worktree's hook said nothing.*Find out why/);
});

test('a lane that is lost during the last question holds the push back', async t => {
  for (const leaseAfter of [{ holder: 'you', claimed_at: 5 }, null]) {
    const { A, C, go, set, hook, tips, file } = world(t);
    set({ leaseAfter });
    // From here on the question takes the lane away while it is asked.
    hook(`sed -i 's/^{/{"halfway":true,/' '${file}'`);
    const w = await go();
    assert.deepEqual([w.code, w.state, tips()], [4, 'not-on-forge', [C, A]], w.err);
    assert.match(w.why, /Nothing was pushed: this session does not hold the lane any more/);
  }
});

test('a renewal that fails for a moment does not end the push, and one that fails for a whole lease does', async t => {
  const failingAs = [3, 'dev-integration: REFUSED — unconfirmed: did:key:z did not acknowledge within 20s'];
  for (const [failing, state, code = 3] of [[1, 'landed'], [1000, 'not-on-forge'], [1000, 'not-on-forge', 1]]) {
    const { dir, go, hook, set } = world(t);
    const began = join(dir, 'began');
    hook(`: > '${began}'; sleep ${failing === 1 ? 20 : 60}`);
    const w = await go({ env: { BERTH_PREPUSH_TTL_S: failing === 1 ? '18' : '9' }, during: async () => { await until(() => existsSync(began)); set({ failing, failingAs: code === 3 ? failingAs : [1, 'dev-integration: renewed here, but the fold failed'] }); } });
    assert.equal(w.state, state, w.err);
    if (code === 3) assert.match(w.err, /the lane was not renewed: .*did not acknowledge/);
    if (failing > 1) assert.match(w.why, /^The lane was lost, so the push was ended: the other devices have heard of no renewal/);
  }
});

test('a renewal that berth does not answer does not keep the push going for longer than the lease', async t => {
  const { dir, go, hook, set } = world(t);
  const began = join(dir, 'began');
  hook(`: > '${began}'; sleep 90`);
  let stalled;
  const w = await go({ env: { BERTH_PREPUSH_TTL_S: '9' }, during: async () => { await until(() => existsSync(began)); set({ stall: 60_000 }); stalled = Date.now(); } });
  assert.equal(w.state, 'not-on-forge', w.err);
  assert.match(w.why, /^The lane was lost, so the push was ended: the other devices have heard of no renewal/);
  const took = Date.now() - stalled;
  assert.ok(took < 20_000, `the push was ended ${took} ms after berth went silent`);
});

test('what berth shows of the session does not count when berth itself failed', async t => {
  const { A, go, set, tips } = world(t);
  set({ fails: 1 });
  const w = await go();
  assert.deepEqual([w.state, tips(), asked(w, 'berth claim')], ['stopped', [A, A], 0], w.err);
  assert.match(w.why, /berth finds no session for this process/);
});

test('a lease is as old as the question for it, not as the answer', async t => {
  const first = world(t);
  first.set({ late: 4000 });
  const w = await first.go({ env: { BERTH_PREPUSH_TTL_S: '3' } });
  assert.deepEqual([w.state, first.tips()], ['stopped', [first.A, first.A]], w.err);
  assert.match(w.why, /the lane was not given: the other devices have heard of no renewal for the whole time of the lease/);

  // Asked for after 4 s and answered 5 s later, with 3 s to spare for a busy machine; the next one is never answered.
  // It ends 12 s after the question, and would end 17 s after it if the answer counted.
  const { dir, go, hook, read, set } = world(t);
  const began = join(dir, 'began');
  hook(`: > '${began}'; sleep 40`);
  const later = await go({ env: { BERTH_PREPUSH_TTL_S: '12' }, during: async () => { await until(() => existsSync(began)); set({ late: 5000, stallNext: 30_000 }); } });
  const age = Date.now() - read().lateAt;
  assert.equal(later.state, 'not-on-forge', later.err);
  assert.match(later.why, /the other devices have heard of no renewal/);
  assert.ok(age >= 11_500 && age < 16_500, `the push was ended ${age} ms after the question`);
});

test('the last yes needs berth to count the lease, and waits for it a while', async t => {
  const wait = [1, 'dev-integration: WAITING — unconfirmed'];
  for (const [checks, state, asks] of [[[wait], 'landed', 4], [[[3, 'dev-integration: REFUSED — held by you']], 'not-on-forge', 2]]) {
    const { go, set } = world(t);
    set({ checks });
    const w = await go();
    assert.deepEqual([w.state, asked(w, 'epr flow landing stands')], [state, asks], w.err);
    if (state !== 'landed') assert.match(w.why, /Nothing was pushed: berth does not say that this session holds the lane: .*held by you/);
  }
});

test('the last line of our own hook is written out for a slow reader', async t => {
  const { tree, bin, program } = world(t);
  program(join(tree, '.husky/_/pre-push'), "#!/bin/bash\nhead -c 3000000 /dev/zero | tr '\\0' x >&2\n");
  const settings = Object.fromEntries(['root', 'worktree', 'lander', 'grant', 'predecessor', 'candidate', 'address', 'claimedAt', 'yes'].map(name => [name, tree]));
  const child = ours(['origin', 'x'], { cwd: tree, env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, LANDING_PUSH: JSON.stringify(settings) }, stdio: ['ignore', 'ignore', 'pipe'] });
  const ended = new Promise(done => { child.on('close', done); });
  await pause(3500);
  let err = '';
  child.stderr.on('data', text => { err = (err + text).slice(-1000); });
  assert.equal(await ended, 1);
  assert.match(err, /\[landing-push\] no: the worktree's hook said nothing/);
});

test('nothing goes out when nobody reads what the hook said', async t => {
  const { A, C, root, tree, forge, bin, program, set, repo, log } = world(t);
  repo.run(['update-ref', DEV, C]);
  set({ recorded: true, lease: { holder: 'me', note: null, claimed_at: 5, since: Date.now() / 1000, ttl_s: 600 } });
  program(join(tree, '.husky/_/pre-push'), "#!/bin/bash\necho '[pre-push] a check'\nhead -c 3000000 /dev/zero | tr '\\0' x >&2\n");
  const settings = { root, worktree: tree, lander: 'did:key:zL', grant: 'bafyG', predecessor: A, candidate: C, address: forge, claimedAt: '5', yes: 'y' };
  for (const [wait, code, last] of [[3000, 0, /\[landing-push\] yes y\n$/], [35_000, 1, /\[landing-push\] no: what the hook said could not be written out/]]) {
    writeFileSync(log, '');
    const child = ours(['origin', forge], { cwd: tree, env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, EPR_STORE: join(tree, 'none'), EPR_BIN: '', LANDING_PUSH: JSON.stringify(settings) }, stdio: ['pipe', 'ignore', 'pipe'] });
    const ended = new Promise(done => { child.on('close', done); });
    child.stdin.end(`${C} ${C} ${DEV} ${A}\n`);
    await pause(wait);
    let err = '';
    child.stderr.on('data', text => { err = (err + text).slice(-1000); });
    assert.equal(await ended, code, err);
    assert.match(err, last);
    assert.equal(readFileSync(log, 'utf8').includes('stands'), code === 0);
  }
});

test('what does not end at a signal is killed before the answer is final', async t => {
  const { dir, go, hook } = world(t);
  const file = join(dir, 'pid');
  hook(`setsid bash -c 'trap "" TERM INT; echo $$ > "${file}"; while :; do sleep 1; done' & wait`);
  await go({ during: async child => { await until(() => existsSync(file) && readFileSync(file, 'utf8').trim()); child.kill('SIGTERM'); } });
  const gate = Number(readFileSync(file, 'utf8'));
  t.after(() => { try { process.kill(gate, 'SIGKILL'); } catch { /* it has ended */ } });
  await until(() => [undefined, 'Z'].includes(readStat(gate)?.state), 2000);
});

test('a lease of an earlier run that berth holds back is given back and claimed afresh', async t => {
  for (const [note, state] of [[`landing-dev ${'c'.repeat(40)}`, 'landed'], ['landing-dev review', 'stopped'], ['by hand', 'stopped']]) {
    const { go, set, read } = world(t);
    const lease = { holder: 'me', note, claimed_at: 5 };
    set({ fenced: 5, lease });
    const w = await go();
    assert.deepEqual([w.state, read().lease], [state, state === 'landed' ? null : lease], w.err);
  }
});

test('a refusal of our own hook is heard after a last line without an end', async t => {
  const { go, hook, file } = world(t);
  hook(`sed -i 's/"since":[0-9.]*/"since":5/' '${file}'; printf 'last words' >&2`);
  const w = await go();
  assert.equal(w.state, 'not-on-forge');
  assert.match(w.why, /Nothing was pushed: the lease of the lane has run out/);
});

/** Puts a `brit` before the device's own that runs `lines` when it is asked to push. */
function onPush({ bin, program }, lines) {
  const real = process.env.PATH.split(':').map(dir => join(dir, 'brit')).find(existsSync);
  program(join(bin, 'brit'), `#!/bin/bash\ncase " $* " in *' push '*) ${lines};; esac\nexec '${real}' "$@"\n`);
}

test('a last word of our own hook that is cut off is not taken for a no', async t => {
  for (const said of ['[landing-push] yes 12', '[landing-push] ', '[landing-pu']) {
    for (const arrives of [false, true]) {
      const w = world(t);
      onPush(w, `${arrives ? `/usr/bin/env git --git-dir='${w.forge}' update-ref ${DEV} ${w.C}; ` : ''}printf '\\n${said}' >&2; exit 1`);
      const done = await w.go();
      assert.deepEqual([done.code, done.state, w.tips()], [4, 'unknown', [w.C, arrives ? w.C : w.A]], `${said} ${arrives}: ${done.err}`);
    }
  }
  const w = world(t);
  onPush(w, `printf '\\n[landing-push] no: the lane is go' >&2; exit 1`);
  assert.equal((await w.go()).state, 'not-on-forge');
});

test('a push that ran without our own hook is on the forge and is not called landed', async t => {
  const w = world(t);
  onPush(w, 'set -- "$@" --no-verify');
  w.hook(HELD);
  const done = await w.go();
  assert.deepEqual([done.code, done.state, done.lane, w.tips()], [4, 'ungated', 'released', [w.C, w.C]], done.err);
  assert.match(readFileSync(join(w.root, '.git/landing/settle.log'), 'utf8'), / unconfirmed dev=\w+ tool=brit reason=ungated held=\d+s released=ok\n$/);
});

/** The heading under which the hook says what became of the gates. */
const told = verdict => `echo =====; echo "  PRE-PUSH GATE: ${verdict} (4s)"; echo =====`;

test('a refusal of the worktree\'s hook is told with its reason, and a red gate not with the same command', async t => {
  for (const [body, why, again] of [
    [`${told('FAILED')}; echo "  Failed: eprfs orchestrator"; exit 1`, /Nothing was pushed: the gates of this device failed: eprfs orchestrator\..*ask the steward/, false],
    ['echo "[pre-push] REFUSED: an earlier one" >&2; echo "[pre-push] REFUSED: the lane is held by you" >&2; echo later; exit 3', /Nothing was pushed: the worktree's hook refused: the lane is held by you\./, true],
    // A gate that passed had printed such a line.
    [`echo "  Failed: 0 of 12"; ${told('ALL CLEAR')}; echo "[pre-push] REFUSED: the lane is held by you" >&2; exit 1`, /Nothing was pushed: the worktree's hook refused: the lane is held by you\./, true],
    [`echo "  Failed: 0 of 12"; echo "[pre-push] REFUSED: the lane is held by you" >&2; exit 1`, /Nothing was pushed: the worktree's hook refused: the lane is held by you\./, true],
    [`${told('NOT RUN')}; echo "  Not run: another push holds the slot"; exit 1`, /Nothing was pushed: the worktree's hook refused: another push holds the slot\./, true],
    ['echo "[pre-push] REFUSED: red before the gates: doc-cut (above)." >&2; exit 1', /Nothing was pushed: the worktree's hook refused: red before the gates: doc-cut.*ask the steward/, false],
    ['echo "[pre-push] REFUSED: red" >&2; exit 1', /Nothing was pushed: the worktree's hook refused: red\..*ask the steward/, false],
    ['echo "[pre-push] RED doc-cut: a document was cut" >&2; exit 1', /Nothing was pushed: a check of this device failed: doc-cut: a document was cut.*ask the steward/, false],
    ['echo "[pre-push] REFUSED before any gate (4s): it would not be confirmed now." >&2; exit 1', /Nothing was pushed: the worktree's hook refused: it would not be confirmed now/, true],
    ['echo "it broke" >&2; exit 7', /Nothing was pushed: the worktree's hook ended with 7: .*it broke/, true],
  ]) {
    const w = world(t);
    w.hook(body);
    const done = await w.go();
    assert.deepEqual([done.code, done.state, w.tips()], [4, 'not-on-forge', [w.C, w.A]], `${body}: ${done.err}`);
    assert.match(done.why, why);
    assert.equal(done.why.includes('he same command again finishes the landing'), again, done.why);
  }
});

test('a signal that comes when the forge has the commit is named, and epr is asked all the same', async t => {
  const w = world(t);
  const real = process.env.PATH.split(':').map(dir => join(dir, 'brit')).find(existsSync);
  const once = join(w.dir, 'once');
  // Just as the forge is read after the push. A stop came as well.
  w.program(join(w.bin, 'brit'), `#!/bin/bash\ncase " $* " in *' refs ') if [ ! -e '${once}' ] && [ "$(git --git-dir='${w.forge}' rev-parse ${DEV})" = ${w.C} ]; then : > '${once}'; sed -i 's/^{/{"halted":true,/' '${w.file}'; kill -INT $PPID; fi;; esac\nexec '${real}' "$@"\n`);
  const done = await w.go();
  assert.deepEqual([done.code, done.state, w.tips(), existsSync(once)], [0, 'landed', [w.C, w.C], true], done.err);
  assert.match(done.why, /The forge has the commit, and this was heard as well: SIGINT; .*landing-halted/);
});

test('a push that only notes the first signal, as brit does, sends nothing after a no', async t => {
  const w = world(t);
  const [began, sent] = [join(w.dir, 'began'), join(w.dir, 'sent')];
  onPush(w, `trap 'noted=1' TERM; : > '${began}'; for i in {1..30}; do sleep 0.1; done; : > '${sent}'; /usr/bin/env git --git-dir='${w.forge}' update-ref ${DEV} ${w.C}; exit 0`);
  const done = await w.go({ during: async child => { await until(() => existsSync(began)); child.kill('SIGINT'); } });
  // One that was only told to end would have sent by now.
  await pause(4000);
  assert.deepEqual([done.code, done.state, w.tips(), existsSync(sent)], [4, 'not-on-forge', [w.C, w.A], false], done.err);
  assert.match(done.why, /The push was ended by SIGINT/);
});

test('a worktree that reaches the forge by settings of its own does not push', async t => {
  for (const [name, value] of [['core.sshCommand', 'ssh -F other'], ['http.proxy', 'http://other:1'], ['remote.origin.proxy', 'http://other:1'], ['gitoxide.ssh.commandWithoutShellFallback', 'other-ssh']]) {
    const w = world(t);
    git(['config', 'extensions.worktreeConfig', 'true'], { cwd: w.tree });
    git(['config', '--worktree', name, value], { cwd: w.tree });
    const done = await w.go();
    assert.deepEqual([done.code, done.state, w.tips(), asked(done, 'epr')], [3, 'stopped', [w.A, w.A], 1], `${name}: ${done.err}`);
    assert.match(done.why, /does not reach the forge by the same settings/);
  }
});

test('a relative path in the way to the forge is refused, and a setting of another remote is not', async t => {
  for (const command of ['ssh -F ./settings', 'ssh -F settings', '../bin/ssh', 'bin/ssh', 'ssh -F none.conf', "ssh -F 'settings'"]) {
    const w = world(t);
    git(['config', 'core.sshCommand', command], { cwd: w.root });
    const done = await w.go();
    assert.deepEqual([done.code, done.state, w.tips()], [3, 'stopped', [w.A, w.A]], `${command}: ${done.err}`);
    assert.match(done.why, /names a relative path/);
  }
  for (const command of ['ssh -F /etc/settings -i ~/.ssh/one', 'ssh -F none', 'ssh -i $HOME/.ssh/one -F none', '/usr/bin/ssh']) {
    const w = world(t);
    git(['config', 'core.sshCommand', command], { cwd: w.root });
    git(['config', 'extensions.worktreeConfig', 'true'], { cwd: w.tree });
    git(['config', '--worktree', 'remote.backup.proxy', 'http://other:1'], { cwd: w.tree });
    const done = await w.go();
    assert.deepEqual([done.code, done.state, w.tips()], [0, 'landed', [w.C, w.C]], `${command}: ${done.err}`);
  }
});

test('dev here that left the candidate is no success when the forge got it another way', async t => {
  const w = world(t);
  const real = process.env.PATH.split(':').map(dir => join(dir, 'brit')).find(existsSync);
  const once = join(w.dir, 'once');
  // Just as the forge is read after the move.
  w.program(join(w.bin, 'brit'), `#!/bin/bash\ncase " $* " in *' refs ') if [ ! -e '${once}' ] && [ "$(git --git-dir='${w.root}/.git' rev-parse ${DEV})" = ${w.C} ]; then : > '${once}'; git --git-dir='${w.root}/.git' update-ref ${DEV} ${w.A}; git --git-dir='${w.forge}' update-ref ${DEV} ${w.C}; fi;; esac\nexec '${real}' "$@"\n`);
  const done = await w.go();
  assert.deepEqual([done.code, done.state, w.tips(), existsSync(once)], [4, 'unknown', [w.A, w.C], true], done.err);
  assert.match(done.why, /dev here does not any more/);
});

test('our own hook must be there, or dev does not move', async t => {
  const { A, dir, go, tips } = world(t);
  const own = copyOf(dir);
  rmSync(join(own, 'landing-push.mjs'));
  const w = await go({ program: join(own, 'landing-dev.mjs') });
  assert.deepEqual([w.code, w.state, w.lane, asked(w, 'epr'), tips()], [3, 'stopped', 'released', 1, [A, A]], w.err);
  assert.match(w.why, /our own hook.*could not be made/);
});

test('a program that is taken away before the push lets nothing out', async t => {
  const w = world(t);
  const own = copyOf(w.dir);
  onPush(w, `rm -r '${own}'`);
  const done = await w.go({ program: join(own, 'landing-dev.mjs') });
  assert.deepEqual([done.code, done.state, w.tips()], [4, 'not-on-forge', [w.C, w.A]], done.err);
});

test('programs that are not the predecessor\'s land nothing, also when dev has moved already', async t => {
  const { A, C, dir, go, hook, tips } = world(t);
  const own = copyOf(dir);
  writeFileSync(join(own, 'landing-push.mjs'), `${readFileSync(join(own, 'landing-push.mjs'), 'utf8')}// changed\n`);
  const program = join(own, 'landing-dev.mjs');
  const w = await go({ program });
  assert.deepEqual([w.code, w.state, w.lane, asked(w, 'epr'), tips()], [3, 'stopped', 'released', 1, [A, A]], w.err);
  assert.match(w.why, /landing-push\.mjs here is not the predecessor's/);
  hook('exit 1');
  await go();
  assert.deepEqual(tips(), [C, A]);
  hook();
  const again = await go({ program });
  assert.deepEqual([again.code, again.state, asked(again, 'hook'), tips()], [4, 'not-on-forge', 0, [C, A]], again.err);
});

test('what loads other code into node reaches no program of the push', async t => {
  const { dir, go, hook } = world(t);
  const saw = join(dir, 'saw');
  hook(`printf '%s' "$NODE_OPTIONS|$NODE_PATH" > '${saw}'`);
  const w = await go({ env: { NODE_OPTIONS: '--no-warnings', NODE_PATH: '/none' } });
  assert.deepEqual([w.state, readFileSync(saw, 'utf8')], ['landed', '|'], w.err);
});

test('berth is asked beside the push whether the lane still counts', async t => {
  const fence = 'dev-integration: WAITING — self-demoted: no head from did:key:z within 570s';
  // The last question hears a fence too, and a fence does not pass by itself.
  const last = world(t);
  last.set({ checks: [[1, fence]] });
  const refused = await last.go();
  assert.deepEqual([refused.state, last.tips(), asked(refused, 'berth check')], ['not-on-forge', [last.C, last.A], 1], refused.err);
  for (const [answer, state] of [[[1, fence], 'not-on-forge'], [[3, 'dev-integration: REFUSED — held by you'], 'not-on-forge'], [[1, 'the steward lease view did not answer'], 'landed']]) {
    const { dir, go, hook, set } = world(t);
    const began = join(dir, 'began');
    hook(`: > '${began}'; sleep ${state === 'landed' ? 3 : 20}`);
    const start = Date.now();
    const w = await go({ env: { LANDING_DEV_ASK_S: '0.5' }, during: async () => { await until(() => existsSync(began)); set({ checks: [answer] }); } });
    assert.equal(w.state, state, w.err);
    if (state !== 'landed') {
      assert.match(w.why, /^The lane was lost, so the push was ended: .*(self-demoted|held by you)/);
      assert.ok(Date.now() - start < 15_000, 'the hook was not waited for');
    }
  }
});

test('the last answers are asked for again when they are old by the time they are all there, for a minute', async t => {
  const [old, late] = [world(t), world(t)];
  old.set({ slowCheck: 31_000 });
  // The second try is quick enough by itself, and ends 62 seconds after the first one began.
  late.set({ slowCheck: 31_000, slowAgain: 29_000 });
  const [w, refused] = await Promise.all([old.go(), late.go()]);
  assert.deepEqual([w.state, refused.state, late.tips()], ['landed', 'not-on-forge', [late.C, late.A]], refused.err);
  assert.match(refused.why, /came too late/);
});

test('a lease that cannot be read is not renewed', async t => {
  const { dir, go, hook, set, log } = world(t);
  const began = join(dir, 'began');
  hook(`: > '${began}'; sleep 12`);
  let before;
  const claims = () => readFileSync(log, 'utf8').match(/berth claim/g).length;
  const w = await go({ env: { BERTH_PREPUSH_TTL_S: '15' }, during: async () => { await until(() => existsSync(began)); set({ blind: true }); await pause(1000); before = claims(); await pause(7000); assert.equal(claims(), before); set({ blind: false }); } });
  assert.match(w.err, /the lane was not renewed: berth finds no session/);
  assert.equal(w.state, 'landed', w.err);
});

test('only the checkout that epr judges may be named', async t => {
  const { A, dir, root, tree, go, tips } = world(t);
  const file = join(dir, 'config/epr/peer/heads.json');
  mkdirSync(dirname(file), { recursive: true });
  for (const [text, why] of [[JSON.stringify({ store: { root: tree } }), /epr judges the checkout at .*tree, which the peer daemon/], ['{', /which checkout epr judges could not be read/]]) {
    writeFileSync(file, text);
    const w = await go();
    assert.deepEqual([w.code, w.state, w.log, tips()], [3, 'stopped', [], [A, A]], w.err);
    assert.match(w.why, why);
  }
  writeFileSync(file, JSON.stringify({ store: { root } }));
  assert.equal((await go()).state, 'landed');
});

test('a silent device that is back while the lane waits for it ends the wait', async t => {
  const { C, go, set, read, tips } = world(t);
  set({ silent: true });
  let first;
  const w = await go({ env: { BERTH_OVERRIDE_POLL_S: '0.05' }, during: async () => { await until(() => read().lease); first = read().lease.claimed_at; set({ back: first, silent: false }); } });
  assert.deepEqual([w.code, w.state, w.lane, tips()], [0, 'landed', 'released', [C, C]], w.err);
  assert.ok(w.log.indexOf('berth release') < w.log.indexOf('epr flow landing move'), 'the first claim was given back before anything moved');
});

test('a renewal that the other devices did not hear of ends no wait for them', async t => {
  const { C, go, set, read, tips } = world(t);
  // The wait below is a whole lease. A renewal has a third of it, 5 seconds, to be late in on a busy machine.
  set({ silent: true });
  const w = await go({ env: { BERTH_OVERRIDE_POLL_S: '0.05', BERTH_PREPUSH_TTL_S: '15' }, during: async () => {
    await until(() => read().lease);
    set({ failing: 1, failingAs: [1, 'dev-integration: renewed here, but the other devices were not told'] });
    await until(() => !read().failing);
    await pause(15_000);
    set({ silent: false });
  } });
  assert.deepEqual([w.code, w.state, w.lane, tips()], [0, 'landed', 'released', [C, C]], w.err);
});

test('a first renewal that the other devices did not hear of has to count before anything moves', async t => {
  const said = [1, 'dev-integration: renewed here, but the other devices were not told'];
  const lease = { holder: 'me', note: 'by hand', claimed_at: 5, since: Date.now() / 1000, ttl_s: 600 };
  const env = { BERTH_OVERRIDE_POLL_S: '0.05' };
  const { A, C, go, set, tips } = world(t);
  set({ lease, failing: 1, failingAs: said, checks: [[3, 'dev-integration: REFUSED — held by did:key:z/you']] });
  const no = await go({ env });
  assert.deepEqual([no.code, no.state, tips()], [3, 'stopped', [A, A]], no.err);
  set({ lease, failing: 1, failingAs: said, checks: [] });
  const yes = await go({ env });
  assert.deepEqual([yes.code, yes.state, tips()], [0, 'landed', [C, C]], yes.err);
  assert.ok(yes.log.includes('berth check') && yes.log.indexOf('berth check') < yes.log.indexOf('epr flow landing move'), 'berth was asked first');
});

test('a hand claim that has run out is not taken for one that is held', async t => {
  const { C, go, set, read, tips } = world(t);
  set({ lease: { holder: 'me', note: 'by hand', claimed_at: 5, since: 5, ttl_s: 600 } });
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane, read().lease, tips()], [0, 'landed', 'released', null, [C, C]], w.err);
});

test('a lease that could not be given back is not claimed over', async t => {
  const { A, C, go, set, read, tips } = world(t);
  const lease = { holder: 'me', note: `landing-dev ${C}`, claimed_at: 5, since: Date.now() / 1000, ttl_s: 600 };
  set({ lease, fenced: 5, keeps: true });
  const w = await go();
  assert.deepEqual([w.code, w.state, asked(w, 'berth claim'), read().lease, tips()], [3, 'stopped', 1, lease, [A, A]], w.err);
  assert.match(w.why, /the store did not answer/);
});

test('a lease that was gone when it was given back is not claimed over', async t => {
  const { A, C, go, set, tips } = world(t);
  set({ lease: { holder: 'me', note: `landing-dev ${C}`, claimed_at: 5, since: Date.now() / 1000, ttl_s: 600 }, fenced: 5, vanished: true });
  const w = await go();
  assert.deepEqual([w.code, w.state, asked(w, 'berth claim'), tips()], [3, 'stopped', 1, [A, A]], w.err);
});

test('a hand claim that another device has won is not called kept', async t => {
  const { A, go, set, tips } = world(t);
  set({ lease: { holder: 'me', note: 'by hand', claimed_at: 5, since: Date.now() / 1000, ttl_s: 600 }, loses: 1 });
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane, tips()], [3, 'stopped', 'not held any more: berth gave it back', [A, A]], w.err);
});

test('a second renewal that the other devices did not hear of does not count either', async t => {
  const { go, set } = world(t);
  set({ lease: { holder: 'me', note: 'by hand', claimed_at: 5, since: Date.now() / 1000, ttl_s: 600 }, failing: 2, failingAs: [1, 'dev-integration: renewed here, but the other devices were not told'] });
  const w = await go({ env: { BERTH_OVERRIDE_POLL_S: '0.05' } });
  assert.equal(w.state, 'landed', w.err);
  // Two that nobody heard of, the one that counts, and the last one before the move.
  assert.equal(w.log.slice(0, w.log.indexOf('epr flow landing move')).filter(entry => entry === 'berth claim').length, 4, w.log.join(', '));
});

test('a berth that breaks while it names what it can do is not asked for the lane', async t => {
  const { A, go, set, tips } = world(t);
  set({ broken: true });
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane, tips()], [3, 'stopped', 'not asked for', [A, A]], w.err);
});

test('a berth that cannot name the claim it renews is not asked for the lane', async t => {
  const { A, go, set, read, tips } = world(t);
  set({ old: true });
  const w = await go();
  assert.deepEqual([w.code, w.state, w.lane, read().lease, tips()], [3, 'stopped', 'not asked for', undefined, [A, A]], w.err);
  assert.match(w.why, /too old for a landing/);
});

test('a hand claim that comes just before a claim of ours is neither released nor marked as ours', async t => {
  const now = Date.now() / 1000;
  const hand = { holder: 'me', note: 'by hand', claimed_at: 7, since: now, ttl_s: 600 };
  // Before the first claim, on a free lane and on one that was held; and before the first renewal.
  for (const [first, slipAfter] of [[null, 0], [{ ...hand, claimed_at: 5 }, 0], [null, 1]]) {
    const { A, go, set, read, tips } = world(t);
    set({ lease: first, slip: hand, slipAfter, slipped: true });
    const w = await go();
    assert.deepEqual([w.code, w.state, tips(), read().lease?.claimed_at], [3, 'stopped', [A, A], 7], w.err);
    assert.deepEqual(read().lease, hand, 'nothing of it was changed');
    // A later run leaves it, too.
    assert.deepEqual([(await go()).lane, read().lease.claimed_at], ['held before, and kept', 7]);
  }
  // Berth itself makes another claim of the one that was held by hand.
  const { A, go, set, read, tips } = world(t);
  set({ lease: hand, anew: 9 });
  const w = await go();
  assert.deepEqual([w.code, w.state, tips(), read().lease], [3, 'stopped', [A, A], { ...hand, claimed_at: 9 }], w.err);
});

test('a yes of berth that comes after its time does not undo the loss', async t => {
  // The clock of this program alone goes on, as after a sleep, just before the answer comes.
  for (const [jump, ms, env] of [['check', 200_000, { LANDING_DEV_ASK_S: '0.5' }], ['claim', 100_000, { BERTH_PREPUSH_TTL_S: '9' }]]) {
    const { dir, A, C, go, hook, set, tips } = world(t);
    const [began, jumped, clock] = ['began', 'jumped', 'clock.mjs'].map(name => join(dir, name));
    writeFileSync(clock, `import { existsSync } from 'node:fs';\nconst real = Date.now;\nDate.now = () => real() + (existsSync('${jumped}') ? ${ms} : 0);\n`);
    hook(`: > '${began}'; until [ -e '${jumped}' ]; do sleep 0.02; done; sleep 3`);
    const w = await go({ env: { NODE_OPTIONS: `--import=${clock}`, ...env }, during: async () => { await until(() => existsSync(began)); set({ jump, jumped }); } });
    assert.deepEqual([w.code, w.state, tips()], [4, 'not-on-forge', [C, A]], `${jump}: ${w.err}`);
    assert.match(w.why, jump === 'check' ? /has not said for 120 seconds/ : /heard of no renewal/);
  }
});

test('the forge that the checks read is the one that gets the push', async t => {
  const { A, C, dir, forge, go, repo, tips } = world(t);
  // A setting of the caller's leads the same address elsewhere, and the checks do not see it.
  const other = join(dir, 'other.git');
  cpSync(forge, other, { recursive: true });
  const config = join(dir, 'gitconfig');
  writeFileSync(config, `[url "${other}"]\n\tinsteadOf = ${forge}\n`);
  const w = await go({ env: { GIT_CONFIG_GLOBAL: config } });
  assert.deepEqual([w.code, w.state, tips(), git(['rev-parse', DEV], { cwd: other }).trim()], [0, 'landed', [C, C], A], w.err);
  // And one that is another place in each worktree is refused before anything moves.
  const near = world(t);
  near.repo.run(['remote', 'set-url', 'origin', '../forge.git']);
  const x = await near.go();
  assert.deepEqual([x.code, x.state, near.tips()], [3, 'stopped', [near.A, near.A]], x.err);
  assert.match(x.why, /another place in another worktree/);
});

test('a lease that berth holds back at a renewal ends the push at once', async t => {
  const { C, A, dir, file, go, hook, set, tips } = world(t);
  const began = join(dir, 'began');
  // The fence is over when the hook ends, so every later question would get a yes.
  hook(`: > '${began}'; until grep -q '"fencedOnce":0' '${file}'; do sleep 0.02; done`);
  const w = await go({ env: { BERTH_PREPUSH_TTL_S: '9' }, during: async () => { await until(() => existsSync(began)); set({ fencedOnce: 1 }); } });
  assert.deepEqual([w.code, w.state, tips()], [4, 'not-on-forge', [C, A]], w.err);
  assert.match(w.why, /self-demoted/);
});

test('a lane that is lost for good ends the push before berth is asked anything else', async t => {
  for (const words of ['this claim was given back or replaced while the other devices were asked about it', 'held by did:key:z/you since T', 'refused by did:key:z',
    "revoked: this device's binding is contested", 'dev-integration frozen pending signed peer agreement and lease drain', 'dev-integration: incomplete lease refusal coverage',
    'sometimes-on device: ask an always-on peer', 'landing revision changed or is no longer active', 'held by did:key:z/lock-timeout-work since T']) {
    const { C, A, dir, file, go, hook, set, tips } = world(t);
    const began = join(dir, 'began');
    // The lease reads as it was, so only the words of the refusal tell. The next question takes six seconds.
    hook(`: > '${began}'; until grep -q '"fencedOnce":0' '${file}'; do sleep 0.02; done; sleep 2`);
    const w = await go({ env: { BERTH_PREPUSH_TTL_S: '9' }, during: async () => { await until(() => existsSync(began)); set({ fencedOnce: 1, fencedAs: words }); } });
    assert.deepEqual([w.code, w.state, tips()], [4, 'not-on-forge', [C, A]], `${words}: ${w.err}`);
    assert.ok(w.why.includes(words), w.why);
  }
});

test('a refused renewal ends a push that waits to send after the last yes, whatever its words are', async t => {
  for (const [words, gone] of [
    ['landing revision changed; release the previous lease and claim again. Ask them, or wait'],
    ["the override record did not reach this device's channel store (/some/where): it is busy", true],
    ["revoked: this device's binding is contested"],
    ['a refusal that nobody has read here'],
  ]) {
    const w = world(t);
    const [began, sent] = [join(w.dir, 'began'), join(w.dir, 'sent')];
    // As brit does: it runs our hook, waits for others, and sends. The next look at the lease takes six seconds.
    onPush(w, `cd "$2"; printf 'HEAD ${w.C} ${DEV} ${w.A}\\n' | "\${4#core.hooksPath=}/pre-push" origin '${w.forge}' || exit 1; : > '${began}'; until grep -q '"fencedOnce":0' '${w.file}'; do sleep 0.02; done; sleep 1.5; : > '${sent}'; /usr/bin/env git --git-dir='${w.forge}' update-ref ${DEV} ${w.C}; exit 0`);
    const done = await w.go({ env: { BERTH_PREPUSH_TTL_S: '9' }, during: async () => { await until(() => existsSync(began)); w.set({ fencedOnce: 1, fencedAs: words, fencedGone: gone }); } });
    await pause(3500);
    assert.deepEqual([done.code, done.state, w.tips(), existsSync(began), existsSync(sent)], [4, 'unknown', [w.C, w.A], true, false], `${words}: ${done.err}`);
    assert.ok(done.why.startsWith('The lane was lost, so the push was ended: ') && done.why.includes(words), done.why);
  }
});

test('a push that was ended after the last yes is not called unsent, because the forge can still take it', async t => {
  const w = world(t);
  w.hook(HELD);
  const began = join(w.dir, 'began');
  mkdirSync(join(w.forge, 'hooks'), { recursive: true });
  // The forge has everything by now, and works on without the one who sent it.
  w.program(join(w.forge, 'hooks/pre-receive'), `#!/bin/bash\n(setsid env -u GIT_QUARANTINE_PATH -u GIT_OBJECT_DIRECTORY bash -c "sleep 5; git --git-dir='${w.forge}' update-ref ${DEV} ${w.C}" > /dev/null 2>&1 < /dev/null &)\nsleep 0.2\n: > '${began}'\nsleep 30\nexit 1\n`);
  const done = await w.go({ during: async child => { await until(() => existsSync(began)); child.kill('SIGINT'); } });
  assert.deepEqual([done.code, done.state, done.forge], [4, 'unknown', w.A], done.err);
  assert.match(done.why, /ended by SIGINT.*can have been sent.*Wait some minutes/);
  assert.match(readFileSync(join(w.root, '.git/landing/settle.log'), 'utf8'), / unconfirmed dev=\w+ tool=brit reason=unknown held=\d+s released=kept\n$/);
  await until(() => w.tips()[1] === w.C);
});

test('a program that /proc does not show is ended all the same', async () => {
  const real = fs.readFileSync;
  fs.readFileSync = (path, ...rest) => { if (String(path).startsWith('/proc/')) throw Object.assign(new Error('no memory'), { code: 'ENOMEM' }); return real(path, ...rest); };
  syncBuiltinESMExports();
  try {
    const began = Date.now();
    const slow = start('bash', ['-c', 'trap "" TERM; while :; do sleep 0.1; done'], { env: process.env, timeout: 300 });
    const { status, signal } = await start('sleep', ['30'], { env: process.env, timeout: 300 });
    assert.deepEqual([status, signal], [null, 'SIGTERM']);
    assert.ok(Date.now() - began < 2000, 'it is told at once, and not only when the wait for the others is over');
    assert.deepEqual([(await slow).status, (await slow).signal], [null, 'SIGKILL']);
  } finally { fs.readFileSync = real; syncBuiltinESMExports(); }
});

test('a program that cannot be started at all is an answer too', async () => {
  const r = await start('true', ['x'.repeat(4_000_000)], { env: process.env });
  assert.equal(r.status, null);
  assert.match(r.err, /E2BIG/);
});

test('dev here that left the candidate is no success either when the forge has it', async t => {
  const { A, C, root, forge, go, hook, tips } = world(t);
  hook(`git -C '${root}' update-ref ${DEV} ${A}; git --git-dir '${forge}' update-ref ${DEV} ${C}`);
  const w = await go();
  assert.deepEqual([w.code, w.state, tips()], [4, 'unknown', [A, C]], w.err);
  assert.match(w.why, /dev here does not any more/);
});

test('dev here that left the candidate while the hook ran is not called ahead', async t => {
  const { A, root, go, hook, tips } = world(t);
  hook(`git -C '${root}' update-ref ${DEV} ${A}`);
  const w = await go();
  assert.deepEqual([w.code, w.state, tips()], [4, 'unknown', [A, A]], w.err);
  assert.match(w.why, /dev here is not at the candidate any more/);
});

test('a time limit ends all that a program had started, and is waited for', async t => {
  const file = join(scratchDir(t), 'pid');
  // The program ends at the signal, and what it had started does not.
  const { status } = await start('bash', ['-c', `(trap '' TERM; echo $BASHPID > '${file}'; while :; do sleep 1; done) & wait`], { env: process.env, timeout: 1000 });
  assert.notEqual(status, 0);
  assert.ok([undefined, 'Z'].includes(readStat(Number(readFileSync(file, 'utf8')))?.state));
});

test('what starts while the others are ended is ended too, and a device that slept still kills', async t => {
  const file = join(scratchDir(t), 'pid');
  const child = spawn('bash', ['-c', `trap '[ -e "${file}" ] || { (trap "" TERM; echo $BASHPID > "${file}"; while :; do sleep 1; done) & }' TERM; echo up; while :; do sleep 0.2; done`], { stdio: ['ignore', 'pipe', 'ignore'] });
  await new Promise(up => { child.stdout.once('data', up); });
  const real = Date.now;
  const done = endAll(treeOf(child));
  await until(() => existsSync(file) && readFileSync(file, 'utf8').trim());
  await pause(500);
  Date.now = () => real() + 60_000;
  try { await done; } finally { Date.now = real; }
  for (const pid of [child.pid, Number(readFileSync(file, 'utf8'))]) assert.ok([undefined, 'Z'].includes(readStat(pid)?.state), `${pid} runs on`);
});

test('a berth that ends at no signal does not keep the answer back', async t => {
  const { dir, go, hook, set } = world(t);
  const [began, deaf] = ['began', 'deaf'].map(name => join(dir, name));
  hook(`: > '${began}'; sleep 30`);
  const start = Date.now();
  const w = await go({ env: { BERTH_PREPUSH_TTL_S: '9' }, during: async () => { await until(() => existsSync(began)); set({ deaf }); await until(() => existsSync(deaf)); set({ deaf: null }); } });
  assert.equal(w.state, 'not-on-forge', w.err);
  assert.match(w.why, /heard of no renewal/);
  assert.ok(Date.now() - start < 40_000, 'nor for the minute that one question may take');
  assert.ok([undefined, 'Z'].includes(readStat(Number(readFileSync(deaf, 'utf8')))?.state));
});

test('a lane that became another claim while a silent device was waited for is neither renewed nor released', async t => {
  const { A, go, set, read, tips } = world(t);
  set({ silent: true });
  const hand = { holder: 'me', note: 'by hand', claimed_at: 7, since: Date.now() / 1000, ttl_s: 600 };
  const w = await go({ env: { BERTH_OVERRIDE_POLL_S: '0.05' }, during: async () => { await until(() => read().lease); set({ lease: hand, silent: false }); } });
  assert.deepEqual([w.code, w.state, read().lease, tips()], [3, 'stopped', hand, [A, A]], w.err);
  assert.match(w.why, /lost and then taken again/);
});

test('a push that failed after our yes, and is on the forge, is looked at by a person', async t => {
  const w = world(t);
  const real = process.env.PATH.split(':').map(dir => join(dir, 'brit')).find(existsSync);
  // The forge has taken it, and its answer is lost.
  w.program(join(w.bin, 'brit'), `#!/bin/bash\n'${real}' "$@"; code=$?\ncase " $* " in *" push origin "*) echo 'the connection was lost' >&2; exit 1;; esac\nexit $code\n`);
  const done = await w.go();
  assert.deepEqual([done.code, done.state, w.tips(), asked(done, 'epr flow landing stands')], [4, 'unknown', [w.C, w.C], 3], done.err);
  assert.match(done.why, /our own hook had said yes/);
});

test('a forge whose tip cannot be placed stops it before anything moves', async t => {
  const w = world(t);
  const X = git(['commit-tree', '-m', 'other', `${w.A}^{tree}`], { cwd: w.forge, env: { ...gitEnv(), GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@t', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@t' } }).trim();
  w.setForge(X);
  const real = process.env.PATH.split(':').map(dir => join(dir, 'brit')).find(existsSync);
  w.program(join(w.bin, 'brit'), `#!/bin/bash\ncase " $* " in *" fetch origin ${X} "*) exit 1;; esac\nexec '${real}' "$@"\n`);
  const done = await w.go();
  assert.deepEqual([done.code, done.state, done.lane, w.tips()], [3, 'stopped', 'released', [w.A, X]], done.err);
  assert.match(done.why, /whether the forge has the candidate could not be told/);
});

test('a push that failed without a word of our own hook, and is on the forge, is looked at by a person', async t => {
  const w = world(t);
  onPush(w, `/usr/bin/env git --git-dir='${w.forge}' update-ref ${DEV} ${w.C}; exit 1`);
  const done = await w.go();
  assert.deepEqual([done.code, done.state, w.tips()], [4, 'unknown', [w.C, w.C]], done.err);
  assert.match(done.why, /our own hook said nothing/);
});

test('a stop that is heard after the last yes and before the commit leaves is named', async t => {
  const w = world(t);
  const real = process.env.PATH.split(':').map(dir => join(dir, 'brit')).find(existsSync);
  // brit goes on at once, and the stop arrives with the commit.
  w.program(join(w.bin, 'brit'), `#!/bin/bash\n'${real}' "$@"; code=$?\ncase " $* " in *" push origin "*) sed -i 's/^{/{"halted":true,/' '${w.file}';; esac\nexit $code\n`);
  const done = await w.go();
  assert.deepEqual([done.code, done.state, done.lane, w.tips()], [0, 'landed', 'released', [w.C, w.C]], done.err);
  assert.match(done.why, /The forge has the commit, and this was heard as well: .*landing-halted/);
});

test('a worktree that pushes to another address is refused before dev moves', async t => {
  const w = world(t);
  git(['config', 'extensions.worktreeConfig', 'true'], { cwd: w.tree });
  git(['config', '--worktree', 'remote.origin.pushurl', join(w.dir, 'other.git')], { cwd: w.tree });
  const done = await w.go();
  assert.deepEqual([done.code, done.state, done.lane, w.tips()], [3, 'stopped', 'released', [w.A, w.A]], done.err);
  assert.match(done.why, /the worktree pushes to another address/);
});

test('a move that epr could not judge for a moment is asked for again', async t => {
  const w = world(t);
  w.set({ moveUnsure: 1 });
  const done = await w.go();
  assert.deepEqual([done.state, asked(done, 'epr flow landing move')], ['landed', 2], done.err);
  const busy = world(t);
  busy.set({ moveUnsure: 1, moveUnsureOf: 'disk-busy' });
  const later = await busy.go();
  assert.deepEqual([later.state, asked(later, 'epr flow landing move')], ['landed', 2], later.err);
});

test('a hook that is gone when the push comes is named with its cure', async t => {
  const w = world(t);
  const real = process.env.PATH.split(':').map(dir => join(dir, 'brit')).find(existsSync);
  w.program(join(w.bin, 'brit'), `#!/bin/bash\ncase " $* " in *" push origin "*) rm '${w.tree}/.husky/_/pre-push';; esac\nexec '${real}' "$@"\n`);
  const done = await w.go();
  assert.deepEqual([done.code, done.state, w.tips()], [4, 'not-on-forge', [w.C, w.A]], done.err);
  assert.match(done.why, /hook did not start.*Run pnpm install in the worktree/);
});

test('a tip of the forge that cannot be placed is not called without the candidate', async t => {
  const w = world(t);
  const X = git(['commit-tree', '-p', w.C, '-m', 'later', `${w.C}^{tree}`], { cwd: w.forge, env: { ...gitEnv(), GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@t', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@t' } }).trim();
  const real = process.env.PATH.split(':').map(dir => join(dir, 'brit')).find(existsSync);
  // Nothing can be fetched any more once the hook has run.
  w.program(join(w.bin, 'brit'), `#!/bin/bash\n[ -e '${w.dir}/cut' ] && [ "$1" = fetch ] && exit 1\nexec '${real}' "$@"\n`);
  w.hook(`(unset GIT_DIR; git --git-dir='${w.forge}' update-ref ${DEV} ${X}); : > '${w.dir}/cut'; exit 1`);
  const done = await w.go();
  assert.deepEqual([done.code, done.state, done.forge], [4, 'unknown', X], done.err);
  assert.match(done.why, /Whether the forge has the candidate could not be told/);
});

test('our own hook lets nothing out unless all is as it was judged', async t => {
  const moves = {
    'the forge is at another commit when brit connects': [w => onPush(w, `/usr/bin/env git --git-dir='${w.forge}' update-ref ${DEV} ${w.B}`), w => [w.C, w.B], /the forge is at \w+ and not at the predecessor.*ask the steward/],
    'the worktree gets a push address of its own as brit starts': [w => { git(['clone', '-q', '--bare', '--template=', w.forge, join(w.dir, 'other.git')], { cwd: w.dir }); git(['config', 'extensions.worktreeConfig', 'true'], { cwd: w.tree }); onPush(w, `/usr/bin/env git -C '${w.tree}' config --worktree remote.origin.pushurl '${join(w.dir, 'other.git')}'`); }, w => [w.C, w.A], /pushes to another address.*Correct the push address/],
    'dev here moves on during the gates': [w => w.hook(`unset GIT_DIR; git -C '${w.root}' update-ref ${DEV} ${w.D}`), w => [w.D, w.A], /dev on this device is not at the candidate any more.*Other work stands on the candidate here already.*ask the steward/],
    'the worktree moves during the gates': [w => w.hook(`unset GIT_DIR; git -C '${w.tree}' checkout -q ${w.S}`), w => [w.C, w.A], /the worktree is not at the candidate any more/],
    'the lease runs out': [w => w.hook(`sed -i 's/"since":[0-9.]*/"since":5/' '${w.file}'`), w => [w.C, w.A], /the lease of the lane has run out/],
  };
  for (const [name, [arrange, end, why]] of Object.entries(moves)) {
    const w = world(t);
    w.D = w.repo.commit(w.C, { a: '4' });
    arrange(w);
    const done = await w.go();
    assert.deepEqual([done.code, done.state, w.tips(), asked(done, 'epr flow landing stands')], [4, 'not-on-forge', end(w), 1], `${name}: ${done.err}`);
    assert.match(done.why, why, name);
    if (existsSync(join(w.dir, 'other.git'))) assert.equal(git(['rev-parse', DEV], { cwd: join(w.dir, 'other.git') }).trim(), w.A, 'nor to the other one');
  }
});

test('a hook that cannot be started at all is a no with its cure', async t => {
  const { A, C, root, tree, forge, bin } = world(t);
  const file = join(tree, '.husky/_/pre-push');
  rmSync(file);
  symlinkSync(file, file); // Node throws for this one, and has an event for one that is missing.
  const settings = { root, worktree: tree, lander: 'did:key:zL', grant: 'bafyG', predecessor: A, candidate: C, address: forge, claimedAt: '5', yes: 'y' };
  const child = ours(['origin', forge], { cwd: tree, env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, LANDING_PUSH: JSON.stringify(settings) }, stdio: ['pipe', 'ignore', 'pipe'] });
  let err = '';
  child.stderr.on('data', text => { err += text; });
  child.stdin.end(`${C} ${C} ${DEV} ${A}\n`);
  assert.equal(await new Promise(done => { child.on('close', done); }), 1);
  assert.match(err, /no: the worktree's hook did not start: .*ELOOP.*Next: Run pnpm install/);
});

test('our own hook takes the one line of the candidate and no other', async t => {
  const { A, B, C, root, tree, forge, bin, log } = world(t);
  const settings = { root, worktree: tree, lander: 'did:key:zL', grant: 'bafyG', predecessor: A, candidate: C, address: forge, claimedAt: '5', yes: 'y' };
  const good = `${C} ${C} ${DEV} ${A}\n`;
  for (const input of ['', good + `${B} ${B} refs/heads/x ${A}\n`, `${B} ${B} ${DEV} ${A}\n`, `${C} ${C} refs/heads/main ${A}\n`]) {
    const child = ours(['origin', forge], { cwd: tree, env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, LANDING_PUSH: JSON.stringify(settings) }, stdio: ['pipe', 'ignore', 'pipe'] });
    let err = '';
    child.stderr.on('data', text => { err += text; });
    child.stdin.end(input);
    assert.equal(await new Promise(done => { child.on('close', done); }), 1);
    assert.match(err, /no: brit was about to push something else than the candidate to dev/);
  }
  assert.doesNotMatch(readFileSync(log, 'utf8'), /epr/);
});

test('our own hook refuses without its settings, before the gates', async t => {
  const { A, C, tree, bin, log, tips } = world(t);
  for (const LANDING_PUSH of ['', '{}', 'null', JSON.stringify({ worktree: tree, predecessor: A, candidate: C })]) {
    const child = ours(['origin', 'x'], { cwd: tree, env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, LANDING_PUSH }, stdio: ['ignore', 'ignore', 'pipe'] });
    let err = '';
    child.stderr.on('data', text => { err += text; });
    assert.equal(await new Promise(done => { child.on('close', done); }), 1);
    assert.match(err, /^\[landing-push\] no: this hook was not told/m);
  }
  assert.equal(readFileSync(log, 'utf8'), '');
  assert.deepEqual(tips(), [A, A]);
});

test('the hook of the worktree gets what brit gives, and nothing of ours', async t => {
  const { A, C, dir, tree, forge, go, program } = world(t);
  const saw = join(dir, 'saw');
  program(join(tree, '.husky/_/pre-push'), `#!/bin/bash\n{ printf '%s\\n' "$0" "$@" "$PWD" "$(cat)" "own:$LANDING_PUSH" "lane:$LANDING_LANE" "$GIT_DIR"; } > '${saw}'\necho '[pre-push] a check'\nsleep 30 &\n`);
  const start = Date.now();
  const w = await go();
  assert.deepEqual([w.state, readFileSync(saw, 'utf8').split('\n').slice(0, -3)], ['landed', [join(tree, '.husky/_/pre-push'), 'origin', forge, tree, `${C} ${C} ${DEV} ${A}`, 'own:']], w.err);
  assert.match(readFileSync(saw, 'utf8'), /\nlane:\d+(?:\.\d+)?\n.*\.git\/worktrees\/tree\n$/);
  assert.ok(Date.now() - start < 20_000, 'what the hook left running is not waited for');
});

test('the last question holds the push until it is answered', async t => {
  const { A, C, go, hook, set, tips, dir } = world(t);
  const began = join(dir, 'began');
  // The hook ends at once after the stop, long before the answer.
  hook(`: > '${began}'; until grep -q '"halted":true' '${dir}/state.json'; do sleep 0.02; done; echo '[pre-push] Phase L: claiming'`);
  const w = await go({ during: async () => { await until(() => existsSync(began)); set({ halted: true, slowStands: 2500 }); } });
  assert.deepEqual([w.code, w.state, tips()], [4, 'not-on-forge', [C, A]], w.err);
  assert.match(w.why, /Nothing was pushed: The landing may not go out now, so the hook refused the push: landing-halted.*A person lifts the stop/);
});

test('nothing goes out when landing-dev was killed outright', async t => {
  for (const halted of [true, false]) {
    const { A, C, dir, go, hook, set, tips, log } = world(t);
    const [began, goOn] = ['began', 'go on'].map(name => join(dir, name));
    hook(`: > '${began}'; while [ ! -e '${goOn}' ]; do sleep 0.05; done; echo '[pre-push] more'`);
    let brit;
    await go({ during: async child => {
      await until(() => existsSync(began));
      brit = [...snapshot().values()].find(stat => stat.ppid === child.pid).pid;
      child.kill('SIGKILL');
      set({ halted });
      writeFileSync(goOn, '');
    } });
    await until(() => [undefined, 'Z'].includes(readStat(brit)?.state));
    assert.deepEqual([tips(), readFileSync(log, 'utf8').match(/epr flow landing stands/g).length], [[C, A], 2], 'nobody hears its yes');
  }
});

test('a signal to our own hook ends the gates and the push', async t => {
  const { A, C, dir, go, hook, tips } = world(t);
  const file = join(dir, 'pid');
  // It ends at no signal, so the ten seconds until it is killed must outlast the hook's own shell.
  hook(`setsid bash -c 'trap "" HUP TERM; echo $$ '$PPID' > "${file}"; while :; do sleep 1; done' & wait`);
  const w = await go({ during: async () => {
    await until(() => existsSync(file) && readFileSync(file, 'utf8').trim());
    const [gate, ours] = readFileSync(file, 'utf8').split(' ').map(Number);
    process.kill(ours, 'SIGHUP');
    await until(() => [undefined, 'Z'].includes(readStat(gate)?.state));
  } });
  assert.deepEqual([w.code, w.state, tips()], [4, 'not-on-forge', [C, A]], w.err);
  assert.match(w.why, /exit status: 129/);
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
    [[1, no('grant-ended', ['a grant-end names the grant'])], /grant-ended; epr names: a grant-end names the grant.*the same command cannot finish the landing. Ask the steward/],
    [[1, no('switched-off')], /switched-off\. .*switched off. Ask the steward/],
    [[1, no('clock-behind-fold')], /Once this device can tell, the same command again finishes/],
    [[1, no('red-unanswered')], /The same command would be refused again. Ask the steward/],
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
  const { A, C, dir, go, hook, set, tips, read } = world(t);
  const began = join(dir, 'began');
  hook(`: > '${began}'; exec sleep 20`);
  const w = await go({ env: { LANDING_DEV_ASK_S: '0.2' }, during: async () => { await until(() => existsSync(began)); set({ halted: true }); } });
  assert.deepEqual([w.code, w.state, tips(), read().lease.holder], [4, 'not-on-forge', [C, A], 'me'], w.err);
  assert.match(w.why, /so the push was ended: landing-halted.*A person lifts the stop/);
});

test('a stop that is heard when the commit is out is told, and a push that stands is let through', async t => {
  const { C, forge, go, hook, set, tips } = world(t);
  // The commit gets there by another way while the hook waits.
  hook(`(unset GIT_DIR; git push -q --no-verify '${forge}' ${C}:${DEV}); exec sleep 20`);
  set({ standsOnce: true });
  const w = await go({ env: { LANDING_DEV_ASK_S: '1' } });
  assert.deepEqual([w.code, w.state, tips()], [0, 'already-there', [C, C]], w.err);
  assert.match(w.why, /The forge has the commit, and this was heard as well: .*landing-halted/);
  const other = world(t);
  other.hook('sleep 1');
  const good = await other.go({ env: { LANDING_DEV_ASK_S: '0.2' } });
  assert.deepEqual([good.code, good.state, good.why], [0, 'landed', undefined], good.err);
  assert.ok(asked(good, 'epr flow landing stands') >= 3);
});

test('a question that is still open when the push ends is heard out', async t => {
  const w = world(t);
  const began = join(w.dir, 'began');
  // The question beside the push reads the stop, and takes its time. The stop is lifted before our hook asks.
  w.hook(`: > '${began}'; while ! grep -q '"halted":false' '${w.file}'; do sleep 0.05; done`);
  const done = await w.go({ env: { LANDING_DEV_ASK_S: '0.5' }, during: async child => {
    await until(() => existsSync(began));
    w.set({ halted: true, slowStands: 4000 });
    await until(() => readFileSync(w.log, 'utf8').match(/epr flow landing stands/g).length > 1);
    await pause(300);
    w.set({ halted: false, slowStands: 0 });
  } });
  assert.deepEqual([done.code, done.state, w.tips()], [0, 'landed', [w.C, w.C]], done.err);
  assert.match(done.why, /The forge has the commit, and this was heard as well: .*landing-halted/);
});

test('a question that epr cannot answer for a moment is asked again', async t => {
  for (const unsureOf of ['halt-view-unknown', 'lander-view-incomplete']) {
    const { C, go, set, tips } = world(t);
    set({ unsure: 1, unsureOf });
    const w = await go();
    assert.deepEqual([w.state, asked(w, 'epr flow landing stands'), tips()], ['landed', 4, [C, C]], w.why);
  }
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

test('a second run that epr refuses names what to do about that refusal', async t => {
  const { A, C, repo, go, set, tips } = world(t);
  repo.run(['update-ref', DEV, C]);
  for (const [move, next] of [['refused', /switched-off.*this device is at .*Landings are switched off. Ask the steward/], ['halted', /landing-halted.*A person lifts the stop/]]) {
    set({ move });
    const w = await go();
    assert.deepEqual([w.code, w.state, tips()], [4, 'not-on-forge', [C, A]]);
    assert.match(w.why, next);
  }
});

test('a commit on top of the candidate is told, on the forge and here', async t => {
  const { A, C, root, forge, repo, go, set, hook, setForge, tips } = world(t);
  // Made in the forge, so this device has to fetch it.
  const D = git(['commit-tree', '-p', C, '-m', 'later', `${C}^{tree}`], { cwd: forge, env: { ...gitEnv(), GIT_AUTHOR_NAME: 't', GIT_AUTHOR_EMAIL: 't@t', GIT_COMMITTER_NAME: 't', GIT_COMMITTER_EMAIL: 't@t' } }).trim();
  setForge(D);
  const there = await go();
  assert.deepEqual([there.code, there.state, there.forge, there.lane, tips()], [0, 'already-there', D, 'released', [A, D]], there.why);
  assert.match(there.why, new RegExp(`its dev is at ${D}, which comes after the candidate`));
  setForge(A);
  git(['update-ref', DEV, D], { cwd: root });
  set({ move: 'refused' });
  const here = await go();
  assert.deepEqual([here.code, here.state, here.local, here.forge, tips()], [4, 'not-on-forge', D, A, [D, A]]);
  assert.match(here.why, new RegExp(`this device is at ${D}, and on the forge it is at ${A}.*ask the steward`));
  // Also when the run ends before the forge was read.
  set({ lease: { holder: 'you', claimed_at: 5 } });
  const early = await go();
  assert.deepEqual([early.code, early.state, early.forge, early.lane], [4, 'not-on-forge', A, 'not held']);
  // And when dev goes on between the move and the push.
  set({ lease: null, move: null });
  repo.run(['update-ref', DEV, A]);
  hook();
  set({ takenOn: D });
  const late = await go();
  assert.deepEqual([late.code, late.state, asked(late, 'hook'), tips()], [4, 'not-on-forge', 0, [D, A]], late.err);
  assert.match(late.why, /ask the steward what goes out/);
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
    assert.deepEqual([w.state, w.lane, read().lease && still(read().lease), tips()], ['landed', before ? 'held before, and kept' : 'released', before, [C, C]]);
  }
});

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
  // On the forge, and still not what this command calls landed.
  git(['update-ref', DEV, A], { cwd: forge });
  hook(`${HELD}; (unset GIT_DIR; git push -q --no-verify '${forge}' ${C}:${DEV}); exit 1`);
  assert.equal((await go()).state, 'already-there');
  assert.match(last(), line(`unconfirmed dev=${C.slice(0, 12)} tool=brit reason=already-there held=\\d+s released=ok`));
  hook(HELD);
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
  assert.deepEqual([w.code, w.state, w.forge], [4, 'unknown', null]);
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

/** The world with the forge gone, and the candidate held as `unpack` leaves it. `asks()` is what brit was asked that goes to a forge. */
function outage(t) {
  const w = world(t);
  const [gone, calls] = [`${w.forge}.gone`, join(w.dir, 'brit-calls')];
  w.repo.run(['update-ref', heldRef(w.C), w.C]);
  w.set({ away: true });
  renameSync(w.forge, gone);
  writeFileSync(calls, '');
  const brit = process.env.PATH.split(':').map(dir => join(dir, 'brit')).find(path => existsSync(path));
  w.program(join(w.bin, 'brit'), `#!/bin/bash\necho " $* " >> '${calls}'\nexec '${brit}' "$@"\n`);
  const here = () => git(['rev-parse', DEV], { cwd: w.root }).trim();
  return {
    ...w, here,
    asks: () => readFileSync(calls, 'utf8').split('\n').filter(line => / (?:refs|fetch|push|pull|ls-remote|clone) /.test(line) && !line.includes(' --push ')),
    leave: (more = {}) => w.go({ ...more, args: { forge: 'away', ...more.args } }),
    back: () => { renameSync(gone, w.forge); w.set({ away: false }); },
  };
}

test('without the forge a landing is made here and pushed later by the ordinary command', async t => {
  const { A, C, here, leave, asks, back, go, tips, read } = outage(t);
  // The second time it is there already, and that is the same good answer.
  for (const _ of [1, 2]) {
    const w = await leave();
    assert.deepEqual([w.code, w.state, w.lane, w.local, w.forge, here(), read().lease], [5, 'landed-here', 'released', C, null, C, null], w.err);
    assert.match(w.why, /gave no answer: no route; nothing was pushed: when the forge answers, the same command without --forge away/);
    assert.deepEqual(w.log, ['epr flow landing mode', 'tip', 'berth show', 'berth claim', 'berth show', 'berth claim', 'epr flow landing move --forge-away', 'epr flow landing stands', 'berth show', 'berth claim', 'berth release']);
  }
  assert.deepEqual(asks(), []);
  back();
  assert.deepEqual(tips(), [C, A]);
  const w = await go();
  assert.deepEqual([w.code, w.state, tips(), asked(w, 'hook')], [0, 'landed', [C, C], 1], w.err);
  // What an ordinary run asks is seen there.
  assert.ok(asks().some(line => line.includes(' refs ')) && asks().some(line => line.includes(' push ')));
});

test('a forge that answers ends a landing without it before the lane is asked for', async t => {
  const { A, C, S, back, leave, tips, setForge, repo } = outage(t);
  back();
  const w = await leave();
  assert.deepEqual([w.code, w.state, w.forge, w.lane, asked(w, 'berth'), tips()], [3, 'stopped', A, 'not asked for', 0, [A, A]]);
  assert.match(w.why, /the forge answers, and its dev is at .*leave out --forge away/);
  // An earlier run has moved dev here: that is told, with what finishes it.
  repo.run(['update-ref', DEV, C]);
  const again = await leave();
  assert.deepEqual([again.code, again.state, again.forge, tips()], [4, 'not-on-forge', A, [C, A]]);
  assert.match(again.why, /same command without --forge away finishes the landing/);
  setForge(S);
  assert.match((await leave()).why, /Someone else has moved the forge/);
  setForge(C);
  const done = await leave();
  assert.deepEqual([done.code, done.state, asked(done, 'berth')], [3, 'stopped', 0]);
  assert.match(done.why, /the forge answers, and its dev is at .*leave out --forge away/);
});

test('an unconfirmed answer of the forge is an answer', async t => {
  const { S, set, leave, here, A, asks } = outage(t);
  for (const state of ['reading', 'conflict']) {
    set({ tip: [1, JSON.stringify({ tip: S, state })] });
    const w = await leave();
    assert.deepEqual([w.code, w.state, w.lane, here()], [3, 'stopped', 'not asked for', A], state);
  }
  // One that is not held here is not fetched to be placed.
  set({ tip: [1, JSON.stringify({ tip: 'f'.repeat(40), state: 'reading' })] });
  assert.deepEqual([(await leave()).code, asks()], [3, []]);
});

test('only silence is taken for silence, and what epr heard counts however it ended', async t => {
  const { A, set, leave, here } = outage(t);
  for (const [tip, why] of [
    [[137, JSON.stringify({ tip: A, state: 'known' })], /the forge answers, and its dev is at/],
    [[137, ''], /whether the forge answers could not be told/],
    [[0, ''], /whether the forge answers could not be told/],
    [[2, '{"tip":'], /whether the forge answers could not be told/],
  ]) {
    set({ tip });
    const w = await leave();
    assert.deepEqual([w.code, w.state, w.lane, here()], [3, 'stopped', 'not asked for', A], w.why);
    assert.match(w.why, why);
  }
});

test('a candidate that is not held stops a landing without the forge, and nothing asks for it', async t => {
  const { A, C, repo, leave, here, asks } = outage(t);
  repo.run(['update-ref', '-d', heldRef(C)]);
  const w = await leave();
  assert.deepEqual([w.code, w.state, w.lane, here(), asks()], [3, 'stopped', 'released', A, []]);
  assert.match(w.why, /not held here.*unpack/);
});

test('without the forge a refusal of epr moves nothing, and the lane is given back', async t => {
  const { A, C, set, leave, here, read, asks, repo } = outage(t);
  set({ move: 'baseline' });
  const w = await leave();
  assert.deepEqual([w.code, w.state, w.lane, here(), read().lease], [3, 'stopped', 'released', A, null]);
  assert.match(w.why, /baseline; epr names: another landing on refs\/heads\/dev is on record$/);
  // With dev at the candidate already, a person is told how it goes on.
  repo.run(['update-ref', DEV, C]);
  const again = await leave();
  assert.deepEqual([again.code, again.state, again.forge], [4, 'unknown', null]);
  assert.match(again.why, /on the forge it is not known\. When the forge answers, the same command without --forge away finishes/);
  assert.deepEqual(asks(), []);
});

test('without the forge only a landing that is recorded, whole and stands is called landed here', async t => {
  for (const [state, why, lane = /^kept until /] of [
    [{ unlocked: true }, /may not go out: the flow log was let go early.*Ask the steward whether/],
    [{ unrecorded: true }, /not recorded here: .*NOT RECORDED.*for the steward to say/],
    [{ stands: [1, '{"stands":false,"reason":"not-recorded"}'] }, /not-recorded.*When the forge answers, the same command without --forge away records the landing/],
    [{ halted: true }, /it is not called landed: landing-halted.*A person lifts the stop/],
    [{ stoppedBy: 'SIGTERM', exit: 143 }, /epr was ended by SIGTERM.*When the forge answers, the same command without --forge away/],
    [{ takenBack: true }, /dev here is not at the candidate/],
    [{ takenBackLater: true }, /dev here is not at the candidate/],
    [{ takenBackLast: true }, /dev here is not at the candidate any more/],
    [{ laneTakenLater: true }, /not called landed: the lane is not held any more/, /^not held any more/],
  ]) {
    const { set, leave, asks } = outage(t);
    set(state);
    const w = await leave();
    assert.deepEqual([w.code, w.state, asks()], [4, 'unknown', []], `${JSON.stringify(state)} ${w.why}`);
    assert.match(w.why, why);
    assert.doesNotMatch(w.why, /the same command again/i);
    assert.match(w.lane, lane);
  }
});

test('only the word away is taken for the forge', async t => {
  const { A, go, tips } = world(t);
  const w = await go({ args: { forge: 'gone' } });
  assert.deepEqual([w.code, w.state, w.lane, w.log, tips()], [3, 'stopped', 'not asked for', [], [A, A]]);
});

test('the tip is read without the lane, and a read that breaks changes no ordinary landing', async t => {
  const { go } = world(t);
  const w = await go();
  const at = w.log.flatMap((entry, i) => (entry === 'tip' ? [i] : []));
  assert.deepEqual([at.length, at[0] < w.log.indexOf('berth claim'), at[1] > w.log.indexOf('berth release')], [2, true, true], w.log.join());
  // This file is written before each program of the device is chosen, and here it cannot be any more.
  const { C, dir, root, hook, set, tips, read, go: goOn } = world(t);
  const reads = join(dir, 'reads');
  mkdirSync(reads);
  set({ releaseRemoves: reads });
  hook(HELD);
  const broke = await goOn({ env: { GATE_DEVICE_EPR_READS: join(reads, 'log') } });
  assert.deepEqual([broke.code, broke.state, broke.lane, tips(), read().lease], [0, 'landed', 'released', [C, C], null], broke.err);
  assert.match(broke.err, /could not land without the forge from here: ENOENT/);
  assert.match(readFileSync(join(root, '.git/landing/settle.log'), 'utf8'), / landed /);
});

test('a tip that epr could not keep is said, and changes no ordinary landing', async t => {
  for (const [tip, why] of [[[2, ''], /could not land without the forge from here: no answer/], [[1, '{"tip":null,"state":"conflict"}'], /not confirmed \(conflict\)/]]) {
    const { C, go, set, tips } = world(t);
    set({ tip });
    const w = await go();
    assert.deepEqual([w.code, w.state, tips(), asked(w, 'tip')], [0, 'landed', [C, C], 2], w.err);
    assert.match(w.err, why);
  }
});
