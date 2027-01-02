#!/usr/bin/env node
// Run ONE named gate for ONE commit and ONE expected closure key, and leave one record and one page:
// result.json and index.html in the output directory. The record is unsigned and counts for nothing.
// Once the key is computed, material.json stands beside them: the exact bytes whose SHA-256 is the key.
//
//   worker.mjs run                                   in the pod, as root with a separate candidate user
//   worker.mjs record not-started|interrupted|pod-lost   where no run left a record
//
// This file is the whole worker. The CI service that starts it is an adapter: it passes the request and
// what it says of itself as WORKER_* variables, and archives what is left. The request is untrusted, and
// so is everything the candidate prints or writes. Nothing of either is ever put in a shell string, and
// only values that pass the checks below reach the record and the page.
//
// The record has the miss feed's names for the same things, so a row of the feed is a request and the
// record leads back to it: event, project, commit, gitRef and closure are what was asked for, and worker is
// { provider, sponsor, runId, sourceRef }. sourceRef is the ref the worker's own run came from, and
// `definition` the commit its programs were at; gitRef is the ref that holds the candidate.
//
// Two facts are measured by dev's programs before any program of the candidate runs, under the names that
// the admission of a carried run has for them. `material` is the closure material (gate-evidence.mjs
// closureMaterial): the record names its file, size and hash. `execRootCommit` is the trusted tree's commit,
// so here the dev commit of this checkout, never the candidate: epr's carrier record defines it so
// (carry/admit/carrier.rs), and the lander refuses one that is not in origin/dev's history and compares the
// candidate with it (gate-evidence.mjs execRootRefusal). It says whose programs measured. It does not say
// that the gate ran on that tree's programs: the gate runner started here is the candidate's.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lookup } from 'node:dns/promises';
import {
  chmodSync, closeSync, constants, existsSync, fstatSync, lstatSync, mkdirSync, openSync, readdirSync, readFileSync,
  readlinkSync, readSync, realpathSync, renameSync, rmSync, statfsSync, statSync, symlinkSync, writeFileSync,
} from 'node:fs';
import { connect } from 'node:net';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { StringDecoder } from 'node:string_decoder';
import { fileURLToPath } from 'node:url';
import { runReaderCommand, sessionCleanup } from '../scripts/run-key-reader.mjs';

const HERE = dirname(fileURLToPath(import.meta.url));
const TRUSTED = resolve(HERE, '../../..');
const FORGE = 'https://github.com/ethosengine/elohim.git';
const DEV = 'refs/heads/dev'; // the only ref a worker's definition may come from
// In the pod: a volume only the gate container mounts, and a directory only root can write.
const WORK = '/candidate';
const TOOLS = '/worker';
const CANDIDATE_USER = Object.freeze({ uid: 10001, gid: 10001 });
const OUTPUT_LIMIT = 16 * 1024 * 1024;
const DEPTH_LIMIT = 2000;
const MATERIAL = 'material.json';
export const MEASURED = 'gate-worker-measured@1 '; // begins the one line that `measure` prints
const MATERIAL_LIMIT = 64 * 1024; // bytes; doorway's is under 7 KiB
const BUSY_EXIT = 73; // gate-runner.mjs GATE_SLOT_BUSY_EXIT: the gate did not run
const STYLE_RED = 'rust-style preflight failed'; // gate-runner.mjs: the style check stopped the run before the recipe
// Processes and threads the candidate user may hold, so that it cannot use up the machine's process ids.
const PROCESS_LIMIT = 4096;
const LEAST_FREE = 256 * 1024 * 1024; // with less disk than this, a red may be the disk's
// Seconds for one step before the gate, and for all of them. The gate's own limit is in gates.json.
const SECONDS = { tools: 150, source: 240, key: 150, prepare: 240, all: 720 };
const STATEMENT = 'Unsigned. This result counts for nothing in any gate decision.';
const COVERS = "A verdict covers the recipe under this closure key, as this commit's own gate runner reported it, and " +
  'nothing else. The Rust style check is not under that key, so the requester still runs its own. Files outside the key can ' +
  'change what the gate does: gateChanged looks for the known kinds, and a false there is no proof that there are none.';
const FACTS = 'The closure material and execRootCommit are unsigned too. Where they are given, programs of dev measured them ' +
  'before any program of this commit ran. execRootCommit is the dev commit of those programs, and not of the gate ' +
  'runner, which was this commit\'s own. No result is admitted on the strength of this record.';

export const OUTCOMES = Object.freeze({
  passed: 'The gate ran and passed, by the report of the gate programs of this commit.',
  failed: 'The gate ran and failed.',
  'closure-differs': 'The gate did not run: this commit has another closure key than the one asked for.',
  'not-started': 'The gate did not run.',
  'timed-out': 'The gate was stopped at its time limit. It neither passed nor failed.',
  interrupted: 'The run was cut short or its result could not be read. The gate neither passed nor failed.',
});

