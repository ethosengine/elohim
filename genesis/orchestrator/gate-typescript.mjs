// Each row runs a fixed program in a private projection: two TypeScript gates
// and one measurement (a cucumber feature that needs no household). Carry reads
// only immutable objects. A developer's local gate still sees working edits.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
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
function measureMatcher({ feature, steps }) {
  const files = new Set(['.ci-ignore', 'pnpm-lock.yaml', 'pnpm-workspace.yaml',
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

function runMeasure(gate, scratch, node) {
  const { profile, scenarios } = gate.measure;
  const report = join(scratch, 'report.json');
  node(gate.dir, '@cucumber/cucumber/bin/cucumber.js', '--profile', profile, '--format', 'json:' + report);
  const passed = passedScenarios(JSON.parse(readFileSync(report, 'utf8')), scenarios);
  process.stdout.write(`[measure] ${gate.project}: ${passed} scenario(s) passed\n`);
  // A carrier's receipt names the count; gate-runner.mjs gives the directory for a carried run only.
  const out = process.env.GATE_CORPUS_RESULT;
  if (out) writeFileSync(join(out, 'scenarios'), passed + '\n');
}

function run(root, gate, scratch, commit) {
  checkTsAncestors(scratch);
  const dest = join(scratch, 'view');
  const env = namedEnv(scratch);
  env.PATH = '/usr/bin:/bin';
  const invoke = (bin, args, cwd, environment = env) => {
    const result = spawnSync(bin, args, { cwd, env: environment, stdio: 'inherit' });
    if (result.error) throw result.error;
    if (result.status !== 0) throw new Error(bin + ' failed: ' + (result.signal || result.status));
  };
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
  const node = (dir, tool, ...args) => invoke(process.execPath, [join(dest, dir, 'node_modules', tool), ...args], join(dest, dir));
  const build = (dir, ...args) => node(dir, 'typescript/bin/tsc', ...args);
  if (gate.measure) {
    runMeasure(gate, scratch, node);
    return;
  }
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
    for (const dir of ['home', 'tmp']) mkdirSync(join(scratch, dir));
    run(fileURLToPath(new URL('../../', import.meta.url)).slice(0, -1), gate, scratch, commit);
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}
