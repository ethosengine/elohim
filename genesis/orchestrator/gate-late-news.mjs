// Late news: a record that reaches this device after a push reused a green may speak against it. With
// GATE_CONFLICTS=shadow|on the bases of the pushes that landed (gate-push-record.mjs) are compared with
// the flow log each time a push, or a gate run by hand, has ended.
//
//   judge   takes in the push records, judges each open basis, writes landing/late-news.json
//   show    prints what is open, one line each; the hook runs it at the start of a push
//   start   judge in a process of its own, its words in landing/late-news.log; returns at once
//
// One word for each open basis: nothing, `contradicted`, `basis withdrawn`, or `unknown` where a read
// failed. judge writes local notes only: the bases, and the mark `unknown`. It answers no conflict, runs no
// gate and undoes no landing. The state file is a copy for the next push on this device; the records are in
// the flow log, and epr writes them and says who is admitted and what is signed.
//
// Always exits 0: nobody waits for it, and nothing is decided by it.

import { spawn as spawnProcess, spawnSync } from 'node:child_process';
import { closeSync, mkdirSync, openSync, readdirSync, renameSync, rmSync, statSync, truncateSync, writeFileSync } from 'node:fs';
import { isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deviceEpr } from './device-epr.mjs';
import {
  BASIS_MEASURE, closedClosures, CONFLICT_KINDS, conflictKey, owesRun, readConflictLog, rowFacts, writeLocalNote, writeMark,
} from './gate-conflicts.mjs';
import { deviceRoot, siblingVerdicts } from './gate-evidence.mjs';
import { readRegular } from './gate-fence-answer.mjs';
import { conflictsMode, parsePushRecord, rosterDigest } from './gate-push-record.mjs';

const SELF = fileURLToPath(import.meta.url);
const DEV = 'refs/remotes/origin/dev';
/** A record of a push that has not come to dev is kept this long, and then until a fetch says so. */
const RECORD_KEPT_MS = 24 * 3600 * 1000;
const FETCH_MS = 60_000;
/** `epr peer status` reads every participant and every folded head: 16 to 32 s on the slowest device. */
const ADMISSION_MS = 180_000;
const JUDGE_WAIT_S = 10;
const LOCK_TAKEN = 75;
const LOG_BYTES = 1 << 20;
/** What a hook has of Git and of its own push. Late news is about the device and not about one push. */
const PUSH_ENV = ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_COMMON_DIR', 'GIT_PREFIX', 'GIT_QUARANTINE_PATH', 'GIT_OBJECT_DIRECTORY',
  'GIT_ALTERNATE_OBJECT_DIRECTORIES', 'GATE_PUSH_RECORD', 'GATE_LIVE_RUN'];

const oneLine = value => String(value?.message ?? value).split('\n')[0];
const shortDid = did => (did ? `${did.replace(/^did:key:/, '').slice(0, 8)}…` : 'this device');
const print = line => process.stdout.write(`[late-news] ${line}\n`);

/** `<git common dir>/landing`, which all worktrees of this device share. */
export function landingDir(root, spawn = spawnSync) {
  const said = spawn('git', ['rev-parse', '--path-format=absolute', '--git-common-dir'], { cwd: root, encoding: 'utf8', timeout: 10_000 });
  if (said?.status !== 0 || !isAbsolute(said.stdout)) throw new Error('the shared Git folder could not be read');
  return join(said.stdout.trim(), 'landing');
}

/**
 * The state that the last judge left, or null when it is absent or damaged:
 *   closed     closure -> the conflicts whose red mark keeps it from reuse; null when the marks are unreadable
 *   conflicts  { key, word, kind, project, closure, device, commit, basis, owed }, those that no run has answered
 *   reds       { key, closure, project, commit, runId }, red late runs still to show
 *   unsaid     { id, line }, lines to show once; `said` holds the ids that have had a line
 *   roster     { digest, devices }, the roster last asked about and the devices admitted under it
 */
