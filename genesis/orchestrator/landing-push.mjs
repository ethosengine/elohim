// The pre-push hook that landing-dev.mjs puts around the worktree's own one. (Station F3-ready-off.)
//
// brit sends nothing unless this ends with 0. It runs <worktree>/.husky/_/pre-push with the same arguments,
// input and environment, but for LANDING_PUSH and LANDING_LANE, and passes on its output, a signal and its exit. When that hook
// refuses, the line that this program says carries its reason. Only when it has ended with 0 it asks, in this order, and the
// first no ends the push:
//   a. did that hook say anything? With HUSKY=0, or without its script, it is silent and has run no gate
//   b. does brit push the candidate to dev and nothing else, and is the forge at the predecessor? brit looks at
//      the forge once more before it sends. When the forge has moved since, it refuses, or has nothing to send
//      because someone else has sent this very commit
//   c. is the address the judged one? The worktree can have a push address of its own
//   d. are the worktree and dev on this device at the candidate?
//   e. does this session hold the lane by the very claim that the landing began with?
//   f. `epr flow landing stands`, as landing-dev.mjs asks it
//   g. does berth say that this claim counts on all devices? And e once more
// f and g count together, and only when it all, up to the written yes, took less than FRESH_MS. Otherwise both
// are asked again. No yes that is written more than a minute after the first try began counts. A lease that berth holds back
// because another device is silent is a no at once.
// No answer is a no. Whatever it decides, it says one line, and the last yes with a word that only landing-dev.mjs
// knows, which is how that program learns that this ran. When that line cannot be written, because landing-dev.mjs
// was killed, nothing goes out. The same holds when nobody reads for half a minute. A signal ends it only when
// what the hook had started has ended, or could not be ended.
import { spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { constants } from 'node:os';
import { join } from 'node:path';
import { setTimeout as pause } from 'node:timers/promises';
import { barred, checkLane, endAll, fenced, lostLease, readLease, SAID, SIGNALS, start, tail, treeOf } from './landing-dev.mjs';

const REF = 'refs/heads/dev';
/** How old the first of the last answers may be when the push goes out. */
const FRESH_MS = 30_000;
const NAMES = ['root', 'worktree', 'lander', 'grant', 'predecessor', 'candidate', 'address', 'claimedAt', 'yes'];

const stopping = new AbortController();
let hook; // while it runs
let ending = Promise.resolve(); // of all that a signal ends
for (const name of Object.keys(SIGNALS)) {
  process.on(name, () => {
    stopping.abort(name);
    // With all that it has started: its shell would end at a signal and leave the gates running.
    if (hook) ending = Promise.all([ending, endAll(treeOf(hook), name, hook)]);
  });
}
// After landing-dev.mjs was killed nobody reads these.
for (const stream of [process.stdout, process.stderr]) stream.on('error', () => {});

/** What was written before is written out, or a slow reader would miss the last line. A reader that is gone is not waited for. */
const written = () => new Promise(done => { process.stdout.write('', () => process.stderr.write('', () => done())); });
/** Ends this program, and never returns. From the time `until` on, what it says is a yes no more. */
function end(code, text = `the push ends here, with ${code}`, until = Infinity) {
  const leave = code => ending.then(() => process.exit(stopping.signal.aborted ? SIGNALS[stopping.signal.reason] : code));
  // Nobody has heard a yes that could not be written.
  setTimeout(() => leave(code || 1), 30_000);
  // The hook's last line can be without its end.
  written().then(() => process.stderr.write(`\n${SAID}${text}\n`, error => leave(error || Date.now() >= until ? code || 1 : code)));
  return new Promise(() => {});
}
const no = (why, cure, code = 1) => end(code, `no: ${[why, cure].filter(Boolean).join('. Next: ').replace(/\s+/g, ' ')}`);

/** The exit of the worktree's hook, and what it said. It keeps to the lease of `claimedAt`, and claims no other. */
function runHook(path, input, claimedAt) {
  return new Promise(done => {
    const said = []; // one for each stream
    const unstarted = error => no(`the worktree's hook did not start: ${error.message}`, 'Run pnpm install in the worktree, and then the same command again finishes the landing');
    let child;
    try {
      child = spawn(path, process.argv.slice(2), { env: { ...process.env, LANDING_LANE: claimedAt }, stdio: ['pipe', 'pipe', 'pipe'] });
      if (!child.stdin || !child.stdout || !child.stderr) throw new Error('it has no streams');
    } catch (error) {
      child?.on('error', () => {});
      unstarted(error);
      return;
    }
    hook = child;
    for (const [from, to] of [[child.stdout, process.stdout], [child.stderr, process.stderr]]) {
      const own = said.push('') - 1;
      from.on('data', bytes => { to.write(bytes); said[own] += bytes; });
    }
    child.stdin.on('error', () => {}); // It may end without reading.
    child.stdin.end(input);
    child.on('error', unstarted);
    child.on('close', () => { hook = null; done({ code: child.exitCode ?? 128 + constants.signals[child.signalCode], said: said.join('\n') }); });
    // Something that the hook left running can hold the pipes open.
    child.on('exit', () => setTimeout(() => { child.stdout.destroy(); child.stderr.destroy(); }, 2000).unref());
  });
}

const CAUSE = 'Read above why. When the cause is the candidate, the same command fails again: ask the steward what becomes of the landing';
/** What the worktree's hook gave as its reason, and the cure when the same command is not the one. */
function refusal(code, said) {
  const lines = said.split('\n');
  const last = (pattern, among = lines) => among.findLast(line => pattern.test(line))?.replace(pattern, '').trim();
  // What the hook says of all gates stands under its own heading. A gate can print such a line too, and pass.
  const heading = lines.findLastIndex(line => /^ {2}PRE-PUSH GATE: /.test(line));
  const verdict = heading < 0 ? [] : lines.slice(heading, heading + 4);
  const red = last(/^ {2}Failed: /, verdict);
  if (red) return [`the gates of this device failed: ${red}`, CAUSE];
  const why = last(/^\[pre-push\] REFUSED(?: before any gate \(\d+s\))?: /) || last(/^ {2}Not run: /, verdict);
  const early = !why && last(/^\[pre-push\] RED /);
  if (early) return [`a check of this device failed: ${early}`, CAUSE];
  if (/^red\b| is red /.test(why)) return [`the worktree's hook refused: ${why}`, CAUSE];
  return [why ? `the worktree's hook refused: ${why}` : `the worktree's hook ended with ${code}: ${tail(said) || 'it said nothing'}`, undefined];
}

let settings;
try { settings = JSON.parse(process.env.LANDING_PUSH); } catch { /* not started by landing-dev.mjs */ }
delete process.env.LANDING_PUSH; // The worktree's hook and its gates run as in any other push.
if (!NAMES.every(name => typeof settings?.[name] === 'string' && settings[name])) await no('this hook was not told what is landing: only landing-dev.mjs runs it');
const { worktree, predecessor, candidate, address, claimedAt, yes } = settings;
const stop = stopping.signal;

const input = readFileSync(0);
const { code, said } = await runHook(join(worktree, '.husky/_/pre-push'), input, claimedAt);
if (stop.aborted) await end(code);
if (code !== 0) await no(...refusal(code, said), code);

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

// Before the last questions: a slow reader would make their answers old.
if (!await Promise.race([written().then(() => true), pause(30_000, false)])) await no('what the hook said could not be written out, so nobody is known to listen');
for (const last = Date.now() + 60_000; ;) {
  const began = Date.now();
  const bar = await barred(settings, 'the hook refused the push', stop);
  if (stop.aborted) await end(1);
  if (bar) await no(...bar);
  const check = await checkLane({ cwd: worktree, stop });
  if (check.status === 0) await needLane();
  if (stop.aborted) await end(1);
  const took = Date.now() - began;
  const late = Date.now() >= last;
  if (check.status === 0 && took < FRESH_MS && !late) await end(0, `yes ${yes}`, Math.min(began + FRESH_MS, last));
  // A renewal that other devices have not confirmed yet does not count for some seconds.
  if (check.status === 3 || fenced(check) || late) await no(check.status === 0 ? `the last answers took ${Math.round(took / 1000)} seconds, and came too late` : `berth does not say that this session holds the lane: ${tail(check.err || check.out) || 'no answer'}`);
  await pause(2000, null, { signal: stop }).catch(() => {});
}
