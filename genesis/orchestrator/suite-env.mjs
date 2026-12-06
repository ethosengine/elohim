// The orchestrator suite's environments, constructed rather than inherited: one constructor for both
// halves (E11 named half; the tree half's envelope).
//
// The named half runs in a view with a private HOME and nothing of the device's (namedEnv). The tree
// half runs in this checkout against this device's tools, so its envelope is declared by name in
// suite-reads.json `treeEnv` and built here from the caller's environment:
//   - PATH is node's directory, then a private tool directory holding one symlink per declared tool
//     to the file it resolves to, then /usr/local/bin:/usr/bin:/bin. A tool's neighbours in its own
//     directory are not on PATH.
//   - The declared `pass` variables are copied when the caller has them, the `fixed` ones set.
//   - EPR_BIN is the caller's, when it names an executable file, and the key names that file's identity
//     once (envelopeRow). Unset, it stays unset: the recipe builds this tree's epr, which the tree
//     key already covers.
//   - TMPDIR is the run's own directory under /var/tmp (runTempDir), never /tmp and never inside a
//     repository; the tests get the gate's. It is a per-run path and is not keyed.
//   - Every other variable is absent, every mode switch included (EPR_FOLLOW_SIBLING among them). A
//     fixture that needs one sets it itself.
// A declared tool that does not resolve, or an epr that cannot be named, is a refusal: one line
// `envelope cannot be satisfied on this device: <what> (<cure>)`, and the gate is NOT RUN. Nothing
// falls back to the inherited environment.
//
// gate-runner.mjs gateChildEnv builds the gate stage once per process; its key (gate-evidence.mjs)
// and its run read that same environment. suite-run.mjs builds the tests stage from what reaches it,
// reusing the gate's tool directory (TREE_ENV_MARKER), so the tests see the same PATH and values.
//
// This constructs the initial environment and nothing more. The run is the same user: no filesystem,
// network or resource sandbox. HOME passes through, so dotfiles under it stay reachable.
import { createHash } from 'node:crypto';
import {
  accessSync, chmodSync, closeSync, constants, lstatSync, mkdtempSync, openSync, readFileSync, readSync, readdirSync,
  readlinkSync, realpathSync, renameSync, rmSync, statSync, symlinkSync, writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, resolve, sep } from 'node:path';
import { deviceHead, storeOf } from './device-epr.mjs';

/** The device directories every constructed PATH ends with. */
export const SYSTEM_PATH = Object.freeze(['/usr/local/bin', '/usr/bin', '/bin']);
/** Gate projects whose environment is a declared envelope, by the repo-relative path of the declaration. */
export const ENVELOPE_LISTS = Object.freeze({ 'orchestrator-tree': 'genesis/orchestrator/suite-reads.json' });
/** The gate stage's tool directory, handed on so the tests stage reuses it rather than building another. */
export const TREE_ENV_MARKER = 'GATE_TREE_ENV';
/** Set instead of running when the envelope cannot be built: the refusal line. */
export const ENVELOPE_REFUSED_ENV = 'GATE_TREE_ENV_REFUSED';
export const REFUSAL_PREFIX = 'envelope cannot be satisfied on this device';
const TOOL_DIR_PREFIX = 'gate-tree-tools-';
const DAY_MS = 24 * 3600 * 1000;

/** PATH from node's directory, any tool directories, and the system directories; then the values. */
export function constructEnv({ execPath = process.execPath, toolDirs = [], fixed = {}, carry = {} } = {}) {
  return { PATH: [...new Set([dirname(execPath), ...toolDirs, ...SYSTEM_PATH])].join(':'), ...carry, ...fixed };
}

/**
 * The named half's environment:
 *   PATH                     node's own directory, then /usr/local/bin:/usr/bin:/bin (device tools)
 *   HOME                     an empty directory in the scratch, so no dotfile or tool state is read
 *   TMPDIR                   a 1777 directory in the scratch, for fixtures (a test may drop its uid)
 *   LANG, TZ                 C.UTF-8 and UTC, so text tools and dates behave the same on every device
 *   GIT_CEILING_DIRECTORIES  the scratch, so git in the view finds no enclosing repository
 *   GIT_CONFIG_NOSYSTEM      1, so /etc/gitconfig is not read
 * Nothing else passes: no COMPUTE_*, GATE_*, EPR_BIN, NODE_OPTIONS or CI variable reaches a test.
 */