export function readState(landing) {
  try {
    const state = JSON.parse(readRegular(join(landing, 'late-news.json')).toString('utf8'));
    return state.v === 1 && [state.conflicts, state.reds, state.unsaid, state.said].every(Array.isArray) ? state : null;
  } catch { return null; }
}

function writeState(landing, state) {
  const path = join(landing, 'late-news.json'), draft = `${path}.${process.pid}`;
  writeFileSync(draft, `${JSON.stringify(state)}\n`, { mode: 0o600 });
  renameSync(draft, path);
}

/** Dev as this start knows it: the local origin/dev, and what the forge has when it is asked, once. */
function devReader(root, { env, spawn }) {
  let fetched = null;
  return {
    /** true, false, or null when Git gave no answer. */
    holds(commit) {
      const { status } = spawn('git', ['-C', root, 'merge-base', '--is-ancestor', commit, DEV], { stdio: 'ignore', timeout: 10_000 });
      return status === 0 ? true : typeof status === 'number' ? false : null;
    },
    /** A push reads FETCH_HEAD, so it is left alone. */
    fetch() {
      fetched ??= spawn('git', ['-C', root, 'fetch', '--quiet', '--no-tags', '--no-write-fetch-head', 'origin', `+refs/heads/dev:${DEV}`],
        { stdio: 'ignore', timeout: FETCH_MS, killSignal: 'SIGKILL', env: { ...env, GIT_TERMINAL_PROMPT: '0' } }).status === 0;
      return fetched;
    },
  };
}

/**
 * The devices that epr admits, or null when it could not say. epr is asked at most once in a start, and only
 * when the roster is not the one that the last answer was given for.
 */
function admissionReader({ device, env, spawn, last, say }) {
  const digest = rosterDigest(device);
  let roster = digest && last?.digest === digest && Array.isArray(last.devices) ? last : null;
  let asked = false;
  return {
    /** For the next start, which asks again when this is an answer for an older roster. */
    roster: () => roster ?? last ?? null,
    devices() {
      if (roster || asked) return roster?.devices ?? null;
      asked = true;
      try {
        const said = spawn(deviceEpr({ env }), ['peer', 'status', '--root', device, '--json'],
          { env, encoding: 'utf8', timeout: ADMISSION_MS, killSignal: 'SIGKILL', maxBuffer: 64 * 1024 * 1024 });
        if (said.status !== 0) throw new Error(said.error?.message || said.stderr?.trim() || `exit ${said.status}`);
        const devices = JSON.parse(said.stdout).devices.map(entry => entry.device);
        if (!devices.every(did => typeof did === 'string')) throw new Error('the answer has another form');
        roster = { digest, devices };
      } catch (error) { say(`the admitted devices could not be read: ${oneLine(error)}`); }
      return roster?.devices ?? null;
    },
  };
}

/** Takes in the push records: the bases of each push that landed become notes, and its file goes. */
function takeIn(landing, { root, env, spawn, now, dev, admission, say }) {
  const folder = join(landing, 'push-record');
  let names;
  try { names = readdirSync(folder); } catch { return; }
  for (const name of names) {
    const path = join(folder, name);
    try {
      const old = now() - statSync(path).mtimeMs > RECORD_KEPT_MS;
      const { lines } = parsePushRecord(readRegular(path).toString('utf8'));
      const reuses = new Map(lines.filter(({ word }) => word === 'reused' || word === 'admitted').map(({ project, value }) => [project, value]));
      // Each basis names the commit too, for a first line that was cut.
      const commit = lines.find(({ word }) => word === 'push')?.value.commit ?? [...reuses.values()][0]?.commit;
      let landed = Boolean(commit) && (lines.some(({ word, value }) => word === 'landed' && value.commit === commit) || dev.holds(commit) === true);
      // Never by age alone: a device that was offline has an old origin/dev.
      if (!landed && old && dev.fetch()) {
        const held = commit ? dev.holds(commit) : false;
        landed = held === true;
        if (held === false) {
          rmSync(path, { force: true });
          say(`${name}: ${commit?.slice(0, 9) ?? 'a push without a commit'} is not on dev; its record is dropped`);
        }
      }
      if (!landed) continue;
      let written = true;
      for (const basis of reuses.values()) {
        const { view } = basis;
        // Null: which devices are admitted could not be read.
        const whole = view?.devices
          ? { ...basis, view: { ...view, neverHeard: admission.devices()?.filter(did => !(did in view.devices)) ?? null } } : basis;
        const note = writeLocalNote(BASIS_MEASURE, { basis: JSON.stringify(whole) }, { root, datedBy: commit, env, spawn });
        if (!note.ok) { written = false; say(`${name}: the basis of ${basis.project} could not be written: ${note.why}`); }
      }
      // Kept, it is taken in again. A basis that is written twice does no harm.
      if (written) rmSync(path, { force: true });
    } catch (error) { if (error?.code !== 'ENOENT') say(`${name}: not taken in: ${oneLine(error)}`); }
  }
}

