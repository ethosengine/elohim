// Each row runs a fixed program in a private projection: two TypeScript gates
// and two measurements (a cucumber feature each, the second against this device's
// own running household). Carry reads
// only immutable objects. A developer's local gate still sees working edits.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { askHousehold, HOUSEHOLD_LOST, householdProblem } from './household.mjs';
import { namedEnv, runTop } from './suite-env.mjs';
import {
  blobAt, checkLockVersions, closureDigest, copyClosure, copyWorkingTree,
  gitEnv, linksOutside, packageClosure, treeEntries, writeBlobs,
} from './suite-inventory.mjs';

const epr = 'elohim/sdk/epr-ts';
const fs = 'elohim/eprfs/eprfs-ts';
const sdk = 'elohim/sdk/storage-client-ts';
const seed = 'genesis/seeder';
const a2o = 'genesis/a2o';
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const tools = ['@types/node', 'typescript'];
const modules = {
  '.': ['@ipld/dag-cbor', '@noble/ed25519', 'ajv', 'ajv-formats'],
  [epr]: [...tools, '@ipld/dag-cbor', '@noble/ed25519', '@noble/hashes', 'multiformats', 'vitest'],
  [fs]: [...tools, '@elohim/epr', '@noble/hashes', 'multiformats'],
  [sdk]: [...tools, '@elohim/epr', '@elohim/eprfs', '@automerge/automerge', 'multiformats', 'zod'],
  [seed]: [...tools, '@elohim/storage-client', '@holochain/client', '@msgpack/msgpack', '@noble/hashes', 'multiformats',
    'ws', 'yaml', '@types/ws', 'playwright', 'tsx', 'vitest'],
};
const measureModules = {
  '.': ['picomatch', 'tsx'],
  [a2o]: ['@cucumber/cucumber'],
  'genesis/orchestrator': ['yaml'],
};
export const tsLauncher = 'genesis/orchestrator/gate-typescript.mjs';
export const tsGates = [
  { project: 'epr-ts', file: 'justfile', recipe: '_gate-epr-ts', dir: epr, kind: 'root-just',
    manifest: 'elohim/epr/build-manifest.json', line: 'node genesis/orchestrator/gate-typescript.mjs epr-ts',
    packages: 'f41c56102af7df9e0a1f9e84aa510311965c28804378693bc2ae194bd478e6e9' },
  { project: 'genesis', file: seed + '/justfile', recipe: 'gate', dir: seed, kind: 'just',
    manifest: 'genesis/build-manifest.json', line: 'node ../orchestrator/gate-typescript.mjs genesis',
    packages: '7d2d8f14b3bc3c2d5440e2d47c169fa82be06b49332da9191146f7e4497e2ee5' },
  // A measurement, not a gate (its step is class `measure`): nothing selects it and nothing reuses it.
  // `scenarios` is the number of scenarios that must run and pass; any other number is a failure.
  { project: 'measure-build-forecast', file: 'justfile', recipe: '_gate-measure-build-forecast', dir: a2o, kind: 'root-just',
    manifest: 'genesis/build-manifest.json', line: 'node genesis/orchestrator/gate-typescript.mjs measure-build-forecast',
    packages: 'f30501b50e90d7263627f4be61dcccae186ce0bf939da3a317a651cdbe4fc34c',
    measure: { profile: 'build-forecast', feature: 'features/devflow/build-forecast.feature',
      steps: 'steps/devflow/build-forecast.steps.ts', scenarios: 1 } },
  // The same, for a feature that asks the household running on this device. GATE_HOUSEHOLD_DIR names the
  // household's directory; `extra` is what the view holds besides a measurement's usual files.
  { project: 'measure-household-peers', file: 'justfile', recipe: '_gate-measure-household-peers', dir: a2o, kind: 'root-just',
    manifest: 'genesis/build-manifest.json', line: 'node genesis/orchestrator/gate-typescript.mjs measure-household-peers',
    packages: 'f30501b50e90d7263627f4be61dcccae186ce0bf939da3a317a651cdbe4fc34c',
    measure: { profile: 'household-peers', feature: 'features/dataplane/household-peers-connected.feature',
      steps: 'steps/dataplane/household-peers-connected.steps.ts', scenarios: 1, household: true,
      extra: ['genesis/a2o/src/framework/fixtures/household-mesh.ts', 'genesis/agentic/compute/household-check.mjs'] } },
];