export const REASONS = Object.freeze({
  WORKER_STOPPED_EARLY: 'The worker ended before the gate began.',
  WORKER_NEVER_STARTED: 'No worker was available for this run.',
  WORKER_LOST: 'The worker was lost while the gate could be running.',
  POD_LOST: 'The pod of the worker was lost or stopped answering before its record could be kept. A build that needed ' +
    'the room may have displaced it, but the worker cannot know that.',
  WORKER_STOPPED: 'Somebody or something asked the worker to stop.',
  WORKER_ERROR: 'The worker itself failed.',
  MEASURE_ONLY: 'Only the closure was asked for.',
  ADAPTER_INVALID: 'The job did not say who runs and sponsors this run.',
  EVENT_INVALID: 'The miss event is not the content id of an event, so the result could not find its requester.',
  GATE_NOT_OFFERED: 'The named gate is not one this worker offers.',
  COMMIT_INVALID: 'The commit is not a full commit id.',
  CLOSURE_INVALID: 'The expected closure is not a closure key.',
  REF_INVALID: 'The ref is not a plain branch ref.',
  NETWORK_OPEN: 'The worker can reach an address that must be closed to a candidate.',
  NODE_UNKNOWN: 'The worker was not told the address of its own machine, so it could not check that it is closed.',
  NO_SEPARATION: 'The candidate could not be kept apart from the worker.',
  TOOLS_UNAVAILABLE: 'A pinned tool could not be fetched.',
  WORK_UNAVAILABLE: 'The candidate has no place to work.',
  DEV_UNAVAILABLE: 'The dev branch could not be fetched.',
  DEFINITION_DIFFERS: 'The programs of this worker are not those of the commit that the job named as its definition.',
  DEFINITION_NOT_ON_DEV: 'The job definition does not come from dev.',
  REF_UNAVAILABLE: 'The named ref could not be fetched.',
  COMMIT_NOT_ON_REF: 'The named ref does not hold this commit.',
  BASE_UNAVAILABLE: 'The commit shares no history with dev.',
  HISTORY_TOO_LONG: 'The commit is too far from dev.',
  SOURCE_UNAVAILABLE: 'The commit could not be checked out.',
  KEY_UNAVAILABLE: 'The closure key could not be computed.',
  MATERIAL_TOO_LARGE: 'The closure material is larger than this worker keeps.',
  MATERIAL_PRIVATE: 'The closure material names a directory or holds a secret of this worker, so it was not kept.',
  COMPONENTS_UNAVAILABLE: 'A toolchain component could not be added.',
  CRATES_UNAVAILABLE: 'The locked crates could not be fetched.',
  GATE_BUSY: 'The gate runner said it could not run now.',
  GATE_TIME_LIMIT: 'The time limit was reached.',
  GATE_KILLED: 'The gate runner was killed.',
  RECIPE_KILLED: 'The gate recipe was killed.',
  STYLE_FAILED: 'The Rust style check failed, so the recipe did not run. This is no verdict on the recipe.',
  STYLE_UNMEASURED: 'The Rust style check could not be made, so the recipe did not run.',
  MEMORY_LIMIT: 'It ended red after the memory limit had killed a program, which may be the only cause.',
  DISK_LIMIT: 'It ended red after the disk had run full, which may be the only cause.',
  RESULT_MISSING: 'The gate runner ended without reporting a run.',
  RESULT_DISAGREES: 'The report of the run does not agree with what the worker saw.',
  SOURCE_MOVED: 'The source changed while the gate ran.',
});

/** An expected end before the gate: `reason` is one of REASONS. */
class NotStarted extends Error {
  constructor(reason) {
    super(reason);
    this.reason = reason;
  }
}

const utc = () => new Date().toISOString();
const plain = value => (typeof value === 'string' ? value : '');
const matching = (value, form) => (form.test(plain(value)) ? value : null);

export function validRef(value) {
  const ref = plain(value);
  const good = ref.length <= 160 && /^refs\/heads\/[A-Za-z0-9_][A-Za-z0-9._/-]*$/.test(ref) &&
    !/\.\.|\/\/|\/\.|\.\/|\.lock(?:\/|$)|[./]$/.test(ref);
  return good ? ref : null;
}

/**
 * The addresses the adapter says must be closed, `host:port` with commas between. Null when malformed. The host
 * `node` stands for the machine the worker runs on, whose address is WORKER_NODE.
 */
export function readClosed(value) {
  if (!plain(value)) return [];
  const all = value.split(',');
  return all.length <= 16 && all.every(one => /^[a-z0-9][a-z0-9.-]{0,252}:[1-9][0-9]{0,4}$/.test(one)) ? all : null;
}

/**
 * The request as record fields, with the first thing wrong with it. A bad value becomes null.
 *
 * `event` is optional: the content id of the miss this run answers, carried unchanged so that the result
 * finds its requester. It is a claim by whoever started the run and proves nothing about who asked. Nothing
 * here looks it up or compares it with the rest of the request. The form is epr's for an event: CIDv1,
 * dag-cbor, sha2-256, in lower-case base32, 59 characters.
 *
 * A malformed event stops the run, although it changes nothing that would run. It means the request did not
 * arrive whole, its result could not be returned, and the one worker would be busy for up to a gate's whole
 * limit. To run without a requester, leave it out. It is checked first, so that a null event beside any
 * other reason always means that none was given.
 */
