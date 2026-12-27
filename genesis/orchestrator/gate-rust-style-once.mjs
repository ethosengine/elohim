// CD-rust-style-once: every cargo gate in one run reads the same scoped Rust style comparison,
// computed once for each baseline, tree, scope and checker.
//
// gate-runner.mjs runs `rust-style.sh --scope <project dir> [--head <GATE_COMMIT>]` before every
// cargo gate other than rust-style, before that gate's reuse decision. The comparison is a function
// of the baseline commit (merge-base of origin/dev and the head), the head's tree, the scope, the
// checker's own sources and its knobs. A pre-push starts one runner process per gate, so the result
// is shared through one directory per run (STYLE_ONCE_ENV), one file per comparison, named by the
// digest of its key and carrying the key itself. A reader re-derives the key and accepts a file only
// when the key, version and shape match; anything else is ignored and the gate computes, as before.
//
// Only a measured green (0) or red (1) with a readable device-epr observation is written: an
// unmeasured run (2, a signal, a stopped gate) stays the gate's own. A working-tree comparison (no
// GATE_COMMIT, as `just gate` runs it) is shared only while the tree is clean, because the HEAD tree
// it is keyed on does not cover dirt. Decides no verdict and changes no gate key: the gate's status
// is the comparison's status, read or computed.

import { createHash } from 'crypto';
import { spawnSync } from 'child_process';
import { readFileSync, readdirSync, realpathSync, renameSync, rmSync, statSync, writeFileSync } from 'fs';
import { join, resolve } from 'path';

export const STYLE_ONCE_ENV = 'GATE_RUST_STYLE_ONCE_DIR';
const VERSION = 1;
const ID = /^[0-9a-f]{64}$/;

// The checker the comparison runs: rust-style.sh builds it from these working-tree bytes with the
// toolchain pool-policy pins, so they are part of what was compared. The crate directory is walked
// whole (build output excluded), so a new source file moves the key without a list to maintain.
const CHECKER_FILES = [
  '.cargo/config.toml',
  'genesis/agentic/pool-policy.json',
  'genesis/agentic/bin/pool-lib.sh',
  'genesis/orchestrator/rust-style.sh',
  'genesis/orchestrator/rust-style-build-env.sh',
];
const CHECKER_TREE = 'genesis/orchestrator/rust-style';

function git(spawn, root, args) {
  const result = spawn('git', args, { cwd: root, encoding: 'utf8' });
  if (result?.status !== 0) {
    throw new Error(`git ${args.join(' ')}: ${String(result?.stderr || result?.error?.message || `exit ${result?.status}`).trim().split('\n')[0]}`);
  }
  return String(result.stdout || '').trim();
}

function sha256(text) {
  return createHash('sha256').update(text).digest('hex');
}

function checkerFiles(root) {
  const files = [...CHECKER_FILES];
  const walk = rel => {
    let names;
    try { names = readdirSync(resolve(root, rel), { withFileTypes: true }); } catch { return; }
    for (const entry of names.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0))) {
      if (entry.name === 'target' || entry.name === '.git') continue;
      const path = `${rel}/${entry.name}`;
      if (entry.isDirectory()) walk(path);
      else files.push(path);
    }
  };
  walk(CHECKER_TREE);
  return files;
}

/** One digest over the checker's working-tree bytes; an absent file is part of the digest. */
export function checkerDigest(root) {
  const hash = createHash('sha256');
  for (const path of checkerFiles(root)) {
    let bytes = null;
    try { bytes = readFileSync(resolve(root, path)); } catch (error) {
      if (error?.code !== 'ENOENT') throw error;
    }
    hash.update(`${path}\0${bytes === null ? 'absent' : `${bytes.length}\0`}`);
    if (bytes !== null) hash.update(bytes);
    hash.update('\0');
  }
  return hash.digest('hex');
}

// The environment the checker may read: PATH (which git and cargo), Git's own variables and the
// rust-style knobs. Cargo variables are reset by rust-style.sh, and a build they break exits 2,
// which is never shared.
function knobs(childEnv = {}) {
  const picked = {};
  for (const name of Object.keys(childEnv).sort()) {
    if (name === 'PATH' || name.startsWith('GIT_') || name.startsWith('RUST_STYLE_')) picked[name] = String(childEnv[name]);
  }
  return sha256(JSON.stringify(picked));
}

/**
 * The identity of one scoped comparison, or `{ key: null, why }` when it cannot be named (the gate
 * then computes and shares nothing). `env` is the runner's (GATE_COMMIT), `childEnv` the checker's.
 */
export function styleComparisonKey({ root, env = {}, childEnv = {}, scope, args = [], spawn = spawnSync }) {
  try {
    const commitMode = Boolean(env.GATE_COMMIT);
    const headRef = commitMode ? env.GATE_COMMIT : 'HEAD';
    if (!commitMode) {
      // The checker reads the working tree (tracked and untracked, not ignored); submodules are opaque
      // gitlinks to it. Any change at all means the HEAD tree does not stand for what it would read.
      const status = git(spawn, root, ['status', '--porcelain=v1', '-z', '--untracked-files=all', '--ignore-submodules=all']);
      if (status) return { key: null, why: 'the working tree has uncommitted changes, which no shared result may stand for' };
    }
    const head = git(spawn, root, ['rev-parse', '--verify', '--quiet', `${headRef}^{commit}`]);
    const tree = git(spawn, root, ['rev-parse', '--verify', '--quiet', `${head}^{tree}`]);
    // rust-style.sh passes no --base: the checker's default is merge-base(origin/dev, head).
    const dev = git(spawn, root, ['rev-parse', '--verify', '--quiet', 'origin/dev^{commit}']);
    const base = git(spawn, root, ['merge-base', dev, head]);
    if (![head, tree, dev, base].every(value => /^[0-9a-f]{40}([0-9a-f]{24})?$/.test(value))) {
      return { key: null, why: 'Git returned an object name that is not one' };
    }
    const key = {
      version: VERSION,
      root: realpathSync(root),
      mode: commitMode ? 'commit' : 'working-tree',
      base,
      tree,
      scope: String(scope),
      args: args.map(String),
      checker: checkerDigest(root),
      env: knobs(childEnv),
    };
    return { key, id: sha256(JSON.stringify(key)) };
  } catch (error) {
    return { key: null, why: String(error?.message || error).split('\n')[0] };
  }
}

