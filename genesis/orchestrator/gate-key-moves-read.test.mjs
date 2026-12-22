// CD-key-moves, the declared-read half (genesis/orchestrator/.epr-meta/push-gate-pays-once.stations.md).
//
// For every gate in pool-policy.json gate_reuse.projects: take one read the gate's real reuse key
// names (an audited or `// gate-reads:` read, a suite-reads.json read, or the whole tree for a gate
// whose reads cannot be named) preferably outside declared inputs, the gate's own
// directory (the key's dirTree row holds that) and other rows of the key, change
// it in a commit made beside HEAD, and require the key GATE_EVIDENCE=reuse decides on
// (gate-evidence.mjs gateKeyMaterial, the closure gateEvidence looks up) to move through its `reads`
// row. A gate whose key names no such read is reported as having no read outside its inputs; a gate
// with no step fingerprints must remain ineligible and move only its tree-bound landing identity.
// The mutated commit is never checked out in this checkout: its
// objects are written loose (no ref names them) and the key reads it as it reads any commit. A gate
// keyed on a native source closure (usesNativeClosure: the evaluator reads a clean checkout at the
// gated commit) is keyed in a scratch linked worktree under genesis/local-dev, removed afterwards.
//
// The station's own Verify is the fixture test at the end: a gate whose key ignores a declared read
// makes this check report it held, and the same gate under the real key moves.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { spawn as spawnAsync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { COMPILER_GATE_INPUTS, gateKeyMaterial, resolveBin } from './gate-evidence.mjs';
import { RECIPE_PROGRAMS } from './gate-governance-paths.mjs';
import { SUITE_READ_LISTS, isReadPattern } from './gate-input-audit.mjs';
import { narrowProject, narrowReading } from './gate-read-narrow.mjs';
import { gateChildEnv } from './gate-runner.mjs';
import { usesNativeClosure } from './gate-source-state.mjs';
import { envelopeDeclaration } from './suite-env.mjs';
import { stageTreeLoader, treeLoaderDigest } from './suite-inventory.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';

const SELF = fileURLToPath(import.meta.url);
const REPO = realpathSync(resolve(dirname(SELF), '../..'));
const WORKER = process.argv.includes('--worker');
const JOBS = 6;

// A gate whose key is known not to move for its read, with the finding that names it. Empty: every
// enrolled gate's key moved when this was written. An entry here turns that gate's red into a
// reported expected failure; it never removes the gate from the check.
const EXPECTED_HELD = Object.freeze({});

// ---------------------------------------------------------------------------------------------
// git plumbing: no ref, no working tree and no index of this checkout is touched.

function cleanEnv(extra = {}) {
  const env = { ...process.env };
  for (const k of Object.keys(env)) {
    if (/^GIT_(DIR|WORK_TREE|INDEX_FILE|PREFIX|OBJECT_DIRECTORY|ALTERNATE_OBJECT_DIRECTORIES|CONFIG_PARAMETERS|CONFIG_COUNT|CONFIG_KEY_\d+|CONFIG_VALUE_\d+)$/.test(k)) delete env[k];
  }
  return { ...env, ...extra };
}

function git(root, args, { input, env = {}, encoding = 'utf8' } = {}) {
  const r = spawnSync('git', args, { cwd: root, env: cleanEnv(env), input, encoding, maxBuffer: 256 * 1024 * 1024 });
  if (r.status !== 0) throw new Error(`git ${args.join(' ')} failed: ${String(r.stderr || r.error?.message || r.status).trim()}`);
  return r.stdout;
}

/** path -> { mode, type, oid } for every entry (trees included) of `commit`. */
function listing(root, commit) {
  const out = new Map();
  for (const entry of git(root, ['ls-tree', '-r', '-t', '-z', '--full-tree', commit]).split('\0')) {
    if (!entry) continue;
    const tab = entry.indexOf('\t');
    const [mode, type, oid] = entry.slice(0, tab).split(' ');
    out.set(entry.slice(tab + 1), { mode, type, oid });
  }
  return out;
}

/**
 * A commit whose tree is `base`'s with one blob changed (a marker line appended), parented on
 * `base`. Deterministic: the same base and path give the same commit, so reruns write no new objects.
 */