export function checkTsAncestors(dir) {
  for (;;) {
    if (lstatSync(join(dir, 'node_modules'), { throwIfNoEntry: false })) {
      throw new Error('ancestor node_modules above staged TypeScript view: ' + dir);
    }
    if (dirname(dir) === dir) return;
    dir = dirname(dir);
  }
}

// The feature imports sprint-forecast.mjs, which imports about thirty orchestrator modules. The view
// takes every top-level module except the tests, so a new import there cannot break the measurement.
function measureMatcher({ feature, steps, extra = [] }) {
  const files = new Set(['.ci-ignore', 'pnpm-lock.yaml', 'pnpm-workspace.yaml', ...extra,
    ...['cucumber.mjs', 'mesh-profile.mjs', 'package.json', 'tsconfig.json', feature, steps].map(name => a2o + '/' + name),
    ...['package.json', 'gate-bootstrap-inventory.json', 'scripts/build-note-epochs.json', 'scripts/brit-attest.mjs']
      .map(name => 'genesis/orchestrator/' + name)]);
  const module = path => /^genesis\/orchestrator\/[^/]+\.mjs$/.test(path) && !path.endsWith('.test.mjs');
  return { paths: [...files, ':(glob)genesis/orchestrator/*.mjs'], has: path => files.has(path) || module(path), inside: () => false };
}

export function tsMatcher(gate) {
  if (gate.measure) return measureMatcher(gate.measure);
  const helpers = ['gate-typescript', 'suite-env', 'suite-inventory', 'device-epr', 'gate-input-audit',
    'gate-read-recipe', 'pipeline-registry', 'manifest-utils'].map(name => 'genesis/orchestrator/' + name + '.mjs');
  const paths = [...helpers, 'pnpm-lock.yaml', 'pnpm-workspace.yaml', 'elohim/epr/tests/vectors',
    epr, fs + '/src', sdk + '/src', 'app/elohim-app/src'];
  if (gate.dir === seed) paths.push(seed, fs, sdk, 'genesis/data', 'genesis/orchestrator/data/deployments.json',
    'genesis/orchestrator/build-artifacts.json', 'genesis/orchestrator/manifests/humans',
    'genesis/docs/humans/humans.json', 'genesis/docs/content/elohim-protocol/manifesto.md',
    'elohim/sdk/domains/lamad/manifest.json', 'elohim/sdk/domains/lamad/manifest', 'elohim/sdk/schemas/v1', 'elohim/sdk/schemas/generated-ts',
    'app/lamad/src/app/generated', 'app/elohim-library/projects/elohim-service/src/generated',
    'elohim/holochain/dna/elohim/zomes/content_store_integrity/src/generated_enums.rs');
  else paths.push('elohim/eprfs/fixtures/tree-vectors.json', 'crates/elohim-address/vectors');
  return { paths, has: path => paths.some(prefix => path === prefix || path.startsWith(prefix + '/')), inside: () => false };
}

export function tsPackages(root, gate, lock) {
  const wanted = gate.measure ? measureModules : gate.dir === seed ? modules : { [epr]: modules[epr] };
  const closure = packageClosure(root, wanted);
  checkLockVersions(closure, lock, { root });
  const digest = closureDigest(closure, root, { omitBin: true, ...(gate.measure && { readFile: withoutEsbuildBin }) });
  return { closure, digest };
}

// A carrier installs with lifecycle scripts off and a desk may not, and esbuild's own install script
// rewrites its `bin/esbuild`. That file is never run here (the library runs the @esbuild/<platform>
// binary, which is in the closure), so a measurement reads it as empty and its private copy is empty.
const isEsbuildBin = path => path.endsWith('/node_modules/esbuild/bin/esbuild');
const withoutEsbuildBin = path => isEsbuildBin(path) ? Buffer.alloc(0) : readFileSync(path);

