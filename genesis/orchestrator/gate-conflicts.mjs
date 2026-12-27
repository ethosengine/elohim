// Conflicts between gate verdicts: the key that names one, the marks that answer it, and what the
// marks allow. A conflict is a record that speaks against a closure this device has reused or would
// reuse. Nothing here decides a gate; a caller asks.
//
// The key names the verdict row and never the signed note beside it. Whoever relays a row can sign a
// fresh note for it, and each would otherwise be a new conflict and a new run. Two runs of one device can
// have the same facts; the log tells them apart, and the second one is a conflict of its own (`nth`).
//
// A mark is a local note, `gate-conflict-answer@1`: how one conflict was answered, and the closure
// that really ran. It answers two questions, and one word for both would let a run under one
// closure excuse another: may this closure be reused (mayReuse), and is a run still owed (owesRun).
//
// `epr flow enrich` cannot hold a mark: it copies the closure from the verdict and not from the run, it
// refuses a verdict whose writer is no longer enrolled, and it does not hold the key.
//
// The flow log is the truth. It is append-only, so the last mark is the last line, and no clock is read.

import { isUtf8 } from 'node:buffer';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { closeSync, constants, fstatSync, openSync, readSync, statSync } from 'node:fs';
import { resolve } from 'node:path';
import { deviceEpr } from './device-epr.mjs';
import { deviceRoot } from './gate-evidence.mjs';

export const MARK_MEASURE = 'gate-conflict-answer@1';
export const BASIS_MEASURE = 'gate-reuse-basis@1';
const VERDICT_MEASURE = 'gate-verdict@1';

export const CONFLICT_KINDS = Object.freeze(['red', 'signed-red', 'withdrawn']);
export const MARK_OUTCOMES = Object.freeze(['green', 'red', 'superseded', 'not-comparable', 'unknown']);
const EXECUTED = ['green', 'red'];
/** The outcome a mark whose fields cannot be read is given here. Never written, and only a later green ends it. */
const MALFORMED = 'malformed';
/** After this many runs without an answer, no more are owed. */
const COMPARE_TRIES = 3;

const DIGEST = /^[0-9a-f]{64}$/;
const COMMIT = /^([0-9a-f]{40}|[0-9a-f]{64})$/;
/** What a mark is about: a conflict key, or the CID of a basis note (only `unknown`) or of a malformed mark. */
const MARKED = /^([0-9a-f]{64}|baf[a-z2-7]{20,})$/;
// The native reader cuts a longer text of another device to this many characters (peer.rs, `bounded`).
const TEXT_LIMIT = 240;

/** The slots of a raw row. The first two are its tag and its subject, whatever they look like. */
const slotsOf = row => (Array.isArray(row?.record?.classifiedAs) ? row.record.classifiedAs.slice(2) : null);

const text = value => typeof value === 'string' && value !== '';

/** The value of the one slot with this prefix: undefined when there is none, null when it repeats. */
function slot(slots, prefix) {
  const found = slots.filter(item => typeof item === 'string' && item.startsWith(prefix));
  return found.length > 1 ? null : found[0]?.slice(prefix.length);
}

/** The facts of a raw flow log row as `epr peer verdicts` prints them (peer.rs, `verdict_from_event`). */
function loggedFacts(slots) {
  if (slot(slots, 'measure:') !== VERDICT_MEASURE || slot(slots, 'reason:') !== 'verdict') return null;
  const env = name => slot(slots, `env:${name}=`);
  const via = slot(slots, 'via:');
  const observedAt = env('observedAt') ?? null;
  return {
    // The log does not name its own device, so an own row has the device null.
    device: via === undefined ? null : via ?? '',
    project: env('project'), closure: env('closure'), commit: env('commit'),
    observedAt: observedAt && [...observedAt].length > TEXT_LIMIT ? `${[...observedAt].slice(0, TEXT_LIMIT - 3).join('')}...` : observedAt,
    seconds: /^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(env('seconds')) ? Number(env('seconds')) : null,
    success: { true: true, false: false }[env('success')],
  };
}

