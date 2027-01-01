#!/usr/bin/env node
// Hand one finished commit over and go on working: `node genesis/orchestrator/landing-handoff.mjs` from the worktree
// that holds it, as one background command of a session.
//
// HEAD of the caller's clean worktree is read once, and everything after that is about that commit. This process
// then waits its turn, makes a worktree of its own for the commit, prepares it (`just dev prep`), and makes the
// repository's ordinary push to dev from there, with the hook and every gate. It says landed only when the forge
// has the commit, the hook let this very push go, and the hook's settle line for the commit says so.
//
// It does not detach itself: berth finds the session by the ancestry of this process. One of these runs at a time
// for a repository. The turn is a socket name that the kernel gives back however its holder ends. The order is
// kept by one empty file for each waiting process, whose name holds the time, the process and its start time;
// a file whose process is gone is passed over.
//
// It changes no check. It does not rebase, force or skip the hook. A push is made again only when the hook
// passed every gate and was then refused the lane, three pushes at most, and only after the forge was read.
//
// What it cannot do:
//   - a process killed outright leaves its push running. The next one in the queue goes on meanwhile, and the
//     lane and the fast-forward check keep the two apart
//   - it does not run beside a lane that the session holds by hand: the hook writes no settle line then
//   - a hook that finds dev moved rebases this worktree and refuses. That is reported as moved, with the
//     commit the worktree is at, and it is not pushed from here
//
// Exit: 0 landed, 3 refused, 4 red, 5 moved, 6 unknown, 2 for a wrong call, 128 plus the signal when stopped.
import { createHash } from 'node:crypto';
import { accessSync, appendFileSync, constants, existsSync, mkdirSync, readdirSync, readFileSync, readlinkSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { homedir } from 'node:os';
import { basename, dirname, join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { readStat, snapshot } from './gate-stop.mjs';
import { readLease, SIGNALS, start, tail } from './landing-dev.mjs';
import { britEnv, britRunner, forgeTip } from './landing-mirror.mjs';

const REF = 'refs/heads/dev';
const PUSHES = 3;
/** Settings of a caller with which the hook can select or test less. */
const FEWER = ['GATE_RECIPE_SELECT', 'GATE_NARROW', 'GATE_ORACLE'];
const EXIT = { landed: 0, refused: 3, red: 4, moved: 5, unknown: 6 };
/** What the hook says when only the lane was refused. It prints CLAIMING once every check and gate has passed. */
const CLAIMING = '[pre-push] Phase L: claiming dev-integration';
const LANE_REFUSED = /^\[pre-push\] REFUSED: (?:this push needs dev-integration \(reason above\)|berth claim dev-integration failed|dev-integration was lost while)/;
const RED = /^ {2}PRE-PUSH GATE: FAILED|^\[pre-push\] REFUSED: (?:red before|candidate rebased to \S+ is red on the moved base)/m;
const seconds = (name, usual) => 1000 * (/^\d+(\.\d+)?$/.test(process.env[name] ?? '') ? Number(process.env[name]) : usual);
const short = oid => oid.slice(0, 12);

/** Whether a push was started: after that an error of this program says nothing about dev. */
let sent = false;
/** An outcome that ends the run: thrown by a step, printed once as the last line. */
class End extends Error { constructor(state, why) { super(why); this.state = state; } }
const end = (state, why) => { throw new End(state, why); };

/** Whether the process that a queue file names still runs. A file that is left over is taken away. */
function waits(queue, name) {
  const [, pid, began] = name.split('-');
  const now = readStat(pid);
  if (now?.start === began && now.state !== 'Z') return true;
  rmSync(join(queue, name), { force: true });
  return false;
}

/** The one turn of this repository, or null while another process has it. It ends with this process. */
const takeLock = common => new Promise((done, failed) => {
  const server = createServer();
  server.on('error', error => (error.code === 'EADDRINUSE' ? done(null) : failed(error)));
  server.listen(`\0landing-handoff-${createHash('sha256').update(common).digest('hex')}`, () => { server.unref(); done(server); });
});

async function myTurn({ common, queue, mine, stop, say }) {
  for (let told; ;) {
    const ahead = readdirSync(queue).sort().filter(name => name < mine && waits(queue, name));
    const turn = !ahead.length && await takeLock(common);
    if (turn) return turn;
    const before = ahead.map(name => name.split('-')[3]).join(', ') || 'one that is ending';
    if (before !== told) say(`waiting for the hand-over before this one: ${before}`);
    told = before;
    await pause(500, null, { signal: stop });
  }
}

/** Whether something still works in the worktree, as the hook's landing agent does for a while after it has settled. */
const inUse = dir => [...snapshot().keys()].some(pid => {
  try { const at = readlinkSync(`/proc/${pid}/cwd`); return at === dir || at.startsWith(`${dir}/`); } catch { return false; }
});

async function handoff({ stop, say }) {
  const here = britRunner(process.cwd());
  const ask = (run, ...args) => { const r = run(args); return r.status === 0 ? r.stdout.trim() : end('refused', `brit ${args.join(' ')}: ${r.error?.message ?? tail(r.stderr)}`); };
  const commit = ask(here, 'rev-parse', '--verify', 'HEAD^{commit}');
  if (ask(here, 'status', '--porcelain', '--no-write')) end('refused', 'this worktree has changes that are not committed: commit them, or take them away');
  const common = ask(here, 'rev-parse', '--path-format=absolute', '--git-common-dir');
  if (basename(common) !== '.git') end('refused', `no main checkout beside ${common}`);
  const main = dirname(common);
  // The caller's worktree is not needed after this line.
  process.chdir(main);
  const run = britRunner(main);
  say(`took ${short(commit)}; go on committing, this run is about that commit alone`);

  const queue = join(common, 'landing/handoff-queue');
  const logs = join(common, 'landing/handoff-logs');
  for (const dir of [queue, logs]) mkdirSync(dir, { recursive: true });
  const id = `${Date.now()}-${process.pid}`;
  const mine = `${id}-${readStat(process.pid).start}-${short(commit)}`;
  writeFileSync(join(queue, mine), '');
  try {
    const turn = await myTurn({ common, queue, mine, stop, say });
    return await collect({ turn, commit, main, run, ask, stop, say, log: join(logs, `${short(commit)}-${id}.log`), worktree: join(main, '.worktrees', `handoff-${short(commit)}-${id}`), settled: join(common, 'landing/settle.log') });
  } finally { rmSync(join(queue, mine), { force: true }); }
}

/** `turn` is only held: it ends with this process. */
async function collect({ turn, commit, main, run, ask, stop, say, log, worktree, settled }) {
  const descends = (from, to) => run(['merge-base', '--is-ancestor', from, to]).status === 0;
  const readForge = async () => {
    for (let tries = 1; ; tries += 1) {
      const said = forgeTip(run, 'origin', REF);
      if (said.tip || tries === 3) return said;
      await pause(1000);
    }
  };
  /** Dev is where this commit can still be put on top of it, or this run ends. A tip that is not held here is no ancestor. */
  const stillAhead = async () => {
    const { tip, why } = await readForge();
    if (!tip) end('refused', `nothing was pushed: ${why}`);
    // A tip that is not here yet can hold this commit too.
    if (tip !== commit && !descends(tip, commit)) run(['fetch', 'origin', 'dev']);
    if (tip === commit || descends(commit, tip)) end('refused', `dev has this commit already (dev is at ${tip}); nothing was pushed`);
    if (!descends(tip, commit)) end('moved', `dev is at ${tip}, which this commit does not have; nothing was pushed. Rebase onto it and hand over again`);
    return tip;
  };
  await stillAhead();

  // One name for this run, so what is removed at the end is what was made here.
  if (existsSync(worktree)) end('refused', `${worktree} is there already`);
  const env = britEnv({ GATE_EVIDENCE: 'reuse', BRIT_MUTATION_WAIT: process.env.BRIT_MUTATION_WAIT || '600' });
  // A session's pinned epr can be older than the device's. Nothing that skips a check is handed on.
  for (const name of Object.keys(env)) if (name === 'EPR_BIN' || name.startsWith('SKIP_') || FEWER.includes(name)) delete env[name];
  const logged = (command, args, more = {}) => {
    appendFileSync(log, `\n$ ${command} ${args.join(' ')}\n`);
    return start(command, args, { cwd: worktree, env, stop, heard: text => appendFileSync(log, text), ...more });
  };
  const left = () => (existsSync(worktree) ? `. Worktree kept: ${worktree}` : '');
  const fail = (state, why) => end(state, `${why}${left()}. Log: ${log}`);
  const stopped = () => { if (stop.aborted) fail('stopped', 'stopped by a signal before anything was sent'); };
  const made = await logged('brit', ['worktree', 'add', '--detach', worktree, commit], { cwd: main });
  stopped();
  if (made.status !== 0) fail('refused', `the worktree could not be made: ${tail(made.err)}`);
  say(`preparing ${worktree}; log ${log}`);
  const prep = await logged('just', ['--justfile', join(worktree, 'justfile'), '--working-directory', worktree, 'dev', 'prep']);
  stopped();
  if (prep.status !== 0) fail('refused', `just dev prep failed, nothing was pushed: ${tail(prep.out || prep.err)}`);

  const inside = britRunner(worktree);
  const fit = async () => {
    // Husky's own start file is read before the hook, and can turn it off without a word.
    const init = join(process.env.XDG_CONFIG_HOME || join(homedir(), '.config'), 'husky/init.sh');
    if (!existsSync(join(worktree, '.husky/pre-push')) || (existsSync(init) && /HUSKY=['"]?0/.test(readFileSync(init, 'utf8')))) end('refused', `.husky/pre-push is missing or ${init} turns the hook off, so no gate would run; nothing was pushed`);
    try { accessSync(join(worktree, '.husky/_/pre-push'), constants.X_OK); } catch { end('refused', 'the worktree has no executable .husky/_/pre-push, so no gate would run; nothing was pushed'); }
    if (ask(inside, 'rev-parse', '--verify', 'HEAD^{commit}') !== commit || ask(inside, 'status', '--porcelain', '--no-write')) end('refused', 'the worktree is not exactly this commit, so the gates would test something else; nothing was pushed');
    const { lease, session, why } = await readLease({ cwd: main, stop });
    if (why) end('refused', `${why}; nothing was pushed`);
    if (lease) end('refused', `session ${session} holds dev-integration by hand: release it and hand over again; nothing was pushed`);
    return stillAhead();
  };

  for (let pushes = 1; ; pushes += 1) {
    let base;
    try { base = await fit(); } catch (error) { stopped(); fail(error.state ?? 'refused', error.message); }
    stopped();
    const from = existsSync(settled) ? statSync(settled).size : 0;
    say(`pushing ${short(commit)} onto ${short(base)}${pushes > 1 ? `, push ${pushes} of at most ${PUSHES}` : ''}`);
    sent = true;
    const push = await logged('brit', ['-c', `core.hooksPath=${join(worktree, '.husky/_')}`, 'push', 'origin', `${commit}:${REF}`], { outright: true });
    const said = `${push.out}\n${push.err}`;
    const lines = said.split('\n');
    const claimed = lines.some(line => line.startsWith(CLAIMING));
    const letGo = `[pre-push] Phase L: landing ${short(commit)} on `;
    const refusal = () => lines.filter(line => /REFUSED|step-failed|^ {2}Failed: /.test(line)).slice(-4).map(line => line.trim().slice(0, 260)).join(' | ') || tail(said) || 'it said nothing';

    // The forge is read before anything is said or done about this push.
    const { tip, why } = await readForge();
    if (!tip) fail('unknown', `the push ended (${push.status ?? 'by a signal'}) and ${why}. Read dev on the forge before pushing again`);
    if (tip !== commit && tip !== base) run(['fetch', 'origin', 'dev']);
    if (tip === commit || descends(commit, tip)) {
      if (!lines.some(line => line.startsWith('[pre-push]'))) fail('unknown', 'dev has the commit, but the hook said nothing in this push, so no gate is known to have run');
      // Another push can land the same commit meanwhile. Its settle line says nothing about this one.
      if (RED.test(said)) fail('red', `dev has the commit, but not by this push, which was red: ${refusal()}`);
      if (!lines.some(line => line.startsWith(letGo))) fail('unknown', `dev has the commit, but the hook did not let this push go, so another push landed it: ${refusal()}`);
      const line = await settleLine(settled, from, commit);
      if (!line?.includes(` settle ${commit} landed dev=`)) fail('unknown', `dev has the commit, but ${line ? `the hook settled it otherwise: ${line}` : `no settle line for it came to ${settled}`}`);
      return { state: 'landed', why: `dev is at ${short(tip)}. ${await tidy({ worktree, run })}Log: ${log}` };
    }
    const reasons = refusal();
    // A red is told as one, also when dev went on during the gates.
    if (RED.test(said)) fail('red', `did not land: ${reasons}${tip === base ? '' : ` (dev went to ${tip} meanwhile)`}`);
    if (tip !== base) fail('moved', `dev went to ${tip} during the push; this commit is not on it. The worktree is at ${inside(['rev-parse', 'HEAD']).stdout?.trim()}. Rebase and hand over again`);
    if (push.status === 0 || lines.some(line => line.startsWith(letGo))) fail('unknown', `the hook let the push go and dev is still at ${tip}. It is not sent again: read dev on the forge first. ${reasons}`);
    stopped();
    if (!claimed || !LANE_REFUSED.test(lines.findLast(line => line.startsWith('[pre-push] REFUSED')) ?? '')) fail('refused', `did not land: ${reasons}`);
    if (pushes === PUSHES) fail('refused', `the gates passed and the lane was refused ${PUSHES} times; did not land: ${reasons}`);
    const rest = seconds('LANDING_HANDOFF_RETRY_S', 60) * pushes;
    say(`the gates passed and the lane was refused; asking again in ${rest / 1000}s`);
    await pause(rest, null, { signal: stop }).catch(() => {});
    stopped();
  }
}

/** The hook's landing agent writes this line after the push has ended. */
async function settleLine(file, from, commit) {
  for (let left = seconds('LANDING_HANDOFF_SETTLE_S', 180); ; left -= 500) {
    const line = existsSync(file) ? readFileSync(file).subarray(from).toString('utf8').split('\n').slice(0, -1).find(one => one.includes(` settle ${commit} `)) : undefined;
    if (line || left <= 0) return line;
    await pause(500);
  }
}

/** Removes the worktree that this run made, when nothing works in it any more. */
async function tidy({ worktree, run }) {
  for (let left = seconds('LANDING_HANDOFF_SETTLE_S', 180); inUse(worktree); left -= 1000) {
    if (left <= 0) return `Something still works in ${worktree}, so it was kept. `;
    await pause(1000);
  }
  // Prepared submodules and packages are in it, which a plain removal refuses.
  const r = run(['worktree', 'remove', '--force', worktree]);
  return r.status === 0 ? '' : `The worktree could not be removed: ${worktree}: ${tail(r.stderr)}. `;
}

if (import.meta.main) {
  const say = text => console.log(`handoff: ${text}`);
  if (process.argv.length > 2 || process.env.HUSKY === '0') {
    say(process.argv.length > 2 ? 'takes no arguments: it hands over HEAD of this worktree' : 'refused: HUSKY=0 would skip the hook');
    process.exit(2);
  }
  const stopping = new AbortController();
  let signal;
  for (const name of Object.keys(SIGNALS)) process.on(name, () => { signal ??= name; stopping.abort(); });
  const { state, why } = await handoff({ stop: stopping.signal, say }).catch(error => (
    error.name === 'AbortError' ? { state: 'stopped', why: 'stopped by a signal before anything was sent' } : { state: error.state ?? (sent ? 'unknown' : 'refused'), why: error.message }));
  say(`${state.toUpperCase()}: ${why}`);
  process.exit(EXIT[state] ?? SIGNALS[signal] ?? 1);
}