function mutatedCommit(root, base, path, scratch) {
  const entries = listing(root, base);
  const entry = entries.get(path);
  if (!entry || entry.type !== 'blob') throw new Error(`${path} is not a blob at ${base}`);
  const bytes = spawnSync('git', ['cat-file', 'blob', entry.oid], { cwd: root, env: cleanEnv(), maxBuffer: 256 * 1024 * 1024 }).stdout;
  const changed = Buffer.concat([bytes, Buffer.from('\ngate-key-moves-read mutation\n')]);
  const blob = git(root, ['hash-object', '-w', '--stdin'], { input: changed }).trim();
  mkdirSync(scratch, { recursive: true });
  const index = join(scratch, `index-${process.pid}-${createHash('sha256').update(path).digest('hex').slice(0, 12)}`);
  try {
    git(root, ['read-tree', base], { env: { GIT_INDEX_FILE: index } });
    git(root, ['update-index', '--cacheinfo', `${entry.mode},${blob},${path}`], { env: { GIT_INDEX_FILE: index } });
    const tree = git(root, ['write-tree'], { env: { GIT_INDEX_FILE: index } }).trim();
    const who = { GIT_AUTHOR_NAME: 'gate-key-moves-read', GIT_AUTHOR_EMAIL: 'gate-key-moves-read@invalid',
      GIT_COMMITTER_NAME: 'gate-key-moves-read', GIT_COMMITTER_EMAIL: 'gate-key-moves-read@invalid',
      GIT_AUTHOR_DATE: '2000-01-01T00:00:00Z', GIT_COMMITTER_DATE: '2000-01-01T00:00:00Z' };
    return git(root, ['-c', 'commit.gpgsign=false', 'commit-tree', tree, '-p', base, '-m', `gate-key-moves-read: ${path}`], { env: who }).trim();
  } finally {
    rmSync(index, { force: true });
  }
}

/**
 * spawnSync for the key computation, answering two read-only git forms from object identity: `git
 * show <sha>:<path>` of a blob (its bytes are its oid's, at any commit) and `git rev-parse
 * <sha>:<path>` (the oid the commit's own listing names). Every other call, and any path the
 * listing does not hold, runs as given. The key code is unchanged; this only spares re-reading the
 * same blob for the mutated commit. The fixture test checks it against plain spawnSync.
 */
export function objectCachedSpawn(root) {
  const listings = new Map();
  const contents = new Map();
  const at = commit => {
    if (!listings.has(commit)) listings.set(commit, listing(root, commit));
    return listings.get(commit);
  };
  return (bin, args, options = {}) => {
    if (bin === 'git' && args.length === 2 && (args[0] === 'show' || args[0] === 'rev-parse')) {
      const m = /^([0-9a-f]{40,64}):(.+)$/.exec(args[1]);
      if (m && resolve(options.cwd || '.') === resolve(root)) {
        const entry = at(m[1]).get(m[2]);
        if (entry && args[0] === 'rev-parse') return { status: 0, stdout: `${entry.oid}\n`, stderr: '', signal: null, output: [] };
        if (entry && entry.type === 'blob') {
          const key = `${entry.oid}\0${options.encoding || ''}`;
          if (!contents.has(key)) {
            const r = spawnSync(bin, args, options);
            if (r.status !== 0) return r;
            contents.set(key, r);
          }
          return contents.get(key);
        }
      }
    }
    return spawnSync(bin, args, options);
  };
}

// ---------------------------------------------------------------------------------------------
// What a gate declares, and which of its reads may be changed for this check.

/** A manifest glob as a regular expression: `**` any depth, `*` and `?` within one segment. */
function globRegex(glob) {
  let out = '';
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === '*' && glob[i + 1] === '*') {
      if (glob[i + 2] === '/') { out += '(?:.*/)?'; i += 2; } else { out += '.*'; i += 1; }
    } else if (c === '*') out += '[^/]*';
    else if (c === '?') out += '[^/]';
    else out += c.replace(/[.+^${}()|[\]\\]/g, '\\$&');
  }
  return new RegExp(`^${out}$`);
}

/**
 * Conservative: a path is a declared input when a declared glob matches it or any directory above
 * it. Wider than brit may be, which only removes candidates; it never lets an input count as a read.
 */
export function coveredByInputs(globs, path) {
  const regexes = globs.map(globRegex);
  const parts = path.split('/');
  for (let n = parts.length; n > 0; n--) {
    const prefix = parts.slice(0, n).join('/');
    if (regexes.some(re => re.test(prefix))) return true;
  }
  return false;
}

