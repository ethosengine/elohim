// The orchestrator suite's environments, constructed rather than inherited: one constructor for both
// halves (E11 named half; the tree half's envelope).
//
// The named half runs in a view with a private HOME and nothing of the device's (namedEnv). The tree
// half runs in this checkout against this device's tools, so its envelope is declared by name in
// suite-reads.json `treeEnv` and built here from the caller's environment:
//   - PATH is a private tool directory holding one exec wrapper per declared tool (toolWrapper) exec'ing
//     the path it was found at, then node's directory, then /usr/local/bin:/usr/bin:/bin. A declared tool
//     is never shadowed. A tool's neighbours in its own
//     directory are not on PATH.
//   - The declared `pass` variables are copied when the caller has them, the `fixed` ones set.
//   - EPR_BIN is the caller's, when it names an executable file, and the key names that file's identity
//     once (envelopeRow). Unset, it stays unset: the recipe builds this tree's epr, which the tree
//     key already covers.
//   - TMPDIR is <run directory>/tmp under /var/tmp (runTop), never /tmp and never inside a
//     repository; the tests get the gate's, checked again. It is a per-run path and is not keyed.
//   - XDG_STATE_HOME and XDG_CACHE_HOME belong to this run. A test recorder
//     cannot fill the developer's gap queue or suppress their first observation.
//   - pnpm alone keeps the device's cache directory (pnpmCacheDir), by its own setting's name, so
//     it finds the repository's pinned release without asking the registry on every run. Not keyed.
//   - The runner's names (`runner`) reach the launcher only; the tests get the `launcher` names. Each
//     is an exact name with its reason: no pattern passes a family of variables.
//   - Every other variable is absent, every mode switch included (EPR_FOLLOW_SIBLING among them). A
//     fixture that needs one sets it itself.
// A declared tool that does not resolve, or an epr that cannot be named, is a refusal: one line
// `envelope cannot be satisfied on this device: <what> (<cure>)`, and the gate is NOT RUN. Nothing
// falls back to the inherited environment.
//
// gate-runner.mjs gateChildEnv builds the gate stage once per process; its key (gate-evidence.mjs)
// and its run read that same environment. suite-run.mjs builds the tests stage from what reaches it,
// reusing the gate's run directory and tool directory, so the tests see the same PATH and values.
//
// The key names each declared tool by identity (its bin-store release, else its reported version).
//
// Residuals, stated plainly:
//   - /usr/local/bin, /usr/bin and /bin are on PATH (node's directory is one of them here), and the
//     tools in them are not declared; their bytes are not keyed, and a declared system tool is keyed
//     by its reported version only.
//   - HOME, CARGO_HOME, RUSTUP_HOME and the stores pass through and are keyed by presence only:
//     dotfiles, tool configuration, installed toolchains and store contents are reachable and unkeyed.
//   - A tool run through the bin store's launcher is keyed as its family's current release; a
//     release the launcher picks for a session pin is not seen.
//   - This constructs the initial environment only: the run is the same user, with no filesystem,
//     network or resource sandbox. Non-node recipes (Python, Groovy) get the gate stage's environment.
import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import {
  accessSync, chmodSync, closeSync, constants, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, readSync,
  readdirSync, realpathSync, rmSync, statSync, writeFileSync, writeSync,
} from 'node:fs';
import { dirname, isAbsolute, join, resolve, sep } from 'node:path';
import { deviceHead, storeOf, toolWrapper, wrappedTool } from './device-epr.mjs';
import { RUSTUP_GUARD } from './gate-rustup-guard.mjs';

import { checkCarriedPackages, TREE_TSX_ENV, treeLoaderDigest, usesTreeTsx } from './suite-inventory.mjs';

export { toolWrapper };

// Only these ordered argv lists have been reviewed. Bind the complete vectors,
// including shell bodies and Python isolation flags. Tool identity and test
// dispatch are separate checks. A changed list still contributes file operands.
const PROBE_DIGEST = {
  named: 'c2d632d7569defb094497caa8fd3f8d65a3917460455f87df76a51bc41b885c5',
  tree: '5876c35c782b4658176b84fa3a979db731149f58421213f4cca93162023ff7b7',
};