/** The newest basis of each project. An older one is about code that dev has replaced. */
function openBases(bases) {
  const taken = entry => entry?.basis.view?.takenAt ?? -Infinity;
  const open = new Map();
  for (const entry of bases) {
    if (!entry.basis || !rowFacts(entry.basis.row)) continue;
    const { project } = entry.basis;
    if (!open.has(project) || taken(entry) >= taken(open.get(project))) open.set(project, entry);
  }
  return [...open.values()];
}

/** What speaks against one open basis, `against: [{ word, kind, row }]`, and why that is not known for sure, `unknown`. */
function judgeBasis(basis, log, { root, env, spawn, admission }) {
  const rows = log.verdicts.filter(row => row.closure === basis.closure);
  const against = rows.filter(row => !row.success).map(row => ({ word: 'contradicted', kind: 'red', row }));
  let unknown = log.unread.length ? `the flow log is damaged (line ${log.unread[0].line}: ${log.unread[0].why})` : null;
  const claims = rows.filter(row => row.noteSaysRed);
  if (claims.length) {
    // The note in the log is a claim. epr checks its signature.
    const read = siblingVerdicts({ name: basis.project }, basis.closure, { root, env, spawn });
    if (read.error) unknown ??= `a signed note that says red could not be checked (${read.why})`;
    const proven = new Set(read.candidates.filter(row => String(row.signedBuildRefused ?? '').startsWith('signed-red'))
      .map(row => conflictKey('signed-red', row)));
    against.push(...claims.filter(row => proven.has(conflictKey('signed-red', row))).map(row => ({ word: 'contradicted', kind: 'signed-red', row })));
  }
  const reused = conflictKey('withdrawn', basis.row);
  if (!rows.some(row => conflictKey('withdrawn', row) === reused)) {
    unknown ??= 'the record it was reused on is not in the flow log';
  } else {
    const admitted = admission.devices();
    if (!admitted) unknown ??= 'the admitted devices could not be read';
    else if (!admitted.includes(basis.row.device)) against.push({ word: 'basis withdrawn', kind: 'withdrawn', row: basis.row });
  }
  return { against, unknown };
}

/** The red late runs to show: each red mark that still closes a closure, unless a newer green took its place. */
function openReds(closed, log) {
  const last = new Map(log.marks.map(mark => [mark.key, mark.outcome]));
  const open = [...closed ?? []].flatMap(([closure, keys]) => keys.map(key => ({ key, closure }))).filter(({ key }) => last.get(key) !== 'superseded');
  if (!open.length) return [];
  // A mark does not name its project. The record that it answers does.
  const projects = new Map(log.verdicts.flatMap(row => CONFLICT_KINDS.map(kind => [conflictKey(kind, row), row.project])));
  return open.map(({ key, closure }) => {
    const run = log.marks.findLast(mark => mark.key === key && mark.closure === closure);
    return { key, closure, project: projects.get(key) ?? null, commit: run?.commit ?? null, runId: run?.runId ?? null };
  });
}