export function namedEnv(scratch, { execPath = process.execPath, eprReads = null } = {}) {
  return constructEnv({
    execPath,
    fixed: {
      HOME: join(scratch, 'home'), TMPDIR: join(scratch, 'tmp'), LANG: 'C.UTF-8', TZ: 'UTC',
      GIT_CEILING_DIRECTORIES: scratch, GIT_CONFIG_NOSYSTEM: '1',
    },
    // The gate runner observes reads of the device head epr (finding 6): the caller hands its record path.
    carry: eprReads ? { GATE_DEVICE_EPR_READS: eprReads } : {},
  });
}

/** The declaration's problems, one line each; empty when it is usable. */
export function declarationProblems(decl) {
  if (!decl || typeof decl !== 'object' || Array.isArray(decl)) return ['treeEnv is not an object'];
  const problems = [];
  const names = value => Array.isArray(value) && value.every(name => typeof name === 'string' && name);
  if (!names(decl.tools)) problems.push('tools is not a list of names');
  if (!names(decl.runner)) problems.push('runner is not a list of names');
  if (!names(decl.launcher)) problems.push('launcher is not a list of names');
  for (const field of ['pass', 'fixed', 'toolDirs']) {
    const value = decl[field];
    if (!value || typeof value !== 'object' || Array.isArray(value)) problems.push(`${field} is not an object`);
  }
  for (const [name, how] of Object.entries(decl.pass || {})) {
    if (!['presence', 'unkeyed'].includes(how)) problems.push(`pass.${name} is neither "presence" nor "unkeyed"`);
  }
  for (const [name, value] of Object.entries(decl.fixed || {})) {
    if (typeof value !== 'string') problems.push(`fixed.${name} is not a string`);
  }
  for (const name of Object.keys(decl.toolDirs || {})) {
    if (!(decl.tools || []).includes(name)) problems.push(`toolDirs.${name} names no declared tool`);
  }
  return problems;
}

/** The declaration for `project` read from `root`'s working tree; null when the project declares none. */
export function envelopeDeclaration(project, root) {
  const list = ENVELOPE_LISTS[project?.name];
  if (!list) return null;
  try {
    return { list, decl: JSON.parse(readFileSync(resolve(root, list), 'utf8')).treeEnv };
  } catch (error) {
    return { list, decl: null, error: `${list} cannot be read (${String(error?.message || error).split('\n')[0]})` };
  }
}

/** The first file `name` resolves to on `pathValue`, skipping relative and node_modules entries. */
export function resolveTool(name, pathValue) {
  for (const dir of String(pathValue || '').split(':')) {
    if (!isAbsolute(dir) || /(^|\/)node_modules(\/|$)/.test(dir)) continue;
    const found = join(dir, name);
    try {
      const real = realpathSync(found);
      if (!statSync(real).isFile()) continue;
      accessSync(real, constants.X_OK);
      return { found, real };
    } catch { /* not here */ }
  }
  return null;
}

const toolDirs = new Map();
let sweptToolDirs = false;

function removeOnExit(dir) {
  process.once('exit', () => { try { rmSync(dir, { recursive: true, force: true }); } catch { /* gone */ } });
}

/** A tool directory left by a run that was killed, older than a day, is removed. */
function sweepToolDirs(base) {
  if (sweptToolDirs) return;
  sweptToolDirs = true;
  const now = Date.now();
  try {
    for (const name of readdirSync(base)) {
      if (!name.startsWith(TOOL_DIR_PREFIX)) continue;
      try { if (now - lstatSync(join(base, name)).mtimeMs > DAY_MS) rmSync(join(base, name), { recursive: true, force: true }); } catch { /* another run's */ }
    }
  } catch { /* unreadable temp: nothing to sweep */ }
}