/**
 * The facts that name one verdict row: device, project, closure, commit, observedAt, seconds and
 * success. `row` is a raw flow log row, a row of `epr peer verdicts --json`, or these facts themselves;
 * the same verdict gives the same facts. Null when it is no whole verdict: the native reader leaves
 * such a row out too.
 */
export function rowFacts(row) {
  const slots = slotsOf(row);
  const said = slots ? loggedFacts(slots) : row;
  if (!said) return null;
  const { device, project, closure, commit, observedAt = null, seconds, success } = said;
  const whole = (device === null || text(device)) && text(project) && text(closure) && COMMIT.test(commit)
    && (observedAt === null || typeof observedAt === 'string')
    && Number.isFinite(seconds) && seconds >= 0 && typeof success === 'boolean';
  return whole ? { device, project, closure, commit, observedAt, seconds, success } : null;
}

/**
 * The key of the conflict that `row` (as rowFacts takes it) raises, or null when it is no whole verdict. The second
 * run with the same facts has `nth` 2 in the log, and a key of its own. A withdrawal is about the device and not
 * about one run.
 */
export function conflictKey(kind, row) {
  if (!CONFLICT_KINDS.includes(kind)) throw new TypeError(`no conflict kind ${kind}`);
  const facts = rowFacts(row);
  if (!facts) return null;
  const { device, project, closure, commit, observedAt, seconds, success } = facts;
  const again = kind !== 'withdrawn' && row.nth > 1 ? [row.nth] : [];
  return createHash('sha256').update(JSON.stringify([1, kind, device, project, closure, commit, observedAt, seconds, success, ...again])).digest('hex');
}

/**
 * The conflicts that `rows` of `epr peer verdicts` and the verdicts `logged` in the flow log raise, each with its row.
 * epr has checked the signed notes of its rows. A note in the log is a claim: where epr has verified one of the runs that
 * share their facts, all of them count, because nothing says which one it was.
 */
export function conflictsIn(rows, logged = []) {
  const signed = new Map();
  for (const row of rows) {
    if (row.success !== true || !String(row.signedBuildRefused ?? '').startsWith('signed-red')) continue;
    signed.set(conflictKey('signed-red', row), row);
  }
  const claims = new Map();
  for (const row of logged) {
    if (!row.noteSaysRed) continue;
    const first = conflictKey('signed-red', { ...row, nth: 1 });
    claims.set(first, Math.max(row.nth, claims.get(first) ?? 0));
  }
  return [
    ...[...rows, ...logged].filter(row => row.success !== true).map(row => ({ kind: 'red', key: conflictKey('red', row), row })),
    ...[...signed].flatMap(([first, row]) => Array.from({ length: claims.get(first) ?? 1 }, (_, at) => {
      const one = { ...row, nth: at + 1 };
      return { kind: 'signed-red', key: conflictKey('signed-red', one), row: one };
    })),
  ];
}

/** Whether the signed note on a raw green row says red. Only a claim: `epr peer verdicts` checks the signature. */
function noteSaysRed(slots) {
  const note = slot(slots, 'env:buildNote=');
  if (!note) return false;
  try { return JSON.parse(Buffer.from(note, 'base64url').toString('utf8')).body.success === false; } catch { return false; }
}

/** The mark on a row. A malformed one keeps what can be read, and the row's own CID stands in for its key. */
function markOf(slots, cid) {
  const env = name => slot(slots, `env:${name}=`);
  const mark = { key: env('key'), outcome: env('outcome'), closure: env('closure') ?? null, commit: env('commit'), runId: env('runId') };
  if (!markFault(mark)) return mark;
  return { ...mark, key: MARKED.test(mark.key) ? mark.key : cid, outcome: MALFORMED, closure: DIGEST.test(mark.closure) ? mark.closure : null };
}