/** One start of late news. The caller holds the lock. Returns the state that it wrote. */
export function judge({ root, env = process.env, spawn = spawnSync, now = Date.now, say = print }) {
  const landing = landingDir(root, spawn), device = deviceRoot(root, spawn);
  const last = readState(landing);
  const admission = admissionReader({ device, env, spawn, last: last?.roster, say });
  takeIn(landing, { root, env, spawn, now, dev: devReader(root, { env, spawn }), admission, say });

  const log = readConflictLog(join(device, '.eprfs/status/flows.jsonl'));
  const answered = new Set(log.marks.filter(mark => ['green', 'red', 'superseded'].includes(mark.outcome)).map(mark => mark.key));
  const conflicts = new Map(), unknown = [];
  for (const { cid, basis } of openBases(log.bases)) {
    const found = judgeBasis(basis, log, { root, env, spawn, admission });
    for (const { word, kind, row } of found.against) {
      const key = conflictKey(kind, row);
      if (answered.has(key)) continue;
      conflicts.set(key, { key, word, kind, project: basis.project, closure: basis.closure, device: row.device, commit: row.commit, basis: cid, owed: owesRun(log, key) });
    }
    if (found.unknown) {
      unknown.push({ id: cid, commit: basis.commit, line: `${basis.project}: unknown whether the green reused at ${basis.commit.slice(0, 9)} still stands: ${found.unknown}` });
    }
  }
  for (const { cid, basis } of log.bases) if (!basis) unknown.push({ id: cid, line: `unknown what a reuse knew: the basis note ${cid} cannot be read` });
  // Without the log there is no basis that could say it.
  if (log.unread[0]?.line === 0) unknown.push({ id: 'flow-log', line: `unknown whether any reused green still stands: the flow log could not be read (${log.unread[0].why})` });

  const closed = closedClosures(log);
  let reds = openReds(closed, log);
  if (log.unread.length) {
    // What was open is not over because it can no longer be read.
    for (const conflict of last?.conflicts ?? []) if (!conflicts.has(conflict.key)) conflicts.set(conflict.key, { ...conflict, owed: false });
    reds = last?.reds ?? [];
  }

  const said = new Set([...(last?.said ?? []), ...log.marks.filter(mark => mark.outcome === 'unknown').map(mark => mark.key)]);
  const fresh = unknown.filter(({ id }) => !said.has(id));
  for (const { id, commit } of fresh) {
    // epr takes no note into a damaged log. `said` in the state file still knows.
    if (!commit || log.unread.length) continue;
    const mark = writeMark({ key: id, outcome: 'unknown', commit, runId: `late-news-${process.pid}-${now()}` }, { root, env, spawn });
    if (!mark.ok) say(`the mark for ${id} could not be written: ${mark.why}`);
  }
  const still = new Set(unknown.map(({ id }) => id));
  const state = {
    v: 1, closed: closed && Object.fromEntries(closed),
    conflicts: [...conflicts.values()].sort((a, b) => (a.key < b.key ? -1 : 1)), reds,
    unsaid: [...(last?.unsaid ?? []).filter(({ id }) => still.has(id)), ...fresh.map(({ id, line }) => ({ id, line }))],
    said: [...still], roster: admission.roster(),
  };
  writeState(landing, state);
  say(`judged: ${state.conflicts.length} open conflict(s), ${reds.length} red late run(s), ${unknown.length} unknown`);
  return state;
}

/** One line for each thing that is open, for one gate project or for all. */
export function newsLines(state, { mode, project = null }) {
  const mine = entry => project === null || entry.project === project;
  return [
    ...(state?.conflicts ?? []).filter(mine).map(({ key, word, kind, project: name, closure, device, commit, owed }) => {
      const news = kind === 'withdrawn' ? `${shortDid(device)}, which recorded it, is no longer admitted`
        : `a ${kind === 'red' ? 'red' : 'signed red note'} of ${shortDid(device)} at ${commit.slice(0, 9)} speaks against it`;
      const run = !owed ? 'no run is owed' : mode === 'on' ? 'one run is owed' : 'shadow: the gate would run once';
      return `${name}: ${word}: a green was reused for closure ${closure.slice(0, 12)}, and ${news} (conflict ${key.slice(0, 12)}); ${run}`;
    }),
    ...(state?.reds ?? []).filter(mine).map(({ key, project: name, closure, commit }) =>
      `${name ?? 'a gate'}: the late run was red for closure ${closure.slice(0, 12)}${commit ? ` at ${commit.slice(0, 9)}` : ''} (conflict ${key.slice(0, 12)})`),
  ];
}