export function reviewedProbes(side, tools) {
  return Array.isArray(tools) && Object.hasOwn(PROBE_DIGEST, side) &&
    createHash('sha256').update(JSON.stringify(tools)).digest('hex') === PROBE_DIGEST[side];
}

/** The device directories every constructed PATH ends with. */
export const SYSTEM_PATH = Object.freeze(['/usr/local/bin', '/usr/bin', '/bin']);
/** Gate projects whose environment is a declared envelope, by the repo-relative path of the declaration. */
export const ENVELOPE_LISTS = Object.freeze({ 'orchestrator-tree': 'genesis/orchestrator/suite-reads.json' });
/** The gate stage's tool directory, handed on so the tests stage reuses it rather than building another. */
export const TREE_ENV_MARKER = 'GATE_TREE_ENV';
/** Set instead of running when the envelope cannot be built: the refusal line. */
export const ENVELOPE_REFUSED_ENV = 'GATE_TREE_ENV_REFUSED';
export const REFUSAL_PREFIX = 'envelope cannot be satisfied on this device';

/**
 * PATH from any tool directories, node's directory (unless `nodeDir` is false) and the system
 * directories; then the values. The tree envelope passes `nodeDir: false`: node is one of its tool
 * directory's wrappers, so nothing else beside node is reachable. RUSTUP_GUARD is in every one: it is
 * this code's constant, neither a declared variable nor in the key's envelope row.
 */
export function constructEnv({ execPath = process.execPath, toolDirs = [], fixed = {}, carry = {}, nodeDir = true } = {}) {
  return { PATH: [...new Set([...toolDirs, ...(nodeDir ? [dirname(execPath)] : []), ...SYSTEM_PATH])].join(':'), ...carry, ...fixed, ...RUSTUP_GUARD };
}

/**
 * The named half's environment:
 *   PATH                     node's own directory, then /usr/local/bin:/usr/bin:/bin (device tools)
 *   HOME                     an empty directory in the scratch, so no dotfile or tool state is read
 *   TMPDIR                   a 1777 directory in the scratch, for fixtures (a test may drop its uid)
 *   LANG, TZ                 C.UTF-8 and UTC, so text tools and dates behave the same on every device
 *   GIT_CEILING_DIRECTORIES  the scratch, so git in the view finds no enclosing repository
 *   GIT_CONFIG_NOSYSTEM      1, so /etc/gitconfig is not read
 *   RUSTUP_AUTO_INSTALL      0: HOME is empty here, so a rustup proxy would otherwise download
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
  const tools = Array.isArray(decl.tools) ? decl.tools : [];
  if (!names(decl.tools)) problems.push('tools is not a list of names');
  // runner and launcher: each name with its one-line reason; a name is exact (no pattern).
  for (const field of ['runner', 'launcher']) {
    const value = decl[field];
    if (!value || typeof value !== 'object' || Array.isArray(value)) { problems.push(`${field} is not an object of names and reasons`); continue; }
    for (const [name, reason] of Object.entries(value)) {
      if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) problems.push(`${field}.${name} is not an exact variable name`);
      if (typeof reason !== 'string' || !reason.trim()) problems.push(`${field}.${name} has no reason`);
    }
  }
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
  // versions: a tool not from a bin store is keyed by the token its pattern matches in `--version`.
  const versions = decl.versions;
  if (!versions || typeof versions !== 'object' || Array.isArray(versions)) problems.push('versions is not an object');
  for (const [name, pattern] of Object.entries(versions || {})) {
    if (!tools.includes(name)) problems.push(`versions.${name} names no declared tool`);
    try { if (typeof pattern !== 'string') throw new Error(); new RegExp(pattern, 'm'); } catch { problems.push(`versions.${name} is not a pattern`); }
  }
  for (const name of Object.keys(decl.toolDirs || {})) {
    if (!tools.includes(name)) problems.push(`toolDirs.${name} names no declared tool`);
  }
  return problems;
}

/** The declaration for `project` read from `root`'s working tree; null when the project declares none. */
export function envelopeDeclaration(project, root) {
  const list = ENVELOPE_LISTS[project?.name];
  if (!list) return null;
  try {
    const suite = JSON.parse(readFileSync(resolve(root, list), 'utf8'));
    return { list, decl: suite.treeEnv, tsx: usesTreeTsx(suite) };
  } catch (error) {
    return { list, decl: null, error: `${list} cannot be read (${String(error?.message || error).split('\n')[0]})` };
  }
}