/** Why these fields are no mark, or null. */
function markFault({ key, outcome, closure, commit, runId }) {
  if (!MARKED.test(key)) return 'key is no conflict key and no basis note';
  if (!MARK_OUTCOMES.includes(outcome)) return `outcome ${outcome} is unknown`;
  if (closure === null ? [...EXECUTED, 'superseded'].includes(outcome) : !DIGEST.test(closure)) return 'closure is not a gate key';
  if (!COMMIT.test(commit)) return 'commit is not a full id';
  // Two equal notes are one row, so without its run a repeated answer would vanish.
  return typeof runId === 'string' && /^\S+$/.test(runId) ? null : 'runId is missing';
}

/** Whether the state of late news may say this conflict, or this red late run: a run could answer it. */
export const wholeConflict = entry => CONFLICT_KINDS.includes(entry?.kind) && text(entry.key) && DIGEST.test(entry.key) && text(entry.closure)
  && DIGEST.test(entry.closure) && text(entry.project) && text(entry.commit) && COMMIT.test(entry.commit) && (entry.device === null || text(entry.device));
export const wholeRed = entry => text(entry?.key) && MARKED.test(entry.key) && text(entry.closure) && DIGEST.test(entry.closure) && (entry.project === null || text(entry.project))
  && (entry.commit === null || typeof entry.commit === 'string');

/** Whether a basis has the parts that a judge of it reads. */
const wholeBasis = basis => basis?.v === 1 && text(basis.project) && text(basis.closure) && COMMIT.test(basis.commit) && rowFacts(basis.row) !== null;

/** What tells one state of an append-only file from another. */
const fileState = ({ dev, ino, size, mtimeNs, ctimeNs }) => [dev, ino, size, mtimeNs, ctimeNs].join(':');

/**
 * Hands the bytes of each line of a regular file to `each` without its newline, up to the size that the file has now,
 * and gives `{ ended, state }`: whether the last line was ended, and which state of the file was read. A pipe never holds
 * the caller, nor does a file that grows while it is read.
 */
function eachLine(path, each, chunkBytes = 1 << 20) {
  const fd = openSync(path, constants.O_RDONLY | constants.O_NONBLOCK);
  try {
    const stat = fstatSync(fd, { bigint: true });
    if (!stat.isFile()) throw new Error('the flow log is no regular file');
    const chunk = Buffer.alloc(chunkBytes);
    let held = [], left = Number(stat.size);
    for (;;) {
      if (left === 0) return { ended: held.length === 0, state: fileState(stat) };
      const size = readSync(fd, chunk, 0, Math.min(chunk.length, left), null);
      if (size === 0) throw new Error('the flow log became shorter while it was read');
      left -= size;
      let from = 0;
      // Cut at the newline byte: a line reader that also cuts at U+2028 would damage a note that holds one.
      for (let end = chunk.indexOf(10); end !== -1 && end < size; end = chunk.indexOf(10, from)) {
        each(Buffer.concat([...held, chunk.subarray(from, end)]));
        held = [];
        from = end + 1;
      }
      if (from < size) held.push(Buffer.from(chunk.subarray(from, size)));
    }
  } finally { closeSync(fd); }
}

/**
 * One pass over a flow log, in log order:
 *   marks     { key, outcome, closure, commit, runId }, outcome `malformed` where the fields are no mark
 *   bases     { cid, basis }, the reuses this device wrote down, basis null where it cannot be read or is not whole
 *   verdicts  { cid, noteSaysRed, nth, ...rowFacts }, own and folded. `nth` counts the runs whose facts are the same, in
 *             the order in which they came: 1 for the first, and the same number for a run that is there twice
 *   unread    { line, why }, what could not be read (line 0: the file)
 * Whatever is in `unread` may have been a mark, so mayReuse and owesRun answer no beside it. epr itself
 * refuses the whole log for one such line, so the damage has to be repaired in any case. A malformed
 * mark or basis is a line epr reads and accepts, and nothing can take it out of the log: it counts only
 * for the key and the closure it names.
 */