/**
 * The run's own temporary directory: TMPDIR for the tree run, one per process, under `base` (/var/tmp:
 * outside /tmp, which another tool may turn into a repository, and short, because a unix socket path is
 * limited to about 108 bytes). Mode 1777 as the named half's (a test may drop its uid), removed when
 * the process exits; one left by a killed run is swept after a day. Unkeyed: it is a per-run path.
 * Refused when any directory from it up to / holds a `.git`, so no run temp sits inside a repository.
 */
export const RUN_TEMP_BASE = '/var/tmp';
const RUN_TEMP_PREFIX = 'gt-';
const runTemps = new Map();
const sweptRunTemps = new Set();

/** The first directory from `dir` up to / that holds a `.git` entry, or null. */
export function repositoryMarkerAbove(dir) {
  for (let at = dir; ; at = dirname(at)) {
    try { lstatSync(join(at, '.git')); return at; } catch { /* none here */ }
    if (at === dirname(at)) return null;
  }
}

/** Whether `dir` is a run temp this module made (or a sibling run's) under `base`. */
function isRunTemp(dir, base) {
  return typeof dir === 'string' && dirname(dir) === base && dir.slice(base.length + 1).startsWith(RUN_TEMP_PREFIX);
}

export function runTempDir(base = RUN_TEMP_BASE) {
  const real = realpathSync(base);
  const known = runTemps.get(real);
  if (known) return known;
  const marker = repositoryMarkerAbove(real);
  if (marker) throw new Error(`${marker}/.git makes ${real} part of a repository`);
  if (!sweptRunTemps.has(real)) {
    sweptRunTemps.add(real);
    const now = Date.now();
    for (const name of readdirSync(real)) {
      if (!name.startsWith(RUN_TEMP_PREFIX)) continue;
      try { if (now - lstatSync(join(real, name)).mtimeMs > DAY_MS) rmSync(join(real, name), { recursive: true, force: true }); } catch { /* another run's */ }
    }
  }
  const dir = mkdtempSync(join(real, RUN_TEMP_PREFIX));
  chmodSync(dir, 0o1777);
  removeOnExit(dir);
  runTemps.set(real, dir);
  return dir;
}

/** Whether `dir` holds exactly one link per tool, each to the file it resolved to. */
function toolDirMatches(dir, links) {
  try {
    if (readdirSync(dir).sort().join('\0') !== Object.keys(links).sort().join('\0')) return false;
    return Object.entries(links).every(([name, real]) => readlinkSync(join(dir, name)) === real);
  } catch {
    return false;
  }
}

/** The private tool directory for these links: the handed one when it matches, else this process's own. */
function toolDirFor(links, handed) {
  if (handed && toolDirMatches(handed, links)) return handed;
  const signature = JSON.stringify(Object.entries(links).sort());
  const known = toolDirs.get(signature);
  if (known && toolDirMatches(known, links)) return known;
  const base = realpathSync(tmpdir());
  sweepToolDirs(base);
  const dir = mkdtempSync(join(base, TOOL_DIR_PREFIX));
  removeOnExit(dir);
  for (const [name, real] of Object.entries(links)) symlinkSync(real, join(dir, name));
  toolDirs.set(signature, dir);
  return dir;
}

function copyNamed(base, names, into) {
  for (const name of names) {
    if (name.endsWith('*')) {
      const prefix = name.slice(0, -1);
      for (const [key, value] of Object.entries(base)) if (key.startsWith(prefix) && value !== undefined) into[key] = value;
    } else if (base[name] !== undefined && base[name] !== '') {
      into[name] = base[name];
    }
  }
  return into;
}

/** The env deviceHead reads the head from: where the launcher and store are, and nothing it would record into. */
function headEnv(env) {
  const out = {};
  for (const name of ['PATH', 'HOME', 'EPR_STORE', 'BIN_STORE']) if (env[name]) out[name] = env[name];
  return out;
}

/**
 * The tree half's envelope over `base`. `stage` 'gate' is what gate-runner hands the launcher (and keys):
 * the declared variables, the runner's own `runner` names, and the tool directory's marker. 'tests' is
 * what suite-run hands the tests: the declared variables and the `launcher` names the gate's launcher
 * set. Returns `{ env, refused, toolDir }`; `refused` is the one line, or null.
 */