export function readRequest(env, gates, { lost = false } = {}) {
  const given = (env.WORKER_EVENT ?? '') !== '';
  // Of a lost run nobody may know the commit of its programs. Then the record says none, and not a later one.
  const unknown = lost && (env.WORKER_DEFINITION ?? '') === '';
  const fields = {
    event: matching(env.WORKER_EVENT, /^bafyrei[a-h][a-z2-7]{50}[aeimquy4]$/),
    project: Object.hasOwn(gates, plain(env.WORKER_PROJECT)) ? env.WORKER_PROJECT : null,
    commit: matching(env.WORKER_COMMIT, /^[0-9a-f]{40}$/),
    closure: matching(env.WORKER_CLOSURE, /^[0-9a-f]{64}$/),
    gitRef: validRef(env.WORKER_GIT_REF),
    worker: {
      provider: matching(env.WORKER_PROVIDER, /^[a-z][a-z0-9-]{0,31}$/),
      sponsor: matching(env.WORKER_SPONSOR, /^[a-z]{1,16}:[A-Za-z0-9._-]{1,64}$/),
      runId: matching(env.WORKER_RUN_ID, /^[A-Za-z0-9][A-Za-z0-9._/#-]{0,159}$/),
      // The adapter's word until the definition is found on dev, before the candidate is fetched.
      sourceRef: env.WORKER_SOURCE_REF === DEV ? DEV : null,
    },
    definition: matching(env.WORKER_DEFINITION, /^[0-9a-f]{40}$/),
  };
  const wrong = [
    [given && !fields.event, 'EVENT_INVALID'],
    [Object.values(fields.worker).includes(null) || !(fields.definition || unknown) || !readClosed(env.WORKER_CLOSED), 'ADAPTER_INVALID'],
    [!fields.project, 'GATE_NOT_OFFERED'],
    [!fields.commit, 'COMMIT_INVALID'],
    [!fields.closure, 'CLOSURE_INVALID'],
    [!fields.gitRef, 'REF_INVALID'],
  ].find(([bad]) => bad);
  return { fields, reason: wrong ? wrong[1] : null };
}

/** The one shape of the record: every field, always, in this order. */
export function makeRecord(known) {
  const value = name => known[name] ?? null;
  return {
    type: 'gate-worker-result@1',
    event: value('event'),
    project: value('project'),
    commit: value('commit'),
    gitRef: value('gitRef'),
    closure: value('closure'),
    closureComputed: value('closureComputed'),
    material: known.material ? { file: MATERIAL, sha256: known.material.sha256, bytes: known.material.bytes } : null,
    execRootCommit: value('execRootCommit'),
    outcome: value('outcome'),
    reason: value('reason'),
    exit: value('exit'),
    recipeExit: value('recipeExit'),
    gateChanged: value('gateChanged'),
    worker: {
      provider: known.worker?.provider ?? null,
      sponsor: known.worker?.sponsor ?? null,
      runId: known.worker?.runId ?? null,
      sourceRef: known.worker?.sourceRef ?? null,
    },
    definition: value('definition'),
    startedAt: value('startedAt'),
    gateStartedAt: value('gateStartedAt'),
    finishedAt: value('finishedAt'),
    signed: false,
    counts: 0,
    covers: COVERS,
    facts: FACTS,
    statement: STATEMENT,
  };
}

const escapeHtml = value => String(value).replace(/[&<>"']/g, c => `&#${c.charCodeAt(0)};`);

/** Plain HTML with no script and no style: the CI service's page policy may block both. */
export function renderPage(record) {
  const rows = [
    ['Outcome', record.outcome], ['Reason', record.reason], ['Gate', record.project],
    ['Commit', record.commit], ['Git ref of the commit', record.gitRef],
    ['Closure asked for', record.closure], ['Closure computed', record.closureComputed],
    ['Closure material, file', record.material?.file ?? null], ['Closure material, SHA-256', record.material?.sha256 ?? null],
    ['Closure material, bytes', record.material?.bytes ?? null],
    ['Execution root (dev commit of the programs that measured)', record.execRootCommit],
    ['Gate runner exit', record.exit], ['Recipe exit', record.recipeExit],
    ['Outside the closure key, this commit changed what can alter the gate', record.gateChanged === null ? null : record.gateChanged ? 'yes' : 'nothing of a known kind'],
    ['Miss event, as given. It does not show who asked', record.event],
    ['Provider', record.worker.provider], ['Sponsor', record.worker.sponsor], ['Run id', record.worker.runId],
    ['Source ref of the worker', record.worker.sourceRef], ['Definition (commit of the worker\'s programs)', record.definition],
    ['Started', record.startedAt], ['Gate started', record.gateStartedAt], ['Finished', record.finishedAt],
  ].map(([name, value]) => `<tr><th align="left">${name}</th><td>${
    value === null ? 'none' : `<code>${escapeHtml(value)}</code>`}</td></tr>`);
  const why = record.reason ? ` ${REASONS[record.reason] ?? ''}` : '';
  return `<!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><title>Gate worker: ${escapeHtml(record.outcome)}</title></head>
<body>
<h1>Gate worker: ${escapeHtml(record.outcome)}</h1>
<p>${escapeHtml(OUTCOMES[record.outcome] ?? '')}${escapeHtml(why)}</p>
<p>${escapeHtml(record.covers)}</p>
<p>${escapeHtml(record.facts)}</p>
<p><strong>${escapeHtml(record.statement)}</strong></p>
<table border="1" cellpadding="6">
${rows.join('\n')}
</table>
<p><a href="result.json">The record</a></p>
</body>
</html>
`;
}

/**
 * All files are written in full before one is replaced, so a full disk leaves the older ones whole. The
 * material is given once, with the first record that names it. It never stands beside a record that does not.
 */
export function publish(out, record, material = null) {
  mkdirSync(out, { recursive: true });
  const files = [...(material === null ? [] : [[MATERIAL, material]]),
    ['result.json', JSON.stringify(record, null, 2) + '\n'], ['index.html', renderPage(record)]];
  for (const [name, text] of files) writeFileSync(join(out, name + '.part'), text, { mode: 0o644 });
  for (const [name] of files) renameSync(join(out, name + '.part'), join(out, name));
  if (!record.material) rmSync(join(out, MATERIAL), { force: true });
}

/**
 * Does the closure material hold one of these directories, or the value of a variable whose name says it is
 * a secret? It is made of committed text, which is public, and of dev's settings for the gate, so neither
 * belongs in it. A directory counts only as a path of its own: `/worker` is no part of `gate/worker.mjs`.
 */
export function holdsPrivate(material, directories, env) {
  const inJson = text => JSON.stringify(text).slice(1, -1);
  const literal = text => inJson(text).replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const secrets = Object.entries(env).filter(([name, value]) => /TOKEN|SECRET|PASSW|CREDENTIAL|_KEY$/i.test(name) && plain(value).length >= 8);
  return secrets.some(([, value]) => material.includes(inJson(value))) ||
    directories.filter(path => plain(path).length > 1)
      .some(path => new RegExp(`(?<![A-Za-z0-9._*/-])${literal(path)}(?![A-Za-z0-9._-])`).test(material));
}

/**
 * Candidate text for the console: no control or direction characters, each line behind a bar so that
 * none can pass for the worker's own, and at most `limit` bytes. The rest is read and dropped.
 */
export function outputCopier(print, limit = OUTPUT_LIMIT) {
  let left = limit;
  let lineStart = true;
  const write = text => {
    if (!text || left <= 0) return;
    let clean = text.replace(/\r\n?/g, '\n')
      .replace(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u200e\u200f\u2028-\u202e\u2066-\u2069]/g, '');
    if (!clean) return;
    const bytes = Buffer.from(clean);
    const cut = bytes.length > left;
    if (cut) clean = bytes.subarray(0, left).toString();
    left -= bytes.length;
    const marked = (lineStart ? '| ' : '') + clean.replace(/\n(?=[^])/g, '\n| ');
    lineStart = marked.endsWith('\n');
    print(marked);
    if (cut) {
      end();
      print('[gate-worker] the gate printed more than is copied here\n');
    }
  };
  const end = () => {
    if (!lineStart) print('\n');
    lineStart = true;
  };
  return {
    attach(stream) {
      const decoder = new StringDecoder('utf8');
      stream.on('data', chunk => write(decoder.write(chunk)));
      stream.on('error', () => {});
    },
    write,
    end,
  };
}

const GATE_PROGRAMS = 'genesis/orchestrator';
const above = dir => dir.split('/').map((_, depth, parts) => parts.slice(0, depth).join('/'));

/**
 * Could a change of `path` alter what the gate does without showing in the closure key? dev's list of what
 * judges gates (`listed`) is made for devices, which bring their own packages. Here the commit's tree is all
 * there is, so this also counts what the gate's programs load or obey because of where it lies:
 *   - a package: Node takes node_modules beside or above the importing file before the worker's own, and a
 *     package.json there can give its own directory the name of a package;
 *   - everything in the directories of the gate's programs;
 *   - cargo's settings in any directory (the key holds the root's and the crate's own), a workspace above the
 *     crate (`directory`), and the files that choose a toolchain or how strict rustfmt and clippy are;
 *   - .gitattributes in any directory: it can write a file with other bytes than the key holds, such as a
 *     script whose line ends then hide a failing command.
 * It errs towards yes. It knows kinds of files, and cannot prove that there is no other.
 */
export function mayChangeGate(path, listed, directory = '') {
  const parts = path.split('/');
  const name = parts.at(-1);
  const dir = parts.slice(0, -1).join('/');
  return listed(path) || parts.includes('node_modules') || parts.includes('.cargo') || name === '.gitattributes' ||
    [GATE_PROGRAMS, 'genesis/agentic'].some(root => path === root || path.startsWith(root + '/')) ||
    (name === 'package.json' && above(GATE_PROGRAMS).includes(dir)) ||
    (/^Cargo\.(?:toml|lock)$/.test(name) && above(directory).includes(dir)) ||
    /^(?:rust-toolchain(?:\.toml)?|\.?(?:rustfmt|clippy)\.toml)$/.test(name);
}

/** What the gate runner reported, from a file the candidate owns: never a device, a link or a large file. */
export function readReport(path) {
  let fd;
  try {
    fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
    const stat = fstatSync(fd);
    if (!stat.isFile() || stat.size > 65536) return [null];
    const bytes = Buffer.alloc(65536);
    const text = bytes.toString('utf8', 0, readSync(fd, bytes, 0, bytes.length, 0));
    return text.split('\n').filter(Boolean).map(line => {
      try { return JSON.parse(line); } catch { return null; }
    });
  } catch (error) {
    return error.code === 'ENOENT' ? [] : [null];
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

/**
 * The outcome of a gate that was started. `exit` and `signal` are the worker's own observation of its
 * child. Both the child and `report` are the candidate's programs, so a pass is this commit's word about
 * itself: the closure key does not cover the gate runner (the record's gateChanged says whether this
 * commit brought another one). `shortage` is what the machine ran out of meanwhile, or null.
 */
export function judge({ exit, signal, timedOut, report, project, commit, closure, shortage = null }) {
  const failed = (reason, recipeExit = null) =>
    (shortage ? { outcome: 'interrupted', reason: shortage, recipeExit } : { outcome: 'failed', reason, recipeExit });
  if (timedOut) return { outcome: 'timed-out', reason: 'GATE_TIME_LIMIT' };
  if (signal) return { outcome: 'interrupted', reason: 'GATE_KILLED' };
  if (exit === BUSY_EXIT) return { outcome: 'not-started', reason: 'GATE_BUSY', gateStartedAt: null };
  if (report.length === 0) return { outcome: 'interrupted', reason: 'RESULT_MISSING' };
  const row = report[0];
  const readable = report.length === 1 && row && row.project === project &&
    Number.isInteger(row.status) && row.status >= 0 && row.status <= 255;
  // The runner checks the Rust style before it computes a closure, so this one row names neither. The
  // checker exits 1 for a finding; any other code is a checker that could not be built or could not look.
  if (readable && exit === 1 && row.executed === false && row.reason === STYLE_RED && row.status > 0 &&
    row.commit === null && row.closure === null) {
    return row.status === 1 ? failed('STYLE_FAILED') : { outcome: 'interrupted', reason: 'STYLE_UNMEASURED' };
  }
  const agrees = readable && row.executed === true && row.commit === commit && row.closure === closure;
  if (!agrees) return { outcome: 'interrupted', reason: 'RESULT_DISAGREES' };
  const recipeExit = row.status;
  if (row.signal || recipeExit >= 128) return { outcome: 'interrupted', reason: 'RECIPE_KILLED', recipeExit };
  if (row.recordable !== true || row.moved) return { outcome: 'interrupted', reason: 'SOURCE_MOVED', recipeExit };
  if (exit === 0 && recipeExit === 0) return { outcome: 'passed', reason: null, recipeExit };
  if (exit === 1 && recipeExit > 0) return failed(null, recipeExit);
  return { outcome: 'interrupted', reason: 'RESULT_DISAGREES', recipeExit };
}

/**
 * Can `user` change what `path` names? Writing the path itself, or any directory above it that lacks the
 * sticky bit, is enough: a directory above can be renamed away and replaced. Returns the weak directory.
 * `below` is an entry of `path` that is asked about in place of the path itself.
 */
export function replaceable(path, user, below = null) {
  for (let at = realpathSync(path); ; at = dirname(at)) {
    const stat = statSync(at);
    const mode = stat.uid === user.uid ? 0o200 : stat.gid === user.gid ? 0o020 : 0o002;
    const held = below !== null && (stat.mode & 0o1000) && below.uid !== user.uid;
    if (stat.uid === user.uid || ((stat.mode & mode) && !held)) return at;
    if (at === dirname(at)) return null;
    below = stat;
  }
}

/** A pod volume starts world-writable. The sticky bit keeps what others put in it from being replaced. */
function holdShared(path) {
  for (let at = dirname(realpathSync(path)); ; at = dirname(at)) {
    const stat = statSync(at);
    if ((stat.mode & 0o002) && !(stat.mode & 0o1000) && stat.uid === process.getuid()) chmodSync(at, (stat.mode & 0o7777) | 0o1000);
    if (at === dirname(at)) return;
  }
}

/** What `path` names, or the nearest directory in which a missing name could be made. */
function nearest(path) {
  for (;;) {
    try { return realpathSync(path); } catch { /* missing, or a link to something missing */ }
    try { path = resolve(dirname(path), readlinkSync(path)); } catch { path = dirname(path); }
  }
}

/**
 * Can `user` choose a program that root runs by its bare name? Returns the weak entry of `searchPath`. The
 * CI service runs its own commands as root in this container, before and after the worker.
 */
export function weakProgram(searchPath, user) {
  for (const dir of plain(searchPath).split(':')) {
    if (!isAbsolute(dir)) return `the search path entry "${dir}"`;
    // Where the entry leads, and the entry itself, which may be a link.
    const own = lstatSync(dir, { throwIfNoEntry: false });
    const weakDir = replaceable(nearest(dir), user) ?? (own ? replaceable(dirname(dir), user, own) : null);
    if (weakDir) return weakDir;
    for (const name of existsSync(dir) ? readdirSync(dir) : []) {
      const weak = replaceable(nearest(join(dir, name)), user);
      if (weak) return weak;
    }
  }
  return null;
}

const WHO = `const fs = require('node:fs');
const lines = fs.readFileSync('/proc/self/status', 'utf8').split('\\n');
const field = name => lines.find(line => line.startsWith(name + ':')).slice(name.length + 1).trim();
const writable = path => { try { fs.accessSync(path, fs.constants.W_OK); return true; } catch { return false; } };
console.log(JSON.stringify({ uids: field('Uid'), gids: field('Gid'), groups: field('Groups'),
  powers: ['CapInh', 'CapPrm', 'CapEff', 'CapAmb'].map(field), fixed: field('NoNewPrivs'),
  writable: process.argv.slice(1).filter(writable) }));`;

// Out of memory, the kernel ends the program with the highest score first. The candidate starts with the highest
// there is, so that it goes before the worker, which has to clean up. It can lower its score to the worker's own
// and no further.
const limited = (command, args) => ['/usr/bin/prlimit',
  [`--nproc=${PROCESS_LIMIT}`, '--', '/usr/bin/choom', '-n', '1000', '--', command, ...args]];

/**
 * The candidate must be another user than the worker, with no capability and no way to regain one, and
 * must not be able to replace the record, the tools, this checkout or any program root runs by name.
 * Otherwise it could write its own result.
 */
export async function requireSeparation(user, { guarded, searchPath, env, say, host }) {
  const refuse = why => {
    say(`no separation: ${why}`);
    throw new NotStarted('NO_SEPARATION');
  };
  if (host.uid() !== 0 || !(user.uid > 0) || !(user.gid > 0)) refuse('this needs root and another user');
  for (const path of guarded) {
    holdShared(path);
    const weak = replaceable(path, user);
    if (weak) refuse(`the candidate can change ${weak}`);
  }
  const weak = weakProgram(searchPath, user);
  if (weak) refuse(`root looks for programs where the candidate can write: ${weak}`);
  // Node's own volume is world-writable and mounted read-only, which only the kernel's answer shows.
  const node = process.execPath;
  const { reason, stdout } = await host.run(...limited(node, ['-e', WHO, node, dirname(node)]), performance.now() + 20_000, { env, cwd: '/', ...user });
  if (reason) refuse('the other user cannot run a program');
  const who = JSON.parse(stdout.toString());
  const only = id => [id, id, id, id].join('\t');
  const apart = who.uids === only(user.uid) && who.gids === only(user.gid) &&
    (who.groups === '' || who.groups === String(user.gid)) &&
    who.powers.every(mask => /^0+$/.test(mask)) && who.fixed === '1' && who.writable.length === 0;
  if (!apart) refuse(`the other user holds ${stdout.toString().trim()}`);
}

/**
 * `open` is the first of these addresses that accepts a connection, or null. `unresolved` are those whose name
 * gives no address: nothing was tried there, so they say nothing about the network policy.
 */
export async function reachable(addresses, ms = 5000) {
  const answers = await Promise.all(addresses.map(async address => {
    const at = address.lastIndexOf(':');
    let late;
    const found = await Promise.race([
      lookup(address.slice(0, at)).catch(() => null),
      new Promise(done => { late = setTimeout(done, ms, null); }),
    ]);
    clearTimeout(late);
    if (!found) return 'unresolved';
    return new Promise(done => {
      const socket = connect({ host: found.address, port: Number(address.slice(at + 1)) });
      const settle = answer => {
        clearTimeout(timer);
        socket.destroy();
        done(answer);
      };
      const timer = setTimeout(() => settle('closed'), ms);
      socket.once('connect', () => settle('open'));
      socket.on('error', () => settle('closed'));
    });
  }));
  return { open: addresses[answers.indexOf('open')] ?? null, unresolved: addresses.filter((_, i) => answers[i] === 'unresolved') };
}

function processesOf(uid, proc) {
  return readdirSync(proc).filter(name => /^\d+$/.test(name)).filter(pid => {
    let status;
    try { status = readFileSync(`${proc}/${pid}/status`, 'utf8'); } catch { return false; } // it has ended
    const field = name => new RegExp(`^${name}:\\s*(.*)$`, 'm').exec(status)?.[1] ?? '';
    // A dead leader may still have running threads.
    const ended = /^[ZX]/.test(field('State')) && field('Threads') === '1';
    return !ended && field('Uid').split('\t').includes(String(uid));
  }).map(Number);
}

/**
 * End everything `uid` still runs, in whatever session. The worker does it itself, as root: a helper that
 * ran as the candidate user could be stopped by it. Each pass stops all of them first, so that none can
 * start another while the rest are killed. Returns how many are left at the deadline.
 */
export function sweepUser(uid, { proc = '/proc', kill = (pid, name) => process.kill(pid, name), ms = 5000 } = {}) {
  if (!(uid > 0)) throw new Error('only another user is swept');
  const deadline = performance.now() + ms;
  for (;;) {
    const left = processesOf(uid, proc);
    if (left.length === 0 || performance.now() >= deadline) return left.length;
    for (const name of ['SIGSTOP', 'SIGKILL']) {
      for (const pid of left) try { kill(pid, name); } catch { /* it has ended */ }
    }
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 5);
  }
}

/** Programs killed for memory in this container so far, and the free bytes of the candidate's disk. Null: not told. */
export function readPressure(work, cgroup = '/sys/fs/cgroup') {
  let kills = null;
  let free = null;
  try {
    const told = /^oom_kill (\d+)$/m.exec(readFileSync(join(cgroup, 'memory.events'), 'utf8'));
    if (told) kills = Number(told[1]);
  } catch { /* not told here */ }
  try {
    const disk = statfsSync(work);
    free = disk.bavail * disk.bsize;
  } catch { /* not told here */ }
  return { kills, free };
}

/** Watch the two limits that end a build with cargo's ordinary exit 101. The result names the one that was hit. */
function watchPressure(read, work) {
  const first = read(work);
  let lowest = first.free ?? Infinity;
  const look = () => {
    const now = read(work);
    lowest = Math.min(lowest, now.free ?? Infinity);
    return now;
  };
  const timer = setInterval(look, 2000).unref();
  return () => {
    clearInterval(timer);
    const { kills } = look();
    if (first.kills !== null && kills > first.kills) return 'MEMORY_LIMIT';
    return lowest < LEAST_FREE ? 'DISK_LIMIT' : null;
  };
}

/** What the worker does to the machine. A test may watch or replace these; the command line cannot. */
const HOST = Object.freeze({
  uid: () => process.getuid(), run: runReaderCommand, spawn, sweep: sweepUser, reachable, pressure: readPressure,
});

/**
 * The worker's own exit codes where the container runtime is the one that is asked (`verdict` and `measure`).
 * Node itself exits 1 to 14 when a program cannot start or throws, and a shell or a signal gives 126 and up, so
 * none of those is ever a verdict. Only `passed` is 0.
 */
export const EXITS = Object.freeze({ passed: 0, failed: 99, none: 125 });

/**
 * The exit that a record earns. A red is the recipe's own: not the style check, which is under no closure key,
 * and not a recipe exit that says nothing of the code (75 come back later, 124 a time limit, 126 and up not run
 * or killed). `watched` is false where a memory kill could not have been seen: a red there may be that kill.
 */
export function exitOf({ outcome, recipeExit } = {}, watched = true) {
  if (outcome === 'passed' && recipeExit === 0) return EXITS.passed;
  const red = Number.isInteger(recipeExit) && recipeExit > 0 && recipeExit < 124 && recipeExit !== 75;
  return outcome === 'failed' && red && watched ? EXITS.failed : EXITS.none;
}

/** The run is over and its record could not be written. */
class RecordLost extends Error {}

/**
 * The whole run. Every option has the pod's value as its default. `user: null` runs the candidate as the
 * caller, with no separation at all; only a test may ask for it, and the command line cannot.
 */
export async function runWorker({
  env = process.env, out = env.WORKER_OUT, work = WORK, tools = TOOLS, trusted = TRUSTED, forge = FORGE,
  user = CANDIDATE_USER, config = JSON.parse(readFileSync(join(HERE, 'gates.json'), 'utf8')),
  prepareTools = true, readKey = join(HERE, 'read-key.mjs'), limitMs = null, print = text => process.stdout.write(text),
  searchPath = process.env.PATH, host: given = {}, measureOnly = false, haltExit = 0,
} = {}) {
  const { fields, reason: refused } = readRequest(env, config.gates);
  const state = { ...fields, startedAt: utc(), outcome: 'not-started', reason: 'WORKER_STOPPED_EARLY' };
  const host = { ...HOST, ...given };
  const say = text => print(`[gate-worker] ${text}\n`);
  // Ends whatever runs as the candidate user. It is in force before the first program of that user starts.
  let endGate = () => {};
  const stopCandidate = () => {
    endGate();
    const left = user && host.uid() === 0 && user.uid > 0 ? host.sweep(user.uid) : 0;
    if (left) say(`${left} processes of the candidate would not end`);
  };
  let finished = false;
  // What could not be written is not taken over, so a later record never names a file that is not there.
  const save = (change, material = null) => {
    const next = { ...state, ...change };
    publish(out, makeRecord(next), material);
    Object.assign(state, change);
  };
  const finish = change => {
    if (finished) return makeRecord(state);
    finished = true;
    stopCandidate();
    const last = { recipeExit: null, ...change, finishedAt: utc() };
    try {
      save(last);
    } catch (error) {
      say(`${last.outcome}, but the record could not be written (${error.code ?? error.name}). An older record stands.`);
      throw new RecordLost('the record could not be written');
    }
    say(`${state.outcome}${state.reason ? ` (${state.reason})` : ''}`);
    return makeRecord(state);
  };
  save({});
  const halt = () => {
    let code = haltExit;
    try {
      finish({ outcome: state.gateStartedAt ? 'interrupted' : 'not-started', reason: 'WORKER_STOPPED' });
    } catch { code = 1; }
    process.exit(code);
  };
  const signals = ['SIGTERM', 'SIGINT', 'SIGHUP'];
  for (const name of signals) process.on(name, halt);

  const began = performance.now();
  const source = join(work, 'src');
  const report = join(work, 'report.jsonl');
  const bin = join(tools, 'bin');
  // The toolchain's own directory is writable for everybody in its image. Only the candidate's search path has it.
  const toolchain = process.env.CARGO_HOME ? [join(process.env.CARGO_HOME, 'bin')] : [];
  // Built from nothing: no variable of the job reaches the candidate unless it is named here.
  const base = {
    PATH: [bin, dirname(process.execPath), ...toolchain, searchPath].join(':'), LANG: 'C.UTF-8',
    HOME: join(work, 'home'), TMPDIR: join(work, 'tmp'), CARGO_HOME: join(work, 'cargo'),
    ...(process.env.RUSTUP_HOME ? { RUSTUP_HOME: process.env.RUSTUP_HOME } : {}),
    GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: join(tools, 'gitconfig'), GIT_TERMINAL_PROMPT: '0',
  };
  const gateEnv = {
    ...base, ...config.environment,
    BRIT_BIN: join(bin, 'brit'), BRIT_BUILD_REF_BIN: join(bin, 'brit-build-ref'),
    CARGO_TARGET_POOL_ROOT: join(work, 'pool'), CARGO_TARGET_POOL_FAMILY: 'worker',
  };
  const step = async (reason, seconds, command, args, { as = user, cwd = work, env: stepEnv = base } = {}) => {
    const until = Math.min(performance.now() + seconds * 1000, began + SECONDS.all * 1000);
    const ran = await host.run(command, args, until, { cwd, env: stepEnv, ...as });
    if (ran.reason) {
      const shown = outputCopier(print, 4096);
      shown.write(ran.stderr.subarray(-4096).toString());
      shown.end();
      throw new NotStarted(reason);
    }
    return ran.stdout.toString().trim();
  };

  try {
    if (refused) throw new NotStarted(refused);
    const { project, commit, gitRef, definition, closure } = fields;
    const gate = config.gates[project];

    say('preparing the tools');
    mkdirSync(tools, { recursive: true });
    if (prepareTools) {
      await step('TOOLS_UNAVAILABLE', SECONDS.tools, 'bash', [join(HERE, '../scripts/gate-tools.sh'), tools], { as: {}, cwd: tools, env: { ...base, PATH: searchPath } });
      // dev's key reader finds its two packages above its own files. The candidate has its own link.
      if (!existsSync(join(trusted, 'node_modules'))) symlinkSync(join(tools, 'node_modules'), join(trusted, 'node_modules'));
    }
    // The checkout belongs to the candidate user, and a credential is never looked for.
    writeFileSync(base.GIT_CONFIG_GLOBAL, '[safe]\n\tdirectory = *\n[credential]\n\thelper =\n[gc]\n\tauto = 0\n');
    if (user) await requireSeparation(user, { guarded: [out, tools, trusted], searchPath, env: base, say, host });
    const closed = readClosed(env.WORKER_CLOSED);
    const node = matching(env.WORKER_NODE, /^(?:[0-9]{1,3}\.){3}[0-9]{1,3}$/);
    if (!node && closed.some(one => one.startsWith('node:'))) throw new NotStarted('NODE_UNKNOWN');
    const { open, unresolved } = await host.reachable(closed.map(one => one.replace(/^node:/, `${node}:`)));
    for (const one of unresolved) say(`${one} has no address here, so it was not tested`);
    if (open) {
      say(`${open} answers`);
      throw new NotStarted('NETWORK_OPEN');
    }
    await step('WORK_UNAVAILABLE', 20, 'mkdir', ['-p', base.HOME, base.TMPDIR, base.CARGO_HOME, gateEnv.CARGO_TARGET_POOL_ROOT]);
    if (prepareTools) await step('WORK_UNAVAILABLE', 20, 'ln', ['-sfn', join(tools, 'node_modules'), join(work, 'node_modules')]);

    // The commit these programs are, read from their own checkout and not taken from the adapter. Files that
    // differ from it would measure as another program than the one named.
    const own = (...args) => step('DEFINITION_DIFFERS', SECONDS.source, 'git', ['-C', trusted, '-c', 'core.fsmonitor=false', ...args]);
    const execRootCommit = await own('rev-parse', '--verify', 'HEAD^{commit}');
    if (execRootCommit !== definition) throw new NotStarted('DEFINITION_DIFFERS');
    await own('diff', '--quiet', '--no-ext-diff', '--ignore-submodules=all', 'HEAD', '--');

    say('fetching the commit');
    // Commits only. A forge also serves commits of forks, so the named ref has to hold this one.
    const history = join(work, 'history.git');
    const git = (reason, ...args) => step(reason, SECONDS.source, 'git', args);
    const past = (reason, ...args) => git(reason, '-C', history, ...args);
    const fetchRef = (reason, from, to) => past(reason, 'fetch', '-q', '--no-tags', '--recurse-submodules=no',
      '--filter=tree:0', forge, `+${from}:${to}`);
    await git('SOURCE_UNAVAILABLE', 'init', '-q', '--bare', history);
    await fetchRef('DEV_UNAVAILABLE', DEV, 'refs/worker/dev');
    await past('DEFINITION_NOT_ON_DEV', 'merge-base', '--is-ancestor', definition, 'refs/worker/dev');
    save({ execRootCommit });
    await fetchRef('REF_UNAVAILABLE', gitRef, 'refs/worker/ref');
    await past('COMMIT_NOT_ON_REF', 'merge-base', '--is-ancestor', commit, 'refs/worker/ref');
    const baseline = await past('BASE_UNAVAILABLE', 'merge-base', 'refs/worker/dev', commit);
    const depth = Number(await past('BASE_UNAVAILABLE', 'rev-list', '--count', `${baseline}..${commit}`)) + 1;
    if (!(depth <= DEPTH_LIMIT)) throw new NotStarted('HISTORY_TOO_LONG');
    // The gate's style check compares with the merge base of origin/dev. No submodule is followed.
    const tree = (...args) => git('SOURCE_UNAVAILABLE', '-C', source, ...args);
    await git('SOURCE_UNAVAILABLE', 'init', '-q', source);
    await tree('fetch', '-q', '--depth', String(depth), '--no-tags', '--recurse-submodules=no', forge, commit);
    await tree('update-ref', 'refs/remotes/origin/dev', baseline);
    await tree('checkout', '-q', '-f', '--detach', commit);
    if (await tree('rev-parse', 'HEAD') !== commit) throw new NotStarted('SOURCE_UNAVAILABLE');
    // The names are only compared, and never shown.
    const { isSiblingGovernancePath } = await import('../gate-governance-paths.mjs');
    const changed = await tree('diff-tree', '-r', '-z', '--name-only', '--no-renames', baseline, commit);
    save({ gateChanged: changed.split('\0').some(path => path && mayChangeGate(path, isSiblingGovernancePath, gate.directory)) });

    say('computing the closure');
    const answer = await step('KEY_UNAVAILABLE', SECONDS.key, process.execPath, [readKey, project, commit], { cwd: source, env: gateEnv });
    const [key, material, ...more] = answer.split('\n');
    const sha256 = createHash('sha256').update(material ?? '').digest('hex');
    if (!material || more.length > 0 || key !== sha256) throw new NotStarted('KEY_UNAVAILABLE');
    save({ closureComputed: key });
    // The candidate's manifest is part of it. Nothing of it is printed or shown.
    const bytes = Buffer.byteLength(material);
    if (bytes > MATERIAL_LIMIT) throw new NotStarted('MATERIAL_TOO_LARGE');
    const places = [out, work, tools, trusted, ...['HOME', 'CARGO_HOME', 'RUSTUP_HOME'].map(name => process.env[name])];
    if (holdsPrivate(material, places, { ...process.env, ...env })) throw new NotStarted('MATERIAL_PRIVATE');
    save({ material: { sha256, bytes } }, material);
    if (measureOnly) return finish({ outcome: 'not-started', reason: 'MEASURE_ONLY' });
    if (key !== closure) return finish({ outcome: 'closure-differs', reason: null });

    say('preparing the gate');
    // No program of the candidate runs yet. cargo and rustup take their toolchain and configuration from the
    // directory they start in, so they start outside the checkout, with dev's pin and dev's configuration.
    const policy = JSON.parse(readFileSync(join(HERE, '../../agentic/pool-policy.json'), 'utf8'));
    const prepareEnv = { ...base, ...config.prepareEnvironment, RUSTUP_TOOLCHAIN: policy.cargo_env_overrides['*'].RUSTUP_TOOLCHAIN };
    for (const { reason, command } of gate.prepare) {
      const [program, ...args] = command.map(part => part.replace(/^\{source\}/, source).replace(/^\{dev\}/, trusted));
      await step(reason, SECONDS.prepare, program, args, { env: prepareEnv });
    }
    stopCandidate();

    // From here on a worker that vanishes leaves `interrupted`: the recipe may have begun.
    save({ outcome: 'interrupted', reason: 'WORKER_LOST', gateStartedAt: utc() });
    say(`running the ${project} gate`);
    const pressed = watchPressure(host.pressure, work);
    const runner = [process.execPath, ['genesis/orchestrator/gate-runner.mjs', '--target', project]];
    const child = host.spawn(...(user ? limited(...runner) : runner), {
      cwd: source, env: { ...gateEnv, GATE_SAMPLE_RESULT: report }, detached: true, stdio: ['ignore', 'pipe', 'pipe'], ...user,
    });
    endGate = sessionCleanup(child);
    const copier = outputCopier(print);
    copier.attach(child.stdout);
    copier.attach(child.stderr);
    const drained = new Promise(done => child.once('close', done));
    // The status is the child's own exit event. The pipes are only copied, and never waited for.
    const ended = await new Promise(done => {
      const limit = setTimeout(() => done({ exit: null, signal: null, timedOut: true }), limitMs ?? gate.limitMinutes * 60_000);
      const settle = result => {
        clearTimeout(limit);
        done(result);
      };
      child.once('error', () => settle({ exit: null, signal: 'SPAWN', timedOut: false }));
      child.once('exit', (exit, signal) => settle({ exit, signal, timedOut: false }));
    });
    const shortage = pressed();
    stopCandidate();
    await Promise.race([drained, new Promise(done => setTimeout(done, 1000))]);
    copier.end();
    child.stdout.destroy();
    child.stderr.destroy();
    child.unref();
    return finish({
      exit: ended.exit, ...judge({ ...ended, report: readReport(report), project, commit, closure: key, shortage }),
    });
  } catch (error) {
    if (error instanceof RecordLost) throw error;
    if (error instanceof NotStarted) return finish({ outcome: 'not-started', reason: error.reason });
    say(`worker error: ${error.code ?? error.name}`);
    return finish({ outcome: state.gateStartedAt ? 'interrupted' : 'not-started', reason: 'WORKER_ERROR' });
  } finally {
    for (const name of signals) process.off(name, halt);
  }
}

/** The whole run as one exit, for a container runtime to read. A stop is no verdict either. */
export async function runForExit(options = {}) {
  const watched = ({ ...HOST, ...options.host }).pressure(options.work ?? WORK).kills !== null;
  return exitOf(await runWorker({ ...options, haltExit: EXITS.none }).catch(() => ({})), watched);
}

/**
 * The record of a run that left none, because its pod never came or was lost. A bad request would never
 * have started a gate, so its own reason is the one recorded.
 */
export function recordLost({ env = process.env, out = env.WORKER_OUT, lostAs, gates }) {
  const known = new Map([
    ['not-started', { outcome: 'not-started', reason: 'WORKER_NEVER_STARTED' }],
    ['interrupted', { outcome: 'interrupted', reason: 'WORKER_LOST' }],
    ['pod-lost', { outcome: 'interrupted', reason: 'POD_LOST' }],
  ]).get(lostAs);
  if (!known) throw new Error('usage: worker.mjs record not-started|interrupted|pod-lost');
  const { fields, reason: refused } = readRequest(env, gates, { lost: true });
  const ended = refused ? { outcome: 'not-started', reason: refused } : known;
  const record = makeRecord({ ...fields, ...ended, finishedAt: utc() });
  publish(out, record);
  return record;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, lostAs] = process.argv.slice(2);
  process.stdout.on('error', () => {}); // a lost console loses text, never the record
  if (!process.env.WORKER_OUT) throw new Error('WORKER_OUT names the directory for the record');
  if (command === 'run') {
    await runWorker();
    process.exit(0);
  } else if (command === 'verdict') {
    // The container runtime reads this exit, and the candidate does not write to it.
    process.exit(await runForExit());
  } else if (command === 'measure') {
    // One line for whoever reads this container's log. No program of the candidate has run in it.
    const print = text => process.stderr.write(text);
    const { reason, execRootCommit, gateChanged } = await runWorker({ measureOnly: true, haltExit: EXITS.none, print }).catch(() => ({}));
    if (reason !== 'MEASURE_ONLY') process.exit(EXITS.none);
    const material = readFileSync(join(process.env.WORKER_OUT, MATERIAL), 'utf8');
    const line = `${MEASURED}${JSON.stringify({ execRootCommit, gateChanged, material })}\n`;
    await new Promise(written => process.stdout.write(line, written));
    process.exit(0);
  } else if (command === 'record') {
    recordLost({ lostAs, gates: JSON.parse(readFileSync(join(HERE, 'gates.json'), 'utf8')).gates });
  } else {
    throw new Error('usage: worker.mjs run | verdict | measure | record not-started|interrupted|pod-lost');
  }
}