/** Prints what is open. With `held` the caller has the lock, and the lines that are shown once are taken. */
export function show({ root, env = process.env, spawn = spawnSync, held = false, say = print }) {
  const landing = landingDir(root, spawn), state = readState(landing);
  for (const line of newsLines(state, { mode: conflictsMode(env) })) say(line);
  if (!held || !state?.unsaid.length) return;
  writeState(landing, { ...state, unsaid: [] });
  for (const { line } of state.unsaid) say(line);
}

/**
 * Runs one verb of this file under a lock that the kernel gives back when its owner dies: `ran`, `taken`, or
 * `none` when no lock can be had. `-o`: a daemon that is left behind cannot keep it.
 */
function underLock(landing, verb, root, waitS) {
  const { status } = spawnSync('flock', ['-o', '-w', String(waitS), '-E', String(LOCK_TAKEN), join(landing, 'late-news.lock'),
    process.execPath, SELF, verb, '--held', '--root', root], { stdio: 'inherit' });
  if (status === LOCK_TAKEN) return 'taken';
  // A verb that was killed (128 and more) had the lock.
  return status === 0 || status >= 128 ? 'ran' : 'none';
}

/** Starts late news in a process of its own, if it is switched on. Never throws, and nothing waits for it. */
export function startLateNews({ root, env = process.env, spawn = spawnProcess, write = line => process.stdout.write(line) }) {
  if (conflictsMode(env) === 'off') return;
  try {
    const landing = landingDir(root);
    mkdirSync(landing, { recursive: true });
    const log = openSync(join(landing, 'late-news.log'), 'a', 0o600);
    try {
      const own = { ...env };
      for (const name of PUSH_ENV) delete own[name];
      const child = spawn(process.execPath, [SELF, 'judge', '--root', root], { cwd: root, env: own, detached: true, stdio: ['ignore', log, log] });
      child.once?.('error', error => write(`[late-news] not started: ${oneLine(error)}\n`));
      child.unref();
    } finally { closeSync(log); }
  } catch (error) { write(`[late-news] not started: ${oneLine(error)}\n`); }
}

function main(argv) {
  const verb = argv[0], at = argv.indexOf('--root'), held = argv.includes('--held');
  if (!['judge', 'show', 'start'].includes(verb)) throw new Error('usage: gate-late-news.mjs judge|show|start --root <checkout>');
  if (conflictsMode() === 'off') return;
  const root = resolve(at > 0 ? argv[at + 1] : '.');
  if (verb === 'start') { startLateNews({ root }); return; }
  const landing = landingDir(root);
  mkdirSync(landing, { recursive: true });
  if (verb === 'show') {
    // A line that is shown once waits for the next push when the lock is taken now.
    if (held || !readState(landing)?.unsaid.length || underLock(landing, verb, root, 0) !== 'ran') show({ root, held });
    return;
  }
  if (!held) {
    const lock = underLock(landing, verb, root, JUDGE_WAIT_S);
    if (lock === 'taken') print('another start is at work; what this one would take in is taken in by the next');
    if (lock !== 'none') return;
    print('no `flock` on this device: judged without a lock');
  }
  const log = join(landing, 'late-news.log');
  try { if (statSync(log).size > LOG_BYTES) truncateSync(log); } catch { /* none yet */ }
  judge({ root });
}

if (process.argv[1] && resolve(process.argv[1]) === SELF) {
  try { main(process.argv.slice(2)); } catch (error) { print(`stopped: ${oneLine(error)}`); }
}