function emptyEsbuildBin(closure, dest) {
  for (const pkg of closure.packages) {
    const path = join(dest, pkg, 'bin/esbuild');
    if (!isEsbuildBin(path) || !lstatSync(path, { throwIfNoEntry: false })) continue;
    rmSync(path);
    writeFileSync(path, '', { mode: 0o755 });
  }
}

// A carried result is specific to the executable in the launcher's fixed PATH.
export function tsViewDigest(gate, entries, digest, unzip) {
  if (digest !== gate.packages) throw new Error('unreviewed installed packages for ' + gate.project);
  if (gate.dir === seed) {
    if (unzip !== 'ee0db05faa19ad1927e30a5736e7290b3bd98354da5b7c4bb85b9710d8d80c84' &&
        // Ubuntu resolute amd64 unzip 6.0-29ubuntu1.
        unzip !== '908a7d41dfe105c724737cb7f355f474186f51d645829af522265f01492a0cc7' &&
        // AlmaLinux 10 x86_64_v2 unzip 6.0-69.el10.
        unzip !== '2f1272c3cf0c3b153359038f6256fe4e788ac87d9d9103ae24df9fd8e7067b11') {
      throw new Error('unreviewed unzip');
    }
    return sha(JSON.stringify({ entries, digest, unzip }));
  }
  return sha(JSON.stringify({ entries, digest }));
}

function verifyTools(gate, entries, digest) {
  return tsViewDigest(gate, entries, digest, gate.dir === seed ? sha(readFileSync('/usr/bin/unzip')) : undefined);
}

export function tsInventory(root, commit, gate, env = gitEnv(), spawn = spawnSync) {
  const matcher = tsMatcher(gate);
  const entries = treeEntries(root, commit, env, spawn).filter(row => matcher.has(row.path));
  for (const row of entries) {
    if (!['100644', '100755'].includes(row.mode) || row.path.split('/').includes('node_modules')) {
      throw new Error('unsafe TypeScript input ' + row.path);
    }
  }
  const { closure, digest } = tsPackages(root, gate, blobAt(root, commit, 'pnpm-lock.yaml', env, spawn));
  return { entries, closure, digest: verifyTools(gate, entries, digest), judge: verifyTools(gate, judgeEntries(gate, entries), digest) };
}

/**
 * The view's rows that decide how a result is reached. A measurement's feature and step file are what
 * it measures, as a crate's sources are for its tests: a carrier may run a candidate that changes
 * them, and nothing else in the view. `digest`, which keys the result, still covers both files.
 */
export function judgeEntries(gate, entries) {
  if (!gate.measure) return entries;
  const measured = new Set([gate.measure.feature, gate.measure.steps].map(name => a2o + '/' + name));
  return entries.filter(row => !measured.has(row.path));
}

/**
 * The number of scenarios that ran and passed, from cucumber's JSON report. Cucumber exits 0 when it
 * ran nothing and when it skipped everything, so its exit status alone is no result.
 */
export function passedScenarios(report, declared) {
  const scenarios = report.flatMap(feature => feature.elements ?? []).filter(row => row.type === 'scenario');
  const passed = scenarios.filter(row => row.steps?.length && row.steps.every(step => step.result?.status === 'passed')).length;
  if (scenarios.length !== declared || passed !== declared) {
    throw new Error(`expected ${declared} passed scenario(s); ${scenarios.length} ran and ${passed} passed`);
  }
  return passed;
}

/** The peer that a failed step of cucumber's JSON report says gave no answer, in the words of the step file, or null. */
export function silentPeer(report, peers) {
  let features;
  try { features = JSON.parse(readFileSync(report, 'utf8')); } catch { return null; } // it ended before its report
  for (const { result } of features.flatMap(feature => feature.elements ?? []).flatMap(row => row.steps ?? [])) {
    const [why, name] = result?.status === 'failed' && /([a-z][a-z0-9-]*) gave no answer on [^\n]*/.exec(result.error_message) || [];
    if (name && Object.hasOwn(peers, name)) return { why, name };
  }
  return null;
}