/** Every input the gate declares at `commit`: its steps' sources and buildProcess, and its gate inputs. */
function declaredInputs(project, root, commit) {
  const rel = project.manifestPath.replace(/^\.\//, '');
  const manifest = JSON.parse(git(root, ['show', `${commit}:${rel}`]));
  const globs = [];
  for (const step of project.steps || []) {
    const inputs = manifest.steps?.[step]?.inputs || {};
    globs.push(...(inputs.sources || []), ...(inputs.buildProcess || []));
  }
  globs.push(...(project.inputs?.sources || []), ...(project.inputs?.buildProcess || []));
  return globs;
}

/** Files other rows of the key name: changing one would move the key for a reason that is not a read. */
function otherRowPaths(project) {
  const rel = project.manifestPath.replace(/^\.\//, '');
  return new Set([rel, 'justfile', `${project.dir}/justfile`, 'genesis/orchestrator/run-local-gate.sh',
    '.cargo/config.toml', ...COMPILER_GATE_INPUTS, ...(RECIPE_PROGRAMS[project.run?.recipe] || []),
    ...(SUITE_READ_LISTS[project.name] ? [SUITE_READ_LISTS[project.name]] : [])]);
}

const isHabitAtom = path => /(^|\/)\.epr-meta\/[^/]+\.habit\.md$/.test(path);
const inside = (dir, path) => dir === '.' || path === dir || path.startsWith(`${dir}/`);

/**
 * The read to change and the blob that carries it, or null. Exact file reads first, then
 * directories, then `**\/<name>` walks; within each, paths outside dot-directories first, sorted. A tree-scoped key's read is the
 * whole tree: the first tracked blob outside the gate's inputs and directory stands for it.
 */
export function chooseRead({ project, closure, root, commit }) {
  const entries = listing(root, commit);
  const inputs = declaredInputs(project, root, commit);
  const other = otherRowPaths(project);
  const dirIsRoot = project.dir === '.';
  const usable = path => {
    const e = entries.get(path);
    return e && e.type === 'blob' && e.mode !== '120000' && !coveredByInputs(inputs, path) && !other.has(path)
      && !path.endsWith('/build-manifest.json') && path !== 'build-manifest.json'
      && !isHabitAtom(path) && (dirIsRoot || !inside(project.dir, path));
  };
  const blobs = [...entries.keys()].filter(p => entries.get(p).type === 'blob').sort();
  if (closure.reads?.scope === 'tree') {
    const path = blobs.find(p => !p.startsWith('.') && usable(p)) || blobs.find(usable);
    return path ? { read: '. (tree scope)', path } : null;
  }
  const reads = (closure.reads?.oids || []).map(row => row.path);
  // Within a class, a path outside dot-directories first: it names the gate's own kind of read.
  const rank = read => (isReadPattern(read) ? 4 : entries.get(read)?.type === 'tree' ? 2 : 0) + (read.startsWith('.') ? 1 : 0);
  for (const read of [...reads].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b))) {
    if (isReadPattern(read)) {
      const name = read.slice(3);
      const path = blobs.find(p => (p === name || p.endsWith(`/${name}`)) && usable(p));
      if (path) return { read, path };
      continue;
    }
    const e = entries.get(read);
    if (!e) continue;
    if (e.type === 'blob' && usable(read)) return { read, path: read };
    if (e.type === 'tree') {
      const path = blobs.find(p => p.startsWith(`${read}/`) && usable(p));
      if (path) return { read, path };
    }
  }
  // Some gates name only reads that are already inputs (rust-style-checker).
  // Require the reads row itself to change even when another row moves too.
  const overlap = reads.find(path => entries.get(path)?.type === 'blob'
    && entries.get(path).mode !== '120000' && !isHabitAtom(path) && !other.has(path));
  return overlap ? { read: overlap, path: overlap, overlap: true } : null;
}

/** Top-level rows of the closure material that differ between two keys. */
function changedRows(a, b) {
  const x = JSON.parse(a);
  const y = JSON.parse(b);
  return [...new Set([...Object.keys(x), ...Object.keys(y)])].filter(k => JSON.stringify(x[k]) !== JSON.stringify(y[k])).sort();
}

/**
 * One gate's check. `keyOf` is the key under test (gateKeyMaterial unless a fixture says
 * otherwise). Status: moved | held | no-read | unavailable.
 */
