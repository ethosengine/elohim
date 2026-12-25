#!/usr/bin/env node
// Accept one offered landing on dev on this device, and hand it to the forge. (Station F3-ready-off.)
//
// One process for one landing and its push, in this order:
//   0. no worktree of this repository has dev checked out: its files would stay behind when dev moves, and
//      the next commit there would undo the landing. This is asked before the lane is, and again in step 4
//   1. claim dev-integration for the caller's session, with the push hook's own words, and wait until
//      the claim is effective. A lane that the session held before is renewed, and is not released here
//   2. bring the candidate (landing-candidate.mjs, take)
//   3. the forge's dev is the predecessor
//   4. the worktree that will push is clean, is at the candidate and has the hook
//   5. `epr flow landing move`: every judgement about the landing is made there, and local dev moves
//   6. the forge's dev is still the predecessor
//   7. the ordinary push of exactly that commit from the worktree. The pre-push hook runs as for any other
//      push to dev, with its gates, and claims the lane as this session once more
//   8. read the forge back, and the worktree. If the hook has rebased it, this is no success
//   9. release the lane, by the time of this claim, so that nobody else's lease is ever given back
//
// Once dev has moved here and the forge does not have it, this device is ahead. The answer says so with
// both tips, the lane is renewed once and left to run out, and dev is not moved back: other work may stand
// on it by then. The same command again finishes it, because the move then answers `already-there`. It
// knows the lane that an earlier run left by its note, and releases that one.
//
// SIGINT, SIGTERM and SIGHUP end a wait and a push, with all that the push has started. A move that runs is
// waited for, because nobody could say where a killed one left the ref. After any of them the steps above
// decide whether the lane is released or left. A process that is killed outright releases nothing: its lane
// ends with the lease, after BERTH_PREPUSH_TTL_S (600 seconds, as in the hook) without a renewal.
//
// What it cannot see:
//   - who has pushed to dev without the lane. The forge takes only a fast-forward, so such a push makes
//     this one fail. The hook then rebases the worktree, and the answer names the commit it is at.
//     Every commit after that is a new candidate, with an offer of its own
//   - a stop that reaches this device after the move's last look. The hook asks its own questions again
//   - a renewal in the same seconds as the hook's claim. Berth's store can be busy then, and the hook
//     refuses the push; the same command again finishes it
//   - what a Ctrl-C did to a move, when epr does not say it. A terminal sends it to epr too. If epr answers that
//     dev has moved, and it has, this is a stop before the push. Without an answer it is `unknown`
//   - whether the hook ran every gate. It looks for the hook's own lines and nothing more
//
// By hand: node genesis/orchestrator/landing-dev.mjs [--root <repo>] --worktree <dir> --remote <name>
//   --lander <did> --grant <cid> --predecessor <commit> --candidate <commit>
// prints one JSON object: { state, ref, remote, predecessor, candidate, local, forge, lane, why? }, with
// local and forge as they were last read. Progress goes to stderr.
// Exit 0: `landed`, or `already-there` when the forge had it. 3: `stopped`, and dev did not move here.
// 4: a person has to look: `not-on-forge` (dev moved here only), `unknown`, or `ungated` (it is on the
// forge, and the hook said nothing). Nothing calls this by default.
import { spawn } from 'node:child_process';
import { accessSync, constants, realpathSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { deviceEpr } from './device-epr.mjs';
import { readStat, snapshot } from './gate-stop.mjs';
import { carryCandidate } from './landing-candidate.mjs';
import { britEnv, britRunner, forgeTip, twoAddresses } from './landing-mirror.mjs';
import { git } from './suite-inventory.mjs';

const REF = 'refs/heads/dev';
const LANE = 'dev-integration';
const NOTE = 'landing-dev';
const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const NAMES = ['worktree', 'remote', 'lander', 'grant', 'predecessor', 'candidate'];
const tail = text => String(text ?? '').trim().split('\n').filter(Boolean).slice(-3).join(' | ').slice(0, 600);

/** Ends `child` and all it has started: the hook's gates run in sessions of their own. */
function endTree(child) {
  const all = snapshot();
  const tree = new Map([[child.pid, all.get(child.pid)]]);
  for (let grew = true; grew;) {
    grew = false;
    for (const stat of all.values()) if (!tree.has(stat.pid) && tree.has(stat.ppid)) { tree.set(stat.pid, stat); grew = true; }
  }
  const send = signal => {
    for (const [pid, stat] of tree) if (stat && readStat(pid)?.start === stat.start) try { process.kill(pid, signal); } catch { /* it has ended */ }
  };
  send('SIGTERM');
  setTimeout(() => send('SIGKILL'), 10_000).unref();
}

/** Runs a program beside the timers and signals of this one: `{ status, out, err }`, with status null when it was ended. */
function start(command, args, { cwd, timeout, stop, heard } = {}) {
  return new Promise(done => {
    const child = spawn(command, args, { cwd, env: britEnv(), timeout, stdio: ['ignore', 'pipe', 'pipe'] });
    const said = { out: '', err: '' };
    for (const [name, stream] of [['out', child.stdout], ['err', child.stderr]]) stream.setEncoding('utf8').on('data', text => { said[name] += text; heard?.(text); });
    const end = () => endTree(child);
    const finish = status => { stop?.removeEventListener('abort', end); done({ status, ...said }); };
    child.on('error', error => { said.err += error.message; finish(null); });
    child.on('close', finish);
    // Something that the hook left running can hold the pipes open.
    child.on('exit', status => setTimeout(() => { child.stdout.destroy(); child.stderr.destroy(); finish(status); }, 2000).unref());
    stop?.addEventListener('abort', end, { once: true });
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
  let note = `${NOTE} ${candidate}`;
  let before = null; // the time of a claim that the session had made already
  let token = null; // the time of the claim that holds the lane now
  let held = false;
  let asked = false;
  let timer, due;
  let turn = Promise.resolve();
  const berth = (...args) => start('berth', args, { cwd: root, timeout: 60_000 });
  const words = r => tail(r.err || r.out) || 'no answer';
  const lease = async () => {
    const r = await berth('session-show');
    try { return { lease: JSON.parse(r.out).leases[LANE] }; } catch { return { why: `berth finds no session for this process: ${words(r)}` }; }
  };
  const claimNow = async () => {
    let r;
    for (let tries = 0; tries < 4; tries += 1) {
      r = await berth('claim', LANE, '--class', 'verify', '--ttl', String(ttl), '--offline-ok', ...(note ? ['--note', note] : []));
      if (r.status === 0 || !r.err.includes('lock-timeout')) break;
      await pause(2000);
    }
    token = /claimed_at=(\d+(?:\.\d+)?)/.exec(r.out + r.err)?.[1] ?? token;
    // Berth keeps a renewed lease that it could not announce to the other devices, and so does the hook.
    held = r.status === 0 || (r.status === 1 && r.err.includes(`${LANE}: renewed here, but `));
    due = Date.now() + period;
    return r;
  };
  /** One after the other: two claims at once would make one of them find berth's store busy. */
  const claim = () => (turn = turn.then(claimNow));
  const renew = () => { due = Infinity; claim().then(r => { if (!held) say(`the lane was not renewed: ${words(r)}`); }); };
  return {
    /** Claims the lane and keeps it renewed. Says why it is not held; or nothing. */
    async take() {
      asked = true;
      const shown = await lease();
      if (shown.why) return shown.why;
      if (shown.lease && !shown.lease.note?.startsWith(`${NOTE} `)) { before = Number(shown.lease.claimed_at); note = shown.lease.note; }
      let r = await claim();
      // A device that is silent: berth has written its override, which counts after ttl, skew and margin.
      const last = Date.now() + (ttl + 100) * 1000;
      const waits = () => r.status === 3 && r.err.includes('— override on the record') && !r.err.includes("this device's peer daemon is not running");
      if (waits()) say(`the lane waits for a silent device: ${words(r)}`);
      while (waits() && !stop.aborted && Date.now() < last) {
        await pause((Number(process.env.BERTH_OVERRIDE_POLL_S) || 10) * 1000, null, { signal: stop }).catch(() => {});
        const check = await berth('claim', LANE, '--check', '--class', 'verify', '--ttl', String(ttl));
        if (check.status === 3) { r = check; break; }
        if (check.status === 0 || Date.now() >= due) r = await claim();
      }
      if (!held) return `the lane was not given: ${words(r)}`;
      timer = setInterval(() => { if (Date.now() >= due) renew(); }, Math.min(1000, period));
    },
    /** Asks for it once more, now. */
    async confirm() {
      const r = await claim();
      return held ? null : `the lane is not held any more: ${words(r)}`;
    },
    /** The hook claims it now, so this process keeps out of its way. */
    hookClaims() { due = Date.now() + period; },
    /** Says what became of the lane. `leave` lets the lease run out instead. */
    async close(leave) {
      if (!asked) return 'not asked for';
      clearInterval(timer);
      await turn;
      if (leave) {
        const r = await claim();
        return held ? `kept until ${new Date(Date.now() + ttl * 1000).toISOString()}` : `not held: ${words(r)}`;
      }
      if (!token) {
        // A claim that was ended before it answered may have written its lease.
        const left = (await lease()).lease;
        if (left?.note?.startsWith(`${NOTE} `)) token = String(left.claimed_at);
      }
      if (before && (!token || Number(token) === before)) return 'held before, and kept';
      if (!token) return 'not held';
      const r = await berth('release', LANE, '--expected-claimed-at', token);
      return r.status === 0 ? 'released' : `not released, it ends with its lease: ${words(r)}`;
    },
  };
}

/** Which worktree keeps dev from moving, as a reason; or nothing. brit's list has no form for a program. */
function devOpen(root) {
  const entries = git(['worktree', 'list', '--porcelain', '-z'], { cwd: root }).split('\0\0').map(entry => entry.split('\0'));
  // In any letter case: on some disks `Dev` and `dev` are one branch.
  const open = entries.find(entry => entry.some(line => line.toLowerCase() === `branch ${REF}`));
  return open && `a worktree has dev checked out: ${open[0].slice('worktree '.length)}`;
}

/** Why the worktree cannot push the candidate through the hook; or nothing. */
function unfitWorktree({ root, worktree, candidate }) {
  const ask = (dir, ...args) => { const r = britRunner(dir)(args); return r.status === 0 ? r.stdout.trim() : null; };
  const store = dir => ask(dir, 'rev-parse', '--path-format=absolute', '--git-common-dir');
  const home = store(worktree);
  if (!home || realpathSync(home) !== realpathSync(store(root) ?? '/')) return 'the worktree is not one of this repository';
  if (ask(worktree, 'rev-parse', '--verify', 'HEAD^{commit}') !== candidate) return 'the worktree is not at the candidate';
  const changes = ask(worktree, 'status', '--porcelain', '--no-write');
  if (changes !== '') return `the worktree is not clean: ${tail(changes) || 'its status could not be read'}`;
  try { accessSync(join(worktree, '.husky/_/pre-push'), constants.X_OK); } catch { return 'the worktree has no executable .husky/_/pre-push, so the push would run no gate: run pnpm install there'; }
}

/** `stop` is an AbortSignal whose reason names what ended the run. */
export async function land({ root, worktree, remote, lander, grant, predecessor, candidate, stop = new AbortController().signal, say = () => {} }) {
  const answer = { state: 'stopped', ref: REF, remote, predecessor, candidate, local: null, forge: null, lane: 'not asked for' };
  if (![predecessor, candidate].every(id => OID.test(id ?? '')) || predecessor === candidate) return { ...answer, why: 'name two different commits by their full ids' };
  if (![worktree, remote, lander, grant].every(value => value && !value.startsWith('-'))) return { ...answer, why: 'name the worktree, the remote, the lander and the grant' };
  const run = britRunner(root);
  const lane = openLane({ root, candidate, stop, say });
  let leave = false; // whether dev may be ahead of the forge here
  const end = (state, why) => ({ state, ...(why && { why }) });
  const stopped = why => end('stopped', why);
  const readForge = () => { const { tip = null, why } = forgeTip(run, remote, REF); answer.forge = tip; return why; };
  const tipHere = () => { const r = run(['rev-parse', '--verify', `${REF}^{commit}`]); return r.status === 0 ? r.stdout.trim() : null; };
  const ahead = why => {
    const next = !answer.forge ? 'Read the forge first. While its dev is at the predecessor, the same command again finishes the landing'
      : answer.forge === predecessor ? 'The same command again finishes the landing'
        : 'Someone else has moved the forge: push nothing, and ask the steward which of the two stands';
    return end('not-on-forge', `${why}. dev on this device is at ${candidate}, and on the forge it is ${answer.forge ? `at ${answer.forge}` : 'not known'}. ${next}. dev was not moved back here, and nobody should move it back by hand`);
  };

  const steps = async () => {
    const early = devOpen(root);
    if (early) return stopped(early);
    say(`claiming ${LANE}`);
    const refused = await lane.take();
    if (refused) return stopped(refused);

    const carried = carryCandidate({ act: 'take', root, remote, predecessor, candidate });
    if (carried.state !== 'here') return stopped(`the candidate is not here: ${carried.why}`);
    const unread = twoAddresses(run, remote) || readForge();
    if (unread) return stopped(unread);
    if (answer.forge === candidate) return end('already-there', 'the forge has it already, and nothing was done here');
    if (answer.forge !== predecessor) return stopped('the forge is not at the predecessor');
    const unfit = devOpen(root) || unfitWorktree({ root, worktree, candidate });
    if (unfit) return stopped(unfit);
    // The steps above ran without a renewal or a signal being heard, and a fetch can outlast a lease.
    const lost = await lane.confirm();
    if (lost) return stopped(lost);
    if (stop.aborted) return stopped(`ended by ${stop.reason} before the move`);

    say('asking whether it may land, and moving dev here');
    leave = true;
    const move = await start(deviceEpr(), ['flow', 'landing', 'move', '--root', root, '--lander', lander, '--grant', grant, '--ref', REF, '--predecessor', predecessor, '--candidate', candidate, '--json'], { cwd: root });
    let done = {};
    try { done = JSON.parse(move.out); } catch { /* it broke, or was ended */ }
    const there = ['moved', 'already-there'].includes(done.outcome);
    // A signal can reach epr when dev has moved already. epr then says both, and has recorded the move.
    const cut = there && (done.stoppedBy || [null, 129, 130, 143].includes(move.status)) && `The move was done, and epr was ended by ${done.stoppedBy ?? 'a signal'}`;
    if (cut && tipHere() !== candidate) return end('unknown', `${cut}, but dev here is not at the candidate. Look at it before anything else`);
    if (!cut && !(there && move.status === 0)) {
      const why = [done.reason, ...[].concat(done.why ?? [])].filter(Boolean).join('; ') || tail(move.err) || 'no answer';
      // epr breaks with an error only before the move. After it, every failure is part of its answer.
      const before = done.outcome === 'refused' || (!done.outcome && [1, 2].includes(move.status));
      if (!before) return end('unknown', `whether dev moved here is not known: ${why}. Look at it before anything else`);
      leave = false;
      return stopped(`the move was refused: ${why}`);
    }
    say(`dev here: ${done.outcome}`);

    const blind = readForge();
    if (answer.forge === candidate) { leave = false; return end('already-there', 'the forge got it another way after the move here'); }
    if (blind || answer.forge !== predecessor) return ahead(blind ?? 'The forge moved before the push');
    if (cut || stop.aborted) return ahead(cut || `Ended by ${stop.reason} before the push`);

    say('pushing, with the hook');
    const push = await start('brit', ['-C', worktree, '-c', `core.hooksPath=${join(worktree, '.husky/_')}`, 'push', remote, `${candidate}:${REF}`], {
      stop, heard: text => { if (text.includes('Phase L: claiming')) lane.hookClaims(); say(text, true); },
    });
    const unsure = readForge();
    const at = britRunner(worktree)(['rev-parse', 'HEAD']).stdout?.trim();
    const rebased = at !== candidate && `the hook has rebased the worktree, which is at ${at || 'a commit that could not be read'} now and not at the candidate`;
    if (answer.forge === candidate) {
      leave = false;
      if (rebased) return end('unknown', `the forge has the candidate, but ${rebased}. Look at both before the next landing`);
      if (push.status !== 0) return end('already-there', `the push did not end well, and the forge has the candidate: ${tail(push.err)}`);
      return /^\[pre-push\]/m.test(`${push.out}\n${push.err}`) ? end('landed') : end('ungated', 'the push went through, and the hook said nothing: no gate is known to have run');
    }
    return ahead([
      stop.aborted ? `The push was ended by ${stop.reason}` : push.status === 0 ? 'The push reported success, but the forge does not have it' : `The push did not go through: ${tail(push.err || push.out)}`,
      rebased,
      unsure,
    ].filter(Boolean).join('; '));
  };

  try {
    Object.assign(answer, await steps());
  } catch (error) {
    Object.assign(answer, leave ? end('unknown', `it broke after the move was begun: ${error.message}`) : stopped(`it broke: ${error.message}`));
  }
  answer.local = tipHere();
  if (answer.state === 'stopped' && answer.local === candidate && answer.forge !== candidate) {
    // An earlier run moved dev, and this one did not get as far as the push.
    leave = true;
    Object.assign(answer, ahead(answer.why));
  }
  answer.lane = await lane.close(leave);
  return answer;
}

// By real path: through a linked directory the names differ, and nothing would run, with exit 0.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  const stopping = new AbortController();
  // Taken every time: a second one must not end this before the lane is settled.
  for (const name of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(name, () => stopping.abort(name));
  // After a hangup nobody reads these, and a failed write must not end it either.
  for (const stream of [process.stdout, process.stderr]) stream.on('error', () => {});
  const say = (text, raw) => process.stderr.write(raw ? text : `[landing-dev] ${text}\n`);
  let answer;
  try {
    const { values } = parseArgs({ options: Object.fromEntries(['root', ...NAMES].map(name => [name, { type: 'string' }])) });
    const root = resolve(values.root ?? join(import.meta.dirname, '../..'));
    answer = await land({ ...values, root, worktree: values.worktree && resolve(values.worktree), stop: stopping.signal, say });
  } catch (error) {
    answer = { state: 'stopped', why: `${error.message}. Usage: landing-dev.mjs [--root <repo>] ${NAMES.map(name => `--${name} <value>`).join(' ')}` };
  }
  process.stdout.write(`${JSON.stringify(answer)}\n`);
  process.exitCode = { landed: 0, 'already-there': 0, stopped: 3 }[answer.state] ?? 4;
}