export function readConflictLog(path) {
  return passOver(path).read;
}

/** The same, read again only where the file is another one than at the last question. */
export function conflictLogReader(path) {
  let last = null;
  return () => {
    let state = null;
    try { state = fileState(statSync(path, { bigint: true })); } catch { /* the read says why */ }
    if (state === null || last?.state !== state) last = passOver(path);
    return last.read;
  };
}

function passOver(path) {
  const read = { marks: [], bases: [], verdicts: [], unread: [] };
  const runs = new Map();
  /** A run names itself. Where none is named, the record without its signed note does. */
  const nthOf = (facts, slots, record) => {
    const run = slot(slots, 'env:runId=')
      ?? createHash('sha256').update(JSON.stringify({ ...record, classifiedAs: slots.filter(item => !String(item).startsWith('env:buildNote=')) })).digest('hex');
    const same = JSON.stringify(Object.values(facts));
    if (!runs.has(same)) runs.set(same, new Map());
    const known = runs.get(same);
    if (!known.has(run)) known.set(run, known.size + 1);
    return known.get(run);
  };
  let line = 0;
  const take = bytes => {
    line += 1;
    const damaged = why => read.unread.push({ line, why });
    // Decoding repairs a bad byte in silence, and a mark would be passed over.
    if (!isUtf8(bytes)) return damaged('the line is not UTF-8');
    const source = bytes.toString('utf8');
    if (source.trim() === '') return;
    let row;
    try { row = JSON.parse(source); } catch { return damaged('the line is damaged'); }
    if (!text(row?.cid) || typeof row.record !== 'object' || row.record === null) return damaged('the line is no flow record');
    const slots = slotsOf(row);
    if (!slots) return;
    const is = measure => slots.includes(`measure:${measure}`);
    if (is(VERDICT_MEASURE)) {
      const facts = rowFacts(row);
      if (facts) {
        const said = facts.success && noteSaysRed(slots);
        // A green that its note calls red is counted apart from the greens beside it.
        read.verdicts.push({ cid: row.cid, noteSaysRed: said, nth: nthOf({ ...facts, said }, slots, row.record), ...facts });
      }
      return;
    }
    // A mark or a basis speaks for the device that wrote it. One that came from another device is not ours.
    if ((!is(MARK_MEASURE) && !is(BASIS_MEASURE)) || slot(slots, 'via:') !== undefined) return;
    if (is(MARK_MEASURE)) { read.marks.push(markOf(slots, row.cid)); return; }
    let basis = null;
    try { basis = JSON.parse(slot(slots, 'env:basis=')); } catch { /* null */ }
    read.bases.push({ cid: row.cid, basis: wholeBasis(basis) ? basis : null });
  };
  let state = null;
  try {
    const file = eachLine(path, take);
    if (file.ended) state = file.state;
    else read.unread.push({ line: line + 1, why: 'the last line is cut' });
  } catch (error) { read.unread.push({ line: 0, why: String(error?.message || error).split('\n')[0] }); }
  return { read, state };
}

/**
 * For each closure that a marked run had, the last outcome of each conflict under it. A malformed mark
 * may have been a red: it stands under its closure, or under each that its key has if it names none.
 */
function lastRuns(marks) {
  const runs = new Map();
  for (const { key, outcome, closure } of marks) {
    if (outcome === MALFORMED && closure === null) {
      for (const outcomes of runs.values()) if (outcomes.has(key)) outcomes.set(key, outcome);
      continue;
    }
    if (outcome !== MALFORMED && !EXECUTED.includes(outcome)) continue;
    if (!runs.has(closure)) runs.set(closure, new Map());
    runs.get(closure).set(key, outcome);
  }
  return runs;
}

/**
 * The closures that the marks keep from reuse, each with the conflicts whose last mark under it is red
 * or malformed. Null when the marks could not be read: that is not "none".
 */
