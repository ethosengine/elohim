// CD-key-moves, declared-input half (genesis/orchestrator/.epr-meta/push-gate-pays-once.stations.md):
// for every gate enrolled in pool-policy.json gate_reuse.projects, change one declared input and the
// gate's REAL reuse key moves, and change a file no gate declares and the key holds.
//
// "The real key" is gateKeyMaterial in gate-evidence.mjs, the exact closure key gateEvidence looks up
// under GATE_EVIDENCE=reuse, called with the environment gate-runner gives the gate (gateChildEnv) and
// that environment's cargo map. Nothing here re-derives a key.
//
// A declared input is a path a glob of the gate's declaration matches (graph-walker's ciGlobMatch, the
// CI and gate-selection reading). Two declarations are probed apart, each with one file:
//   step  the sources and buildProcess of the manifest steps the gate project names (what brit
//         fingerprints), and
//   gate  the gate project's own `inputs` (gate.projects.<name>.inputs, which select the gate).
// The probe file prefers a path outside the gate's own directory and, for the gate declaration, one no
// step glob matches: a file inside the directory moves the key through the directory tree alone and
// would prove nothing about whether the declaration is keyed.
//
// Design (cheaper than a clone and a commit per gate): each mutation is ONE dangling commit, base plus
// one changed blob, written with git plumbing into this checkout's object store (no ref, index or
// working-tree change; fixed identity and dates, so a rerun on the same base writes the same objects,
// and git gc prunes them as unreachable). The key reads every input at a commit, so no checkout is
// needed, except for the gates keyed on a native source closure (gate-source-state.mjs: eprfs,
// eprfs-live-corpus, orchestrator-tree), which read a clean checkout at HEAD: each is keyed in a
// shared clone of its own under genesis/local-dev, checked out at each commit, and the clone's base
// key is compared with this checkout's when this checkout is clean. Git reads of immutable objects
// are cached (blob bytes by object id) and the gates are keyed in parallel child processes; the
// cached key is checked against one computed with the real spawnSync.
import test, { after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn as spawnChild, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, rmSync } from 'node:fs';
import { availableParallelism } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

import { gateKeyMaterial } from './gate-evidence.mjs';
import { gateChildEnv } from './gate-runner.mjs';
import { usesNativeClosure } from './gate-source-state.mjs';
import { ciGlobMatch } from './graph-walker.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';
import { stageTreeLoader, treeLoaderDigest } from './suite-inventory.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');

// Known findings: a declaration whose probe does not move the key. Each entry pins the finding: the
// test asserts the key still HOLDS for that probe, so it stays visible, and turns red when the key is
// fixed (then remove the entry). Keyed `<gate>:<declaration>`.
const KNOWN_FINDINGS = {
  // Found by this test on its first run, 2026-12-18 at c3ef1baefd. elohim/eprfs/build-manifest.json
  // gate.projects.eprfs.inputs declares elohim/Cargo.lock and elohim/ark/cli/** (they select the gate),
  // but gateKeyMaterial reads a gate's own `inputs` only for a landing intent's gate-only key: the
  // reuse key is the manifest step's fingerprint (rust-build-test, which declares neither), the
  // elohim/eprfs tree, the audited reads and the native closure, and none of them covers these paths.
  // This test probes elohim/Cargo.lock; a one-off sweep of every gate-declared glob saw
  // elohim/ark/cli/Cargo.toml hold too. What still stops a stale reuse is reusableHit's selectorCheck
  // (a path that selects the gate changed since the attested commit), not the key.
  'eprfs:gate': 'the eprfs reuse key ignores its gate-declared inputs elohim/Cargo.lock and elohim/ark/cli/**',
};

// ---------------------------------------------------------------------------------------------
// Git plumbing for this checkout. The environment drops a hook's repository pins and config
// parameters (gateChildEnv does the same for the gate), so every call names this checkout's store.

function plainEnv(extra = {}) {
  const env = { ...process.env, ...extra };
  for (const key of ['GIT_DIR', 'GIT_WORK_TREE', 'GIT_INDEX_FILE', 'GIT_PREFIX', 'GIT_OBJECT_DIRECTORY',
    'GIT_ALTERNATE_OBJECT_DIRECTORIES', 'GIT_CONFIG_PARAMETERS', 'GIT_CONFIG_COUNT']) delete env[key];
  for (const key of Object.keys(env)) if (/^GIT_CONFIG_(KEY|VALUE)_\d+$/.test(key)) delete env[key];
  return env;
}