export function checkGate(project, { root, commit, scratch, keyOf = gateKeyMaterial, spawn = objectCachedSpawn(root), shared = {}, baseEnv = process.env }) {
  const started = Date.now();
  const env = gateChildEnv(project, baseEnv, root, { warn: () => {} });
  let cargoEnv = {};
  try { cargoEnv = JSON.parse(env.GATE_CARGO_ENV || '{}'); } catch { cargoEnv = {}; }
  const landingOnly = project.steps.length === 0;
  const key = c => {
    const options = { env, root, commit: c, cargoEnv, spawn, shared };
    const reuse = keyOf(project, options);
    if (!landingOnly) return reuse;
    assert.ok(!reuse.key);
    assert.match(reuse.line, /gate-only inputs, no step fingerprint/);
    return keyOf(project, { ...options, landingIntent: true });
  };
  const done = row => ({ gate: project.name, landingOnly, seconds: (Date.now() - started) / 1000, ...row });
  const base = key(commit);
  if (!base.key) return done({ status: 'unavailable', line: base.line });
  const chosen = chooseRead({ project, closure: base, root, commit });
  if (!chosen) {
    if (base.reads?.scope !== 'paths' || base.reads.oids.length) {
      return done({ status: 'unavailable', line: 'no mutation selected for nonempty reads' });
    }
    return done({ status: 'no-read', scope: base.scope, line: 'empty audited read set' });
  }
  const mutated = mutatedCommit(root, commit, chosen.path, scratch);
  return { mutated, chosen, base, finish: moved => {
    if (!moved.key) return done({ status: 'unavailable', ...chosen, scope: base.scope, line: `at the mutated commit: ${moved.line}` });
    const rows = changedRows(base.material, moved.material);
    const status = moved.key === base.key ? 'held' : rows.includes('reads') ? 'moved' : 'moved-elsewhere';
    return done({ status, ...chosen, scope: base.scope, rows, baseKey: base.key, movedKey: moved.key });
  }, key };
}

/** Run checkGate to the end in `root` (a checkout at `commit` already, for a native gate). */
export function runCheck(project, options) {
  const step = checkGate(project, options);
  if (!step.finish) return step;
  const { root } = options;
  if (options.checkout) {
    // The native evaluator reads the checkout: move the scratch worktree to the mutated commit and back.
    git(root, ['checkout', '-q', '--detach', step.mutated]);
    try { return step.finish(step.key(step.mutated)); } finally { git(root, ['checkout', '-q', '--detach', options.commit]); }
  }
  return step.finish(step.key(step.mutated));
}

/**
 * Station Attest-narrow-cargo-reads: the gate's real and shadow-narrowed key (gate-read-narrow.mjs) at
 * `commit` against a commit that changes one file of the narrowed crate. `{ file: reading.moved, omits }`.
 */
function checkNarrowed(project, { root, commit, scratch, spawn, files }) {
  const env = gateChildEnv(project, process.env, root, { warn: () => {} });
  const cargoEnv = JSON.parse(env.GATE_CARGO_ENV || '{}');
  const moved = {};
  let head = null;
  for (const file of files) {
    head = narrowReading(project, { root, env, cargoEnv, spawn, base: commit, commit: mutatedCommit(root, commit, file, scratch), changed: [file] });
    if (!head.moved) return { gate: project.name, why: head.why || head.baseWhy };
    moved[file] = head.moved;
  }
  return { gate: project.name, moved, blockers: head.narrow.blockers, omits: head.omits.map(row => row.path) };
}

// ---------------------------------------------------------------------------------------------
// Worker: one process per batch of gates, so the real key computations run side by side.

function workerMain() {
  const job = JSON.parse(readFileSync(0, 'utf8'));
  const registry = loadGateRegistry(job.root);
  const spawn = objectCachedSpawn(job.root);
  const shared = {};
  const results = [];
  for (const name of job.gates) {
    try {
      if (job.narrow) { results.push(checkNarrowed(registry.get(name), { ...job, spawn, files: job.narrow })); continue; }
      results.push(runCheck(registry.get(name), { root: job.root, commit: job.commit, scratch: job.scratch,
        spawn, shared, checkout: job.checkout }));
    } catch (error) {
      results.push({ gate: name, status: 'error', line: String(error?.stack || error) });
    }
  }
  process.stdout.write(JSON.stringify(results));
}

