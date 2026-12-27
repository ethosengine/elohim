#!/usr/bin/env node
// After a dev landing settles, re-execute one reused gate verdict and record the comparison
// (station push-gate-pays-once/CD-key-moves, its second half).
//
// The pre-push hook names a candidates file (GATE_REEXEC_CANDIDATES) before its gates run. Every
// gate whose verdict was reused appends one row there (gate-runner.mjs offerReexecCandidate). The
// landing agent starts this script, detached, only after it has written a `landed` settle line for
// a push to dev. The script picks one candidate by a fixed rule (selectCandidate), and re-runs that
// gate's real recipe on the landed commit through enrich-sample.mjs. The comparison is recorded
// with `epr flow enrich --kind re-executed`, an attestation-enrichment@1 record that names the
// reused verdict by CID and carries its project and closure. A red outcome is the disagreement:
// the re-execution failed where a green stood in. That record is the finding (the verdict design,
// 2026-11-24, section 8: "written as an enrichment record instead of a separate finding"), and
// the grade line of the next run of that gate on that closure lists it among its disagreements.
//
// What this script never does: decide, change or delay the landing that already happened; hold a
// lease; wait for the device. When the knob is off, the landing did not settle as landed on dev,
// no gate was reused, or the device is busy, it records nothing and says why in one line. It
// always exits 0.

import { readlinkSync, readFileSync, readdirSync, rmSync, statSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { runEnrichSample } from './enrich-sample.mjs';
import { deviceRoot } from './gate-evidence.mjs';

export const REEXEC_KNOB = 'GATE_REEXEC';
const STALE_CANDIDATES_MS = 24 * 3600 * 1000;
const FULL_SHA = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;

function oneLine(value) {
  return String(value ?? '').replace(/[\r\n]+/g, ' ').trim();
}

/**
 * The valid candidate rows in a candidates file's text, one per distinct reused verdict. A line of
 * any other shape is skipped: a damaged line must not hide the others, and never becomes a
 * candidate. Pure.
 */
export function parseCandidates(text) {
  const seen = new Set();
  const rows = [];
  for (const line of String(text ?? '').split('\n')) {
    if (!line.trim()) continue;
    let row;
    try { row = JSON.parse(line); } catch { continue; }
    if (!row || row.v !== 1) continue;
    const project = oneLine(row.project);
    const commit = oneLine(row.commit);
    const closure = oneLine(row.closure);
    const verdictCommit = oneLine(row.verdictCommit);
    const fromDevice = row.fromDevice == null ? null : oneLine(row.fromDevice) || null;
    if (!/^[A-Za-z0-9._-]+$/.test(project) || !FULL_SHA.test(commit) || !closure
      || !FULL_SHA.test(verdictCommit)) continue;
    const id = JSON.stringify([project, closure, verdictCommit, fromDevice]);
    if (seen.has(id)) continue;
    seen.add(id);
    const session = typeof row.session === 'string' && /^[a-f0-9]{64}$/.test(row.session) ? row.session : null;
    rows.push({ project, commit, closure, verdictCommit, fromDevice, session });
  }
  return rows;
}

/**
 * The one reused verdict a landing re-executes.
 *
 * Rule: among the candidates gated at the landed commit, the one whose verdict was executed the
 * most commits before the landed commit (`git rev-list --count <verdict commit>..<landed>`), that
 * is, the verdict whose last real execution is oldest, read in the commit graph and never on a
 * clock: a sibling's clock is display-only (gate-evidence.mjs reusableHit). A verdict commit this
 * device cannot count from sorts after every counted one. Ties go to the project name, then the
 * closure, then this device's own verdict before a sibling's, then the sibling's device id, so the
 * same candidates and graph always give the same answer. Pure: `distance` is the only reader.
 */
export function selectCandidate(candidates, { landed, distance }) {
  const atLanded = candidates.filter(row => row.commit === landed);
  if (atLanded.length === 0) return { candidate: null, why: 'no gate was reused at the landed commit' };
  const ranked = atLanded.map(row => {
    const counted = distance(row.verdictCommit);
    return { row, distance: Number.isInteger(counted) && counted >= 0 ? counted : null };
  });
  const text = value => value ?? '';
  ranked.sort((a, b) => {
    if ((a.distance === null) !== (b.distance === null)) return a.distance === null ? 1 : -1;
    if (a.distance !== b.distance) return b.distance - a.distance;
    for (const key of ['project', 'closure']) {
      if (a.row[key] !== b.row[key]) return a.row[key] < b.row[key] ? -1 : 1;
    }
    if ((a.row.fromDevice === null) !== (b.row.fromDevice === null)) return a.row.fromDevice === null ? -1 : 1;
    return text(a.row.fromDevice) < text(b.row.fromDevice) ? -1 : text(a.row.fromDevice) > text(b.row.fromDevice) ? 1 : 0;
  });
  const [first] = ranked;
  return {
    candidate: first.row,
    distance: first.distance,
    of: ranked.length,
    why: first.distance === null
      ? `verdict commit ${first.row.verdictCommit.slice(0, 12)} is not countable here`
      : `verdict executed ${first.distance} commit(s) before the landing`,
  };
}

/** Commits reachable from `to` and not from `from`, or null when git cannot say. */
export function commitDistance(root, from, to, spawn = spawnSync) {
  const result = spawn('git', ['-C', root, 'rev-list', '--count', `${from}..${to}`], {
    encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], timeout: 10_000,
  });
  if (result?.status !== 0) return null;
  const count = Number(String(result.stdout ?? '').trim());
  return Number.isInteger(count) && count >= 0 ? count : null;
}