function git(cwd, args, { input, env = plainEnv(), buffer = false } = {}) {
  const r = spawnSync('git', args, { cwd, env, input, maxBuffer: 1 << 29, ...(buffer ? {} : { encoding: 'utf8' }) });
  if (r.status !== 0) throw new Error(`git ${args.join(' ')} exited ${r.status}: ${String(r.stderr).trim()}`);
  return buffer ? r.stdout : r.stdout.trim();
}

const IDENTITY = {
  GIT_AUTHOR_NAME: 'gate-key-moves-input', GIT_AUTHOR_EMAIL: 'gate-key-moves-input@invalid',
  GIT_COMMITTER_NAME: 'gate-key-moves-input', GIT_COMMITTER_EMAIL: 'gate-key-moves-input@invalid',
  GIT_AUTHOR_DATE: '2000-01-01T00:00:00Z', GIT_COMMITTER_DATE: '2000-01-01T00:00:00Z',
};

/** Every entry of `commit`'s tree, recursively, trees included: path -> { mode, type, oid }. */
function treeEntries(cwd, commit) {
  const out = new Map();
  for (const entry of git(cwd, ['ls-tree', '-r', '-t', '-z', '--full-tree', commit]).split('\0')) {
    if (!entry) continue;
    const tab = entry.indexOf('\t');
    const [mode, type, oid] = entry.slice(0, tab).split(' ');
    out.set(entry.slice(tab + 1), { mode, type, oid });
  }
  return out;
}

/**
 * A dangling commit: `base` with the entry at `path` replaced by `entry` ({ mode, type, oid }), every
 * ancestor tree rebuilt with mktree. No ref, index or working tree is touched.
 */
function commitWith(cwd, base, path, entry, message) {
  const parts = path.split('/');
  let child = entry;
  for (let depth = parts.length - 1; depth >= 0; depth--) {
    const dir = parts.slice(0, depth).join('/');
    const name = parts[depth];
    let rows = [];
    try {
      rows = git(cwd, ['ls-tree', '-z', dir ? `${base}:${dir}` : `${base}^{tree}`]).split('\0').filter(Boolean);
    } catch { rows = []; } // a new directory
    rows = rows.filter(row => row.slice(row.indexOf('\t') + 1) !== name);
    rows.push(`${child.mode} ${child.type} ${child.oid}\t${name}`);
    child = { mode: '040000', type: 'tree', oid: git(cwd, ['mktree', '-z'], { input: `${rows.join('\0')}\0` }) };
  }
  return git(cwd, ['commit-tree', child.oid, '-p', base, '-m', message], { env: plainEnv(IDENTITY) });
}

/** One changed byte stream at `path`: a blob gains a trailing newline; a gitlink pins another commit. */
function mutatedEntry(cwd, entry) {
  if (entry.type === 'commit') {
    const last = entry.oid.slice(-1);
    return { ...entry, oid: entry.oid.slice(0, -1) + (last === '0' ? '1' : '0') };
  }
  const bytes = git(cwd, ['cat-file', 'blob', entry.oid], { buffer: true });
  const oid = git(cwd, ['hash-object', '-w', '--stdin'], { input: Buffer.concat([bytes, Buffer.from('\n')]) });
  return { ...entry, oid };
}

// ---------------------------------------------------------------------------------------------
// A spawn for the key that answers reads of immutable objects from a cache. Only reads whose answer
// is a function of the object store are cached: `git show <sha>:<path>` and `git rev-parse
// <sha>:<path>` for a path the commit's tree holds (bytes by object id, so a mutated commit reuses
// the base's), and any git or brit read that names commits by full sha alone. Everything else, and
// every call with its own environment, goes to the real spawnSync.

const SHA = /^[0-9a-f]{40}$/;