// The only places a confined job may write.
const jobDirs = ['home', 'tmp', 'out'];

/**
 * The words that start a measurement so that the kernel refuses it and its children every file they
 * open themselves outside the view, /usr, /etc, node and three directories of their own. So a view
 * names the repository's inputs and not all inputs: /usr and /etc are the device's. Nor is this every way to a file's bytes: `stat`, sockets and the network stay open and all of /usr can be
 * executed, so a service of the same user (its systemd over the user bus, say) could read for the job.
 * A private network and no user bus belong to ark's supervisor, which replaces this prefix when it
 * confines a run (suite-run.mjs names that plan).
 */
export function confinedArgv(scratch) {
  const rules = [
    ...['/usr', '/etc', scratch].map(path => ['execute,read-file,read-dir', path]),
    ['execute,read-file', realpathSync(process.execPath)],
    ['read-file,write-file', '/dev/null'],
    ...jobDirs.map(name => ['read-file,read-dir,write-file,truncate,make-reg,make-dir,remove-file,remove-dir,refer', join(scratch, name)]),
  ];
  return ['/usr/bin/setpriv', '--no-new-privs', '--landlock-access', 'fs',
    ...rules.flatMap(([rights, path]) => ['--landlock-rule', `path-beneath:${rights}:${path}`])];
}

// Reads the first file, must be refused the second, then asks the same of a child.
const PROBE = `const { readFileSync } = require('node:fs');
const [inside, outside, source] = process.argv.slice(1);
readFileSync(inside);
let answer = 'was read';
try { readFileSync(outside); } catch (error) { answer = error.code; }
if (!['EACCES', 'EPERM'].includes(answer)) { console.log('a file outside the view: ' + answer); process.exit(1); }
if (source) {
  const child = require('node:child_process').spawnSync(process.execPath, ['-e', source, inside, outside], { encoding: 'utf8' });
  if (child.stdout !== 'confined\\n') { console.log('in a child process: ' + (child.error?.message || child.stdout || child.stderr)); process.exit(1); }
}
console.log('confined');`;

/** Why this device cannot confine a measurement, in one line, or null. Only a try decides. Never throws. */
export function confinementProblem(scratch, { spawn = spawnSync } = {}) {
  try {
    for (const name of jobDirs) mkdirSync(join(scratch, name), { recursive: true });
    const inside = join(scratch, 'probe');
    writeFileSync(inside, 'probe\n');
    const [bin, ...args] = [...confinedArgv(scratch), process.execPath, '-e', PROBE, inside, fileURLToPath(import.meta.url), PROBE];
    const result = spawn(bin, args, { cwd: scratch, env: jobEnv(scratch), encoding: 'utf8', timeout: 20_000 });
    if (!result.error && result.status === 0 && result.stdout === 'confined\n') return null;
    const said = result.error?.message || result.stdout?.trim() || result.stderr?.trim() || 'the probe ended with ' + (result.signal || result.status);
    return said.split('\n')[0];
  } catch (error) {
    return String(error?.message || error).split('\n')[0];
  }
}

/** The first difference between the files at `dest` and the commit's `entries`, or null. Packages have their own digest. */
export function stagedProblem(entries, dest) {
  const missing = new Map(entries.map(row => [row.path, row]));
  const walk = dir => {
    for (const entry of readdirSync(join(dest, dir), { withFileTypes: true })) {
      const path = dir + entry.name;
      if (entry.isDirectory()) {
        const found = entry.name === 'node_modules' ? null : walk(path + '/');
        if (found) return found;
        continue;
      }
      const row = missing.get(path);
      if (!row || !entry.isFile()) return 'not in the commit: ' + path;
      const bytes = readFileSync(join(dest, path));
      const oid = createHash(row.oid.length === 40 ? 'sha1' : 'sha256').update(`blob ${bytes.length}\0`).update(bytes).digest('hex');
      const mode = lstatSync(join(dest, path)).mode & 0o111 ? '100755' : '100644';
      if (oid !== row.oid || mode !== row.mode) return 'altered: ' + path;
      missing.delete(path);
    }
    return null;
  };
  return walk('') ?? (missing.size ? 'missing: ' + missing.keys().next().value : null);
}