// What makes the device busy for a re-execution: a build, a gate, or another sample. The sample
// is skipped, never queued: a later landing offers another.
const BUSY = [
  ['a cargo build', ['-x', 'cargo']],
  ['a rustc compile', ['-x', 'rustc']],
  ['a gate run', ['-f', 'gate-runner[.]mjs']],
  ['another sample', ['-f', 'enrich-sample[.]mjs']],
  ['another landing re-execution', ['-f', 'landing-reexec[.]mjs']],
];

function processInfo(pid) {
  return { executable: readlinkSync(`/proc/${pid}/exe`),
    argv: readFileSync(`/proc/${pid}/cmdline`, 'utf8').split('\0').slice(0, -1) };
}

// pgrep is only a shortlist. A shell, editor or node -e quoting the command
// has no script entry point for this job. Never split arguments on spaces.
function runningScript({ executable, argv }, script) {
  if (executable !== process.execPath && !/^node(?:js)?(?:[-.]?v?\d+(?:\.\d+)*)?$/.test(basename(executable))) return false;
  let i = 1;
  while (argv[i]?.startsWith('-')) {
    const flag = argv[i++];
    if (flag === '--') break;
    if (['-e', '--eval', '-p', '--print'].includes(flag) || /^--(eval|print)=/.test(flag)) return false;
    if (['-r', '--require', '--import', '--loader', '--experimental-loader', '--conditions', '-C',
      '--env-file', '--env-file-if-exists', '--input-type', '--title', '--inspect-port',
      '--icu-data-dir', '--openssl-config', '--redirect-warnings', '--diagnostic-dir',
      '--trace-event-categories', '--trace-event-file-pattern', '--report-directory',
      '--report-filename', '--heapsnapshot-signal', '--experimental-policy', '--experimental-default-type'].includes(flag)) i++;
  }
  return argv[i] && basename(argv[i]) === script;
}

/** Why the device is busy now, or null. Its own process never counts. */
export function busyReason({ spawn = spawnSync, selfPid = process.pid, inspect = processInfo } = {}) {
  for (const [what, args] of BUSY) {
    const result = spawn('pgrep', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], timeout: 5_000 });
    if (result?.error || ![0, 1].includes(result?.status)) return `device busy: pgrep could not answer (${oneLine(result?.error?.message || result?.signal || 'no status')})`;
    for (const pid of String(result.stdout ?? '').split(/\s+/).filter(Boolean)) {
      if (Number(pid) === selfPid) continue;
      try {
        if (args[0] === '-f' && !runningScript(inspect(pid), args[1].replace('[.]', '.'))) continue;
      } catch (error) {
        if (['ENOENT', 'ESRCH'].includes(error.code)) continue;
        return `device busy: cannot inspect pid ${pid}`;
      }
      return `device busy: ${what} is running (pid ${pid})`;
    }
  }
  return null;
}

function sweepStale(directory, keep, now) {
  let entries = [];
  try { entries = readdirSync(directory); } catch { return; }
  for (const name of entries) {
    if (!name.endsWith('.jsonl')) continue;
    const path = join(directory, name);
    if (path === keep) continue;
    try { if (now - statSync(path).mtimeMs > STALE_CANDIDATES_MS) rmSync(path, { force: true }); } catch { /* scratch */ }
  }
}

/**
 * One landing's re-execution. Returns `{ state, line }` where state is `skipped`, `green`, `red` or
 * `not-comparable`, and `line` is the one line written for it. Every reader and the sampler are
 * injectable; nothing here throws past its caller.
 */