export function cachingSpawn(root, real = spawnSync) {
  const memo = new Map();
  const trees = new Map();
  const blobs = new Map();
  const ok = (bytes, options) => {
    const stdout = options?.encoding ? bytes.toString(options.encoding) : bytes;
    const stderr = options?.encoding ? '' : Buffer.alloc(0);
    return { status: 0, signal: null, stdout, stderr, output: [null, stdout, stderr], pid: 0 };
  };
  const tree = commit => {
    if (!trees.has(commit)) trees.set(commit, treeEntries(root, commit));
    return trees.get(commit);
  };
  const fetch = oids => {
    const want = [...new Set(oids)].filter(oid => !blobs.has(oid));
    if (want.length === 0) return;
    const out = git(root, ['cat-file', '--batch'], { input: `${want.join('\n')}\n`, buffer: true });
    let at = 0;
    while (at < out.length) {
      const eol = out.indexOf(0x0a, at);
      const [oid, type, size] = out.subarray(at, eol).toString('utf8').split(' ');
      if (type !== 'blob') throw new Error(`cat-file --batch: ${oid} is ${type}`);
      const start = eol + 1;
      blobs.set(oid, out.subarray(start, start + Number(size)));
      at = start + Number(size) + 1;
    }
  };
  const blob = (commit, path, oid) => {
    if (!blobs.has(oid)) {
      // The read-set audit reads every Rust source of a gate: take them all in one batch.
      const batch = path.endsWith('.rs')
        ? [...tree(commit)].filter(([p, e]) => e.type === 'blob' && p.endsWith('.rs')).map(([, e]) => e.oid)
        : [];
      fetch([oid, ...batch]);
    }
    return blobs.get(oid);
  };
  const pure = (cmd, args) => {
    const name = cmd.split('/').pop();
    const commits = args.filter(arg => /^[0-9a-f]{40}([:^]|$)/.test(arg));
    if (args.some(arg => /HEAD|^@/.test(arg))) return false;
    if (name === 'git') return ['ls-tree', 'show', 'rev-parse', 'cat-file'].includes(args[0]) && commits.length > 0;
    if (name === 'brit') {
      const at = args.indexOf('--commit');
      return args[0] === 'build' && args[1] === 'fingerprint' && at > 0 && SHA.test(args[at + 1] || '');
    }
    return false;
  };
  return (cmd, args, options = {}) => {
    if (options.env || options.cwd !== root) return real(cmd, args, options);
    if (cmd === 'git' && args.length === 2 && (args[0] === 'show' || args[0] === 'rev-parse')) {
      const match = /^([0-9a-f]{40}):(.+)$/.exec(args[1]);
      const entry = match && tree(match[1]).get(match[2]);
      if (entry && args[0] === 'rev-parse') return ok(Buffer.from(`${entry.oid}\n`), options);
      if (entry && entry.type === 'blob' && entry.mode !== '120000') return ok(blob(match[1], match[2], entry.oid), options);
    }
    if (!pure(cmd, args)) return real(cmd, args, options);
    const key = JSON.stringify([cmd, args, options.input ?? null, options.encoding ?? null]);
    if (!memo.has(key)) memo.set(key, real(cmd, args, options));
    return memo.get(key);
  };
}

// ---------------------------------------------------------------------------------------------
// The key, and the probes.

/** The gate's real reuse key at `commit` from checkout `root`: `{ key, scope, reads }` or `{ line }`. */
export function realKey(project, commit, { root, spawn }) {
  const env = gateChildEnv(project, process.env, root, { warn: () => {} });
  let cargoEnv = {};
  try { cargoEnv = JSON.parse(env.GATE_CARGO_ENV || '{}'); } catch { cargoEnv = {}; }
  const closure = gateKeyMaterial(project, { env, root, commit, cargoEnv, spawn });
  return closure.key ? { key: closure.key, scope: closure.reads?.scope, reads: closure.reads } : { line: closure.line };
}

const positive = globs => (globs || []).filter(glob => typeof glob === 'string' && !glob.startsWith('!'));