/** The first file `name` resolves to on `pathValue`, skipping relative and node_modules entries. */
export function resolveTool(name, pathValue, { toolDir = null } = {}) {
  for (const dir of String(pathValue || '').split(':')) {
    if (!isAbsolute(dir) || /(^|\/)node_modules(\/|$)/.test(dir)) continue;
    let found = join(dir, name);
    try {
      // A wrapper the envelope wrote (wrappedTool) stands for the path it execs: the key and a reused
      // tool directory see the tool itself, never the wrapper. `toolDir`, when known, is the only
      // directory a wrapper is followed in.
      found = wrappedTool(found, { within: toolDir }) ?? found;
      const real = realpathSync(found);
      if (!statSync(real).isFile()) continue;
      accessSync(real, constants.X_OK);
      return { found, real };
    } catch { /* not here */ }
  }
  return null;
}

function removeOnExit(dir) {
  process.once('exit', () => { try { rmSync(dir, { recursive: true, force: true }); } catch { /* gone */ } });
}

const uidNow = () => (typeof process.getuid === 'function' ? process.getuid() : -1);

/**
 * The run's own directory under `base` (/var/tmp: outside /tmp, which another tool may turn into a
 * repository, and short, because a unix socket path is limited to about 108 bytes), one per process:
 *   <base>/gt-XXXXXX/        0755, owned by the runner, so no other user can plant an entry beside its own
 *   <base>/gt-XXXXXX/owner   the creating process's pid and start time
 *   <base>/gt-XXXXXX/tmp/    1777: TMPDIR for the run (a test may drop its uid, as in the named half)
 *   <base>/gt-XXXXXX/tools-* the tool directories
 * Removed when the process exits. A sweep removes another such directory only when it is this user's
 * and its recorded owner process is gone; a live owner, or one that cannot be read, is never swept.
 * Refused when any directory from it up to / holds a `.git`, here and whenever one is handed in.
 * Unkeyed: it is a per-run path.
 */
export const RUN_TEMP_BASE = '/var/tmp';
const RUN_TOP_PREFIX = 'gt-';
const OWNER_FILE = 'owner';
const runTops = new Map();
const sweptBases = new Set();

/** The first directory from `dir` up to / that holds a `.git` entry, or null. */
export function repositoryMarkerAbove(dir) {
  for (let at = dir; ; at = dirname(at)) {
    try { lstatSync(join(at, '.git')); return at; } catch { /* none here */ }
    if (at === dirname(at)) return null;
  }
}

/**
 * What /proc says of process `pid`: `{ gone: true }` only when its entry does not exist (ENOENT),
 * `{ start }` (field 22 of /proc/<pid>/stat) when it is there, else `{ unknown: why }`: any other
 * error, or a stat line that cannot be read, is no evidence either way.
 */
export function processState(pid, { read = path => readFileSync(path, 'utf8') } = {}) {
  if (!Number.isInteger(pid) || pid <= 0) return { unknown: 'not a pid' };
  let stat;
  try {
    stat = read(`/proc/${pid}/stat`);
  } catch (error) {
    return error?.code === 'ENOENT' ? { gone: true } : { unknown: error?.code || String(error?.message || error) };
  }
  const start = String(stat).slice(String(stat).lastIndexOf(')') + 2).split(' ')[19];
  return /^\d+$/.test(start || '') ? { start } : { unknown: 'unreadable stat line' };
}

/** The start time of process `pid`, or null when it cannot be read. */
export function processStart(pid) {
  return processState(pid).start ?? null;
}

function readOwner(top) {
  try {
    const owner = JSON.parse(readFileSync(join(top, OWNER_FILE), 'utf8'));
    return Number.isInteger(owner?.pid) && typeof owner.start === 'string' ? owner : null;
  } catch {
    return null;
  }
}