/**
 * Runs the feature. `view` is the digest of a commit's view, or null for the working tree. The view is
 * named only when the job was confined to it. A carried run that cannot be confined does not start;
 * gate-runner.mjs asks the same just before the recipe and answers not-run, so the throw is the last guard.
 *
 * `household` asks the household a feature needs. The job cannot open the household's directory: it
 * is told each peer's name and loopback address in a file beside its view that it can only read, and it
 * reaches the peers over the network, which confinedArgv leaves open. The household is asked again
 * after the run, and the result names it only when the same peers answered both times from the same
 * processes: a peer that restarts keeps its transport id. When they did not, whether the feature passed
 * or failed, a carried run is told so in HOUSEHOLD_LOST and is no red. Nor is a feature that failed because
 * a peer left a question of it unanswered: only a wrong answer is a red.
 */
export function runMeasure(gate, scratch, { node, view, carried, out, staged = () => null,
  problem = () => confinementProblem(scratch), household = null, write = text => process.stdout.write(text) }) {
  const { profile, scenarios } = gate.measure;
  const open = problem();
  if (open && carried) throw new Error('a carried measurement must be confined to its view: ' + open);
  const differs = staged();
  if (differs) throw new Error('the staged view is not the commit\'s: ' + differs);
  if (open) write(`[measure] ${gate.project}: not confined on this device: ${open}\n`);
  const lost = (why, missing) => {
    if (out) writeFileSync(join(out, HOUSEHOLD_LOST), JSON.stringify({ why: why.slice(0, 500), missing }) + '\n');
    throw new Error(why);
  };
  const answering = when => {
    const asked = household();
    const why = householdProblem(asked);
    if (why) lost(`the household is ${why} (${when} the run)`, asked.missing?.[0]);
    return asked;
  };
  const before = gate.measure.household ? answering('before') : null;
  if (before) {
    writeFileSync(join(scratch, HOUSEHOLD_FILE), JSON.stringify({
      storagePeers: Object.fromEntries(Object.keys(before.household.peers).map(name => [name, { url: before.addresses[name] }])),
    }) + '\n');
  }
  const report = join(scratch, 'out/report.json');
  const same = asked => JSON.stringify([asked.household, asked.processes]);
  let passed;
  try {
    node(open ? [] : confinedArgv(scratch), gate.dir, '@cucumber/cucumber/bin/cucumber.js', '--profile', profile, '--format', 'json:' + report);
    passed = passedScenarios(JSON.parse(readFileSync(report, 'utf8')), scenarios);
  } catch (error) {
    const silent = before && silentPeer(report, before.household.peers);
    if (silent) lost(silent.why, `household-peer-${silent.name}`);
    throw error;
  } finally {
    // Its throw replaces the feature's own failure, which cucumber has already printed.
    if (before && same(answering('after')) !== same(before)) lost('the household changed during the run', 'household-changed');
  }
  const named = open ? '' : view ? '; view ' + view : '; view: working tree';
  write(`[measure] ${gate.project}: ${passed} scenario(s) passed${named}\n`);
  // A carrier's receipt names both; gate-runner.mjs gives the directory for a carried run only.
  if (!out) return;
  // A named view is the repository's inputs, not all inputs: the job could also read this device's /usr
  // and /etc, and a service of the same user could read for it (confinedArgv says what stays open).
  writeFileSync(join(out, 'scenarios'), passed + '\n');
  if (before) writeFileSync(join(out, 'household'), JSON.stringify(before.household) + '\n');
  if (view && !open) writeFileSync(join(out, 'view'), view + '\n');
}

// What a confined job is told of the household: beside its view, where it reads and cannot write.
const HOUSEHOLD_FILE = 'household-peers.json';

