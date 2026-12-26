#!/usr/bin/env node
// Accept one offered landing on dev on this device, and hand it to the forge. (Station F3-ready-off.)
//
// Before it, by hand, because the worktree can only stand at a commit that is here already:
//   landing-candidate.mjs take origin <predecessor> <candidate>
//   brit worktree add --detach <dir> <candidate>, then pnpm install in it, which brings the hook
//
// One process for one landing and its push, in this order:
//   0. epr judges the checkout that is named here. No worktree of this repository has dev checked out: its files would stay behind when dev moves, and
//      the next commit there would undo the landing. Both are asked before the lane is, and again in step 4
//   1. claim dev-integration for the caller's session, with the push hook's own words, and wait until
//      the claim is effective. A lane that the session held before is renewed, and is not released here.
//      Each claim names the one that it renews, or that there is none, and berth refuses any other
//   2. bring the candidate (landing-candidate.mjs, take)
//   3. the forge's dev is the predecessor
//   4. the worktree that will push is clean, is at the candidate, pushes to the judged address and has the
//      hook, and the programs beside this file are the predecessor's. That address has to mean the same place
//      in every worktree, so both reach it by the same ssh, http, url, gitoxide and remote settings, and none
//      of these names a place by a relative path. brit gets no GIT_
//      variable from the caller, because the checks get none: a login that only such a variable gives does not work
//   5. `epr flow landing move`: every judgement about the landing is made there, and local dev moves
//   6. the forge's dev is still the predecessor, the lane is still held, and dev here is at the candidate
//   7. `epr flow landing stands`: may what moved here still go out? It asks the mode, the stops, the grant,
//      the lander, reds and this device's record of the landing once more. Without a clear yes, no push
//   8. the ordinary push of exactly that commit from the worktree, with a hook of our own around the
//      worktree's (a file made for this one push, which runs landing-push.mjs). The worktree's hook runs as for
//      any other push to dev, with its gates, and renews the lane as this session once more. When it has ended
//      well, ours asks whether it said anything, whether brit pushes exactly this from the predecessor to
//      the judged address, whether the worktree and dev here are at the candidate, whether the lane is still
//      the lease of step 1, then question 7, and whether berth counts that lease. brit sends nothing without a
//      clear yes to each. Beside it, question 7 and whether berth counts the lease are asked every 30 seconds
//      (LANDING_DEV_ASK_S, 30 at most), only to end a push early. A lost lane ends it: another lease, one that
//      berth holds back, any refusal of a renewal but one that can pass by itself, two minutes of the push
//      without a yes from berth, or a whole ttl without a renewal that the other devices could hear of
//   9. read the forge back, and the worktree. If the hook has rebased it, this is no success
//  10. release the lane, by the time of this claim, so that nobody else's lease is ever given back. A lease
//      that this run did not begin with is neither released nor renewed, and none is claimed after a loss
//  11. write the hook's own kind of line to <git-common-dir>/landing/settle.log. The hook writes none for a
//      push whose session holds the lane. It says `landed` only where the answer does. Where the hook has a
//      landing intent of its own, it still watches the forge after the push and settles that intent
//
// Once dev has moved here and the forge does not have it, this device is ahead. The answer says so with
// both tips, the lane is renewed once and left to run out, and dev is not moved back: other work may stand
// on it by then. The same command again finishes it, because the move then answers `already-there`. It
// knows the lane that an earlier run left by its note, and releases that one. One session runs one of these
// at a time, so the run that left that note has ended.
//
// SIGINT, SIGTERM, SIGHUP and SIGQUIT end a wait and a push, with all that the push has started. brit is killed
// for it, as for every no that comes during a push: at a first signal it goes on, and could still send. epr is told
// with one SIGTERM when it runs the move, also when the lane is lost meanwhile, and is waited for: it ends at
// once while nothing can have moved, and after that it finishes and records what was done. After any of them
// the steps above decide whether the lane is released or left. A process that is killed outright releases
// nothing: its lane ends with the lease, after BERTH_PREPUSH_TTL_S (600 seconds, as in the hook) without a
// renewal. Its push may still run, and nothing here looks for it. The hook of that push asks all of step 8
// by itself, and berth has to find the same session for it.
//
// What it cannot see:
//   - who has pushed to dev without the lane. The forge takes only a fast-forward, so such a push makes
//     this one fail. The hook then rebases the worktree, and the answer names the commit it is at.
//     Every commit after that is a new candidate, with an offer of its own
//   - a stop that reaches this device after the last yes. brit then connects again and sends. Before that it
//     waits for other brit writers in this repository, for 600 seconds or more, and no setting makes that
//     shorter for one push. The questions every 30 seconds go on meanwhile and can end it. Question 7 is
//     asked once more when the forge has the candidate, unless our hook had refused: `why` names a no
//   - someone who changes a program here after step 4 has compared it, or who takes the file
//     of our hook away. brit sends without a hook that is not there; then the answer is `ungated`
//   - a program that the push started and that has left it, once what had started it has ended
//   - someone else who sends this very commit after the last yes. The answer is `landed` then too
//   - a grant that ends while epr moves dev. The move can come up to about 13 seconds after that end
//   - a Ctrl-C in the last milliseconds before the commit is sent. It can come too late, and then the commit
//     is out. `why` names it when the forge is seen to have the commit
//   - a renewal in the same seconds as the hook's claim. Berth's store can be busy then, and the hook
//     refuses the push; the same command again finishes it
//   - what a Ctrl-C did to a move, when epr does not say it. A terminal sends it to epr too. If epr answers that
//     dev has moved, and it has, this is a stop before the push. Without an answer it is `unknown`
//   - whether the worktree's hook ran every gate. It looks for that hook's own lines and nothing more
//
// With `--forge away` the landing is made on this device alone, while the forge gives no answer. Ask another device
// first: if one still reaches the forge, that one lands. The steps are the same up to the move, with these changes:
//   - this program reads no forge. epr does, once before the lane is claimed and once before the move, and it refuses
//     when it hears anything. It also asks whether this device can go on from the predecessor: that was the
//     forge's tip when epr last read it, and no landing is on record since that the predecessor lacks
//   - the candidate has to be held here already: `landing-candidate.mjs unpack` reads it from a file
//   - after the move question 7 is asked, nothing is pushed, and the lane is released, so that another device can
//     follow with the same option under a permission of its own
// The answer is `landed-here`. When the forge is back, the same command without the option sends the commit, with the
// hook and every question of a push. Until then no other landing is made without the forge: epr refuses it.
// For that day an ordinary run has epr read the forge and keep the tip, before the lane is claimed and after it was
// given back. When that fails, it is said and changes nothing.
//
// By hand: node genesis/orchestrator/landing-dev.mjs [--root <repo>] --worktree <dir> --remote origin
//   --lander <did> --grant <cid> --predecessor <commit> --candidate <commit> [--forge away]
// prints one JSON object: { state, ref, remote, predecessor, candidate, local, forge, lane, why? }, with
// local and forge as they were last read. Progress goes to stderr.
// The remote is always origin: the checks of the move have read that one.
// --root is the checkout that this device's peer daemon serves: epr judges that one, whatever it is told.
// Exit 0: `landed`: our hook said its last yes in this push, the push ended well, and the forge has the candidate.
// Or `already-there`: the forge has it, and this run began no push or our hook refused it. 3: `stopped`, and dev
// did not move here. 4: a person has to look: `not-on-forge` (dev moved here only, and may have gone on since),
// `unknown` (also when dev here left the candidate, when the forge could not be read or its tip not be placed, or when
// the forge has the candidate after a push that did not end well and that our hook had not refused, or when our hook
// had said yes and the forge is not seen to have it: the commit can still arrive then), or `ungated`
// (the push went through without the last yes, so brit ran no hook of ours: neither a gate nor the last question
// is known to have run). 5: `landed-here`, with `--forge away` alone: dev moved here, the landing is recorded and stands,
// and it still has to go to the forge. Nothing calls this by default.
import { spawn } from 'node:child_process';
import { createHash, randomUUID } from 'node:crypto';
import { accessSync, appendFileSync, constants, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { deviceEpr } from './device-epr.mjs';
import { readStat, snapshot } from './gate-stop.mjs';
import { carryCandidate } from './landing-candidate.mjs';
import { requireOwnCode } from './landing-checks.mjs';
import { britEnv, britRunner, forgeTip, twoAddresses } from './landing-mirror.mjs';
import { git } from './suite-inventory.mjs';

const REF = 'refs/heads/dev';
const REMOTE = 'origin';
const LANE = 'dev-integration';
const NOTE = 'landing-dev';
/** The note of a lease that a run of this program left. A person's own note can begin with the same word. */
const LEFT = /^landing-dev (?:[0-9a-f]{40}|[0-9a-f]{64})$/;
// What follows a refusal is what stands in the way, or the check that did not hold: `a signed pass proves x`.
const NAMED = 'epr names: ';
const OURS = join(import.meta.dirname, 'landing-push.mjs');
const SAME = 'the same command again finishes the landing';
const LATER = 'when the forge answers, the same command without --forge away finishes the landing';
const UNLOCKED_CURE = 'Nothing goes out in this run. Ask the steward whether it may go out by an ordinary push';
/** What a person does after epr refused for a reason. For any other, the steward is asked. */
const CURES = {
  'landing-halted': `A person lifts the stop, and then ${SAME}`,
  'switched-off': `Landings are switched off. Ask the steward: once they are switched on again, ${SAME}`,
  'not-recorded': 'The same command again records the landing, and then finishes it',
  'moved-unlocked': UNLOCKED_CURE,
  baseline: `W${LATER.slice(1)}`,
  ...Object.fromEntries(['grant-ended', 'grant-outside-window', 'grant-absent'].map(reason => [reason, 'The permission does not hold any more, so the same command cannot finish the landing. Ask the steward what becomes of it'])),
  ...Object.fromEntries(['halt-view-unknown', 'lander-view-incomplete', 'clock-behind-fold', 'offer-not-seen', 'standing-unknown', 'checks-unavailable', 'gate-unavailable', 'disk-busy', 'busy'].map(reason => [reason, `Once this device can tell, ${SAME}`])),
};
const cureOf = reason => (Object.hasOwn(CURES, reason) ? CURES[reason] : 'The same command would be refused again. Ask the steward what becomes of the landing');
/** How long a push goes on while berth does not say that the lane counts. One question can take a minute. */
const PATIENCE_MS = 120_000;
/** While a new head of a device is taken in, or the disk is flooded, epr answers one of these for a moment. */
const PASSING = ['halt-view-unknown', 'lander-view-incomplete', 'disk-busy'];
const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const NAMES = ['worktree', 'remote', 'lander', 'grant', 'predecessor', 'candidate'];
/** How a line of our own hook begins. */
export const SAID = '[landing-push] ';
/** Whether what was heard ends inside the last word of our own hook, and that word can have been its yes. */
const cutShort = heard => {
  const last = heard.slice(heard.lastIndexOf('\n') + 1);
  return last !== '' && (SAID.startsWith(last) || (last.startsWith(SAID) && !last.startsWith(`${SAID}no: `)));
};
export const tail = text => String(text ?? '').trim().split('\n').filter(Boolean).slice(-3).join(' | ').slice(0, 600);

/** The signals that end a run, and the exit of a program that one of them ended. */
export const SIGNALS = { SIGHUP: 129, SIGINT: 130, SIGQUIT: 131, SIGTERM: 143 };

/** Adds to `tree` what its processes have started. A process id that is another process by now adds nothing. */
function grow(tree, all = snapshot()) {
  for (let grew = true; grew;) {
    grew = false;
    for (const stat of all.values()) {
      const parent = tree.get(stat.ppid);
      if (!tree.has(stat.pid) && parent && all.get(stat.ppid)?.start === parent.start) { tree.set(stat.pid, stat); grew = true; }
    }
  }
  return tree;
}
/** `child` and all it has started: the hook's gates run in sessions of their own. */
export function treeOf(child) {
  const all = snapshot();
  return grow(new Map([[child.pid, all.get(child.pid)]]), all);
}

/** Whether a program that was started here still runs. */
const alive = child => child.pid !== undefined && child.exitCode === null && child.signalCode === null;

/**
 * Ends them with `first`, and after ten seconds outright. Done when none is left, or two seconds after they were
 * killed. `child`, of which they come, gets each signal by its handle at once: /proc can fail to show it.
 */
export function endAll(tree, first = 'SIGTERM', child = null) {
  const send = signal => {
    if (child && alive(child)) child.kill(signal);
    for (const [pid, stat] of tree) if (pid !== child?.pid && stat && readStat(pid)?.start === stat.start) try { process.kill(pid, signal); } catch { /* it has ended */ }
  };
  const left = () => (child && alive(child)) || [...tree].some(([pid, stat]) => { if (pid === child?.pid) return false; const now = stat && readStat(pid); return now?.start === stat?.start && now && now.state !== 'Z'; });
  send(first);
  const kill = Date.now() + 10_000;
  let killed; // since when. A device that slept is past every other time at once
  // This keeps the process here until then.
  return new Promise(done => {
    const timer = setInterval(() => {
      if (child && alive(child) && !tree.get(child.pid)) tree.set(child.pid, readStat(child.pid));
      grow(tree);
      if (!left() || Date.now() > killed + 2000) { clearInterval(timer); done(); } else if (Date.now() > kill) { send('SIGKILL'); killed ??= Date.now(); }
    }, 200);
  });
}

/**
 * Runs a program beside the timers and signals of this one: `{ status, signal, out, err }`, with status null
 * when a signal ended it. `stop` ends it with all it has started, and so does the `timeout`; that is waited for.
 * One that is there even then is left, with status null. `tell` sends one SIGTERM to the program alone.
 * With `outright` the program itself gets no signal that it could only note: brit goes on at a first SIGTERM, and
 * could still send. It is held, and killed as soon as what it has started is known.
 */
export function start(command, args, { cwd, env = britEnv(), timeout, stop, tell, heard, outright } = {}) {
  // One that is aborted already says so no second time.
  if (stop?.aborted) return Promise.resolve({ status: null, signal: null, out: '', err: '' });
  return new Promise(done => {
    let child;
    try {
      child = spawn(command, args, { cwd, env, stdio: ['ignore', 'pipe', 'pipe'] });
      if (!child.stdout || !child.stderr) throw new Error(`${command} could not be started`);
    } catch (error) {
      // Most failures come as an event. One for want of memory is thrown, and one for want of files has no streams.
      child?.on('error', () => {});
      done({ status: null, signal: null, out: '', err: error.message });
      return;
    }
    const said = { out: '', err: '' };
    for (const [name, stream] of [['out', child.stdout], ['err', child.stderr]]) stream.setEncoding('utf8').on('data', text => { said[name] += text; heard?.(text); });
    let left = null;
    let ending = Promise.resolve();
    const endTree = tree => { ending = Promise.all([ending, endAll(tree, 'SIGTERM', child)]); };
    const shut = () => { child.stdout.destroy(); child.stderr.destroy(); };
    const end = async () => {
      if (outright) child.kill('SIGSTOP');
      let tree;
      try { tree = treeOf(child); } finally { if (outright) child.kill('SIGKILL'); }
      endTree(tree);
      await ending;
      if (!alive(child)) return;
      said.err += `\n${command} could not be ended`;
      shut();
      child.unref();
      finish(null);
    };
    const once = () => { left = treeOf(child); child.kill('SIGTERM'); };
    // Not spawn's own: a program that does not end at one signal would be waited for without an end.
    const timer = timeout && setTimeout(end, timeout);
    const finish = (status, signal = null) => {
      clearTimeout(timer);
      stop?.removeEventListener('abort', end);
      tell?.removeEventListener('abort', once);
      ending.then(() => done({ status, signal, ...said }));
    };
    child.on('error', error => { said.err += error.message; finish(null); });
    child.on('close', finish);
    child.on('exit', (status, signal) => {
      // It ended at once, so nothing waits for what it had started any more.
      if (left && signal === 'SIGTERM') endTree(left);
      // Something that the hook left running can hold the pipes open.
      setTimeout(() => { shut(); finish(status, signal); }, 2000).unref();
    });
    stop?.addEventListener('abort', end, { once: true });
    tell?.addEventListener('abort', once, { once: true });
  });
}

const landing = (verb, { root, lander, grant, predecessor, candidate }) => ['flow', 'landing', verb, '--root', root, '--lander', lander, '--grant', grant, '--ref', REF, '--predecessor', predecessor, '--candidate', candidate, '--json'];

/** Why what moved here may not go to the forge now, with what is done `then`, and the cure; or nothing. */
export async function barred(asked, then, stop) {
  let r, said;
  for (let tries = 0; ; tries += 1) {
    r = await start(deviceEpr(), landing('stands', asked), { cwd: asked.root, timeout: 120_000, stop });
    said = null;
    try { said = JSON.parse(r.out); } catch { /* it broke, was ended, or is older than this question */ }
    if (!PASSING.includes(said?.reason) || tries === 4 || stop.aborted) break;
    await pause(2000, null, { signal: stop }).catch(() => {});
  }
  if (r.status === 0 && said?.stands === true) return;
  const reason = said?.stands === false && said.reason;
  if (!reason) return [`epr did not say whether the landing still stands, so ${then}: ${tail(r.err || r.out) || 'no answer'}`, `When epr can answer, ${SAME}`];
  return [`The landing may not go out now, so ${then}: ${reason}${said.why?.length ? `; ${NAMED}${[].concat(said.why).join('; ')}` : ''}`, cureOf(reason)];
}

/**
 * Why no landing can begin by the mode, or null. The move asks again and decides: this only keeps a device whose
 * landings are off from claiming the lane, which holds up everyone's pushes, for a move that will be refused.
 */
async function switchedOff(root, stop) {
  const r = await start(deviceEpr(), ['flow', 'landing', 'mode', '--root', root, '--json'], { cwd: root, timeout: 60_000, stop });
  let said = {};
  try { said = JSON.parse(r.out) ?? {}; } catch { /* no answer */ }
  if (r.status === 0 && said.on === true) return null;
  if (r.status === 1 && said.on === false) return 'switched-off';
  return `whether landings are switched on could not be read: ${words(r)}`;
}

/**
 * Has epr read the forge's dev and keep what it said, for a landing without the forge: `{ heard, tip, state }`,
 * `{ silent, why }` when epr ended by itself and named no tip, or `{ why }` when it did not get that far. epr is the
 * only one that writes it down. It ends by itself well within this time, and then leaves no program of its own behind.
 */
async function askTip(root, stop) {
  try {
    const r = await start(deviceEpr(), ['flow', 'landing', 'forge-tip', '--root', root, '--ref', REF, '--json'], { cwd: root, timeout: 120_000, stop });
    let said;
    try { said = JSON.parse(r.out); } catch { /* no answer */ }
    // What was heard counts, however epr ended after it.
    if (typeof said?.state === 'string') return { heard: true, tip: said.tip ?? null, state: said.state };
    return { silent: r.status === 2 && !r.out.trim(), why: words(r) };
  } catch (error) { return { why: error.message }; }
}

/** Berth holds back a lease whose holder has not heard from another device. A renewal cannot end that. */
export const fenced = r => [1, 3].includes(r.status) && `${r.err}${r.out}`.includes('self-demoted: no head from');
const words = r => tail(r.err || r.out) || 'no answer';
/** Asks berth again while another process keeps its store busy. */
async function berth(args, { cwd, stop }) {
  for (let tries = 0; ; tries += 1) {
    const r = await start('berth', args, { cwd, timeout: 60_000, stop });
    if (r.status === 0 || taken(r) || !r.err.includes('lock-timeout') || tries === 3 || stop?.aborted) return r;
    await pause(2000, null, { signal: stop }).catch(() => {});
  }
}
/** The session that berth finds for this process, and its lease of the lane if it has one; or `{ why }`. */
export async function readLease(options) {
  const r = await berth(['session-show'], options);
  if (r.status !== 0) return { why: `berth finds no session for this process: ${words(r)}` };
  try { const { leases, mooring } = JSON.parse(r.out); return { lease: leases[LANE], session: mooring.session }; } catch { return { why: `berth finds no session for this process: ${words(r)}` }; }
}
/**
 * Whether berth said no for good. Every refusal is one, but for those after which it keeps the lease and the next question can go
 * well: the other devices have not confirmed yet, or berth could not read what they said.
 */
const taken = r => r.status === 3 && /REFUSED — (?!unconfirmed\b|this device's lease on |the steward lease view |override on the record, but )/.test(r.err);
/** Asks berth whether this session's claim of the lane counts on all devices: status 0 is yes, 3 is no, and others may change. */
export const checkLane = (options, ttl = 600) => berth(['claim', LANE, '--check', '--class', 'verify', '--ttl', String(ttl)], options);
/** Why `lease` is not the one that was claimed at `claimedAt`, or does not hold any more; or nothing. */
export function lostLease(lease, claimedAt) {
  if (!lease) return 'this session does not hold the lane any more';
  if (Number(lease.claimed_at) !== Number(claimedAt)) return 'the lane was lost and then taken again, so another landing may have come between';
  if (!(Number(lease.since) + Number(lease.ttl_s) > Date.now() / 1000)) return 'the lease of the lane has run out';
}

/**
 * Makes this the only run for `session`, until the answer is closed or this process ends in any way: a
 * socket name without a file is the kernel's, so none is left behind. Says why it is not the only one.
 */
function alone(session) {
  return new Promise(done => {
    const server = createServer();
    server.on('error', error => done({ why: error.code === 'EADDRINUSE' ? 'another landing-dev of this session runs now: wait for its answer' : `whether another landing-dev runs could not be asked: ${error.message}` }));
    server.listen(`\0landing-dev-${createHash('sha256').update(session).digest('hex')}`, () => { server.unref(); done({ server }); });
  });
}

/**
 * dev-integration for the session that berth finds for this process. The hook is a descendant of this
 * process with the same environment, so berth finds the same one there: no session is named here, because
 * a named one could be another than the hook's.
 */
function openLane({ root, candidate, stop, say }) {
  const ttl = Number(process.env.BERTH_PREPUSH_TTL_S) || 600;
  const period = ttl * 1000 / 3;
  let marks = true; // whether the claim is a new one, which gets our note. A renewal keeps the note that is there
  let theirs = false; // whether another claim of this session came before our first one
  let before = null; // the time of a claim that the session had made already
  let token = null; // the time of the claim that holds the lane
  let sure = Date.now(); // when the renewal was asked for that last went well
  let since = sure; // when the claim was asked for that berth last agreed to
  let counted = Infinity; // when berth last counted it, while a push is watched
  let known = false; // whether a claim of this run told its time. From then on another time means that it was lost
  let mine = false; // whether the lane was held once
  let held = false;
  let asked = false;
  let only; // that no other run of this session is there
  const lost = new AbortController();
  let timer, due;
  let turn = Promise.resolve();
  const ask = (...args) => berth(args, { cwd: root });
  const lease = () => readLease({ cwd: root });
  const lose = why => { held = false; if (!lost.signal.aborted) lost.abort(why); return { status: null, out: '', err: lost.signal.reason }; };
  /** Whether a yes is missing for too long. An answer that comes after that, as when this device slept, is too late. */
  const overdue = () => {
    if (Date.now() >= sure + ttl * 1000) lose('the other devices have heard of no renewal for the whole time of the lease');
    else if (Date.now() > counted + PATIENCE_MS) lose(`berth has not said for ${PATIENCE_MS / 1000} seconds that the lane counts on all devices`);
    return lost.signal.aborted;
  };
  const claimNow = async () => {
    if (lost.signal.aborted) return lose();
    if (known) {
      // Berth would claim a free lane anew where a renewal was meant.
      const shown = await lease();
      if (shown.why) {
        // Which lease a claim would renew is not known now.
        held = false;
        due = Date.now() + Math.min(10_000, period);
        return { status: null, out: '', err: shown.why };
      }
      const why = lostLease(shown.lease, token);
      if (why) return lose(why);
    }
    // Once the lane is lost, nothing waits for its renewal.
    // Berth itself refuses any other claim of this session than the one that is meant, under the lock that writes it.
    const fresh = marks && !known;
    // Berth counts the lease from some time after this. From its answer on would be too long: it can come late.
    const sent = Date.now();
    const r = await berth(['claim', LANE, '--class', 'verify', '--ttl', String(ttl), '--offline-ok', '--expect', fresh ? 'none' : token, ...(fresh ? ['--note', `${NOTE} ${candidate}`] : [])], { cwd: root, stop: lost.signal });
    const at = /claimed_at=(\d+(?:\.\d+)?)/.exec(r.out + r.err)?.[1] ?? token;
    if (known && Number(at) !== Number(token)) return lose(lostLease({ claimed_at: at }, token));
    const other = r.status === 3 && r.err.includes(`${LANE}: REFUSED — not the expected claim`);
    if (known && other) return lose(words(r));
    // Berth can also give a lease back and claim it anew by itself, when a silent device is back.
    if (!known && (other || (!fresh && Number(at) !== Number(token)))) {
      theirs = true;
      return lose(`another claim of this session came just before this one, and it is left alone: ${words(r)}`);
    }
    token = at;
    known = Boolean(token);
    // Berth keeps a renewed lease that it could not announce to the other devices, and so does the hook.
    held = r.status === 0 || (r.status === 1 && r.err.includes(`${LANE}: renewed here, but `));
    due = Date.now() + period;
    if (r.status === 0) since = sent;
    if (mine && r.status === 0) { if (overdue()) return lose(); sure = since; if (overdue()) return lose(); }
    if (!held && mine) {
      if (fenced(r) || taken(r)) return lose(words(r));
      // A renewal can fail for a moment and leave the lease as it is.
      const shown = await lease();
      if (!shown.why && lostLease(shown.lease, token)) return lose(words(r));
      due = Date.now() + Math.min(10_000, period);
    }
    return r;
  };
  /** One after the other: two claims at once would make one of them find berth's store busy. */
  const claim = () => (turn = turn.then(claimNow));
  const renew = () => { due = Infinity; claim().then(r => { if (!held) say(`the lane was not renewed: ${words(r)}`); }); };
  return {
    /** Aborted once the lane was lost, with the reason. */
    lost: lost.signal,
    /** Claims the lane and keeps it renewed. Says why it is not held; or nothing. */
    async take() {
      const can = await ask('capabilities');
      if (can.status !== 0 || !can.out.split(/\s+/).includes('claim-expect')) return `this berth cannot renew one claim and no other, so it is too old for a landing: ${can.status === 0 ? 'it does not name claim-expect' : words(can)}`;
      const shown = await lease();
      if (shown.why) return shown.why;
      // Before the first claim: the lease of a run that is alive is neither renewed nor released here.
      only = await alone(String(shown.session));
      if (only.why) return only.why;
      asked = true;
      // Berth shows a lease that has run out too, and gives a new one in its place.
      const live = shown.lease && (shown.lease.ttl_s == null || !lostLease(shown.lease, String(shown.lease.claimed_at)));
      if (live) token = String(shown.lease.claimed_at);
      marks = !live;
      if (live && !LEFT.test(shown.lease.note)) before = Number(shown.lease.claimed_at);
      let r = await claim();
      /** As the hook does with a lease that no renewal can help: gives it back, and claims afresh. */
      const afresh = async () => {
        const given = await ask('release', LANE, '--expected-claimed-at', token);
        // Then it can still be there, here or for the other devices.
        if (given.status !== 0 || !given.out.includes(': released by ')) { r = given; return; }
        token = null;
        known = false;
        marks = true;
        r = await claim();
      };
      // An earlier run left it.
      if (fenced(r) && live && !before) await afresh();
      // A device that is silent: berth has written its override, which counts after ttl, skew and margin.
      const last = Date.now() + (ttl + 100) * 1000;
      const waits = () => r.status === 3 && r.err.includes('— override on the record') && !r.err.includes("this device's peer daemon is not running");
      if (waits()) say(`the lane waits for a silent device: ${words(r)}`);
      // Only a renewal that the other devices were told of counts from now on for a whole lease.
      let counts = r.status === 0;
      while (!counts && (waits() || held) && !stop.aborted && Date.now() < last) {
        await pause((Number(process.env.BERTH_OVERRIDE_POLL_S) || 10) * 1000, null, { signal: stop }).catch(() => {});
        if (stop.aborted) break;
        const check = await checkLane({ cwd: root }, ttl);
        if (stop.aborted) break;
        if (check.status === 3) { r = check; break; }
        if (check.status !== 0 && Date.now() < due) continue;
        r = await claim();
        // The silent device is back, and berth exchanges no claim that was named. One made by hand waits on.
        if (!before && r.status === 3 && r.err.includes('only a new claim could withdraw it')) await afresh();
        counts = r.status === 0;
      }
      held = held && counts;
      if (!held) return `the lane was not given: ${words(r)}`;
      mine = true;
      sure = since;
      if (overdue()) return `the lane was not given: ${lost.signal.reason}`;
      timer = setInterval(() => { if (!overdue() && Date.now() >= due) renew(); }, Math.min(1000, period));
    },
    /** Asks for it once more, now. */
    async confirm() {
      const r = await claim();
      return held ? null : `the lane ${lost.signal.aborted ? 'is not held any more' : 'could not be renewed'}: ${words(r)}`;
    },
    /** Whether a push runs. While it does, berth has to say again and again that the lane counts. */
    pushing(runs) { counted = runs ? Date.now() : Infinity; },
    /** Asks berth whether the lane counts on all devices. */
    async watch(stop) {
      const r = await checkLane({ cwd: root, stop }, ttl);
      if (stop.aborted) return;
      if (r.status === 0) { if (!overdue()) counted = Date.now(); }
      else if (r.status === 3 || fenced(r)) lose(words(r));
    },
    /** The hook claims it now, so this process keeps out of its way. */
    hookClaims() { due = Date.now() + period; },
    /** The time of the claim that this run began with. */
    token: () => token,
    /** How many seconds the claim is old. */
    age: () => (token ? Math.max(0, Math.round(Date.now() / 1000 - token)) : 0),
    /** Says what became of the lane. `leave` lets the lease run out instead. */
    async close(leave) {
      try { return await this.settled(leave); } finally { only?.server?.close(); }
    },
    async settled(leave) {
      if (!asked) return 'not asked for';
      clearInterval(timer);
      await turn;
      if (theirs) return `not held: ${lost.signal.reason}`;
      if (leave && mine) {
        const r = await claim();
        return held ? `kept until ${new Date(since + ttl * 1000).toISOString()}` : `${lost.signal.aborted ? 'not held any more' : 'not renewed, it ends with its lease'}: ${words(r)}`;
      }
      if (!token) {
        // A claim that was ended before it answered may have written its lease.
        const left = await lease();
        if (left.why) return `not known: a claim of this run ends with its lease: ${left.why}`;
        if (left.lease?.note === `${NOTE} ${candidate}`) token = String(left.lease.claimed_at);
      }
      if (before && (!token || Number(token) === before)) {
        if (lost.signal.aborted) return `not held any more: ${lost.signal.reason}`;
        // Berth itself gives back a lease that another device has won.
        const now = await lease();
        if (now.why) return `held before, and not known now: ${now.why}`;
        return Number(now.lease?.claimed_at) === before ? 'held before, and kept' : 'not held any more: berth gave it back';
      }
      if (!token) return 'not held';
      const r = await ask('release', LANE, '--expected-claimed-at', token);
      if (r.status !== 0) return `not released, it ends with its lease: ${words(r)}`;
      // Berth ends well too when the lease is another one by now.
      return r.out.includes(': released by ') ? 'released' : `not held any more: ${words(r)}`;
    },
  };
}

/**
 * One line in the log where the hook tells what became of a push, in the hook's form. It writes there itself
 * unless this session holds the lane, and then it says that the lane stays held.
 */
function settle({ root, push, predecessor, candidate, state, forge, lane, held }) {
  const said = `${push.out}\n${push.err}`;
  if (said.includes(`Phase L: ${LANE} claimed in `)) return; // The hook writes its own line about a lane of its own.
  if (!said.includes('it stays held after the push') && !['landed', 'ungated'].includes(state)) return;
  const result = state === 'landed' ? 'landed' : forge === predecessor && state === 'not-on-forge' ? 'did-not-land' : 'unconfirmed';
  const reason = result === 'unconfirmed' ? ` reason=${forge ? state : 'remote-unreadable'}` : '';
  const released = lane === 'released' ? 'ok' : /^(?:held before, and )?kept/.test(lane) ? 'kept' : lane.startsWith('not held') ? 'not-held' : `failed:${lane}`;
  const store = britRunner(root)(['rev-parse', '--path-format=absolute', '--git-common-dir']);
  if (store.status !== 0) throw new Error(tail(store.stderr) || 'the repository could not be read');
  const log = join(store.stdout.trim(), 'landing/settle.log');
  mkdirSync(dirname(log), { recursive: true });
  appendFileSync(log, `${new Date().toISOString().replace(/\.\d+Z$/, 'Z')} settle ${candidate} ${result} dev=${(forge ?? '').slice(0, 12)} tool=brit${reason} held=${held}s released=${released}\n`);
}

/** Which worktree keeps dev from moving, as a reason; or nothing. brit's list has no form for a program. */
function devOpen(root) {
  const entries = git(['worktree', 'list', '--porcelain', '-z'], { cwd: root }).split('\0\0').map(entry => entry.split('\0'));
  // In any letter case: on some disks `Dev` and `dev` are one branch.
  const open = entries.find(entry => entry.some(line => line.toLowerCase() === `branch ${REF}`));
  return open && `a worktree has dev checked out: ${open[0].slice('worktree '.length)}`;
}

/** The settings that decide which place an address means, as brit reads them in `dir`; or null. */
function wayOut(ask, dir, remote) {
  const text = ask(dir, 'config', 'core', 'ssh', 'gitoxide', 'http*', 'url*', `remote.${remote}.url`);
  if (text === null) return null;
  let section = '';
  const kept = [];
  for (const line of text.split('\n')) {
    if (line.startsWith('[')) section = line;
    else if (line.trim() && !line.startsWith('#') && (!/^\[core\]/i.test(section) || /^\s*(ssh|gitproxy)/i.test(line))) kept.push(`${section} ${line.trim()}`);
  }
  return kept.join('\n');
}

/** Why the worktree cannot push the candidate through the hook; or nothing. */
function unfitWorktree({ root, worktree, candidate, remote, address }) {
  const ask = (dir, ...args) => { const r = britRunner(dir)(args); return r.status === 0 ? r.stdout.trim() : null; };
  const store = dir => ask(dir, 'rev-parse', '--path-format=absolute', '--git-common-dir');
  const home = store(worktree);
  if (!home || realpathSync(home) !== realpathSync(store(root) ?? '/')) return 'the worktree is not one of this repository';
  if (ask(worktree, 'rev-parse', '--verify', 'HEAD^{commit}') !== candidate) return 'the worktree is not at the candidate';
  if (ask(worktree, 'remote', '--name', remote, 'url', '--all', '--push') !== address) return 'the worktree pushes to another address than the one that was judged: correct its push address';
  const way = wayOut(ask, root, remote);
  if (/(?:^|[\s='"])(?:\.{1,2}\/|-[Fi]\s*['"]?(?!none(?:[\s'"]|$)|[\s/~'"$]))/m.test(way ?? '') || /(?:sshCommand|commandWithoutShellFallback)\s*=\s*['"]?[^\s/~'"=$]+\//i.test(way ?? '')) return 'a setting for the way to the forge names a relative path, which is another file in another worktree: give it its whole path';
  if (way === null || wayOut(ask, worktree, remote) !== way) return 'the worktree does not reach the forge by the same settings as the checkout that was judged: give both the same ssh, http, url and remote settings';
  const changes = ask(worktree, 'status', '--porcelain', '--no-write');
  if (changes !== '') return `the worktree is not clean: ${tail(changes) || 'its status could not be read'}`;
  try { accessSync(join(worktree, '.husky/_/pre-push'), constants.X_OK); } catch { return 'the worktree has no executable .husky/_/pre-push, so the push would run no gate: run pnpm install there'; }
}

/**
 * Makes the directory that brit takes our hook from in this one push: `{ dir }`, or `{ why }`. It is none of a
 * checkout, because brit sends without a hook that is not there, and a checkout can change during a push.
 */
function makeHook() {
  let dir;
  try {
    accessSync(OURS, constants.R_OK);
    dir = mkdtempSync(join(tmpdir(), 'landing-push-'));
    const hook = join(dir, 'pre-push');
    const [node, program] = [process.execPath, OURS].map(path => `'${path.replaceAll("'", "'\\''")}'`);
    writeFileSync(hook, `#!/bin/sh\nexec ${node} ${program} "$@"\n`, { mode: 0o700 });
    accessSync(hook, constants.X_OK);
    return { dir };
  } catch (error) { return { dir, why: `our own hook, which asks the last question of a push, could not be made: ${error.message}` }; }
}

/** Why epr would judge another checkout than `root`; or nothing. It judges the one that the device's peer daemon serves. */
function otherCheckout(root) {
  const { XDG_CONFIG_HOME: config, HOME } = process.env;
  const file = join(isAbsolute(config ?? '') ? config : join(HOME ?? '/', '.config'), 'epr/peer/heads.json');
  try {
    const served = JSON.parse(readFileSync(file, 'utf8')).store?.root;
    if (served && realpathSync(served) !== realpathSync(root)) return `epr judges the checkout at ${served}, which the peer daemon of this device serves: give that one as --root`;
  } catch (error) {
    // Without this file no daemon has served any, and epr takes --root.
    if (error.code !== 'ENOENT') return `which checkout epr judges could not be read: ${error.message}`;
  }
}

/** Why the programs that run here are not the ones that were judged; or nothing. The move checks a landing only once, and perhaps in another checkout. */
function otherCode(root, predecessor) {
  try { requireOwnCode({ root, predecessor }); } catch (error) { return error.message; }
}

/** `stop` is an AbortSignal whose reason names what ended the run. */
export async function land({ root, worktree, remote, lander, grant, predecessor, candidate, forge, stop = new AbortController().signal, say = () => {} }) {
  const answer = { state: 'stopped', ref: REF, remote, predecessor, candidate, local: null, forge: null, lane: 'not asked for' };
  if (![predecessor, candidate].every(id => OID.test(id ?? '')) || predecessor === candidate) return { ...answer, why: 'name two different commits by their full ids' };
  if (![worktree, remote, lander, grant].every(value => value && !value.startsWith('-'))) return { ...answer, why: 'name the worktree, the remote, the lander and the grant' };
  if (remote !== REMOTE) return { ...answer, why: `the remote must be ${REMOTE}: the checks read that forge and no other` };
  if (forge !== undefined && forge !== 'away') return { ...answer, why: 'say --forge away, or leave it out' };
  const away = forge === 'away';
  const run = britRunner(root);
  const lane = openLane({ root, candidate, stop, say });
  let leave = false; // whether dev may be ahead of the forge here
  let push = null; // what the push said, once one was begun
  let hook; // the directory of our own hook for it
  let cure; // what a person does after a refused move
  const end = (state, ...why) => { const said = why.filter(Boolean).join('; '); return { state, ...(said && { why: said }) }; };
  const stopped = why => end('stopped', why);
  let moved = false; // whether this run saw dev here at the candidate
  let has = null; // whether the forge has the candidate, or null when that is not known
  const place = tip => {
    answer.forge = tip;
    has = !tip ? null : tip === candidate || (tip !== predecessor && after(tip));
  };
  const readForge = () => {
    if (away) return 'with --forge away only epr reads the forge';
    const { tip = null, why } = forgeTip(run, remote, REF);
    place(tip);
    return why;
  };
  const keepTip = async () => {
    const { state, why } = await askTip(root, stop);
    if (state !== 'known') say(`this device could not land without the forge from here: ${state ? `the tip that epr read is not confirmed (${state})` : why}`);
  };
  const tipHere = () => { const r = run(['rev-parse', '--verify', `${REF}^{commit}`]); return r.status === 0 ? r.stdout.trim() : null; };
  /** Whether the candidate is an ancestor of `tip`, which is another commit; null when it cannot be told. One that is not here is fetched. */
  const after = tip => {
    const ask = () => ({ 0: true, 1: false })[run(['merge-base', '--is-ancestor', candidate, tip]).status] ?? null;
    return ask() ?? (!away && run(['fetch', remote, tip]).status === 0 ? ask() : null);
  };
  const further = () => answer.forge !== candidate && `its dev is at ${answer.forge}, which comes after the candidate`;
  const goneOn = (tip = tipHere()) => Boolean(tip && tip !== candidate && tip !== predecessor && after(tip));
  const ahead = (why, then = `T${SAME.slice(1)}`) => {
    if (away) then = then.replace(/(t)he same command again/gi, (_, t) => `${t === 'T' ? 'W' : 'w'}hen the forge answers, the same command without --forge away`);
    const next = !answer.forge && away ? then
      : !answer.forge ? `Read the forge first. While its dev is at the predecessor, ${SAME}`
      : answer.forge !== predecessor ? 'Someone else has moved the forge: push nothing, and ask the steward which of the two stands'
        : goneOn() ? 'Other work stands on the candidate here already, and this command pushes the candidate alone: ask the steward what goes out'
          : then;
    return end(has === null ? 'unknown' : 'not-on-forge', `${why}. ${has === null ? 'Whether the forge has the candidate could not be told. ' : ''}dev on this device is at ${tipHere() ?? 'a commit that could not be read'}, and on the forge it is ${answer.forge ? `at ${answer.forge}` : 'not known'}. ${next}. dev was not moved back here, and nobody should move it back by hand`);
  };
  const asked = { root, lander, grant, predecessor, candidate };

  const steps = async () => {
    const early = otherCheckout(root) || devOpen(root);
    if (early) return stopped(early);
    const shut = await switchedOff(root, stop);
    if (stop.aborted) return stopped(`ended by ${stop.reason} before anything was done`);
    // An earlier run can have moved dev here and sent it. That one is still settled below, and its lane given back.
    const settled = () => { const here = tipHere(); if (here === candidate || goneOn(here)) readForge(); return has; };
    if (shut && !settled()) {
      if (shut === 'switched-off') cure = cureOf(shut);
      return stopped(shut);
    }
    if (away) {
      const now = await askTip(root, stop);
      if (stop.aborted) return stopped(`ended by ${stop.reason} before anything was done`);
      if (now.heard) {
        // Whether it landed is for the ordinary command to say, which looks at both addresses of the forge.
        place(now.tip);
        cure = CURES.baseline;
        return stopped(`the forge answers, and its dev is ${now.tip ? `at ${now.tip}` : 'not there'}: leave out --forge away`);
      }
      // The move asks the forge again and decides. Here a doubt only spares the lane.
      if (!now.silent) return stopped(`whether the forge answers could not be told: ${now.why}`);
      say(`the forge gives no answer: ${now.why}`);
    } else {
      // Now, because the forge can be gone after the move. Without the lane, because it can take long.
      await keepTip();
      if (stop.aborted) return stopped(`ended by ${stop.reason} before anything was done`);
    }
    say(`claiming ${LANE}`);
    const refused = await lane.take();
    if (refused) return stopped(refused);

    const carried = carryCandidate({ act: away ? 'held' : 'take', root, remote, predecessor, candidate });
    if (carried.state !== 'here') return stopped(`the candidate is not here: ${carried.why}`);
    const unread = twoAddresses(run, remote) || (!away && readForge());
    if (unread) return stopped(unread);
    if (!away) {
      if (has) return end('already-there', 'the forge has it already, and nothing was done here', further());
      if (has === null) return stopped(`whether the forge has the candidate could not be told: its dev is at ${answer.forge}`);
      if (answer.forge !== predecessor) return stopped('the forge is not at the predecessor');
    }
    // As brit prints it, which is as it gives it to a hook.
    const address = run(['remote', '--name', remote, 'url', '--all', '--push']).stdout.trim();
    if (!isAbsolute(address) && !/^(?:[a-z][a-z\d+.-]*:\/\/|(?:[^/:@[\]\s]+@)?(?:\[[^\]\s/]+\]|[^/:[\]\s]+):)./i.test(address)) return stopped(`the address of the forge is ${address || 'empty'}, which is another place in another worktree: give origin its whole path`);
    const unfit = otherCheckout(root) || otherCode(root, predecessor) || devOpen(root) || unfitWorktree({ root, worktree, candidate, remote, address });
    if (unfit) return stopped(unfit);
    if (!away) hook = makeHook();
    if (hook?.why) return stopped(hook.why);
    // The steps above ran without a renewal or a signal being heard, and a fetch can outlast a lease.
    const lost = await lane.confirm();
    if (lost) return stopped(lost);
    if (stop.aborted) return stopped(`ended by ${stop.reason} before the move`);
    if (lane.lost.aborted) return stopped(`the lane was lost before the move: ${lane.lost.reason}`);

    say('asking whether it may land, and moving dev here');
    leave = true;
    let move;
    let done = {};
    for (let tries = 0; ; tries += 1) {
      move = await start(deviceEpr(), [...landing('move', asked), ...(away ? ['--forge-away'] : [])], { cwd: root, tell: AbortSignal.any([stop, lane.lost]) });
      done = {};
      try { done = JSON.parse(move.out); } catch { /* it broke, or was ended */ }
      if (done.outcome !== 'refused' || !PASSING.includes(done.reason) || tries === 4 || stop.aborted || lane.lost.aborted) break;
      await pause(2000, null, { signal: stop }).catch(() => {});
      if (stop.aborted || lane.lost.aborted) break;
    }
    const ended = stop.aborted ? `Ended by ${stop.reason}` : lane.lost.aborted ? `The lane was lost: ${lane.lost.reason}` : null;
    const there = ['moved', 'already-there'].includes(done.outcome);
    // A signal can reach epr when dev has moved already. epr then says both, and has recorded the move.
    const cut = there && (done.stoppedBy || [null, ...Object.values(SIGNALS)].includes(move.status)) && `The move was done, and epr was ended by ${done.stoppedBy ?? 'a signal'}`;
    const gone = (tip = tipHere()) => tip !== candidate && (goneOn(tip) ? ahead(`Nothing was pushed: ${cut || 'the move was done'}, and dev here has gone on from the candidate`) : end('unknown', `${cut || 'The move was done'}, but dev here is not at the candidate: it is at ${tip ?? 'a commit that could not be read'}. Look at it before anything else`));
    const off = there && gone();
    if (off) return off;
    if (!cut && !(there && move.status === 0)) {
      const named = [].concat(done.why ?? []).join('; ');
      const why = [done.reason, named && (done.outcome === 'refused' ? NAMED + named : named)].filter(Boolean).join('; ') || tail(move.err) || 'no answer';
      // epr breaks with an error only before the move, and holds these signals from then on. After that,
      // every failure is part of its answer.
      const before = done.outcome === 'refused' || (!done.outcome && ([1, 2].includes(move.status) || (move.signal in SIGNALS && tipHere() === predecessor)));
      if (!before) {
        return end('unknown', `whether dev moved here is not known: ${why}. ${tipHere() === predecessor
          ? 'dev here was still at the predecessor just now. A move that still runs can change that; the same command again asks anew'
          : 'Look at it before anything else'}`);
      }
      leave = false;
      if (done.reason) cure = cureOf(done.reason);
      return stopped([ended, move.signal ? `epr was ended by ${move.signal} before the move` : `the move was refused: ${why}`].filter(Boolean).join('; '));
    }
    moved = true;
    say(['dev here', done.outcome, ...[].concat(done.why ?? [])].join(': '));

    if (away) {
      const told = [].concat(done.why ?? []).join('; ');
      if (done.unlocked) return ahead(`dev moved here, and it may not go out: ${told}`, UNLOCKED_CURE);
      if (ended || cut) return ahead(ended ? `${ended}, and dev had moved here` : cut);
      if (done.outcome === 'moved' && !done.recorded) return ahead(`The move is not recorded here: ${told || 'epr named no record'}`, 'When the forge answers, the same command without --forge away records the landing. Whether it goes out is for the steward to say');
      const bar = await barred(asked, 'it is not called landed', stop);
      const strayed = gone();
      if (strayed) return strayed;
      const unheld = await lane.confirm();
      if (stop.aborted) return ahead(`Ended by ${stop.reason}, and dev had moved here`);
      if (unheld) return ahead(`It is not called landed: ${unheld}`);
      if (bar) return ahead(...bar);
      leave = false;
      return end('landed-here', told, `nothing was pushed: ${LATER}`);
    }

    const blind = readForge();
    if (has) { leave = false; return end('already-there', 'the forge got it another way after the move here', further()); }
    if (blind || answer.forge !== predecessor) return ahead(blind ?? 'The forge moved before the push');
    if (done.unlocked) return ahead(`Nothing was pushed: ${[].concat(done.why ?? []).join('; ')}`, UNLOCKED_CURE);
    if (ended || cut) return ahead(ended ? `${ended} before the push` : cut);
    if (done.outcome === 'moved' && !done.recorded) return ahead(`The move is not recorded here, so nothing was pushed: ${[].concat(done.why ?? []).join('; ') || 'epr named no record'}`, 'The same command again records the landing, and then finishes it');
    const unheld = await lane.confirm();
    const bar = !unheld && await barred(asked, 'nothing was pushed', stop);
    if (stop.aborted) return ahead(`Ended by ${stop.reason} before the push`);
    if (unheld) return ahead(`Nothing was pushed: ${unheld}`);
    const strayed = gone();
    if (strayed) return strayed;
    if (bar) return ahead(...bar);

    say('pushing, with the hook');
    const no = new AbortController();
    let late = null; // why the push was ended, and the cure
    const looks = new Set();
    const refuse = why => { if (late || stop.aborted) return; late = why; no.abort(); say(why[0]); };
    const look = () => {
      const one = barred(asked, 'the push was ended', stop).then(why => { if (why) refuse(why); }).finally(() => looks.delete(one));
      looks.add(one);
    };
    const over = new AbortController();
    let watching = false;
    const watch = () => { watching = true; lane.watch(over.signal).finally(() => { watching = false; }); };
    lane.pushing(true);
    const asks = setInterval(() => { if (!looks.size) look(); if (!watching) watch(); }, Math.min(30, Number(process.env.LANDING_DEV_ASK_S) || 30) * 1000);
    const left = () => refuse([`The lane was lost, so the push was ended: ${lane.lost.reason}`]);
    if (lane.lost.aborted) left(); else lane.lost.addEventListener('abort', left, { once: true });
    const yes = randomUUID(); // Our hook says it with its last yes, and the worktree's hook never hears it.
    let line = '';
    push = await start('brit', ['-C', worktree, '-c', `core.hooksPath=${hook.dir}`, 'push', remote, `${candidate}:${REF}`], {
      env: britEnv({ LANDING_PUSH: JSON.stringify({ ...asked, worktree, address, claimedAt: lane.token(), yes }) }),
      stop: AbortSignal.any([stop, no.signal]),
      outright: true,
      heard: text => {
        // A line can come in two pieces.
        line = (line + text).slice(-text.length - 100);
        if (line.includes('Phase L: claiming')) lane.hookClaims();
        say(text, true);
      },
    });
    clearInterval(asks);
    lane.pushing(false);
    over.abort();
    lane.lost.removeEventListener('abort', left);
    // One that is still open can have a no to tell.
    await Promise.all(looks);
    const unsure = readForge();
    const at = britRunner(worktree)(['rev-parse', 'HEAD']).stdout?.trim();
    const rebased = at !== candidate && `the hook has rebased the worktree, which is at ${at || 'a commit that could not be read'} now and not at the candidate`;
    if (has) {
      leave = false;
      const ours = push.err.includes(`${SAID}yes ${yes}\n`);
      const heard = push.err.includes(`\n${SAID}`) && !cutShort(push.err);
      const refusedHere = push.status !== 0 && heard && !ours;
      // A no that came after the last yes, and before a timed question. brit may have waited for others in between.
      if (!late && !refusedHere) late = await barred(asked, 'a person has to know that it did', AbortSignal.timeout(60_000));
      const also = [stop.aborted && stop.reason, late?.[0]].filter(Boolean).join('; ');
      const missed = also && `The forge has the commit, and this was heard as well: ${also}`;
      if (rebased) return end('unknown', missed, `the forge has the candidate, but ${rebased}. Look at both before the next landing`);
      if (push.status !== 0) {
        return end(refusedHere ? 'already-there' : 'unknown', missed, `the push did not end well, and the forge has the candidate: ${tail(push.err)}`,
          refusedHere ? 'our own hook had not said yes, so this run did not send it'
            : ours ? 'our own hook had said yes, so this run or another has sent it' : 'our own hook said nothing, so whether this run sent it, and whether a gate ran, is not known', further());
      }
      return ours ? end('landed', missed, further()) : end('ungated', 'the push went through, and our own hook did not say yes: no gate and no last question is known to have run', missed, further());
    }
    const [, noWhy, noCure] = push.err.split('\n').findLast(text => text.startsWith(`${SAID}no: `))?.match(/no: (.*?)(?:\. Next: (.*))?$/) ?? [];
    const half = cutShort(push.err);
    const sent = push.err.includes(`${SAID}yes ${yes}\n`) || half;
    const why = [
      late ? late[0] : stop.aborted ? `The push was ended by ${stop.reason}` : push.status === 0 ? `The push reported success${has === false ? ', but the forge does not have it' : ''}` : noWhy ? `Nothing was pushed: ${noWhy}` : `${sent ? 'brit did not confirm the push' : 'The push did not go through'}: ${tail(push.err || push.out)}`,
      rebased,
      unsure,
    ].filter(Boolean).join('; ');
    const here = tipHere();
    if (sent && (!answer.forge || answer.forge === predecessor)) {
      return end('unknown', why, `our own hook ${half ? 'was cut off in its last word, which can have been a yes' : 'had said yes'}, so the commit can have been sent, and the forge can still take it. dev here is at ${here ?? 'a commit that could not be read'}, and on the forge it is ${answer.forge ? `at ${answer.forge}` : 'not known'}. Wait some minutes and read both again. If the forge is at the predecessor then, and dev here at the candidate: ${late?.[1] || SAME}. Nobody should move dev back here by hand`);
    }
    if (here !== candidate && !goneOn(here)) return end('unknown', why, `dev here is not at the candidate any more: it is at ${here ?? 'a commit that could not be read'}. Look at it before anything else`);
    return ahead(why, late ? late[1] : stop.aborted ? undefined : noCure);
  };

  try {
    Object.assign(answer, await steps());
  } catch (error) {
    Object.assign(answer, leave || push ? end('unknown', `it broke after the move was begun: ${error.message}`) : stopped(`it broke: ${error.message}`));
  }
  answer.local = tipHere();
  if (answer.state === 'landed-here' && answer.local !== candidate) {
    leave = true;
    Object.assign(answer, end('unknown', `dev moved here, but dev here is not at the candidate any more: it is at ${answer.local ?? 'a commit that could not be read'}. Nothing was pushed. Look at it before anything else`));
  }
  if (moved && ['landed', 'already-there', 'ungated'].includes(answer.state) && answer.local !== candidate && !goneOn(answer.local)) {
    Object.assign(answer, end('unknown', answer.why, `the forge has the candidate, but dev here does not any more: it is at ${answer.local ?? 'a commit that could not be read'}. Look at both before the next landing`));
  }
  if (answer.state === 'stopped' && (answer.local === candidate || goneOn(answer.local))) {
    // An earlier run moved dev, and this one did not get as far as the push, or as the forge.
    if (!answer.forge) readForge();
    if (!has) {
      leave = true;
      Object.assign(answer, ahead(answer.why, cure));
    }
  }
  answer.lane = await lane.close(leave);
  if (hook?.dir) try { rmSync(hook.dir, { recursive: true, force: true }); } catch (error) { say(`${hook.dir} is still there: ${error.message}`); }
  // The answer is the same without this line.
  if (push) try { settle({ root, push, predecessor, candidate, state: answer.state, forge: answer.forge, lane: answer.lane, held: lane.age() }); } catch (error) { say(`no line was written to settle.log: ${error.message}`); }
  // Also when nothing was done: what the forge has moved on to is not to be forgotten.
  if (!away && answer.forge && answer.forge !== predecessor) await keepTip();
  return answer;
}

// By real path: through a linked directory the names differ, and nothing would run, with exit 0.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const stopping = new AbortController();
  // Taken every time: a second one must not end this before the lane is settled.
  for (const name of Object.keys(SIGNALS)) process.on(name, () => stopping.abort(name));
  // After a hangup nobody reads these, and a failed write must not end it either.
  for (const stream of [process.stdout, process.stderr]) stream.on('error', () => {});
  const say = (text, raw) => process.stderr.write(raw ? text : `[landing-dev] ${text}\n`);
  let answer;
  try {
    const { values } = parseArgs({ options: Object.fromEntries(['root', 'forge', ...NAMES].map(name => [name, { type: 'string' }])) });
    const root = resolve(values.root ?? join(import.meta.dirname, '../..'));
    answer = await land({ ...values, root, worktree: values.worktree && resolve(values.worktree), stop: stopping.signal, say });
  } catch (error) {
    answer = { state: 'stopped', why: `${error.message}. Usage: landing-dev.mjs [--root <repo>] ${NAMES.map(name => `--${name} <value>`).join(' ')} [--forge away]` };
  }
  process.stdout.write(`${JSON.stringify(answer)}\n`);
  process.exitCode = { landed: 0, 'already-there': 0, stopped: 3, 'landed-here': 5 }[answer.state] ?? 4;
}