/**
 * Removes this user's run directories under `real` whose recorded owner process is gone, on positive
 * evidence only: its /proc entry does not exist, or it exists with another start time. An owner that
 * cannot be read, or a /proc read that fails any other way, keeps the directory.
 */
export function sweepRunTops(real, { state = processState } = {}) {
  const uid = uidNow();
  let names = [];
  try { names = readdirSync(real); } catch { return; }
  for (const name of names) {
    if (!name.startsWith(RUN_TOP_PREFIX)) continue;
    const top = join(real, name);
    try {
      const st = lstatSync(top);
      if (!st.isDirectory() || st.uid !== uid) continue;
      const owner = readOwner(top);
      if (!owner) continue;
      const now = state(owner.pid);
      const dead = now.gone === true || (typeof now.start === 'string' && now.start !== owner.start);
      if (dead) rmSync(top, { recursive: true, force: true });
    } catch { /* another run's, or gone */ }
  }
}

/** Whether `top` is a run directory as runTop makes them, under `realBase`, with no repository above it. */
export function validRunTop(top, realBase) {
  try {
    if (typeof top !== 'string' || realpathSync(top) !== top || dirname(top) !== realBase) return false;
    if (!top.slice(realBase.length + 1).startsWith(RUN_TOP_PREFIX)) return false;
    const st = lstatSync(top);
    if (!st.isDirectory() || st.uid !== uidNow() || (st.mode & 0o7777) !== 0o755) return false;
    for (const name of ['state', 'cache']) {
      const dir = lstatSync(join(top, name));
      if (!dir.isDirectory() || dir.uid !== uidNow() || (dir.mode & 0o7777) !== 0o700) return false;
    }
    const tmp = lstatSync(join(top, 'tmp'));
    if (!tmp.isDirectory() || tmp.uid !== uidNow() || (tmp.mode & 0o7777) !== 0o1777) return false;
    // From tmp/ itself up: a .git planted in tmp/ (1777) counts as much as one above the base.
    return repositoryMarkerAbove(join(top, 'tmp')) === null;
  } catch {
    return false;
  }
}

/** This process's run directory under `base`, made once. Throws with the reason it cannot be. */
export function runTop(base = RUN_TEMP_BASE) {
  const real = realpathSync(base);
  const known = runTops.get(real);
  if (known && validRunTop(known, real)) return known;
  const marker = repositoryMarkerAbove(real);
  if (marker) throw new Error(`${marker}/.git makes ${real} part of a repository`);
  if (!sweptBases.has(real)) { sweptBases.add(real); sweepRunTops(real); }
  const top = mkdtempSync(join(real, RUN_TOP_PREFIX));
  removeOnExit(top);
  chmodSync(top, 0o755);
  const fd = openSync(join(top, OWNER_FILE), constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | constants.O_NOFOLLOW, 0o644);
  try { writeSync(fd, JSON.stringify({ pid: process.pid, start: processStart(process.pid) })); } finally { closeSync(fd); }
  for (const name of ['state', 'cache']) mkdirSync(join(top, name), { mode: 0o700 });
  mkdirSync(join(top, 'tmp'));
  chmodSync(join(top, 'tmp'), 0o1777);
  runTops.set(real, top);
  return top;
}

/** Whether `dir` holds exactly one wrapper per tool, each exec'ing the path that tool was found at. */
function toolDirMatches(dir, links) {
  try {
    if (readdirSync(dir).sort().join('\0') !== Object.keys(links).sort().join('\0')) return false;
    return Object.entries(links).every(([name, found]) => readFileSync(join(dir, name), 'utf8') === toolWrapper(found));
  } catch {
    return false;
  }
}

/** The tool directory for these links inside `top`: the handed one when it is there and matches, else made. */
function toolDirFor(links, handed, top) {
  if (handed && dirname(handed) === top && toolDirMatches(handed, links)) return handed;
  const signature = createHash('sha256').update(JSON.stringify(Object.entries(links).sort())).digest('hex').slice(0, 12);
  const dir = join(top, `tools-${signature}`);
  if (toolDirMatches(dir, links)) return dir;
  mkdirSync(dir, { mode: 0o755 });
  for (const [name, found] of Object.entries(links)) writeFileSync(join(dir, name), toolWrapper(found), { mode: 0o755 });
  return dir;
}

