// Late news: a record that reaches this device after a push reused a green may speak against it. With
// GATE_CONFLICTS=shadow|on the bases of the pushes that landed (gate-push-record.mjs) are compared with
// the flow log each time a push, or a gate run by hand, has ended.
//
//   judge   takes in the push records, judges each open basis, writes landing/late-news.json
//   run     judge, then (only with GATE_CONFLICTS=on) at most one late run, then judge again
//   show    prints what is open, one line each; the hook runs it at the start of a push
//   start   judge or run in a process of its own, its words in landing/late-news.log; returns at once
//
// One word for each open basis: nothing, `contradicted`, `basis withdrawn`, or `unknown` where a read
// failed. A late run is one gate, at dev's tip, for the oldest conflict that is owed one, and it answers
// every owed conflict of that gate. Where the tip already has a good green under another key, that is the
// answer (`superseded`) and nothing runs. Green or red, a conflict gets one run: a red is shown at each
// push and not run again from here. Nothing undoes a landing.
//
// All it writes in the flow log are local notes: the bases, and the marks that answer a conflict. The state
// file is a copy for the next push on this device. epr writes the records and says who is admitted and
// what is signed. It always exits 0, because nobody waits for it.

import { spawn as spawnProcess, spawnSync } from 'node:child_process';
import { closeSync, existsSync, mkdirSync, openSync, readdirSync, renameSync, rmSync, statSync, truncateSync, writeFileSync } from 'node:fs';
import { isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { deviceEpr } from './device-epr.mjs';
import {
  BASIS_MEASURE, closedClosures, CONFLICT_KINDS, conflictKey, conflictsIn, owesRun, readConflictLog, triesOf,
  wholeConflict, wholeRed, writeLocalNote, writeMark, writesWithin,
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
/** For all the pairs of bases that one `rev-list` could not place. */
const PLACE_MS = 30_000;
const JUDGE_WAIT_S = 10;
/** The judge that follows a run has the run's marks to read, and nobody waits for it. */
const AFTER_RUN_WAIT_S = 1800;
const LOCK_TAKEN = 75;
/** A verb that had its lock and failed. `flock` itself ends with 1 or with 64 to 78. */
const VERB_FAILED = 100;
const LOG_BYTES = 1 << 20;
/** What a hook has of Git and of its own push. Late news is about the device and not about one push. */
const PUSH_ENV = ['GATE_COMMIT', 'GATE_EVIDENCE_RECORD', 'GATE_PUSH_REFS', 'GATE_PUSH_TARGETS', 'GATE_PUSH_BRANCHES', 'GATE_CHANGED_FILES',
  'GATE_NARROW_BASE', 'GATE_FENCE_ANSWER', 'GATE_FENCE_ANSWER_SHA256', 'GATE_FENCE_REFS', 'GATE_REEXEC_CANDIDATES', 'GATE_ANSWERS',
  'GATE_RUST_STYLE_ONCE_DIR', 'GATE_RUST_STYLE_SHADOW_REPORT', 'GATE_INPUTS_STATE', 'GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_COMMON_DIR', 'GIT_PREFIX', 'GIT_QUARANTINE_PATH', 'GIT_OBJECT_DIRECTORY',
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
 * The state that the last judge left, or null when it is absent, or when one entry in it cannot be read. It is a copy,
 * and the next judge makes it again from the records:
 *   closed     closure -> the conflicts whose red mark keeps it from reuse; null when the marks are unreadable.
 *              For whoever looks: a push takes the marks from the log
 *   conflicts  { key, word, kind, project, closure, device, commit, basis, owed }, those that no run has answered
 *   reds       { key, closure, project, commit, runId }, red late runs still to show
 *   unsaid     { id, line }, lines to show once; `said` holds the ids that have had a line
 *   roster     { digest, devices }, the roster last asked about and the devices admitted under it
 *   signers    { digest, stand }, for each basis with a signer whether it still stands under that roster
 */
export function readState(landing) {
  try {
    const state = JSON.parse(readRegular(join(landing, 'late-news.json')).toString('utf8'));
    if (state.v !== 1 || ![state.conflicts, state.reds, state.unsaid, state.said].every(Array.isArray)) return null;
    const lines = state.unsaid.every(entry => typeof entry?.id === 'string' && typeof entry.line === 'string') && state.said.every(id => typeof id === 'string');
    return lines && state.conflicts.every(wholeConflict) && state.reds.every(wholeRed) ? state : null;
  } catch { return null; }
}

function writeState(landing, state) {
  const path = join(landing, 'late-news.json'), draft = `${path}.${process.pid}`;
  writeFileSync(draft, `${JSON.stringify(state)}\n`, { mode: 0o600 });
  renameSync(draft, path);
}

/** Dev as this start knows it: the local origin/dev, and what the forge has when it is asked, once. */
function devReader(root, { env, spawn }) {
  let fetched = null, placedMs = 0;
  return {
    /** true, false, or null when Git gave no answer. */
    holds(commit) {
      const { status } = spawn('git', ['-C', root, 'merge-base', '--is-ancestor', commit, DEV], { stdio: 'ignore', timeout: 10_000 });
      // 1 is Git's no. 128 says that the commit or dev is not here.
      return { 0: true, 1: false }[status] ?? null;
    },
    /** Whether `later` holds `commit`: true, false, or null when Git gave no answer or the time for such questions is over. */
    within(commit, later) {
      const began = performance.now();
      if (placedMs > PLACE_MS) return null;
      const { status } = spawn('git', ['-C', root, 'merge-base', '--is-ancestor', commit, later], { stdio: 'ignore', timeout: 10_000 });
      placedMs += performance.now() - began;
      return { 0: true, 1: false }[status] ?? null;
    },
    /** These commits, a descendant before its ancestors. What lies too deep, or is not here, is left out. */
    ordered(commits) {
      const { status, stdout } = spawn('git', ['-C', root, 'rev-list', '--topo-order', '--ignore-missing', '-n', '5000', '--stdin'],
        { input: `${commits.join('\n')}\n`, encoding: 'utf8', timeout: 10_000 });
      const wanted = new Set(commits);
      return status === 0 ? stdout.split('\n').filter(commit => wanted.has(commit)) : [];
    },
    tip() {
      const said = spawn('git', ['-C', root, 'rev-parse', '--verify', '--quiet', `${DEV}^{commit}`], { encoding: 'utf8', timeout: 10_000 });
      return said.status === 0 ? said.stdout.trim() : null;
    },
    /** Dev and nothing else: no submodule, no repack. A push reads FETCH_HEAD, so it is left alone. */
    fetch() {
      fetched ??= spawn('git', ['-C', root, '-c', 'gc.auto=0', '-c', 'maintenance.auto=false', 'fetch', '--quiet', '--no-tags', '--no-recurse-submodules',
        '--no-write-fetch-head', 'origin', `+refs/heads/dev:${DEV}`],
        { stdio: 'ignore', timeout: FETCH_MS, killSignal: 'SIGKILL', env: { ...env, GIT_TERMINAL_PROMPT: '0' } }).status === 0;
      return fetched;
    },
  };
}

/**
 * The devices that epr admits, or null when it could not say. epr is asked at most once in a start, and only
 * when the roster is not the one that the last answer was given for.
 */
function admissionReader({ device, digest, env, spawn, last, say }) {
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
  try { names = readdirSync(folder).sort(); } catch { return; }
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

/**
 * The basis of each project whose commit is nearest to dev's tip: an older one is about code that dev has
 * replaced. Of two at one commit the last one written counts. Two that Git cannot place both count.
 */
function openBases(bases, dev) {
  const projects = new Map();
  for (const entry of bases) {
    if (!entry.basis) continue;
    const { project, commit } = entry.basis;
    if (!projects.has(project)) projects.set(project, new Map());
    projects.get(project).set(commit, entry);
  }
  if (!projects.size) return [];
  const order = new Map(dev.ordered([...new Set([...projects.values()].flatMap(entries => [...entries.keys()]))]).map((commit, at) => [commit, at]));
  return [...projects.values()].flatMap(entries => {
    const placed = [...entries.keys()].filter(commit => order.has(commit)).sort((a, b) => order.get(a) - order.get(b));
    let nearest = placed.slice(0, 1);
    for (const commit of entries.keys()) {
      if (order.has(commit) || nearest.some(later => dev.within(commit, later) === true)) continue;
      nearest = [...nearest.filter(older => dev.within(older, commit) !== true), commit];
    }
    return nearest.map(commit => entries.get(commit));
  });
}

/**
 * Whether the key that signed the reused record's build note is still its device's alone, and `why` when that
 * is not known. A key can be contested while its device stays admitted. `stand` has the answers for this roster.
 */
function signerStands(cid, { roster, row, fence }, { digest, stand, signed }) {
  if (digest && roster === digest) return { stands: true };
  if (!(cid in stand)) {
    const { candidates, error, why } = signed(), key = conflictKey('withdrawn', row);
    if (error) return { why };
    const note = candidates.find(one => conflictKey('withdrawn', one) === key && one.signedBuild?.signer === fence.signer)?.signedBuild;
    if (!note) return { why: 'the signed note is not on the record that epr gives' };
    stand[cid] = note.signerRead?.answer === 'one-device' && note.signerRead.device === row.device;
  }
  return { stands: stand[cid] };
}

/** What speaks against one open basis, `against: [{ word, kind, row }]`, and why that is not known for sure, `unknown`. */
function judgeBasis({ cid, basis }, log, { root, env, spawn, admission, digest, stand }) {
  let answer;
  const signed = () => (answer ??= siblingVerdicts({ name: basis.project }, basis.closure, { root, env, spawn }));
  const rows = log.verdicts.filter(row => row.closure === basis.closure);
  const against = rows.filter(row => !row.success).map(row => ({ word: 'contradicted', kind: 'red', row }));
  let unknown = log.unread.length ? `the flow log is damaged (line ${log.unread[0].line}: ${log.unread[0].why})` : null;
  if (rows.some(row => row.noteSaysRed)) {
    // The note in the log is a claim. epr checks its signature.
    const read = signed();
    if (read.error) unknown ??= `a signed note that says red could not be checked (${read.why})`;
    const claimed = new Set(rows.filter(row => row.noteSaysRed).map(row => conflictKey('signed-red', row)));
    against.push(...conflictsIn(read.candidates, rows).filter(({ kind, key }) => kind === 'signed-red' && claimed.has(key))
      .map(({ row }) => ({ word: 'contradicted', kind: 'signed-red', row })));
  }
  const reused = conflictKey('withdrawn', basis.row);
  if (!rows.some(row => conflictKey('withdrawn', row) === reused)) {
    unknown ??= 'the record it was reused on is not in the flow log';
  } else {
    const admitted = admission.devices();
    if (!admitted) unknown ??= 'the admitted devices could not be read';
    else if (!admitted.includes(basis.row.device)) against.push({ word: 'basis withdrawn', kind: 'withdrawn', row: basis.row });
    else if (basis.fence?.signer) {
      const { stands, why } = signerStands(cid, basis, { digest, stand, signed });
      if (why) unknown ??= `the signer of the record could not be read (${why})`;
      else if (!stands) against.push({ word: 'basis withdrawn', kind: 'withdrawn', row: basis.row, signer: true });
    }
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
export function judge({ root, env = process.env, spawn = spawnSync, now = Date.now, clock, say = print }) {
  const landing = landingDir(root, spawn), device = deviceRoot(root, spawn);
  const last = readState(landing);
  if (!last && existsSync(join(landing, 'late-news.json'))) say('late-news.json could not be read; it is made again from the records');
  const digest = rosterDigest(device), admission = admissionReader({ device, digest, env, spawn, last: last?.roster, say });
  const dev = devReader(root, { env, spawn });
  takeIn(landing, { root, env, spawn, now, dev, admission, say });

  const log = readConflictLog(join(device, '.eprfs/status/flows.jsonl'));
  const answered = new Set(log.marks.filter(mark => ['green', 'red', 'superseded'].includes(mark.outcome)).map(mark => mark.key));
  const conflicts = new Map(), unknown = [], open = openBases(log.bases, dev);
  const known = digest && last?.signers?.digest === digest ? last.signers.stand : {};
  const stand = Object.fromEntries(open.filter(({ cid }) => typeof known[cid] === 'boolean').map(({ cid }) => [cid, known[cid]]));
  for (const entry of open) {
    const { cid, basis } = entry, found = judgeBasis(entry, log, { root, env, spawn, admission, digest, stand });
    for (const { word, kind, row, signer } of found.against) {
      const key = conflictKey(kind, row);
      if (answered.has(key)) continue;
      conflicts.set(key, { key, word, kind, project: basis.project, closure: basis.closure, device: row.device, commit: row.commit, basis: cid, ...(signer ? { signer } : {}), owed: owesRun(log, key) });
    }
    if (found.unknown) {
      unknown.push({ id: cid, commit: basis.commit, line: `${basis.project}: unknown whether the green reused at ${basis.commit.slice(0, 9)} still stands: ${found.unknown}` });
    }
  }
  for (const { cid, basis } of log.bases) if (!basis) unknown.push({ id: cid, line: `unknown what a reuse knew: the basis note ${cid} cannot be read` });
  // Without the log there is no basis that could say it.
  if (log.unread[0]?.line === 0) unknown.push({ id: 'flow-log', line: `unknown whether any reused green still stands: the flow log could not be read (${log.unread[0].why})` });

  // epr has verified this note once. That it does not say so now is no answer to it.
  for (const conflict of last?.conflicts ?? []) {
    if (conflict.kind === 'signed-red' && !answered.has(conflict.key) && !conflicts.has(conflict.key)) conflicts.set(conflict.key, { ...conflict, owed: owesRun(log, conflict.key) });
  }

  const closed = closedClosures(log);
  let reds = openReds(closed, log);
  if (log.unread.length) {
    // What was open is not over because it can no longer be read.
    for (const conflict of last?.conflicts ?? []) if (!conflicts.has(conflict.key)) conflicts.set(conflict.key, { ...conflict, owed: false });
    reds = last?.reds ?? [];
  }

  const said = new Set([...(last?.said ?? []), ...log.marks.filter(mark => mark.outcome === 'unknown').map(mark => mark.key)]);
  const fresh = unknown.filter(({ id }) => !said.has(id)), within = writesWithin({ root, env, spawn }, { clock });
  for (const { id, commit } of fresh) {
    // epr takes no note into a damaged log. `said` in the state file still knows.
    if (!commit || log.unread.length) continue;
    const mark = writeMark({ key: id, outcome: 'unknown', commit, runId: `late-news-${process.pid}-${now()}` }, within());
    if (!mark.ok) say(`the mark for ${id} could not be written: ${mark.why}`);
  }
  const still = new Set(unknown.map(({ id }) => id));
  const state = {
    v: 1, closed: closed && Object.fromEntries(closed),
    conflicts: [...conflicts.values()].sort((a, b) => (a.key < b.key ? -1 : 1)), reds,
    unsaid: [...(last?.unsaid ?? []).filter(({ id }) => still.has(id)), ...fresh.map(({ id, line }) => ({ id, line }))],
    said: [...still], roster: admission.roster(), signers: { digest, stand },
  };
  writeState(landing, state);
  say(`judged: ${state.conflicts.length} open conflict(s), ${reds.length} red late run(s), ${unknown.length} unknown`);
  return state;
}

/** Whether dev's tip, which this checkout stands at, has a green that stands in, and under which key: null when it has not. */
async function greenAtTip(project, tip, { root, env, spawn }) {
  // Only a late run needs the runner, which itself reads this file.
  const { decisionAt } = await import('./gate-runner.mjs');
  const at = decisionAt(project, tip, { root, env, spawn });
  return at?.reuse ? at.key : null;
}

/**
 * At most one late run. The caller holds the lock of `run`, and judge has just written the state. Returns
 * whether a mark was written. `sample`, `green` and `busy` are the run, the question about the tip and the
 * question whether the device is busy.
 */
export async function run({ root, env = process.env, spawn = spawnSync, now = Date.now, clock, say = print, sample = null, green = greenAtTip, busy = null }) {
  if (conflictsMode(env) !== 'on') return false;
  const landing = landingDir(root, spawn), device = deviceRoot(root, spawn), state = readState(landing);
  const log = readConflictLog(join(device, '.eprfs/status/flows.jsonl'));
  if (!state) return false;
  // The marks in the log and not the state: another run may have ended since it was written.
  const place = ({ key, kind, closure }) => log.verdicts.findIndex(row => row.closure === closure && conflictKey(kind, row) === key);
  const owed = state.conflicts.filter(({ key }) => owesRun(log, key)).map(conflict => ({ ...conflict, tries: triesOf(log, conflict.key), place: place(conflict) }))
    .sort((a, b) => a.tries - b.tries || a.place - b.place);
  const reds = state.reds.filter(({ project }) => project);
  if (!owed.length && !reds.length) return false;

  const dev = devReader(root, { env, spawn });
  const fetched = dev.fetch(), tip = dev.tip();
  if (!tip) { say('no late run: this device has no origin/dev'); return false; }
  if (!fetched) say(`dev could not be fetched; its tip here is ${tip.slice(0, 9)}`);
  let marked = false;
  const mark = (entries, outcome, closure) => {
    const runId = `late-news-${process.pid}-${now()}`, within = writesWithin({ root, env, spawn }, { clock });
    for (const { key } of entries) {
      const note = writeMark({ key, outcome, closure, commit: tip, runId }, within());
      if (note.ok) marked = true;
      else say(`the mark ${outcome} for conflict ${key.slice(0, 12)} could not be written: ${note.why}`);
    }
  };

  const head = spawn('git', ['-C', root, 'rev-parse', '--verify', '--quiet', 'HEAD'], { encoding: 'utf8', timeout: 10_000 });
  const superseded = new Set();
  if (head.status === 0 && head.stdout.trim() === tip) {
    for (const project of new Set([...owed, ...reds].map(entry => entry.project))) {
      let key = null;
      try { key = await green(project, tip, { root, env, spawn }); } catch (error) { say(`${project}: its key at ${tip.slice(0, 9)} could not be read: ${oneLine(error)}`); }
      const older = key ? [...owed, ...reds].filter(entry => entry.project === project && entry.closure !== key) : [];
      if (!older.length) continue;
      mark(older, 'superseded', key);
      older.forEach(entry => superseded.add(entry));
      say(`${project}: a newer green stands at ${tip.slice(0, 9)} for closure ${key.slice(0, 12)}; nothing is run`);
    }
  }

  const [first] = owed.filter(entry => !superseded.has(entry));
  if (!first) return marked;
  const { project, closure } = first;
  const why = (busy ?? (await import('./enrich-sample.mjs')).busyReason)({ spawn });
  if (why) { say(`${project}: still owed a run: ${why}`); return marked; }
  // A run whose answer cannot be written would come again at each start, so a first note is written before it.
  const beginning = writesWithin({ root, env, spawn }, { clock });
  const begin = ({ key }) => writeMark({ key, outcome: 'unknown', commit: tip, runId: `late-news-begin-${process.pid}-${now()}` }, beginning());
  const begun = begin(first);
  if (!begun.ok) { say(`${project}: still owed a run: its answer could not be written: ${begun.why}`); return marked; }
  const group = [first, ...owed.filter(entry => entry !== first && entry.project === project && begin(entry).ok)];
  // The enrichment names the very record that was reused. epr takes none about a device that is no longer admitted.
  const reused = conflictKey('withdrawn', log.bases.find(({ cid }) => cid === first.basis)?.basis?.row);
  const record = log.verdicts.find(row => row.closure === closure && conflictKey('withdrawn', row) === reused);
  const verdict = group.some(({ kind }) => kind === 'withdrawn') ? null : record?.cid ?? null;
  say(`${project}: a late run at ${tip.slice(0, 9)} for ${group.length} conflict(s) with closure ${closure.slice(0, 12)}`);
  const ran = await (sample ?? (await import('./enrich-sample.mjs')).runEnrichSample)(
    { project, commit: tip, closure, verdict, verdict_commit: record?.commit ?? tip, root: device }, { env, spawn });
  mark(group, ran.outcome, ran.closure);
  say(`${project}: the late run was ${ran.outcome}${ran.closure ? ` for closure ${ran.closure.slice(0, 12)}` : ''}${ran.reason ? ` (${ran.reason})` : ''}; log ${ran.logPath}`);
  return marked;
}

/** One line for each thing that is open, for one gate project or for all. */
export function newsLines(state, { mode, project = null }) {
  const mine = entry => project === null || entry.project === project;
  return [
    ...(state?.conflicts ?? []).filter(mine).map(({ key, word, kind, project: name, closure, device, commit, signer, owed }) => {
      const news = signer ? `the key that signed it is no longer read as that of ${shortDid(device)} alone`
        : kind === 'withdrawn' ? `${shortDid(device)}, which recorded it, is no longer admitted`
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
 * Runs one verb of this file under a lock that the kernel gives back when its owner dies: `ran`, `failed`,
 * `taken`, or `none` when no lock can be had. `-o`: a daemon that is left behind cannot keep it. A late run can last an
 * hour, so it has a lock of its own and never holds up a judge.
 */
function underLock(landing, verb, root, waitS) {
  const { status } = spawnSync('flock', ['-o', '-w', String(waitS), '-E', String(LOCK_TAKEN), join(landing, verb === 'run' ? 'late-news-run.lock' : 'late-news.lock'),
    process.execPath, SELF, verb, '--held', '--root', root], { stdio: 'inherit' });
  if (status === LOCK_TAKEN) return 'taken';
  // A verb that was killed (128 and more) had the lock.
  return status === 0 ? 'ran' : status === VERB_FAILED || status >= 128 ? 'failed' : 'none';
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
      const child = spawn(process.execPath, [SELF, conflictsMode(env) === 'on' ? 'run' : 'judge', '--root', root], { cwd: root, env: own, detached: true, stdio: ['ignore', log, log] });
      child.once?.('error', error => write(`[late-news] not started: ${oneLine(error)}\n`));
      child.unref();
    } finally { closeSync(log); }
  } catch (error) { write(`[late-news] not started: ${oneLine(error)}\n`); }
}

/** judge under its lock. Says whether a run may follow: only on the state that this start has written itself. */
function judgeLocked(landing, root, waitS = JUDGE_WAIT_S) {
  const lock = underLock(landing, 'judge', root, waitS);
  if (lock === 'taken') print('another start is at work; what this one would take in is taken in by the next');
  if (lock === 'none') {
    print('no `flock` on this device: judged without a lock');
    judge({ root });
  }
  return lock === 'ran';
}

async function main(argv) {
  const verb = argv[0], at = argv.indexOf('--root'), held = argv.includes('--held');
  if (!['judge', 'run', 'show', 'start'].includes(verb)) throw new Error('usage: gate-late-news.mjs judge|run|show|start --root <checkout>');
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
  if (held) {
    if (verb === 'judge') { judge({ root }); return; }
    if (await run({ root })) judgeLocked(landing, root, AFTER_RUN_WAIT_S);
    return;
  }
  const log = join(landing, 'late-news.log');
  try { if (statSync(log).size > LOG_BYTES) truncateSync(log); } catch { /* none yet */ }
  if (!judgeLocked(landing, root) || verb === 'judge') return;
  if (underLock(landing, 'run', root, 0) === 'taken') print('another late run is at work');
}

// Not awaited here: the runner, which a late run reads, waits until this file is evaluated.
if (process.argv[1] && resolve(process.argv[1]) === SELF) {
  main(process.argv.slice(2)).catch(error => {
    print(`stopped: ${oneLine(error)}`);
    if (process.argv.includes('--held')) process.exitCode = VERB_FAILED;
  });
}