function runWorker(job) {
  return new Promise((done, fail) => {
    const child = spawnAsync(process.execPath, [SELF, '--worker'], { cwd: REPO, stdio: ['pipe', 'pipe', 'pipe'] });
    let out = '';
    let err = '';
    child.stdout.on('data', d => { out += d; });
    child.stderr.on('data', d => { err += d; });
    child.on('error', fail);
    child.on('close', code => {
      try { done(JSON.parse(out)); } catch {
        done(job.gates.map(gate => ({ gate, status: 'error', line: `worker exit ${code}: ${err.trim().split('\n').slice(-3).join(' | ')}` })));
      }
    });
    child.stdin.end(JSON.stringify(job));
  });
}

async function pool(jobs, limit) {
  const results = [];
  let next = 0;
  const lanes = Array.from({ length: Math.min(limit, jobs.length) }, async () => {
    while (next < jobs.length) results.push(...await jobs[next++]());
  });
  await Promise.all(lanes);
  return results;
}

/**
 * A clean linked worktree at `commit`. When a gate's envelope keys the tree loader, this checkout's
 * tsx closure is copied in by the suite's own stager (the bytes the tree half itself stages), so
 * the worktree's loader digest is this checkout's; node_modules is ignored, so it stays clean.
 */
function scratchWorktree(scratch, commit, { loader }) {
  const path = join(scratch, `wt-${process.pid}`);
  git(REPO, ['worktree', 'add', '-q', '--detach', path, commit]);
  if (loader) stageTreeLoader(REPO, path, treeLoaderDigest(REPO));
  return path;
}

function removeWorktree(path) {
  spawnSync('git', ['worktree', 'remove', '--force', path], { cwd: REPO, env: cleanEnv() });
  rmSync(path, { recursive: true, force: true });
  spawnSync('git', ['worktree', 'prune'], { cwd: REPO, env: cleanEnv() });
}

// ---------------------------------------------------------------------------------------------
// Tests

const fixtureDirs = [];
if (!WORKER) process.on('exit', () => { for (const d of fixtureDirs) rmSync(d, { recursive: true, force: true }); });