export function closedClosures({ marks, unread }) {
  if (unread.length) return null;
  const closed = new Map();
  for (const [closure, outcomes] of lastRuns(marks)) {
    const keys = [...outcomes].filter(([, outcome]) => outcome !== 'green').map(([key]) => key);
    if (keys.length) closed.set(closure, keys);
  }
  return closed;
}

/**
 * Whether `closure` may be reused although the conflicts `keys` speak against it: `{ reuse: true }`,
 * or `{ reuse: false, why, key? }`. Each of them needs a green as its last run under this very closure,
 * and no conflict at all may have a red or malformed mark there. A missing key is a conflict nobody answered.
 */
export function mayReuse({ marks, unread }, closure, keys) {
  if (unread.length) return { reuse: false, why: `the marks could not be read (line ${unread[0].line}: ${unread[0].why})` };
  const closed = closedClosures({ marks, unread }).get(closure)?.[0];
  if (closed) return { reuse: false, key: closed, why: 'the last mark of a conflict under this closure is red or malformed' };
  const runs = lastRuns(marks).get(closure);
  const open = keys.findIndex(key => runs?.get(key) !== 'green');
  return open === -1 ? { reuse: true } : { reuse: false, key: keys[open], why: 'no green run under this closure has answered the conflict' };
}

/**
 * What the conflicts say about one gate with the key `closure`. `rows` are the rows of `epr peer verdicts`
 * for it, `readState` gives the copy that late news left, or null, and `readLog` the marks and verdicts of the
 * flow log. Both are asked again at each question, because a late run may write while a push waits.
 * A red counts from wherever it is known: the native reader leaves out this device's own and those of a device
 * that has been withdrawn since. A signed note that says red was verified once where the state or a mark names it.
 *   against(rows, { own })  why this closure may not be reused, naming the record and the conflict, or null. A red
 *                           that a green run here has answered speaks no longer against this device's own green
 *                           (`own`), and still against that of every other device. A signed one is no exception
 *   unmarked(rows)          the keys of the signed reds that epr has verified and that no mark names. Until one does, only
 *                           this gate knows of them
 *   open(rows)              the keys that a run of this closure answers. Asked before the run, so that a record
 *                           which comes during it stays open.
 */
export function conflictGuard({ mode, closure, readState, readLog, say }) {
  const known = rows => {
    const log = readLog(), logged = log.verdicts.filter(row => row.closure === closure), marked = new Set(log.marks.map(({ key }) => key));
    const verified = logged.filter(row => row.noteSaysRed).map(row => ({ kind: 'signed-red', key: conflictKey('signed-red', row), row })).filter(({ key }) => marked.has(key));
    return { log, marked, all: [...rows, ...logged], reds: [...conflictsIn(rows, logged), ...verified],
      noted: (readState()?.conflicts ?? []).filter(conflict => conflict.closure === closure) };
  };
  return {
    mode, say,
    against(rows, { own }) {
      const { log, all, reds, noted } = known(rows);
      // A withdrawn device speaks against its own green only, and the native reader no longer returns that one.
      const speaking = [...reds, ...noted.filter(({ kind }) => kind !== 'withdrawn')];
      const red = own ? null : speaking[0];
      const answer = mayReuse(log, closure, speaking.map(conflict => conflict.key));
      if (answer.reuse && !red) return null;
      const { key, why } = answer.reuse ? { key: red.key, why: 'a red under this closure is answered for this device\'s own green alone' } : answer;
      const row = key && all.find(one => CONFLICT_KINDS.some(kind => conflictKey(kind, one) === key));
      return `${why}${row ? `; the record is of ${row.device ?? 'this device'} at ${row.commit.slice(0, 9)}` : ''}${key ? ` (conflict ${key.slice(0, 12)})` : ''}`;
    },
    unmarked(rows) {
      const { marked, reds } = known(rows);
      return reds.filter(({ kind, key }) => kind === 'signed-red' && !marked.has(key)).map(({ key }) => key);
    },
    open(rows) {
      const { log, reds, noted } = known(rows);
      return [...new Set([...reds, ...noted].map(({ key }) => key).concat(closedClosures(log)?.get(closure) ?? []))].filter(Boolean);
    },
  };
}