function validObservation(observation) {
  if (!observation || typeof observation !== 'object' || !Array.isArray(observation.reads)) return false;
  const text = value => typeof value === 'string' && value.length > 0;
  return observation.reads.every(read => read && typeof read === 'object'
    && text(read.store) && text(read.argv1) && typeof read.cwd === 'string');
}

function shareable(result) {
  return (result.status === 0 || result.status === 1) && validObservation(result.observation)
    && typeof result.stdout === 'string' && typeof result.stderr === 'string'
    && typeof result.computedBy === 'string';
}

/** The shared result for `named` (a styleComparisonKey answer) in `dir`, or null: then compute. */
export function readStyleResult(dir, named) {
  if (!dir || !named?.key || !ID.test(named.id || '')) return null;
  let record;
  try { record = JSON.parse(readFileSync(join(dir, `${named.id}.json`), 'utf8')); } catch { return null; }
  if (!record || typeof record !== 'object' || record.version !== VERSION || record.id !== named.id) return null;
  if (JSON.stringify(record.key) !== JSON.stringify(named.key)) return null;
  if (!shareable(record)) return null;
  return record;
}

/** Writes a measured comparison for later gates of the run; false when it is not shareable or cannot be written. */
export function writeStyleResult(dir, named, result) {
  if (!dir || !named?.key || !ID.test(named.id || '') || !shareable(result)) return false;
  try {
    if (!statSync(dir).isDirectory()) return false;
  } catch { return false; }
  const path = join(dir, `${named.id}.json`);
  const temporary = `${path}.${process.pid}.tmp`;
  const record = {
    version: VERSION, id: named.id, key: named.key, status: result.status,
    observation: { reads: result.observation.reads }, stdout: result.stdout, stderr: result.stderr,
    computedBy: result.computedBy,
  };
  try {
    writeFileSync(temporary, `${JSON.stringify(record)}\n`, { flag: 'wx' });
    renameSync(temporary, path);
    return true;
  } catch {
    try { rmSync(temporary, { force: true }); } catch { /* nothing was written */ }
    return false;
  }
}

// The paired oracle compares serialized reports in the checker itself. Refuse
// the whole batch on an omitted scope or a red hidden by an aggregate green.
export function preparedBatch(batch, scopes, base, head, exit) {
  if (batch?.preparations !== 1 || typeof batch.method !== 'string' || !batch.method.trim() ||
      ![batch.parsed_sources, batch.companion_parses, batch.prepared_ms].every(n => Number.isSafeInteger(n) && n >= 0) ||
      !Array.isArray(batch.scopes) || !scopes.size || batch.scopes.length !== scopes.size ||
      ![0, 1].includes(exit)) return false;
  // Standalone runs can leave both refs implicit. The native reader resolves
  // them once, so even then every scope must report the same pair.
  const first = batch.scopes[0]?.report;
  base ??= first?.base;
  head ??= first?.head;
  if (![base, head].every(ref => typeof ref === 'string' && ref.trim())) return false;
  const pending = new Set(scopes);
  let worst = 0;
  for (const row of batch.scopes) {
    if (typeof row?.scope !== 'string' || !row.scope || !pending.delete(row.scope) ||
        'error' in row || 'checks_error' in row || Object.keys(row.checks ?? {}).length !== 2) return false;
    const reports = [row.report, row.checks?.['RS-SAF-01'], row.checks?.['RS-FMT-02']];
    if (!reports.every(report => report?.version === 1 && Array.isArray(report.failures) &&
        Array.isArray(report.findings) && Number.isSafeInteger(report.scanned_files) && report.scanned_files >= 0 &&
        report.crates && typeof report.crates === 'object' && !Array.isArray(report.crates) &&
        typeof report.enrollment === 'boolean' && report.effective_policy?.version === 1 &&
        report.base === base && report.head === head)) return false;
    const status = Number(reports.some(report => report.failures.length));
    if (row.primary_status !== Number(row.report.failures.length > 0) || row.status !== status) return false;
    worst = Math.max(worst, status);
  }
  return worst === exit && pending.size === 0;
}

export function sealPreparation(batch) {
  return { ...batch, digest: sha256(JSON.stringify(batch)) };
}

export function intactPreparation(prepared) {
  if (!Array.isArray(prepared?.scopes)) return false;
  const { digest, ...batch } = prepared;
  if (digest !== sha256(JSON.stringify(batch))) return false;
  // A matching checksum alone does not establish that a saved report is complete.
  const scopes = new Set(batch.scopes.map(row => row?.scope));
  const status = Number(batch.scopes.some(row => row?.status === 1));
  return preparedBatch(batch, scopes, undefined, undefined, status);
}