export function treeEnvelope(base, decl, { stage = 'gate', execPath = process.execPath, tempBase = RUN_TEMP_BASE } = {}) {
  const refuse = (items, env = {}) => ({ env, refused: `${REFUSAL_PREFIX}: ${items.join('; ')}`, toolDir: null });
  const problems = declarationProblems(decl);
  if (problems.length) return refuse([`the treeEnv declaration in suite-reads.json is malformed (${problems.join(', ')}) (correct it and rerun: just gate orchestrator-tree)`]);
  const missing = [];
  const links = {};
  const exceptionDirs = [];
  // Node's directory comes first on the constructed PATH, so a tool there is resolved there first: the
  // link then names the file the run would find anyway.
  const searchPath = [dirname(execPath), base.PATH || ''].join(':');
  for (const name of decl.tools) {
    const tool = resolveTool(name, searchPath);
    if (!tool) { missing.push(`${name} does not resolve on PATH (install ${name}, then rerun: just gate orchestrator-tree)`); continue; }
    // A tool that cannot work through a link is declared with its directory, by name and reason.
    if (Object.hasOwn(decl.toolDirs, name)) exceptionDirs.push(dirname(tool.found));
    else links[name] = tool.real;
  }
  const carry = {};
  for (const [name] of Object.entries(decl.pass)) if (base[name]) carry[name] = base[name];
  if (missing.length) return refuse(missing);
  const toolDir = toolDirFor(links, base[TREE_ENV_MARKER] || null);
  // The epr the run executes. When the caller names one, it is that file, and it must be one. When
  // EPR_BIN is unset it stays unset: the recipe (justfile test-suite-tree) builds this tree's epr into
  // the gate's cargo slot and runs the tests against that, so the epr under test is a derivation of the
  // keyed source, never the device's head.
  const epr = (base.EPR_BIN || '').trim();
  if (epr) {
    try {
      if (!isAbsolute(epr) || !statSync(epr).isFile()) throw new Error();
      accessSync(epr, constants.X_OK);
    } catch {
      return refuse([`EPR_BIN=${epr} is not an absolute path to an executable file (unset EPR_BIN so the gate builds this tree's epr, or point it at an epr file, then rerun: just gate orchestrator-tree)`]);
    }
    carry.EPR_BIN = epr;
  }
  if (stage === 'gate') {
    copyNamed(base, decl.runner, carry);
    carry[TREE_ENV_MARKER] = toolDir;
  } else {
    copyNamed(base, decl.launcher, carry);
  }
  // TMPDIR: the gate's run temp, handed on to the tests; one of its own for a run started any other way.
  let realTempBase = null;
  try { realTempBase = realpathSync(tempBase); } catch { /* refused below */ }
  if (stage !== 'gate' && isRunTemp(base.TMPDIR, realTempBase)) {
    carry.TMPDIR = base.TMPDIR;
  } else {
    try {
      carry.TMPDIR = runTempDir(tempBase);
    } catch (error) {
      return refuse([`no private temporary directory under ${tempBase} (${String(error?.message || error).split('\n')[0]}) (make ${tempBase} a writable directory outside every repository, then rerun: just gate orchestrator-tree)`]);
    }
  }
  // A refusal line inherited from a caller is never carried on.
  delete carry[ENVELOPE_REFUSED_ENV];
  if (stage !== 'gate') delete carry[TREE_ENV_MARKER];
  return { env: constructEnv({ execPath, toolDirs: [toolDir, ...exceptionDirs], fixed: decl.fixed, carry }), refused: null, toolDir };
}

/**
 * The gate stage for `project` over `base`: its envelope env, or a refused env carrying the line in
 * ENVELOPE_REFUSED_ENV; null when the project declares no envelope.
 */
export function gateEnvelope(project, base, root) {
  const declared = envelopeDeclaration(project, root);
  if (!declared) return null;
  if (declared.error) return { env: {}, refused: `${REFUSAL_PREFIX}: ${declared.error} (restore it and rerun: just gate ${project.name})` };
  return treeEnvelope(base, declared.decl, { stage: 'gate' });
}