/**
 * How many runs for the conflict `key` came to no answer. A run writes `unknown` before it begins, so one that
 * was killed, or whose answer could not be written, counts too.
 */
export function triesOf({ marks }, key) {
  const count = outcome => marks.filter(mark => mark.key === key && mark.outcome === outcome).length;
  return Math.max(count('not-comparable'), count('unknown'));
}

/**
 * Whether late news still owes the conflict `key` a run. Any run that came to a verdict ends that,
 * under whatever closure, and so does a newer green that took its place. Marks that could not be
 * read may have been that answer, so nothing is owed beside them: the same run would come at each start.
 */
export function owesRun({ marks, unread }, key) {
  if (unread.length || !MARKED.test(key)) return false;
  return !marks.some(mark => mark.key === key && [...EXECUTED, 'superseded'].includes(mark.outcome))
    && triesOf({ marks }, key) < COMPARE_TRIES;
}

/**
 * Appends one local note of a declared measure to this device's flow log: `{ ok: true }` or
 * `{ ok: false, why }`, and it never throws. `slots` become its env slots. `root` is the checkout whose
 * registry declares the measure, because the device's main checkout may be older. A landing holds the
 * log for up to 23 s, hence the limit.
 */
export function writeLocalNote(measure, slots, { root, datedBy = null, env = process.env, spawn = spawnSync, timeout = 60_000 }) {
  try {
    const args = ['flow', 'note', '--kind', 'observation', '--measure', measure, '--subject', '.', '--value', '1',
      ...(datedBy ? ['--dated-by', datedBy] : []),
      ...Object.entries(slots).flatMap(([name, value]) => ['--env', `${name}=${value}`]),
      '--measures', resolve(root, '.claude/epr-meta/measures.yaml'), '--root', deviceRoot(root, spawn)];
    const said = spawn(deviceEpr({ env }), args, { cwd: root, env, encoding: 'utf8', timeout, killSignal: 'SIGKILL' });
    if (said.status === 0) return { ok: true };
    // A write that was killed may have been made. A second one is a second row, and that does no harm.
    if (said.status == null && said.signal) return { ok: false, why: `killed (${said.signal}); the append is unconfirmed` };
    return { ok: false, why: (said.error?.message || said.stderr?.trim() || `exit ${said.status}`).split('\n').pop() };
  } catch (error) { return { ok: false, why: String(error?.message || error).split('\n')[0] }; }
}

/** One limit for all the notes that one question or one run writes, each of which may wait for the log. */
export const MARKS_MS = 60_000;

/**
 * What is left of one common limit: a function that gives the options of the next write, or null when the time is over.
 */
export function writesWithin(options, { limit = MARKS_MS, clock = () => performance.now() } = {}) {
  const end = clock() + limit;
  return () => { const timeout = Math.floor(end - clock()); return timeout > 0 ? { ...options, timeout } : null; };
}

/**
 * Writes the mark that answers the conflict `key`. `closure` is the key that really ran, from the
 * gate's own result and never from the conflict; for `superseded` it is the one whose green took the
 * place. A run that could not be compared, or a read that failed, may have none (null).
 */
export function writeMark({ key, outcome, closure = null, commit, runId }, options) {
  if (!options) return { ok: false, why: `the time for the answers (${MARKS_MS / 1000} s) is over` };
  const fault = markFault({ key, outcome, closure, commit, runId });
  if (fault) return { ok: false, why: fault };
  return writeLocalNote(MARK_MEASURE, { key, outcome, ...(closure ? { closure } : {}), commit, runId }, options);
}