if (WORKER) {
  workerMain();
} else {
  test('every enrolled gate: changing a declared read moves the reads row', async t => {
    assert.ok(resolveBin('brit', ['BRIT_BIN']), 'brit not found (set BRIT_BIN or PATH)');
    const policy = JSON.parse(readFileSync(join(REPO, 'genesis/agentic/pool-policy.json'), 'utf8'));
    const enrolled = policy.gate_reuse?.projects;
    assert.ok(Array.isArray(enrolled) && enrolled.length > 0, 'pool-policy.json gate_reuse.projects is empty');
    const registry = loadGateRegistry(REPO);
    for (const name of enrolled) assert.ok(registry.has(name), `enrolled gate ${name} is in no build-manifest.json`);
    const commit = git(REPO, ['rev-parse', 'HEAD^{commit}']).trim();
    const scratch = join(REPO, 'genesis', 'local-dev', 'gate-key-moves-read');
    mkdirSync(scratch, { recursive: true });

    const native = enrolled.filter(name => usesNativeClosure(registry.get(name)));
    const plain = enrolled.filter(name => !native.includes(name));
    let worktree = null;
    const jobs = plain.map(name => () => runWorker({ root: REPO, commit, scratch, gates: [name] }));
    if (native.length) {
      jobs.unshift(async () => {
        try {
          worktree = scratchWorktree(scratch, commit, {
            loader: native.some(name => envelopeDeclaration(registry.get(name), REPO)?.tsx),
          });
        } catch (error) {
          return native.map(gate => ({ gate, status: 'error', line: String(error?.message || error) }));
        }
        return runWorker({ root: worktree, commit, scratch, gates: native, checkout: true });
      });
    }
    let results;
    try {
      results = await pool(jobs, JOBS);
    } finally {
      if (worktree) removeWorktree(worktree);
    }

    const byGate = new Map(results.map(row => [row.gate, row]));
    assert.deepEqual([...byGate.keys()].sort(), [...enrolled].sort(), 'every enrolled gate has one result');
    const reds = [];
    for (const name of enrolled) {
      const row = byGate.get(name);
      if (row.landingOnly) t.diagnostic(`${name}: no step fingerprint, reuse ineligible, probing landing identity only`);
      if (row.overlap) t.diagnostic(`${name}: read also covered by inputs`);
      const what = row.path ? `${row.read}${row.path !== row.read ? ` (changed ${row.path})` : ''}` : '';
      t.diagnostic(`${name}: ${row.status}${what ? ` — ${what}` : ''}${row.rows ? ` [rows ${row.rows.join(',')}]` : ''}`
        + `${row.line ? ` — ${row.line}` : ''} (${row.seconds?.toFixed?.(1) ?? '?'} s)`);
      if (row.status === 'moved' || row.status === 'no-read') continue;
      if (row.status === 'held' && EXPECTED_HELD[name]) {
        t.diagnostic(`${name}: expected failure — ${EXPECTED_HELD[name]}`);
        continue;
      }
      reds.push(`${name}: ${row.status}${what ? ` for ${what}` : ''}${row.line ? ` (${row.line})` : ''}`);
    }
    for (const name of Object.keys(EXPECTED_HELD)) {
      if (byGate.get(name)?.status === 'moved') reds.push(`${name}: listed in EXPECTED_HELD but its key moved; remove the entry`);
    }
    assert.deepEqual(reds, [], `a reuse key did not move for a read outside its inputs:\n${reds.join('\n')}`);
  });

  // Station Attest-narrow-cargo-reads (shadow): a file inside the narrowed read moves the narrowed key
  // through BOTH rows that name the crate, and one no gate reads holds that key while the real key moves.
  // One row left whole, in either place, reds the last part; one dropped reds the first. The bridges'
  // `cargo fmt --all` formats the crate's tests, so there a test file moves the narrowed key as well.
  test('the narrowed key of each gate that declares device-runtime moves inside src and holds outside it', async t => {
    const crate = 'elohim/eprfs/device-runtime';
    const inside = `${crate}/src/lib.rs`;
    const formatted = `${crate}/tests/boundary.rs`;
    const outside = `${crate}/seam-registry.yaml`;
    const registry = loadGateRegistry(REPO);
    const gates = [...registry.values()].filter(project => narrowProject(project, { root: REPO })).map(project => project.name).sort();
    assert.deepEqual(gates, ['cargo-bridge', 'elohim-ark', 'elohim-storage', 'jenkins-bridge', 'steward-node']);
    const commit = git(REPO, ['rev-parse', 'HEAD^{commit}']).trim();
    const scratch = join(REPO, 'genesis', 'local-dev', 'gate-key-moves-read');
    mkdirSync(scratch, { recursive: true });
    const results = await pool(gates.map(name => () => runWorker({ root: REPO, commit, scratch, gates: [name], narrow: [inside, formatted, outside] })), JOBS);
    const side = ({ held, rows }) => (held ? 'held' : `moved ${rows.join(',')}`);
    for (const row of results) {
      assert.ok(row.moved, `${row.gate}: ${row.why || row.line}`);
      t.diagnostic(`${row.gate}: ${Object.entries(row.moved).map(([file, m]) => `${file}: real ${side(m.real)}, narrowed ${side(m.narrowed)}`).join('; ')}`
        + `${row.omits.length ? `; OMITS ${row.omits.join(' ')}` : ''}`);
      assert.deepEqual(row.blockers, [], `${row.gate}: a read still names the whole crate`);
      assert.deepEqual([side(row.moved[inside].real), side(row.moved[inside].narrowed)], ['moved reads,steps', 'moved reads,steps'], row.gate);
      assert.deepEqual(row.moved[inside].files, [inside], row.gate);
      assert.deepEqual([side(row.moved[outside].real), side(row.moved[outside].narrowed)], ['moved reads,steps', 'held'], row.gate);
      // A gate that leaves this list, or joins it, changes what its narrowed key must hold.
      const formats = ['cargo-bridge', 'jenkins-bridge'].includes(row.gate);
      assert.deepEqual([side(row.moved[formatted].real), side(row.moved[formatted].narrowed)],
        ['moved reads,steps', formats ? 'moved reads,steps' : 'held'], row.gate);
      assert.deepEqual(row.moved[formatted].files, formats ? [formatted] : [], row.gate);
      assert.deepEqual(row.omits, [], `${row.gate}: a file its recipe reads is in neither row`);
    }
  });

  // The station's Verify: the check fails for a gate whose key ignores a declared read.
  test('fixture: a key that ignores a declared read is held; the real key moves', () => {
    const britBin = resolveBin('brit', ['BRIT_BIN']);
    assert.ok(britBin, 'brit not found (set BRIT_BIN or PATH)');
    const root = realpathSync(mkdtempSync(join(tmpdir(), 'gate-key-moves-read-')));
    fixtureDirs.push(root);
    const put = (rel, text) => { mkdirSync(dirname(join(root, rel)), { recursive: true }); writeFileSync(join(root, rel), text); };
    put('.gitignore', '**/local-dev/\n');
    put('justfile', 'r:\n\ttrue\n');
    put('genesis/orchestrator/run-local-gate.sh', '#!/bin/sh\n');
    put('shared/data.json', '{"a":1}\n');
    put('crate/Cargo.toml', '[package]\nname = "fx"\nversion = "0.1.0"\nedition = "2021"\n');
    put('crate/src/lib.rs', 'pub const DATA: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../shared/data.json"));\n');
    put('build-manifest.json', JSON.stringify({
      manifestVersion: '1.0', pipeline: 'fx', description: 'fixture',
      steps: { build: { description: 'b', depends: [], executor: { stage: 's', function: null },
        outputs: { artifacts: [], verify: 'true' }, inputs: { sources: ['crate/**'], buildProcess: [] } } },
      gate: { projects: { fx: { dir: 'crate', steps: ['build'],
        run: { kind: 'root-just', recipe: 'r', cargo: { workspace: 'crate', profile: 'dev', rustflags: '' } } } } },
    }));
    const vcs = (...args) => git(root, ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args],
      { env: { HOME: root, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' } });
    vcs('init', '-q', '.');
    vcs('add', '-A');
    vcs('commit', '-q', '-m', 'fixture');
    const commit = vcs('rev-parse', 'HEAD').trim();
    const project = loadGateRegistry(root).get('fx');
    const scratch = join(root, 'local-dev');
    const baseEnv = { ...cleanEnv(), BRIT_BIN: britBin };

    const real = runCheck(project, { root, commit, scratch, baseEnv });
    assert.equal(real.status, 'moved', JSON.stringify(real));
    assert.equal(real.read, 'shared/data.json');
    assert.deepEqual(real.rows, ['reads']);

    // The defect the station names: a key whose material leaves out the reads row.
    const ignoresReads = (p, options) => {
      const closure = gateKeyMaterial(p, options);
      if (!closure.key) return closure;
      const { reads: _dropped, ...material } = JSON.parse(closure.material);
      const text = JSON.stringify(material);
      return { ...closure, material: text, key: createHash('sha256').update(text).digest('hex') };
    };
    const broken = runCheck(project, { root, commit, scratch, baseEnv, keyOf: ignoresReads });
    assert.equal(broken.status, 'held', JSON.stringify(broken));
    assert.equal(broken.read, 'shared/data.json');

    // The object-identity cache answers exactly as plain spawnSync at both commits.
    const env = gateChildEnv(project, baseEnv, root, { warn: () => {} });
    const step = checkGate(project, { root, commit, scratch, baseEnv });
    for (const c of [commit, step.mutated]) {
      const plain = gateKeyMaterial(project, { env, root, commit: c, cargoEnv: {}, spawn: spawnSync });
      const cached = gateKeyMaterial(project, { env, root, commit: c, cargoEnv: {}, spawn: objectCachedSpawn(root) });
      assert.ok(plain.key);
      assert.equal(cached.material, plain.material);
    }
  });

  test('declared inputs are matched conservatively', () => {
    assert.ok(coveredByInputs(['**/Cargo.toml'], 'a/b/Cargo.toml'));
    assert.ok(coveredByInputs(['**/Cargo.toml'], 'Cargo.toml'));
    assert.ok(coveredByInputs(['scripts/ci/*compute-worker*'], 'scripts/ci/build-compute-worker.sh'));
    assert.ok(coveredByInputs(['app/scripts/**/*.test.sh'], 'app/scripts/x/y.test.sh'));
    assert.ok(coveredByInputs(['**/.epr-meta'], 'a/.epr-meta/rule.md'), 'a glob naming a directory covers its files');
    assert.ok(coveredByInputs(['elohim/epr/**'], 'elohim/epr/src/lib.rs'));
    assert.ok(!coveredByInputs(['elohim/epr/**'], 'elohim/epr-rea/src/lib.rs'));
    assert.ok(!coveredByInputs(['scripts/ci/*compute-worker*'], 'scripts/ci/sub/compute-worker.sh'));
    assert.ok(!existsSync(join(REPO, 'genesis/local-dev/gate-key-moves-read', `wt-${process.pid}`)));
  });
}