const HASH_CACHE_VERSION = 1;

function hashCachePath() {
  const uid = typeof process.getuid === 'function' ? process.getuid() : 'u';
  return join(realpathSync(tmpdir()), `gate-epr-identity-${uid}.json`);
}

/**
 * sha256 of a file's bytes, cached by real path, size, mtime and inode in a file under the temporary
 * directory (a restart that clears it only costs one hash). A cache that cannot be read or written is
 * no cache.
 */
export function fileSha256(path, { cachePath = hashCachePath() } = {}) {
  const real = realpathSync(path);
  const st = statSync(real);
  const id = [real, st.size, st.mtimeMs, st.ino].join('\0');
  let cache = {};
  try {
    const read = JSON.parse(readFileSync(cachePath, 'utf8'));
    if (read?.v === HASH_CACHE_VERSION && read.entries && typeof read.entries === 'object') cache = read.entries;
  } catch { /* no cache yet */ }
  if (typeof cache[id] === 'string') return cache[id];
  const hash = createHash('sha256');
  const fd = openSync(real, 'r');
  try {
    const buffer = Buffer.alloc(1 << 22);
    for (let n; (n = readSync(fd, buffer, 0, buffer.length, null)) > 0;) hash.update(buffer.subarray(0, n));
  } finally {
    closeSync(fd);
  }
  const sha = hash.digest('hex');
  try {
    // Entries for a path that changed are dropped: the cache holds what is on disk now.
    const entries = Object.fromEntries(Object.entries(cache).filter(([key]) => key.split('\0')[0] !== real));
    entries[id] = sha;
    const tmp = `${cachePath}.${process.pid}`;
    writeFileSync(tmp, JSON.stringify({ v: HASH_CACHE_VERSION, entries }), { mode: 0o600 });
    renameSync(tmp, cachePath);
  } catch { /* uncached */ }
  return sha;
}

/**
 * The identity of the epr at `path`, as the key names it: `{ head: cid }` when it is this device's head
 * (the same file, or the same bytes), `{ release: cid }` for another release in the device's store, and
 * `{ sha256 }` for a file outside it. Bytes are hashed only for a file outside the store.
 */
export function eprIdentity(path, env, { hash = fileSha256 } = {}) {
  const real = realpathSync(path);
  const quiet = headEnv(env);
  let head = null;
  try { head = deviceHead({ env: quiet }); } catch { /* no head: the file names itself */ }
  if (head && head.path === real) return { head: head.cid };
  let store = null;
  try { store = realpathSync(storeOf(quiet)); } catch { /* no store */ }
  if (store && real.startsWith(store + sep)) {
    const cid = real.slice(store.length + 1).split(sep)[0];
    if (/^b[a-z2-7]+$/.test(cid)) return { release: cid };
  }
  const sha256 = hash(real);
  if (head && hash(head.path) === sha256) return { head: head.cid };
  return { sha256 };
}

/**
 * The key's envelope row: what of the environment the verdict depends on, with no device path in it.
 * `epr` is 'tree-built' when no EPR_BIN is given (the recipe builds this tree's epr), 'head' when the
 * given epr is the head the key's device-epr row already names (one fact, one field), else its identity. Device paths (HOME, the tool directory, the homes) never enter it.
 */
export function envelopeRow(decl, env, { deviceEprHead = null, identity = eprIdentity } = {}) {
  // No EPR_BIN: the recipe builds this tree's epr, whose identity is the tree and toolchain the key holds.
  const epr = env.EPR_BIN ? identity(env.EPR_BIN, env) : 'tree-built';
  return {
    node: process.version,
    tools: [...decl.tools].sort(),
    toolDirs: Object.keys(decl.toolDirs).sort(),
    fixed: decl.fixed,
    present: Object.entries(decl.pass).filter(([name, how]) => how === 'presence' && env[name]).map(([name]) => name).sort(),
    epr: epr?.head && epr.head === deviceEprHead ? 'head' : epr,
  };
}

/** Exported for tests: forget this process's tool directories (the files stay until exit). */
export function resetToolDirs() {
  toolDirs.clear();
}