/** The gate's two declarations at `commit`: { step: [globs], gate: [globs] }. */
export function declarations(project, commit, root) {
  const rel = project.manifestPath.replace(/^\.\//, '');
  const manifest = JSON.parse(git(root, ['show', `${commit}:${rel}`]));
  const step = project.steps.flatMap(name => {
    const inputs = manifest.steps?.[name]?.inputs || {};
    return [...positive(inputs.sources), ...positive(inputs.buildProcess)];
  });
  const gate = [...positive(project.inputs?.sources), ...positive(project.inputs?.buildProcess)];
  return { step: [...new Set(step)], gate: [...new Set(gate)] };
}

const under = (dir, path) => dir === '.' || path === dir || path.startsWith(`${dir}/`);
const habitAtom = path => /(^|\/)\.epr-meta\/[^/]+\.habit\.md$/.test(path);

/**
 * The probe file for one declaration: a regular file or gitlink a glob matches, preferring (in order)
 * one outside the gate's directory that no glob of `other` matches, then one outside the directory,
 * then any. Null when the declaration matches no tracked path.
 */
export function probeFile(globs, { entries, dir, other = [] }) {
  const candidates = [];
  for (const [path, entry] of entries) {
    const regular = entry.type === 'blob' && (entry.mode === '100644' || entry.mode === '100755');
    if (!(regular || entry.type === 'commit') || habitAtom(path)) continue;
    if (globs.some(glob => ciGlobMatch(path, glob))) candidates.push(path);
  }
  candidates.sort();
  const outside = candidates.filter(path => !under(dir, path));
  return outside.find(path => !other.some(glob => ciGlobMatch(path, glob))) ?? outside[0] ?? candidates[0] ?? null;
}

/** The verdict for one probe: throws when the key did not move. */
export function assertMoved(probe) {
  assert.ok(probe.after.key, `${probe.gate}: no key at the mutated commit (${probe.after.line})`);
  assert.notEqual(probe.after.key, probe.before.key,
    `${probe.gate}: its reuse key did not move when its declared ${probe.declaration} input ${probe.path} changed`);
}

// ---------------------------------------------------------------------------------------------
// A job keys one gate (or a fixture built from one) at several commits, from this checkout or from a
// clone of its own. The parent runs jobs in parallel child processes of this same file: the read-set
// audit of a large Rust gate costs tens of seconds of JavaScript at each commit. On Shem (load ~15 on
// 24 cores) the run took 388 s in series and about 200 s with six jobs at a time.

const JOB = process.env.GATE_KEY_MOVES_INPUT_JOB;
const MARK = '\n@@gate-key-moves-input@@';

function runJob(job) {
  let project = loadGateRegistry(ROOT).get(job.gate);
  if (job.fixture) project = { ...project, ...job.fixture };
  let root = ROOT;
  if (job.clone) {
    root = job.clone;
    mkdirSync(dirname(root), { recursive: true });
    git(dirname(root), ['clone', '-q', '--shared', '--no-checkout', ROOT, root]);
    // A gate whose envelope runs tsx keys the root install's loader closure; the clone gets a copy of
    // it through suite-inventory's own staging, which refuses a copy whose digest differs.
    try { stageTreeLoader(ROOT, root, treeLoaderDigest(ROOT)); } catch { /* none here: the key says so */ }
  }
  const spawn = job.uncached ? spawnSync : cachingSpawn(root);
  const keys = {};
  const seconds = {};
  for (const [label, commit] of Object.entries(job.commits)) {
    if (job.clone) {
      git(root, ['-c', 'advice.detachedHead=false', '-c', 'core.hooksPath=/dev/null', 'checkout', '-q', '--detach', commit]);
    }
    const at = process.hrtime.bigint();
    const { key, scope, reads, line } = realKey(project, commit, { root, spawn });
    keys[label] = { key, scope, line, ...(label === 'base' ? { reads: reads?.oids?.map(row => row.path) ?? [] } : {}) };
    seconds[label] = Number(process.hrtime.bigint() - at) / 1e9;
  }
  return { keys, seconds };
}

function pool(jobs, limit) {
  return new Promise(done => {
    const out = new Array(jobs.length);
    let next = 0;
    let running = 0;
    let finished = 0;
    const launch = () => {
      while (running < limit && next < jobs.length) {
        const index = next++;
        running++;
        const env = { ...process.env, GATE_KEY_MOVES_INPUT_JOB: JSON.stringify(jobs[index]) };
        delete env.NODE_TEST_CONTEXT;
        const child = spawnChild(process.execPath, [fileURLToPath(import.meta.url)], { env, stdio: ['ignore', 'pipe', 'pipe'] });
        let stdout = '';
        let stderr = '';
        child.stdout.on('data', data => { stdout += data; });
        child.stderr.on('data', data => { stderr += data; });
        child.on('close', code => {
          const at = stdout.lastIndexOf(MARK);
          out[index] = code === 0 && at >= 0 ? JSON.parse(stdout.slice(at + MARK.length))
            : { error: `job ${jobs[index].kind} ${jobs[index].gate} exited ${code}: ${stderr.trim().split('\n').slice(-3).join(' | ')}` };
          running--;
          finished++;
          if (finished === jobs.length) done(out);
          else launch();
        });
      }
    };
    if (jobs.length === 0) done(out);
    else launch();
  });
}

const sum = values => Object.values(values).reduce((total, value) => total + value, 0);

if (JOB) {
  process.stdout.write(MARK + JSON.stringify(runJob(JSON.parse(JOB))));
} else {
  // ---------------------------------------------------------------------------------------------
  // The parent: the probes and their commits, then every job at once; the tests only judge.

  const started = process.hrtime.bigint();
  const policy = JSON.parse(readFileSync(join(ROOT, 'genesis/agentic/pool-policy.json'), 'utf8'));
  const ENROLLED = policy.gate_reuse.projects;
  const registry = loadGateRegistry(ROOT);
  const BASE = git(ROOT, ['rev-parse', 'HEAD^{commit}']);
  const ENTRIES = treeEntries(ROOT, BASE);
  const scratch = join(ROOT, 'genesis/local-dev', `gate-key-moves-input-${process.pid}`);
  after(() => { if (existsSync(scratch)) rmSync(scratch, { recursive: true, force: true }); });

  const commits = new Map();
  const commitFor = path => {
    if (!commits.has(path)) {
      const entry = mutatedEntry(ROOT, ENTRIES.get(path));
      commits.set(path, commitWith(ROOT, BASE, path, entry, `gate-key-moves-input: ${path}`));
    }
    return commits.get(path);
  };

  const gates = ENROLLED.map(name => ({ name, project: registry.get(name) }));
  const plans = new Map();
  for (const { name, project } of gates) {
    if (!project) continue;
    const declared = declarations(project, BASE, ROOT);
    const probes = [];
    for (const [declaration, globs, other] of [['step', declared.step, declared.gate], ['gate', declared.gate, declared.step]]) {
      if (globs.length === 0) continue;
      probes.push({ declaration, globs, path: probeFile(globs, { entries: ENTRIES, dir: project.dir, other }) });
    }
    plans.set(name, { project, declared, probes });
  }

  // The undeclared file: tracked, regular, matched by no declaration of any enrolled gate and outside
  // every gate's directory (a gate rooted at `.` is tree-keyed and judged apart). A gate whose audited
  // reads name it is reported, not judged: that is a declared read, the other half of the station.
  const allGlobs = [...plans.values()].flatMap(plan => [...plan.declared.step, ...plan.declared.gate]);
  const UNDECLARED = [...ENTRIES].filter(([path, entry]) => entry.type === 'blob' && entry.mode === '100644'
    && !path.startsWith('.') && !path.includes('/.') && !habitAtom(path)
    && ![...plans.values()].some(({ project }) => project.dir !== '.' && under(project.dir, path))
    && !allGlobs.some(glob => ciGlobMatch(path, glob)))
    .map(([path]) => path).sort()[0];

  const jobs = [];
  for (const [name, plan] of plans) {
    const jobCommits = { base: BASE };
    for (const probe of plan.probes) if (probe.path) jobCommits[probe.declaration] = commitFor(probe.path);
    if (UNDECLARED) jobCommits.undeclared = commitFor(UNDECLARED);
    const native = usesNativeClosure(plan.project);
    // One job per gate (a native gate's in its own clone). One job per commit was measured too: 200 s
    // against 194 s on Shem, the packing gain eaten by the extra processes' imports and blob batches.
    jobs.push({ kind: 'gate', gate: name, commits: jobCommits, ...(native ? { clone: join(scratch, name, 'clone') } : {}) });
    if (native) jobs.push({ kind: 'here', gate: name, commits: { base: BASE } });
  }
  for (const name of ['browser-bridge', 'elohim-epr']) {
    const probe = plans.get(name)?.probes.find(p => p.path);
    if (probe) jobs.push({ kind: 'uncached', gate: name, uncached: true, commits: { base: BASE, [probe.declaration]: commitFor(probe.path) } });
  }
  // Each job is one node process, mostly JavaScript (the audit) and short git reads: at most six.
  const limit = Math.max(2, Math.min(6, availableParallelism() - 2));
  // Clone jobs first: each pays a checkout before its keys.
  const order = jobs.map((job, index) => index).sort((a, b) => Number(Boolean(jobs[b].clone)) - Number(Boolean(jobs[a].clone)));
  const ran = await pool(order.map(index => jobs[index]), limit);
  const answers = new Array(jobs.length);
  order.forEach((index, at) => { answers[index] = ran[at]; });
  // One answer per kind and gate: the keys and seconds of all its jobs, or the first job's error.
  const answer = (kind, gate) => {
    const parts = answers.filter((_, index) => jobs[index].kind === kind && jobs[index].gate === gate);
    if (parts.length === 0) return undefined;
    return parts.find(part => part.error) || {
      keys: Object.assign({}, ...parts.map(part => part.keys)),
      seconds: Object.assign({}, ...parts.map(part => part.seconds)),
    };
  };

  // The fixture: the cheapest path-keyed gate whose key held for the undeclared file, declaring that
  // file as one more input.
  const cheapest = [...plans.keys()]
    .map(name => ({ name, a: answer('gate', name) }))
    .filter(({ name, a }) => !usesNativeClosure(plans.get(name).project) && a?.keys?.base?.key
      && a.keys.base.scope === 'paths' && a.keys.undeclared?.key === a.keys.base.key)
    .sort((x, y) => sum(x.a.seconds) - sum(y.a.seconds))[0];
  const fixture = cheapest && {
    from: cheapest.name,
    name: `${cheapest.name}-fixture-ignores-declared-input`,
    inputs: { sources: [UNDECLARED], buildProcess: [] },
  };
  const [fixtureAnswer] = fixture
    ? await pool([{ kind: 'fixture', gate: fixture.from, fixture: { name: fixture.name, inputs: fixture.inputs },
      commits: { base: BASE, gate: commitFor(UNDECLARED) } }], 1)
    : [null];
  const seconds = Number(process.hrtime.bigint() - started) / 1e9;
  console.log(`[key-moves-input] base ${BASE.slice(0, 12)}; ${gates.length} enrolled; ${commits.size} probe commits; `
    + `${jobs.length + (fixture ? 1 : 0)} jobs, ${limit} at a time; ${seconds.toFixed(1)} s`);

  // -------------------------------------------------------------------------------------------

  test('the gate list is the pool policy\'s gate_reuse.projects, and every one is a registered gate', () => {
    assert.ok(ENROLLED.length > 0);
    assert.deepEqual(gates.filter(({ project }) => !project).map(({ name }) => name), []);
  });

  for (const { name } of gates) {
    test(`${name}: a changed declared input moves its reuse key`, t => {
      const plan = plans.get(name);
      if (!plan) assert.fail(`${name} is enrolled but no manifest declares it`);
      const a = answer('gate', name);
      assert.ok(!a.error, a.error);
      const before = a.keys.base;
      if (!before.key) {
        // No reuse key: GATE_EVIDENCE=reuse has nothing to reuse for this gate on this checkout.
        t.skip(`no reuse key at the base (${before.line})`);
        return;
      }
      assert.ok(plan.probes.length > 0, `${name} declares no input`);
      t.diagnostic(`keyed at ${Object.keys(a.seconds).length} commits in ${sum(a.seconds).toFixed(1)} s`);
      for (const { declaration, globs, path } of plan.probes) {
        if (!path) {
          // A declaration that matches nothing tracked has nothing to change; it is named, not judged.
          t.diagnostic(`${declaration} declaration matches no tracked path: ${globs.join(' ')}`);
          continue;
        }
        const probe = { gate: name, declaration, path, before, after: a.keys[declaration] };
        t.diagnostic(`${declaration}: ${path} -> ${probe.after.key ? (probe.after.key === before.key ? 'held' : 'moved') : probe.after.line}`);
        const finding = KNOWN_FINDINGS[`${name}:${declaration}`];
        if (finding) {
          assert.equal(probe.after.key, before.key,
            `${name}:${declaration} now moves; the known finding is fixed, remove it from KNOWN_FINDINGS (${finding})`);
          t.diagnostic(`KNOWN FINDING ${name}:${declaration}: ${finding}`);
          continue;
        }
        assertMoved(probe);
      }
    });
  }

  test('a changed file no enrolled gate declares leaves every path-keyed reuse key unchanged', t => {
    assert.ok(UNDECLARED, 'no tracked file is outside every enrolled gate\'s declarations');
    t.diagnostic(`undeclared file: ${UNDECLARED}`);
    const moved = [];
    let judged = 0;
    for (const { name } of gates) {
      const a = answer('gate', name);
      if (!a || a.error || !a.keys.base.key) continue;
      const { base, undeclared } = a.keys;
      assert.ok(undeclared.key, `${name}: no key at the undeclared commit (${undeclared.line})`);
      if (base.scope === 'tree') {
        // Keyed on the whole commit tree by design (its reads cannot be named): every change moves it.
        assert.notEqual(undeclared.key, base.key, `${name} is tree-keyed and must move for any change`);
        t.diagnostic(`${name}: tree-keyed, moved as declared`);
        continue;
      }
      if (base.reads.some(read => (read.startsWith('**/')
        ? UNDECLARED === read.slice(3) || UNDECLARED.endsWith(`/${read.slice(3)}`)
        : UNDECLARED === read || UNDECLARED.startsWith(`${read}/`)))) {
        t.diagnostic(`${name}: its audited reads name ${UNDECLARED}; not judged here`);
        continue;
      }
      judged++;
      if (undeclared.key !== base.key) moved.push(name);
    }
    assert.ok(judged > 0, 'no path-keyed gate was judged');
    assert.deepEqual(moved, [], `keys moved for ${UNDECLARED}, which none of them declares`);
  });

  test('the test can fail: a fixture gate whose key ignores a declared input is caught', t => {
    // A real enrolled gate given one more declared input, the undeclared file, which nothing its key
    // reads covers. The same probe choice and the same assertion must report it.
    assert.ok(fixture, 'no path-keyed gate to build the fixture from');
    assert.ok(!fixtureAnswer.error, fixtureAnswer.error);
    t.diagnostic(`fixture ${fixture.name} from ${fixture.from}, declaring ${UNDECLARED}`);
    assert.equal(probeFile([UNDECLARED], { entries: ENTRIES, dir: plans.get(fixture.from).project.dir }), UNDECLARED);
    const probe = { gate: fixture.name, declaration: 'gate', path: UNDECLARED,
      before: fixtureAnswer.keys.base, after: fixtureAnswer.keys.gate };
    assert.ok(probe.before.key && probe.after.key, 'the fixture has a key');
    assert.throws(() => assertMoved(probe), /did not move when its declared gate input/);
  });

  test('the cached spawn computes the same key as the real spawnSync', () => {
    let compared = 0;
    for (const name of ['browser-bridge', 'elohim-epr']) {
      const real = answer('uncached', name);
      const cached = answer('gate', name);
      if (!real || !cached?.keys?.base?.key) continue;
      assert.ok(!real.error, real.error);
      for (const label of Object.keys(real.keys)) {
        assert.equal(cached.keys[label].key, real.keys[label].key, `${name} at ${label}`);
        compared++;
      }
    }
    assert.ok(compared > 0, 'no cheap gate had a key to compare');
  });

  test('the clone keys a native-closure gate as this checkout does', t => {
    for (const { name } of gates) {
      const here = answer('here', name);
      if (!here) continue;
      assert.ok(!here.error, here.error);
      const clone = answer('gate', name).keys.base;
      if (!here.keys.base.key) {
        t.diagnostic(`${name}: this checkout has no native key (${here.keys.base.line}); the clone's is not compared`);
        continue;
      }
      assert.equal(clone.key, here.keys.base.key, `${name}: clone and checkout keys differ at the base`);
    }
  });
}
