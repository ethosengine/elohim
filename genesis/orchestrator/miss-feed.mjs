#!/usr/bin/env node
// miss-feed: how a sponsored worker outside the devices learns which gates are wanted.
// (Station push-gate-pays-once/Jenkins-miss-feed.)
//
// It runs on a device, outside any job of the worker's provider, reads that device's open misses
// through the landed epr, and prints each reading as one line of JSON on stdout. An adapter reads
// the lines. What the code holds to:
//   - The misses are epr's own rows, unchanged and in its order: the array that
//     `epr peer intents --misses --json` prints. Which misses are open is epr's judgement. The full
//     `epr peer intents --json` is asked, because it also says when there was no store to read.
//   - It only reads. Its one epr command is that read, it keeps no state, and a claim, a grant check
//     and a verdict are all somebody else's. A line reserves nothing; a runner asks again before it claims.
//   - No requester runs, reads or waits for this program, so neither a feed that cannot be read nor a
//     runner that is not listening can delay a gate. A busy runner is not queued for: it reads again when free.
//   - A reading that fails is `unreadable` with a reason, never an empty list.
//   - The worker's provider, sponsor, run id and source ref come from the caller. No provider is known here.
//   - epr gets a short list of variables, so a credential in the caller's environment does not reach it,
//     and nothing epr writes to stderr is repeated.
//
// The line is not signed. It is for a program on this device; a feed that leaves the device needs a
// signature that only epr can make.
//
//   node miss-feed.mjs --provider <name> --sponsor <who> [--run-id <id>] [--source-ref <ref>]
//                      [--root <checkout>] [--follow [--every <seconds>]]
// One reading: exit 0, or 1 when unreadable. --follow reads until it is stopped or its reader is gone.
import { execFile } from 'node:child_process';
import { once } from 'node:events';
import { setTimeout as sleep } from 'node:timers/promises';
import { parseArgs } from 'node:util';
import { pathToFileURL } from 'node:url';
import { deviceEprResolution } from './device-epr.mjs';
import { deviceRoot } from './gate-evidence.mjs';

// A full reading took 18 s on a loaded device (2027-01-01); the carry watcher allows the same 120 s.
const READ_TIMEOUT_MS = 120_000;
const MAX_OUTPUT = 64 * 1024 * 1024;
const EVERY_S = 120;
// Places and locale, by exact name. ELOHIM_DEVICE_KEY_FILE is where the key is, not the key.
const PASSED = ['PATH', 'HOME', 'USER', 'LANG', 'LC_ALL', 'TMPDIR', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME',
  'XDG_STATE_HOME', 'XDG_CACHE_HOME', 'XDG_RUNTIME_DIR', 'BIN_STORE', 'EPR_STORE', 'ELOHIM_DEVICE_KEY_FILE'];
const ROW = ['intent', 'event', 'commit', 'gitRef', 'project', 'closure'];

/** epr's answer as `{ device, standing, misses }`, or `{ why }` when it is not a reading. */
export function parseMisses(text) {
  let answer;
  try { answer = JSON.parse(text); } catch { return { why: 'epr printed no JSON' }; }
  if (!answer || answer.error || !answer.store) return { why: 'the device has no flow store to read' };
  const { misses } = answer;
  if (!Array.isArray(misses) || !misses.every(row => ROW.every(name => row && typeof row[name] === 'string' && row[name]))) {
    return { why: 'epr printed misses in a form not known here' };
  }
  return { device: answer.device, standing: answer.standing, misses };
}

/** One reading of the device that holds `root`. It always resolves. */
export async function readMisses({ root, env = process.env, timeout = READ_TIMEOUT_MS }) {
  const readAt = new Date().toISOString();
  const store = deviceRoot(root);
  const passed = Object.fromEntries(PASSED.filter(name => env[name]).map(name => [name, env[name]]));
  const answer = await new Promise(done => {
    execFile(deviceEprResolution({ env }).command, ['peer', 'intents', '--json', '--root', store],
      { cwd: store, env: passed, timeout, killSignal: 'SIGKILL', maxBuffer: MAX_OUTPUT, encoding: 'utf8' },
      (error, stdout) => {
        if (!error) return done(parseMisses(stdout));
        if (error.code === 'ERR_CHILD_PROCESS_STDIO_MAXBUFFER') return done({ why: 'epr printed more than is read' });
        if (error.killed) return done({ why: `epr did not answer in ${timeout / 1000} s` });
        return done({ why: typeof error.code === 'number' ? `epr exited ${error.code}` : 'epr could not be run' });
      });
  });
  return { readAt, state: answer.why ? 'unreadable' : 'read', ...answer };
}

/** Milliseconds until the next reading: at least `every`, and four times what the last one took. */
export const pause = (every, took) => Math.max(every, 4 * took);

async function main() {
  const text = { type: 'string' };
  const { values } = parseArgs({ options: {
    provider: text, sponsor: text, 'run-id': text, 'source-ref': text, root: text, every: text, follow: { type: 'boolean' },
  } });
  const every = Number(values.every ?? EVERY_S);
  if (!values.provider || !values.sponsor || !(every > 0)) throw new Error('--provider and --sponsor are needed, and --every is a number of seconds');
  const worker = { provider: values.provider, sponsor: values.sponsor, runId: values['run-id'] ?? null, sourceRef: values['source-ref'] ?? null };
  process.stdout.on('error', () => process.exit(0)); // its reader is gone
  for (;;) {
    const began = performance.now();
    const reading = await readMisses({ root: values.root ?? process.cwd() });
    const took = performance.now() - began; // not the time a busy reader takes
    const taken = process.stdout.write(`${JSON.stringify({ type: 'miss-feed@1', worker, ...reading })}\n`);
    if (!values.follow) { process.exitCode = reading.state === 'read' ? 0 : 1; return; }
    if (!taken) await once(process.stdout, 'drain'); // a reader that is busy is not read for
    await sleep(pause(every * 1000, took));
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(error => { console.error(`miss-feed: ${error.message}`); process.exitCode = 2; });
}
