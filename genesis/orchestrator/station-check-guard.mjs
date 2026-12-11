// station-check: a seconds check that runs `epr flow station check <base>..<tip>` for each pushed
// dev or main ref, so a stations file's history (`<dir>/.epr-meta/<id>.stations.md`) is refused
// before any gate when a revision breaks one of the ten refusals of §5 of
// genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md:
// a structure change without a higher `version`, a name dropped without a word, a reused name, a
// `Was:` rewritten or naming nothing, a retired entry removed, a file removed while its atom
// remains, a new file that strands a plan-declared station. Habit `careless-reds-cost-seconds`.
//
// The verb decides; this module only asks it and turns its lines into rows. Exit 0 is one `ok` row,
// `N revision(s) read, nothing refused`, when the verb's summary names at least one revision, no row
// when it names none, and a WARN saying the leg is unmeasured when exit 0 prints no summary this
// module reads (empty output among them), so a push log shows the leg ran exactly when it had something to read; exit 3 is
// one REFUSED row per line it printed (each names its revision, file, line, refusal and
// cure). Any other outcome (an `epr` that predates the verb, a timeout, an error) means the range
// was not judged, and §5 makes that red: the range has something to judge, so one REFUSED row says
// the check could not run, as doc-cut is red when it cannot run on a push to dev or main. The
// device's landed `epr` is asked (device-epr.mjs), and it lags the pushed source by one landing at
// least. Only when git could not say whether the range has anything to judge is such an outcome a
// WARN saying the check is unmeasured.
//
// WHAT IS JUDGED. Only refs/heads/dev and refs/heads/main; a push to any other ref adds no row. The
// range is <destination tip>..<pushed tip>. One `git log --first-parent -z` over that range first
// asks whether any revision changes a stations file or removes or moves a habit atom (the revisions
// the verb reads; with renames off a move is a delete and an add, so the delete is what counts), or
// changes any stations file or atom at a path that is not UTF-8 (read as bytes; the verb refuses
// such a path under 1).
// When none does, the ref adds no row and `epr` is not asked, so an edit to an atom's content (a
// habit delta) is never held up by a device whose `epr` has not followed dev. A ref this push deletes, a destination tip this clone
// does not hold, or a push that creates dev or main names no range the check can judge: one WARN
// says why and the push continues, as the other checks do.
//
// `GATE_STATION_CHECK=refuse|warn|off`, default `refuse`: `warn` turns each refusal into a WARN,
// `off` adds no read and no spawn.

import { isUtf8 } from 'node:buffer';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { deviceEpr } from './device-epr.mjs';
import { parseRefs } from './doc-cut-guard.mjs';

export const CHECK = 'station-check';
export const EXIT_REFUSED = 3;
export const EPR_TIMEOUT_MS = 60_000;
const BUFFER = 64 * 1024 * 1024;
const GIT_TIMEOUT_MS = 20_000;
const PROTECTED = new Set(['dev', 'main']);
const isZero = sha => /^0+$/.test(String(sha ?? ''));
const short = sha => String(sha ?? '').slice(0, 12);
const row = (level, why, cure = '') => ({ check: CHECK, level, why, cure });
const firstLine = text => String(text ?? '').trim().split('\n')[0];
const PATHSPECS = [
  ':(glob)**/.epr-meta/*.stations.md', ':(glob).epr-meta/*.stations.md',
  ':(glob)**/.epr-meta/*.habit.md', ':(glob).epr-meta/*.habit.md',
];

/** The knob: 'refuse' (default), 'warn' or 'off'; any other value reads as refuse and says so. */
export function modeOf(env = process.env) {
  const value = String(env.GATE_STATION_CHECK ?? '').trim();
  if (value === '' || value === 'refuse') return { mode: 'refuse' };
  if (value === 'warn' || value === 'off') return { mode: value };
  return { mode: 'refuse', unknown: value };
}

function resolves(spawn, root, sha) {
  const r = spawn('git', ['-C', root, 'rev-parse', '--verify', '--quiet', `${sha}^{commit}`], { encoding: 'utf8', timeout: GIT_TIMEOUT_MS });
  return !r.error && r.status === 0;
}

