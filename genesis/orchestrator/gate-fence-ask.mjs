#!/usr/bin/env node
// The two asks of the native fence check for a push, both run by .husky/pre-push.bash.
//
//   node gate-fence-ask.mjs <file> --root <checkout>       before any gate
//   node gate-fence-ask.mjs --confirm --root <checkout>    after the last gate ended green
//
// With --print-reader the first also prints, one line each, the release it ran, that release's CID and source
// commit, and the SHA-256 of what the verb printed. A hook that enforces the live rule keeps these and asks the
// second time itself, because this file may change while the gates run; --confirm is for the shadow.
//
// The first writes one gate-fence-file@1 to <file> and prints that file's SHA-256 on stdout; the hook hands both
// to the gates (gate-fence-answer.mjs reads them). With nothing to ask about (the shadow is off, no
// single branch, or a branch that is new) it writes and prints nothing. It always exits 0: a check that
// could not be made leaves the gates an `unobserved` shadow and costs the push one line on stderr. The limit
// here is on the programs it starts; the hook holds the whole of it under a limit of its own.
//
// The verb runs from this device's landed epr and not from the pushed checkout, because every module
// here is a file the push may have changed.
//
// The first ask looks at the judge files on disk once, so one edited while the gates run is not seen by
// it. --confirm asks the same question again and writes one row to the gate-reading ledger: `same`,
// `changed` with the first field that differs, or `unobserved` with the cause. gate-fence-count.mjs
// counts no push without `same`. It asks only when the first answer was judge-unchanged, prints a line
// only when the push cannot count for its sake, and always exits 0 too.

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { appendFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { FENCE_FILE_SCHEMA, installedRelease, malformedAnswer, readFenceFile, unboundAnswer } from './gate-fence-answer.mjs';
import { fenceScopeMode, NO_NATIVE_ANSWER, pushedBranch } from './gate-fence-scope.mjs';

/** What the programs of each ask may cost a push, this program's own start included. */
export const FENCE_ASK_LIMIT_MS = 10_000;

// Text from a program or a push: one line, with nothing in it that could act on a terminal.
const oneLine = text => String(text ?? '').trim().split(/\r?\n/)[0]
  .replace(/[\p{C}\p{Zl}\p{Zp}]/gu, char => `\\u{${char.codePointAt(0).toString(16)}}`).slice(0, 200);

/** The release that is this device's head now: `{ release }`, or `{ why }`. */
function headRelease(env) {
  let release;
  try { release = installedRelease(env); } catch (error) { return { why: `the device's epr release is unreadable (${oneLine(error?.message ?? error)})` }; }
  return typeof release?.commit === 'string' ? { release } : { why: 'the device\'s epr has no clean release record' };
}

/**
 * The object the gates are handed, or null when this push asks no question. `from` is what headRelease()
 * said, for a caller that must know which release is run. `heard(release, text)` is told what the verb printed,
 * when that is an answer about this push.
 */
export function askFence({ env, root, spawn = spawnSync, limitMs = FENCE_ASK_LIMIT_MS, from = null, heard = () => {} }) {
  if (fenceScopeMode(env) === 'off') return null;
  const branch = pushedBranch(env.GATE_FENCE_REFS);
  if (!branch) return null;
  const no = why => ({ schema: FENCE_FILE_SCHEMA, why: oneLine(why) || 'no cause given' });
  const { release, why } = from ?? headRelease(env);
  if (!release) return no(why);
  const { head, ref, tip } = branch;
  const said = spawn(release.path, ['flow', 'gate-fence', '--candidate', head, '--destination', tip, '--ref', ref,
    '--reader-commit', release.commit, '--reader-cid', release.cid, '--root', root, '--json'], {
    cwd: root, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 32 * 1024 * 1024,
    timeout: Math.max(1, Math.round(limitMs)), killSignal: 'SIGKILL',
  });
  if (said.error?.code === 'ETIMEDOUT') return no('the native check was cut by its time limit');
  if (said.error || said.signal) return no(`the native check did not finish (${said.error?.message ?? said.signal})`);
  if (said.status !== 0) {
    const cause = oneLine(said.stderr);
    return no(/\b(?:unknown|unrecognized)\b.*\bsubcommand\b/.test(cause) ? 'the device\'s epr has no `flow gate-fence`'
      : `the native check exited ${said.status}${cause && `: ${cause}`}`);
  }
  let answer;
  try { if (/^[^\n]+\n?$/.test(said.stdout)) answer = JSON.parse(said.stdout); } catch { /* named below */ }
  if (answer === undefined) return no('the native check did not print one JSON object');
  const malformed = malformedAnswer(answer);
  if (malformed) return no(`the native answer is malformed: ${malformed}`);
  const other = unboundAnswer(answer, { head, ref, tip, reader: release });
  if (other) return no(`the native answer is about another ${other}`);
  heard(release, said.stdout);
  return { schema: FENCE_FILE_SCHEMA, answer };
}

/** The first field of `was` that `is` does not repeat, in the verb's own order, or null. */
function firstDifference(was, is, at = '') {
  for (const [key, value] of Object.entries(was)) {
    const nested = value !== null && typeof value === 'object' && !Array.isArray(value);
    const found = nested ? firstDifference(value, is[key], `${at}${key}.`)
      : JSON.stringify(value) === JSON.stringify(is[key]) ? null : at + key;
    if (found) return found;
  }
  return null;
}

/** The most paths a changed answer names. The row is a pointer for a person, not the evidence. */
const SHOWN_PATHS = 3;

/**
 * The second ask: `{ outcome, candidate, destination, ref, field?, paths?, why? }`, or null when the first
 * gave no judge-unchanged, so there is nothing to confirm.
 */
export function confirmFence({ env, root, spawn = spawnSync, limitMs = FENCE_ASK_LIMIT_MS }) {
  if (fenceScopeMode(env) === 'off') return null;
  const started = performance.now();
  const left = () => Math.max(1, limitMs - (performance.now() - started));
  const first = readFenceFile(env);
  if (first.told || first.why === NO_NATIVE_ANSWER || (first.answer && first.answer.answer !== 'judge-unchanged')) return null;
  const branch = pushedBranch(env.GATE_FENCE_REFS);
  if (!first.answer) {
    return { outcome: 'unobserved', candidate: branch?.head, destination: branch?.tip, ref: branch?.ref, why: `the first answer: ${first.why}` };
  }
  const { candidate, destination, ref, reader } = first.answer;
  const about = { candidate, destination, ref };
  const unobserved = why => ({ outcome: 'unobserved', ...about, why: oneLine(why) });
  const changed = (field, paths = []) => ({ outcome: 'changed', ...about, field, paths: paths.slice(0, SHOWN_PATHS).map(oneLine) });
  if (branch?.head !== candidate || branch.tip !== destination || branch.ref !== ref) return unobserved('the pushed refs are not those of the first ask');
  // Another release may judge by other rules, so it is a difference before it is asked anything.
  const from = headRelease(env);
  if (!from.release) return unobserved(from.why);
  if (from.release.cid !== reader.cid) return changed('reader.cid');
  const second = askFence({ env, root, spawn, limitMs: left(), from });
  if (!second?.answer) return unobserved(second?.why ?? 'nothing was asked');
  // A rebase or a commit moves HEAD, and the candidate's answer then says nothing about this checkout. The
  // verb does not look at HEAD, so it is read after the verb: a move during the ask is seen too.
  const head = spawn('git', ['rev-parse', '--verify', 'HEAD'], { cwd: root, env, encoding: 'utf8', timeout: Math.round(left()), killSignal: 'SIGKILL' });
  // A read that was cut can still show the commit and exit 0.
  if (head.error || head.signal || head.status !== 0) return unobserved('HEAD could not be read');
  if (head.stdout.trim() !== candidate) return unobserved('HEAD is not the pushed commit');
  // The device head can move during the ask as well. The old release answers as before and is the head no more.
  const now = headRelease(env);
  if (!now.release) return unobserved(now.why);
  if (now.release.cid !== reader.cid) return changed('reader.cid');
  const field = firstDifference(first.answer, second.answer);
  if (!field) return { outcome: 'same', ...about };
  const { judge, verifier, grant, checkout } = second.answer;
  return changed(field, [...new Set([...judge, ...verifier, ...grant, ...checkout])]);
}

/**
 * The ledger row's step. The native ledger refuses fields it does not know, so all of it is in this text.
 * A gate's fence row has its gate first and `fence-scope` second; this one has neither, so no reader of
 * gate rows takes it for one.
 */
export function fenceConfirmStep({ outcome, candidate, destination, ref, field, paths, why }) {
  const pairs = Object.entries({ T: destination, c: candidate, ref, field, paths: paths?.join(', '), why }).filter(([, value]) => value)
    .map(([name, value]) => `${name}=${encodeURIComponent(String(value).toWellFormed())}`);
  return `fence-confirm:${outcome}:${pairs.join(';')}`;
}

/**
 * One row in the file the hook hands to `epr flow reading append` when it exits, beside the gates' rows
 * (gateReadingRow in gate-runner.mjs has the same fields). The runner is not imported for it: that reads
 * the registry and the submodules, and may refuse. `skipped` and `none` are the ledger's words for a row
 * that is no gate's verdict. `parent` keeps its seconds out of the push's own, as it does for a gate's fence
 * row: the native timing report takes a row with one for a part of another step. A row that cannot be written leaves the push uncounted, and that is said once.
 */
function recordConfirm(said, env, startedAt) {
  if (env.GATE_RECORD === 'off' || env.GATE_READING === 'off' || !env.GATE_READING_ROWS || !env.GATE_READING_RUN_ID) return;
  const endedAt = new Date();
  const row = {
    measure: 'gate-step-reading@1', value: (endedAt - startedAt) / 1000, unit: 'seconds', run_id: env.GATE_READING_RUN_ID,
    step: fenceConfirmStep(said), parent: 'fence-scope', key: 'none: the second native fence ask, no gate', key_changed: 'unknown', status: 'none',
    outcome: 'skipped', waited_seconds: 0, lease_waited_seconds: 0, synthesized: false,
    started_at: startedAt.toISOString(), ended_at: endedAt.toISOString(), at: endedAt.toISOString(),
  };
  try { appendFileSync(env.GATE_READING_ROWS, `${JSON.stringify(row)}\n`, { mode: 0o600 }); } catch {
    if (said.outcome === 'same') tell('same, but its row could not be written');
  }
}

const tell = what => process.stderr.write(`[gate] fence-scope (shadow): second native ask: ${what}; this push does not count\n`);

function confirm(root) {
  const startedAt = new Date();
  const said = confirmFence({ env: process.env, root, limitMs: FENCE_ASK_LIMIT_MS - process.uptime() * 1000 });
  if (!said) return;
  if (said.outcome !== 'same') {
    const cause = said.why ?? `${said.field}${said.paths.length ? ` (${said.paths.join(', ')})` : ''}`;
    tell(`${said.outcome}: ${cause}`);
  }
  recordConfirm(said, process.env, startedAt);
}

const sha256 = bytes => createHash('sha256').update(bytes).digest('hex');

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const confirming = process.argv[2] === '--confirm';
  const say = why => process.stderr.write(`[gate] fence-scope (shadow): ${confirming ? 'second native ask: unobserved' : 'no native answer'}: ${why}\n`);
  try {
    const at = process.argv.indexOf('--root');
    const root = resolve(at > 0 ? process.argv[at + 1] : '.');
    if (confirming) confirm(root);
    let reader = '';
    const heard = process.argv.includes('--print-reader')
      ? ({ path, cid, commit }, text) => { reader = `${path}\n${cid}\n${commit}\n${sha256(text)}\n`; } : undefined;
    const file = confirming ? null : askFence({ env: process.env, root, limitMs: FENCE_ASK_LIMIT_MS - process.uptime() * 1000, heard });
    if (file) {
      if (file.why) say(file.why);
      const bytes = `${JSON.stringify(file)}\n`;
      writeFileSync(process.argv[2], bytes, { mode: 0o600 });
      process.stdout.write(`${sha256(bytes)}\n${reader}`);
    }
  } catch (error) { say(oneLine(error?.message ?? error)); }
}
