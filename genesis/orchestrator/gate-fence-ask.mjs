#!/usr/bin/env node
// The one ask of the native fence check for a push, run by .husky/pre-push.bash before any gate.
//
//   node gate-fence-ask.mjs <file> --root <checkout>
//
// It writes one gate-fence-file@1 to <file> and prints that file's SHA-256 on stdout; the hook hands both
// to the gates (gate-fence-answer.mjs reads them). With nothing to ask about (the shadow is off, no
// single branch, or a branch that is new) it writes and prints nothing. It always exits 0: a check that
// could not be made leaves the gates an `unobserved` shadow and costs the push one line on stderr.
//
// The verb runs from this device's landed epr and not from the pushed checkout, because every module
// here is a file the push may have changed.

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { FENCE_FILE_SCHEMA, installedRelease, malformedAnswer, unboundAnswer } from './gate-fence-answer.mjs';
import { fenceScopeMode, pushedBranch } from './gate-fence-scope.mjs';

/** What the whole ask may cost a push, this program's own start included. */
export const FENCE_ASK_LIMIT_MS = 10_000;

// Text from a program or a push: one line, with nothing in it that could act on a terminal.
const oneLine = text => String(text ?? '').trim().split(/\r?\n/)[0]
  .replace(/[\p{C}\p{Zl}\p{Zp}]/gu, char => `\\u{${char.codePointAt(0).toString(16)}}`).slice(0, 200);

/** The object the gates are handed, or null when this push asks no question. */
export function askFence({ env, root, spawn = spawnSync, limitMs = FENCE_ASK_LIMIT_MS }) {
  if (fenceScopeMode(env) === 'off') return null;
  const branch = pushedBranch(env.GATE_PUSH_REFS);
  if (!branch) return null;
  const no = why => ({ schema: FENCE_FILE_SCHEMA, why: oneLine(why) || 'no cause given' });
  let release;
  try { release = installedRelease(env); } catch (error) { return no(`the device's epr release is unreadable (${oneLine(error?.message ?? error)})`); }
  if (typeof release?.commit !== 'string') return no('the device\'s epr has no clean release record');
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
  return other ? no(`the native answer is about another ${other}`) : { schema: FENCE_FILE_SCHEMA, answer };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const say = why => process.stderr.write(`[gate] fence-scope (shadow): no native answer: ${why}\n`);
  try {
    const at = process.argv.indexOf('--root');
    const root = resolve(at > 0 ? process.argv[at + 1] : '.');
    const file = askFence({ env: process.env, root, limitMs: FENCE_ASK_LIMIT_MS - process.uptime() * 1000 });
    if (file) {
      if (file.why) say(file.why);
      const bytes = `${JSON.stringify(file)}\n`;
      writeFileSync(process.argv[2], bytes, { mode: 0o600 });
      process.stdout.write(`${createHash('sha256').update(bytes).digest('hex')}\n`);
    }
  } catch (error) { say(oneLine(error?.message ?? error)); }
}