export async function runLandingReexec({ candidates, landed, root, result, target }, {
  env = process.env, spawn = spawnSync, sample = runEnrichSample, now = Date.now(),
  write = text => process.stdout.write(text),
} = {}) {
  const say = (state, text) => {
    const line = `[reexec] ${text}`;
    write(`${line}\n`);
    return { state, line };
  };
  if (!candidates) return say('skipped', 'skipped: no candidates file was named');
  sweepStale(dirname(candidates), candidates, now);
  let text = '';
  try { text = readFileSync(candidates, 'utf8'); } catch { text = ''; }
  try { rmSync(candidates, { force: true }); } catch { /* the sweep removes it later */ }

  if (env[REEXEC_KNOB] !== 'on') return say('skipped', `skipped: ${REEXEC_KNOB} is not on`);
  if (result !== 'landed' || target !== 'dev') {
    return say('skipped', `skipped: the push settled ${result || 'unknown'} on ${target || 'unknown'}, not landed on dev`);
  }
  if (!FULL_SHA.test(String(landed ?? ''))) return say('skipped', `skipped: the landed commit ${oneLine(landed) || '(none)'} is not a full commit id`);
  const rows = parseCandidates(text);
  const chosen = selectCandidate(rows, { landed, distance: from => commitDistance(root, from, landed, spawn) });
  if (!chosen.candidate) return say('skipped', `skipped: ${chosen.why}`);
  const { candidate } = chosen;
  const busy = busyReason({ spawn });
  if (busy) return say('skipped', `skipped ${candidate.project}: ${busy}`);

  const sampleEnv = { ...env };
  delete sampleEnv.GATE_REEXEC_CANDIDATES;
  delete sampleEnv.GATE_PUSH_RECORD;
  // A push hook pins Git to the landing checkout. Let the detached sample discover its own.
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX']) delete sampleEnv[key];
  // The push's native fence answer is about the pushing checkout, and its file is gone by now.
  for (const key of ['GATE_FENCE_ANSWER', 'GATE_FENCE_ANSWER_SHA256']) delete sampleEnv[key];
  // Older landing workers replace both session inputs with the lease owner's.
  if (/^pre-push-\d+-\d+-\d+$/.test(sampleEnv.ELOHIM_SESSION_ID ?? '')) {
    return say('not-comparable', `${candidate.project}: not comparable (landing worker replaced caller session)`);
  }
  const owner = sampleEnv.ELOHIM_SESSION_OWNER_PID;
  if (owner !== undefined) {
    try {
      if (!/^[1-9][0-9]*$/.test(owner)) throw Error('invalid owner');
      process.kill(Number(owner), 0);
    } catch {
      return say('not-comparable', `${candidate.project}: not comparable (caller session owner unavailable)`);
    }
  }
  const sampleRoot = deviceRoot(root, spawn);
  const sampled = await sample({
    project: candidate.project,
    commit: landed,
    closure: candidate.closure,
    verdict_commit: candidate.verdictCommit,
    expectedSession: candidate.session,
    ...(candidate.fromDevice ? { from_device: candidate.fromDevice } : {}),
    root: sampleRoot,
  }, { env: sampleEnv });
  const picked = `${candidate.project} (1 of ${chosen.of}; ${chosen.why})`;
  const recorded = sampled.enriched ? 'recorded as attestation-enrichment@1' : 'NOT recorded: the enrichment was refused or the verdict was not found';
  if (sampled.outcome === 'red') {
    return say('red', `RED finding on ${candidate.project} key ${candidate.closure}: re-executed at ${landed.slice(0, 12)}, it disagrees with the reused green executed at ${candidate.verdictCommit.slice(0, 12)}${candidate.fromDevice ? ` on ${candidate.fromDevice}` : ''}; ${recorded}; log ${sampled.logPath}`);
  }
  if (sampled.outcome === 'green') {
    return say('green', `${picked}: re-executed at ${landed.slice(0, 12)}, agrees with the reused green on key ${candidate.closure}; ${recorded}`);
  }
  return say('not-comparable', `${picked}: not comparable (${oneLine(sampled.reason)}); ${recorded}; log ${sampled.logPath}`);
}

export function parseArgs(argv) {
  const values = {};
  for (let index = 0; index < argv.length; index += 2) {
    const flag = argv[index];
    if (!['--candidates', '--landed', '--root', '--result', '--target'].includes(flag)) throw new Error(`unknown argument ${flag || '(empty)'}`);
    if (index + 1 >= argv.length) throw new Error(`${flag} needs a value`);
    values[flag.slice(2)] = oneLine(argv[index + 1]);
  }
  if (!values.root) throw new Error('--root is required');
  return { ...values, root: resolve(values.root) };
}

export async function main(argv = process.argv.slice(2), dependencies = {}) {
  try {
    await runLandingReexec(parseArgs(argv), dependencies);
  } catch (error) {
    process.stdout.write(`[reexec] stopped: ${oneLine(error?.message || error)}\n`);
  }
  return 0;
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  await main();
  process.exitCode = 0;
}