function copyNamed(base, names, into) {
  for (const name of names) if (base[name] !== undefined && base[name] !== '') into[name] = base[name];
  return into;
}

/** The env deviceHead reads the head from: where the launcher and store are, and nothing it would record into. */
function headEnv(env) {
  const out = {};
  for (const name of ['PATH', 'HOME', 'EPR_STORE', 'BIN_STORE']) if (env[name]) out[name] = env[name];
  return out;
}

/**
 * The directory pnpm caches registry metadata in for a caller with `base`: its environment setting,
 * else pnpm's Linux default; null when none can be named. A `cacheDir` in pnpm's own config file is
 * not read, and the variable set from this answer overrides it. A pnpm that is not the release package.json
 * pins resolves that release before it prints even a version, from this metadata. In a directory made
 * for the run that is a registry request every time, and one dropped request waits out pnpm's 10 s
 * first retry, which is the whole version probe (observed 2026-12-22: eight requests cold, none warm).
 * A device whose own cache lacks an entry still asks the registry for it.
 */
export function pnpmCacheDir(base) {
  if (isAbsolute(base.pnpm_config_cache_dir || '')) return base.pnpm_config_cache_dir;
  if (isAbsolute(base.XDG_CACHE_HOME || '')) return join(base.XDG_CACHE_HOME, 'pnpm');
  return isAbsolute(base.HOME || '') ? join(base.HOME, '.cache', 'pnpm') : null;
}

/**
 * The registry a pnpm started in `cwd` with `env` asks for its pinned release: the last `registry=` of the
 * nearest .npmrc that sets one, from `cwd` up and then HOME's, else npm's own. Read for a refusal line
 * alone, so it is the scheme, host and path: never credentials, a query, or any other line of the file.
 */