const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const STATUS = /^[A-Z][0-9]*$/;

/**
 * Whether a first-parent revision of `range` changes a stations file or removes or moves a habit
 * atom: true or false, or null when git cannot say (the verb is then asked, and decides).
 *
 * The output is read as git's `-z` tokens, and a record is never framed by a byte a path may
 * hold: each revision is a header token (its full object ID) and each change a status token and
 * then its path token. A header or status token is recognised by its fixed shape where one may
 * stand; a path token is taken whole, whatever bytes it holds (a tab, a newline, 0x1e).
 *
 * The output is read as bytes, and a revision is chosen by the bytes of its paths (§5): a path
 * that is not UTF-8 is one the verb reads and refuses under 1, so any such path among the
 * stations files and atoms the pathspecs select means the range has something to judge.
 */
export function rangeTouchesStations({ spawn = spawnSync, root, range }) {
  const r = spawn('git', ['-C', root, 'log', '--first-parent', '--no-renames', '--format=%H', '--name-status', '-z', range, '--', ...PATHSPECS], { encoding: 'buffer', maxBuffer: BUFFER, timeout: GIT_TIMEOUT_MS });
  if (r.error || r.status !== 0) return null;
  const out = Buffer.isBuffer(r.stdout) ? r.stdout : Buffer.from(String(r.stdout ?? ''));
  const tokens = [];
  for (let start = 0; start <= out.length;) {
    const end = out.indexOf(0, start);
    tokens.push(out.subarray(start, end === -1 ? out.length : end));
    if (end === -1) break;
    start = end + 1;
  }
  for (let i = 0; i < tokens.length; i += 1) {
    // latin1 maps each byte to one character, so a token's shape is read byte for byte.
    const token = tokens[i].toString('latin1').replace(/^\n+/, '');
    if (OID.test(token) || !STATUS.test(token)) continue;
    const path = tokens[i + 1];
    i += 1;
    if (path === undefined) break;
    if (!isUtf8(path)) return true;
    const name = path.toString('latin1');
    if (name.endsWith('.stations.md')) return true;
    if (name.endsWith('.habit.md') && token.startsWith('D')) return true;
  }
  return false;
}

/**
 * The rows for one verb run over `range`: `ok`, one REFUSED (or WARN under `warn`) per printed
 * line on exit 3. When the verb could not run, one REFUSED (WARN under `warn`) if the range has
 * something to judge (`touched` true), else one WARN saying the check is unmeasured.
 */
export function rowsFromRun({ result, range, target, command, mode, touched = true }) {
  const again = `${command} flow station check ${range}`;
  const level = mode === 'warn' ? 'WARN' : 'REFUSED';
  if (result.error || (result.status !== 0 && result.status !== EXIT_REFUSED)) {
    const what = result.error?.code === 'ETIMEDOUT'
      ? `timed out after ${EPR_TIMEOUT_MS / 1000}s`
      : `exited ${result.status ?? result.error?.code}: ${firstLine(result.stderr || result.error?.message)}`;
    if (touched === true) {
      return [row(level,
        `push to ${target}: the station check could not run on a range that changes a stations file or removes or moves a habit atom: ${again} ${what}`,
        'an epr that predates `flow station check` cannot judge it: run the check with an epr built from this push (or let the device follow dev), then push again')];
    }
    return [row('WARN',
      `push to ${target}: the station check is unmeasured: ${again} ${what}`,
      'git could not say whether the range has anything to judge, and the verb could not run; the stations files of this range were not checked')];
  }
  if (result.status === 0) {
    // The verb's summary, its whole output on exit 0: exactly one line,
    // `station check <range>: N revision(s) judged, nothing refused`, for the range asked, with N
    // a count written without sign or leading zero. Only that is a reading: a positive count is
    // the ok row, zero is no row, and anything else (empty output, a second line, another range,
    // a signed or embedded count) leaves the leg unmeasured.
    const printedLines = String(result.stdout ?? '').split('\n').filter(l => l.trim() !== '');
    const summary = printedLines.length === 1
      ? /^station check (\S+): (0|[1-9]\d*) revision\(s\) judged, nothing refused$/.exec(printedLines[0])
      : null;
    const read = summary && summary[1] === range ? [summary[0], summary[2]] : null;
    if (!read) {
      const printed = firstLine(result.stdout);
      return [row('WARN',
        `push to ${target}: the station check is unmeasured: ${again} exited 0 and ${printed ? `printed no summary this guard reads: ${printed}` : 'printed nothing'}`,
        'run the verb by hand and read its answer; an epr whose summary changed needs this guard to follow it')];
    }
    if (Number(read[1]) === 0) return [];
    return [row('ok', `${Number(read[1])} revision(s) read, nothing refused`)];
  }
  const lines = String(result.stdout ?? '').split('\n').map(l => l.trim()).filter(Boolean);
  if (!lines.length) return [row(level, `push to ${target}: ${again} refused and printed no line`, `run ${again} to read it`)];
  return lines.map(line => row(level, `push to ${target}: ${line}`, `the line names its cure; ${again} reads it again`));
}