function jobEnv(scratch, household = false) {
  return { ...namedEnv(scratch), PATH: '/usr/bin:/bin',
    ...(household && { E2E_HOUSEHOLD_FIXTURE_PATH: join(scratch, HOUSEHOLD_FILE) }) };
}

function invoke(bin, args, cwd, env, { prefix = [], stdio = 'inherit' } = {}) {
  const [first, ...rest] = [...prefix, bin, ...args];
  const result = spawnSync(first, rest, { cwd, env, stdio });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(bin + ' failed: ' + (result.signal || result.status));
}

/** Measures the view staged at `scratch`/view. `view` is its commit's inventory, absent for the working tree. */
export function measureStagedView(gate, scratch, view, outer = process.env, ask = askHousehold) {
  const dest = join(scratch, 'view');
  runMeasure(gate, scratch, {
    node: (prefix, dir, tool, ...args) => invoke(process.execPath, [join(dest, dir, 'node_modules', tool), ...args], join(dest, dir),
      jobEnv(scratch, gate.measure.household), { prefix, stdio: ['ignore', 'inherit', 'inherit'] }),
    staged: () => view ? stagedProblem(view.entries, dest) : null,
    household: () => ask(outer.GATE_HOUSEHOLD_DIR),
    view: view?.digest ?? null, carried: outer.GATE_RUN_KIND === 'carried', out: outer.GATE_CORPUS_RESULT,
  });
}

function run(root, gate, scratch, commit) {
  checkTsAncestors(scratch);
  const dest = join(scratch, 'view');
  const env = jobEnv(scratch);
  // The ordinary gate retains frozen installation. Carry uses a prepared
  // workspace and verifies its entire copied dependency graph instead.
  if (gate.dir === seed && process.env.GATE_RUN_KIND !== 'carried') {
    invoke('pnpm', ['install', '--frozen-lockfile', '--ignore-scripts'], join(root, seed), process.env);
  }
  let closure, view;
  if (commit) {
    if (!/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(commit)) throw new Error('invalid gate commit');
    view = tsInventory(root, commit, gate);
    writeBlobs(root, view.entries, dest);
    closure = view.closure;
  } else {
    copyWorkingTree(tsMatcher(gate), dest, { root });
    closure = tsPackages(root, gate, readFileSync(join(dest, 'pnpm-lock.yaml'), 'utf8')).closure;
  }
  if (linksOutside(dest).length) throw new Error('external input link');
  copyClosure(closure, dest, { root, omitBin: true });
  if (gate.measure) emptyEsbuildBin(closure, dest);
  if (linksOutside(dest).length) throw new Error('external package link');
  const staged = tsPackages(dest, gate, readFileSync(join(dest, 'pnpm-lock.yaml'), 'utf8'));
  if (commit && verifyTools(gate, view.entries, staged.digest) !== view.digest) {
    throw new Error('TypeScript gate inputs changed during staging');
  }
  if (gate.measure) {
    measureStagedView(gate, scratch, view);
    return;
  }
  const node = (dir, tool, ...args) => invoke(process.execPath, [join(dest, dir, 'node_modules', tool), ...args], join(dest, dir), env);
  const build = (dir, ...args) => node(dir, 'typescript/bin/tsc', ...args);
  build(epr);
  if (gate.dir === seed) {
    build(fs);
    build(sdk);
    node(seed, 'tsx/dist/cli.mjs', 'src/schema-validation.ts', '../data/lamad/content');
    build(seed, '--noEmit');
  }
  node(gate.dir, 'vitest/vitest.mjs', 'run');
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const gate = tsGates.find(row => row.project === process.argv[2]);
  if (!gate || process.argv.length !== 3) throw new Error('unknown TypeScript gate');
  const commit = process.env.GATE_TS_COMMIT;
  if (process.env.GATE_RUN_KIND === 'carried' && !commit) throw new Error('missing gate commit');
  const scratch = mkdtempSync(join(runTop(), 'typescript-'));
  try {
    for (const dir of jobDirs) mkdirSync(join(scratch, dir));
    run(fileURLToPath(new URL('../../', import.meta.url)).slice(0, -1), gate, scratch, commit);
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}