export function pnpmRegistry(env, cwd = process.cwd()) {
  const dirs = [];
  for (let dir = resolve(cwd); ; dir = dirname(dir)) { dirs.push(dir); if (dir === dirname(dir)) break; }
  if (isAbsolute(env.HOME || '')) dirs.push(env.HOME);
  for (const dir of dirs) {
    let text;
    try { text = readFileSync(join(dir, '.npmrc'), 'utf8'); } catch { continue; }
    const named = [...text.matchAll(/^[ \t]*registry[ \t]*=[ \t]*["']?([^\s"']+)/gm)].pop()?.[1];
    if (!named) continue;
    try {
      const url = new URL(named);
      return `${url.protocol}//${url.host}${url.pathname}`;
    } catch { return 'the registry that .npmrc names'; }
  }
  return 'https://registry.npmjs.org/';
}

/** What to do about a `<tool> --version` that printed nothing within its limit: no other version cures that. */
function timeoutCure(name, env) {
  if (name !== 'pnpm') return `it printed nothing in ${VERSION_PROBE_MS / 1000} s: run ${name} --version by hand to see what it waits for, then rerun: just gate orchestrator-tree`;
  return `a pnpm that is not the release package.json pins looks that release up before it prints a version: in its cache ${env.pnpm_config_cache_dir || 'directory, which could not be named'}, ` +
    `else from ${pnpmRegistry(env)}; check that the registry answers, run pnpm --version in this checkout once to fill that cache, then rerun: just gate orchestrator-tree`;
}

/**
 * The tree half's envelope over `base`. `stage` 'gate' is what gate-runner hands the launcher (and keys):
 * the declared variables, the runner's own `runner` names, and the tool directory's marker. 'tests' is
 * what suite-run hands the tests: the declared variables and the `launcher` names the gate's launcher
 * set. Returns `{ env, refused, toolDir }`; `refused` is the one line, or null.
 */
export function treeEnvelope(base, decl, { stage = 'gate', execPath = process.execPath, tempBase = RUN_TEMP_BASE, cargoEnv = null, run = spawnSync } = {}) {
  const refuse = (items, env = {}) => ({ env, refused: `${REFUSAL_PREFIX}: ${items.join('; ')}`, toolDir: null });
  const problems = declarationProblems(decl);
  if (problems.length) return refuse([`the treeEnv declaration in suite-reads.json is malformed (${problems.join(', ')}) (correct it and rerun: just gate orchestrator-tree)`]);
  const missing = [];
  const links = {};
  const exceptionDirs = [];
  // A declared tool is never shadowed: it resolves from the caller's PATH first, and the tool directory
  // comes first on the constructed PATH. Node's directory is searched only after the caller's PATH, so
  // a same-named program beside node (an image's own just) does not replace the one the caller pinned;
  // it is searched for a declared tool only and never put on the constructed PATH.
  const searchPath = [base.PATH || '', dirname(execPath)].join(':');
  for (const name of decl.tools) {
    const tool = resolveTool(name, searchPath, { toolDir: base[TREE_ENV_MARKER] || null });
    if (!tool) { missing.push(`${name} does not resolve on PATH (install ${name}, then rerun: just gate orchestrator-tree)`); continue; }
    // A tool that cannot work through a link is declared with its directory, by name and reason.
    if (Object.hasOwn(decl.toolDirs, name)) exceptionDirs.push(dirname(tool.found));
    else links[name] = tool.found;
  }
  // Node enters as one more wrapper, to the node running this (backlog row 228): its directory stays
  // off PATH, so a program beside it (npm, npx, corepack, an image's own tools) is not reachable. It is
  // not a declared tool and its key field is unchanged: envelopeRow names it by process.version.
  links.node = execPath;
  const carry = {};
  for (const [name] of Object.entries(decl.pass)) if (base[name]) carry[name] = base[name];
  if (missing.length) return refuse(missing);
  // The run directory: the gate's, handed to the tests in TMPDIR and checked again here; else this
  // process's own.
  let top;
  try {
    const realBase = realpathSync(tempBase);
    const handed = stage !== 'gate' && typeof base.TMPDIR === 'string' && base.TMPDIR.endsWith('/tmp') ? dirname(base.TMPDIR) : null;
    top = handed && validRunTop(handed, realBase) ? handed : runTop(tempBase);
  } catch (error) {
    return refuse([`no private temporary directory under ${tempBase} (${String(error?.message || error).split('\n')[0]}) (make ${tempBase} a writable directory outside every repository, then rerun: just gate orchestrator-tree)`]);
  }
  const toolDir = toolDirFor(links, base[TREE_ENV_MARKER] || null, top);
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
  // The runner's names reach the launcher only; the tests get the launcher's names, each declared.
  if (stage === 'gate') {
    copyNamed(base, Object.keys(decl.runner), carry);
    carry[TREE_ENV_MARKER] = toolDir;
  } else {
    copyNamed(base, Object.keys(decl.launcher), carry);
  }
  carry.TMPDIR = join(top, 'tmp');
  carry.XDG_STATE_HOME = join(top, 'state');
  carry.XDG_CACHE_HOME = join(top, 'cache');
  const pnpmCache = decl.tools.includes('pnpm') ? pnpmCacheDir(base) : null;
  if (pnpmCache) carry.pnpm_config_cache_dir = pnpmCache;
  // A refusal line inherited from a caller is never carried on.
  delete carry[ENVELOPE_REFUSED_ENV];
  if (stage !== 'gate') delete carry[TREE_ENV_MARKER];
  const env = constructEnv({ execPath, toolDirs: [toolDir, ...exceptionDirs], fixed: decl.fixed, carry, nodeDir: false });
  // The gate stage is what is keyed: each tool's identity must be known here, before anything runs, or
  // the envelope is not satisfied (never a run with no key).
  if (stage === 'gate') {
    const cargoJson = cargoEnv ? JSON.stringify(cargoEnv) : base.GATE_CARGO_ENV;
    try {
      declaredToolIdentities(decl, cargoJson ? { ...env, GATE_CARGO_ENV: cargoJson } : env, {
        tool: (name, real, toolEnv, options) => toolIdentity(name, real, toolEnv, { ...options, run }),
      });
    } catch (error) {
      return refuse([`${String(error?.message || error).split('\n')[0]} (${error?.cure || 'install one whose --version the pattern in suite-reads.json treeEnv.versions matches, or declare its pattern, then rerun: just gate orchestrator-tree'})`]);
    }
  }
  return { env, refused: null, toolDir };
}

/**
 * The gate stage for `project` over `base`: its envelope env, or a refused env carrying the line in
 * ENVELOPE_REFUSED_ENV; null when the project declares no envelope.
 */
export function gateEnvelope(project, base, root, { cargoEnv = null } = {}) {
  const declared = envelopeDeclaration(project, root);
  if (!declared) return null;
  if (declared.error) return { env: {}, refused: `${REFUSAL_PREFIX}: ${declared.error} (restore it and rerun: just gate ${project.name})` };
  const built = treeEnvelope(base, declared.decl, { stage: 'gate', cargoEnv });
  if (!built.refused && declared.tsx) {
    try {
      built.env[TREE_TSX_ENV] = treeLoaderDigest(root);
      if (base.GATE_RUN_KIND === 'carried') checkCarriedPackages('tree', built.env[TREE_TSX_ENV]);
    } catch (error) { return { env: {}, refused: REFUSAL_PREFIX + ': ' + error.message }; }
  }
  return built;
}

const hashes = new Map();

/**
 * sha256 of a file's bytes, at most once per process for one file as it is on disk (real path, size,
 * mtime, inode), held in memory only: nothing is written to a shared directory.
 */
export function fileSha256(path) {
  const real = realpathSync(path);
  const st = statSync(real);
  const id = [real, st.size, st.mtimeMs, st.ino].join('\0');
  const known = hashes.get(id);
  if (known) return known;
  const hash = createHash('sha256');
  const fd = openSync(real, 'r');
  try {
    const buffer = Buffer.alloc(1 << 22);
    for (let n; (n = readSync(fd, buffer, 0, buffer.length, null)) > 0;) hash.update(buffer.subarray(0, n));
  } finally {
    closeSync(fd);
  }
  const sha = hash.digest('hex');
  hashes.set(id, sha);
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

const CID = /^b[a-z2-7]{20,}$/;
const toolIdentities = new Map();

/** `<family>/<cid>` when `real` is a release file in a bin store (<store>/<family>/<cid>/<name>), else null. */
function storeResident(real) {
  const release = dirname(real);
  const family = dirname(release);
  if (!CID.test(release.slice(family.length + 1))) return null;
  try { statSync(join(family, 'current.json')); } catch { return null; }
  return `${family.slice(dirname(family).length + 1)}/${release.slice(family.length + 1)}`;
}

/** `<family>/<cid>` of the current release that holds `name`, for a tool run through the store's launcher. */
function launchedRelease(name, launcher) {
  const store = dirname(dirname(launcher));
  for (const family of readdirSync(store).sort()) {
    if (family === 'bin' || family === 'incoming') continue;
    try {
      const { cid } = JSON.parse(readFileSync(join(store, family, 'current.json'), 'utf8'));
      if (typeof cid === 'string' && CID.test(cid) && statSync(join(store, family, cid, name)).isFile()) return `${family}/${cid}`;
    } catch { /* not this family */ }
  }
  throw new Error(`${name} runs through ${launcher}, and no current release in ${store} holds it`);
}

/**
 * How long one `<tool> --version` may take. It ends a tool that waits on the network, not one that
 * waits for a core: pnpm needs 0.6 s alone on 8 cores and 6.2 s beside 24 busy loops, and the tree
 * half's own load can pass 10 s.
 */
const VERSION_PROBE_MS = 30_000;
/** A version token: what a declared pattern may put in the key. No path, host or space fits it. */
const VERSION_TOKEN = /^[0-9A-Za-z][0-9A-Za-z.+_-]{0,63}$/;

/**
 * A declared tool's identity, as the key names it: `{ store: '<family>/<cid>' }` when it comes from a
 * bin store (directly, or through the store's launcher, as its current release), else
 * `{ version: <token> }`, the token the tool's declared pattern (treeEnv.versions) matches in what
 * `<tool> --version` prints (its first group, else the whole match), from one bounded call per
 * process for the file as it is on disk under that cargo env. Only the token enters the key, never
 * the rest of the output (paths, hosts, dates). Throws when neither can be read, when the tool has no
 * pattern, or when the match is no plain token: an unknown identity, which the envelope refuses. A
 * system tool's bytes are not keyed, only its reported version.
 */
export function toolIdentity(name, real, env, { run = spawnSync, invoke = real, pattern = null } = {}) {
  const st = statSync(real);
  let cargoEnv = {};
  try { cargoEnv = JSON.parse(env.GATE_CARGO_ENV || '{}') || {}; } catch { /* none */ }
  const id = [name, real, st.size, st.mtimeMs, st.ino, pattern ?? '', JSON.stringify(cargoEnv)].join('\0');
  const known = toolIdentities.get(id);
  if (known) return known;
  let identity;
  const resident = real.endsWith('/bin/bin-launch') ? launchedRelease(name, real) : storeResident(real);
  if (resident) {
    identity = { store: resident };
  } else {
    if (typeof pattern !== 'string') throw new Error(`${name} is not from a bin store and declares no version pattern`);
    // Called by its own name (`invoke`, the run's link), since rustup's proxies dispatch on it, under the
    // cargo env the run gets, so cargo and rustc report the pinned toolchain.
    const result = run(invoke, ['--version'], { env: { ...env, ...cargoEnv }, encoding: 'utf8', timeout: VERSION_PROBE_MS, maxBuffer: 1 << 20 });
    if (result.error?.code === 'ETIMEDOUT') {
      throw Object.assign(new Error(`${name} --version did not run (ETIMEDOUT)`), { cure: timeoutCure(name, env) });
    }
    if (result.error || result.status !== 0) {
      throw new Error(`${name} --version ${result.error ? `did not run (${result.error.code || result.error.message})` : `exited ${result.status}`}`);
    }
    const match = String(result.stdout || '').match(new RegExp(pattern, 'm'));
    const token = match ? (match[1] ?? match[0]) : null;
    if (!token || !VERSION_TOKEN.test(token)) {
      throw new Error(`${name} --version printed no version its declared pattern matches as a plain token`);
    }
    identity = { version: token };
  }
  toolIdentities.set(id, identity);
  return identity;
}

/** Every declared tool's identity in `env`, or throws naming the first that is unknown. */
export function declaredToolIdentities(decl, env, { tool = toolIdentity } = {}) {
  const files = declaredToolFiles(decl, env);
  return Object.fromEntries(Object.keys(files).sort().map(name =>
    [name, tool(name, files[name].real, env, { invoke: files[name].found, pattern: decl.versions?.[name] ?? null })]));
}

/** Each declared tool in `env`: the path the run calls it by and its real file. */
function declaredToolFiles(decl, env) {
  const files = {};
  for (const name of decl.tools) {
    const found = resolveTool(name, env.PATH, { toolDir: env[TREE_ENV_MARKER] || null });
    if (!found) throw new Error(`${name} does not resolve`);
    files[name] = found;
  }
  return files;
}

/**
 * The key's envelope row: what of the environment the verdict depends on, with no device path in it.
 * `tools` names each declared tool's identity (toolIdentity). `epr` is 'tree-built' when no EPR_BIN is
 * given (the recipe builds this tree's epr), 'head' when the given epr is the head the key's device-epr
 * row already names (one fact, one field), else its identity. HOME and the stores enter by presence
 * only. No device path enters it: tools are a store CID or a plain version token (VERSION_TOKEN), the
 * epr a CID, 'head', 'tree-built' or a sha256, the rest declared names and values.
 */
export function envelopeRow(decl, env, { deviceEprHead = null, identity = eprIdentity, tool = toolIdentity } = {}) {
  // No EPR_BIN: the recipe builds this tree's epr, whose identity is the tree and toolchain the key holds.
  const epr = env.EPR_BIN ? identity(env.EPR_BIN, env) : 'tree-built';
  return {
    node: process.version,
    tools: declaredToolIdentities(decl, env, { tool }),
    toolDirs: Object.keys(decl.toolDirs).sort(),
    fixed: decl.fixed,
    present: Object.entries(decl.pass).filter(([name, how]) => how === 'presence' && env[name]).map(([name]) => name).sort(),
    epr: epr?.head && epr.head === deviceEprHead ? 'head' : epr,
  };
}
