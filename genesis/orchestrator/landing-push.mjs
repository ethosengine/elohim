// The pre-push hook that landing-dev.mjs puts around the worktree's own one. (Station F3-ready-off.)
//
// brit sends nothing unless this ends with 0. It runs <worktree>/.husky/_/pre-push with the same arguments,
// input and environment, but for LANDING_PUSH, and passes on its output, a signal and its exit. Only when that
// hook has ended with 0 it asks, in this order, and the first no ends the push:
//   a. did that hook say anything? With HUSKY=0, or without its script, it is silent and has run no gate
//   b. does brit push the candidate to dev and nothing else, and is the forge at the predecessor? brit looks at
//      the forge once more before it sends. When the forge has moved since, it refuses, or has nothing to send
//      because someone else has sent this very commit
//   c. is the address the judged one? The worktree can have a push address of its own
//   d. are the worktree and dev on this device at the candidate?
//   e. does this session hold the lane by the very claim that the landing began with?
//   f. `epr flow landing stands`, as landing-dev.mjs asks it
//   g. does berth say that this claim counts on all devices? And e once more, because f can take minutes. When
//      berth has to be waited for, f is asked again
// No answer is a no. It says each no in one line, and the last yes with a word that only landing-dev.mjs knows,
// which is how that program learns that this ran. It needs nobody to listen: when landing-dev.mjs was killed,
// the push still goes out only after a yes to each of these.
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { constants } from 'node:os';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { barred, checkLane, endAll, lostLease, readLease, SAID, SIGNALS, start, tail, treeOf } from './landing-dev.mjs';

const REF = 'refs/heads/dev';
const NAMES = ['root', 'worktree', 'lander', 'grant', 'predecessor', 'candidate', 'address', 'claimedAt', 'yes'];

const stopping = new AbortController();
let hook; // while it runs
for (const name of Object.keys(SIGNALS)) {
  process.on(name, () => {
    stopping.abort(name);
    // With all that it has started: its shell would end at a signal and leave the gates running.
    if (hook) endAll(treeOf(hook), name);
  });
}
// After landing-dev.mjs was killed nobody reads these.
for (const stream of [process.stdout, process.stderr]) stream.on('error', () => {});

/** Ends this program, and never returns. What was written before is written out first, or a slow reader would miss the last line. */
function end(code, text) {
  const leave = code => process.exit(stopping.signal.aborted ? SIGNALS[stopping.signal.reason] : code);
  // Nobody has heard a yes that could not be written out.
  setTimeout(() => leave(code || 1), 30_000);
  // The hook's last line can be without its end. A reader that is gone is an error here, and no reason to wait.
  process.stdout.write('', () => process.stderr.write(text ? `\n${SAID}${text}\n` : '', () => leave(code)));
  return new Promise(() => {});
}
const no = (why, cure) => end(1, `no: ${[why, cure].filter(Boolean).join('. Next: ').replace(/\s+/g, ' ')}`);

/** The exit of the worktree's hook, and what it said. */
function runHook(path, input) {
  return new Promise(done => {
    const said = []; // one for each stream
    const child = hook = spawn(path, process.argv.slice(2), { stdio: ['pipe', 'pipe', 'pipe'] });
    for (const [from, to] of [[child.stdout, process.stdout], [child.stderr, process.stderr]]) {
      const own = said.push('') - 1;
      from.on('data', bytes => { to.write(bytes); said[own] += bytes; });
    }
    child.stdin.on('error', () => {}); // It may end without reading.
    child.stdin.end(input);
    child.on('error', error => no(`the worktree's hook did not start: ${error.message}`));
    child.on('close', () => { hook = null; done({ code: child.exitCode ?? 128 + constants.signals[child.signalCode], said: said.join('\n') }); });
    // Something that the hook left running can hold the pipes open.
    child.on('exit', () => setTimeout(() => { child.stdout.destroy(); child.stderr.destroy(); }, 2000).unref());
  });
}

let settings;
try { settings = JSON.parse(process.env.LANDING_PUSH); } catch { /* not started by landing-dev.mjs */ }
delete process.env.LANDING_PUSH; // The worktree's hook and its gates run as in any other push.
if (!NAMES.every(name => typeof settings?.[name] === 'string' && settings[name])) await no('this hook was not told what is landing: only landing-dev.mjs runs it');
const { worktree, predecessor, candidate, address, claimedAt, yes } = settings;
const stop = stopping.signal;

const input = readFileSync(0);
const { code, said } = await runHook(join(worktree, '.husky/_/pre-push'), input);
if (code !== 0 || stop.aborted) await end(code);

if (!/^\[pre-push\]/m.test(said)) await no("the worktree's hook said nothing, so no gate is known to have run", 'Find out why before the same command runs again');

const lines = input.toString().split('\n').filter(Boolean);
const [, oid, ref, old] = lines[0]?.split(' ') ?? [];
if (lines.length !== 1 || oid !== candidate || ref !== REF) await no('brit was about to push something else than the candidate to dev');
if (old !== predecessor) await no(`the forge is at ${old} and not at the predecessor`);

if (process.argv[3] !== address) await no('the worktree pushes to another address than the one that was judged', 'Correct the push address of the worktree, and then the same command again finishes the landing');

for (const [where, name] of [['the worktree', 'HEAD'], ['dev on this device', REF]]) {
  const r = await start('brit', ['-C', worktree, 'rev-parse', '--verify', `${name}^{commit}`], { timeout: 60_000, stop });
  if (r.status !== 0 || r.out.trim() !== candidate) await no(`${where} is not at the candidate any more: ${tail(r.out || r.err) || 'no answer'}`);
}

const needLane = async () => {
  const shown = await readLease({ cwd: worktree, stop });
  const lost = shown.why ?? lostLease(shown.lease, claimedAt);
  if (lost) await no(lost);
};
await needLane();

// A renewal that other devices have not confirmed yet does not count for some seconds.
for (const last = Date.now() + 60_000; ;) {
  const bar = await barred(settings, 'the hook refused the push', stop);
  if (bar) await no(...bar);
  const check = await checkLane({ cwd: worktree, stop });
  if (check.status === 0) break;
  if (check.status === 3 || Date.now() > last || stop.aborted) await no(`berth does not say that this session holds the lane: ${tail(check.err || check.out) || 'no answer'}`);
  await pause(2000, null, { signal: stop }).catch(() => {});
}
await needLane();
if (stop.aborted) await end(1);
await end(0, `yes ${yes}`);