/** The station-check rows for every pushed dev or main ref in GATE_PUSH_REFS. */
export function checkStationHistory({ env = process.env, root = process.cwd(), spawn = spawnSync, epr = null } = {}) {
  const { mode, unknown } = modeOf(env);
  if (mode === 'off') return [];
  if (env.GATE_PUSH_REFS === undefined) return [];
  const rows = [];
  if (unknown) rows.push(row('WARN', `GATE_STATION_CHECK=${unknown} is not refuse, warn or off, so it reads as refuse`, 'set GATE_STATION_CHECK=refuse, warn or off'));
  const remoteName = env.GATE_PUSH_REMOTE || 'origin';
  for (const ref of parseRefs(env.GATE_PUSH_REFS)) {
    if (!PROTECTED.has(ref.branch)) continue;
    const target = ref.branch;
    const cannot = isZero(ref.local) ? 'this push deletes it'
      : isZero(ref.remote) ? `this push creates ${target}, so there is no destination tip to compare with`
        : !resolves(spawn, root, ref.remote) ? `the destination tip ${short(ref.remote)} is not in this clone (git fetch ${remoteName} ${target})`
          : null;
    if (cannot) {
      rows.push(row('WARN', `push to ${target}: the station check names no range it can judge: ${cannot}`,
        `run epr flow station check <base>..${short(ref.local)} by hand once the base is known`));
      continue;
    }
    const range = `${ref.remote}..${ref.local}`;
    const touched = rangeTouchesStations({ spawn, root, range });
    if (touched === false) continue;
    const command = epr ?? deviceEpr({ env });
    const result = spawn(command, ['flow', 'station', 'check', range, '--root', root], { cwd: root, encoding: 'utf8', maxBuffer: BUFFER, timeout: EPR_TIMEOUT_MS });
    rows.push(...rowsFromRun({ result, range, target, command, mode, touched }));
  }
  return rows;
}

/** The early hook block's mark, as doc-cut's: the run writes the ref list it judged to this file. */
export function stationCheckMarkHonoured(env = process.env) {
  if (!env.GATE_STATION_CHECK_MARK || !env.GATE_PUSH_REFS) return false;
  try { return readFileSync(env.GATE_STATION_CHECK_MARK, 'utf8') === env.GATE_PUSH_REFS; } catch { return false; }
}

// By hand: GATE_PUSH_REFS='refs/heads/dev <tip> <base>' node station-check-guard.mjs [root]
if (process.argv[1] && import.meta.url === new URL(`file://${process.argv[1]}`).href) {
  const rows = checkStationHistory({ root: process.argv[2] || process.cwd() });
  for (const r of rows) process.stdout.write(`${r.level} ${r.check}: ${r.why}${r.cure ? `\n  cure: ${r.cure}` : ''}\n`);
  if (!rows.length) process.stdout.write('clear: no pushed dev or main ref to judge\n');
}
