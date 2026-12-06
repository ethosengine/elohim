import { readFileSync } from 'node:fs';
import { relative, resolve } from 'node:path';
import { matchInputs } from './gate-inputs.mjs';
import { auditDeadline, cargoTestInventory } from './cargo-test-inventory.mjs';
import { walkGraph } from './graph-walker.mjs';

// The ordinary case is the gate's own crate. These recipes compile a different
// package set, or use Cargo only to build a tool. Ownership is independent of
// the selection globs being tested, including when two gates share a crate.
const packageDirs = {
  'elohim-epr': ['elohim/epr', 'elohim/epr-rea', 'elohim/epr-index'],
  'elohim-ark': ['elohim/ark/core', 'elohim/ark/cli', 'elohim/ark/supervisor'],
  'elohim-placement': ['elohim/placement/core', 'elohim/elohim-compute'],
  'manifest-hygiene': ['elohim/holochain/tests/manifest-hygiene'],
  'sweettest-check': ['elohim/holochain/tests/sweettest'],
  'memory-ceremony': ['elohim/eprfs'],
  'domain-types': ['imagodei', 'infrastructure', 'lamad', 'qahal', 'shefa', 'avodah']
    .map(domain => `elohim/sdk/domains/${domain}/types`),
  'orchestrator-tree': [], // builds epr for the Node suite
  'rust-style': [], // builds and runs the style checker; rust-style-checker tests it
};

// Read named test subsets from the commands that actually run them. A change
// in command shape must be reviewed before it can narrow the inventory.
function namedTargets(root, name) {
  let targets;
  const read = path => readFileSync(resolve(root, path), 'utf8');
  if (name === 'memory-ceremony' || name === 'epr-storage') {
    const recipe = name === 'memory-ceremony'
      ? read('genesis/orchestrator/gate-memory-ceremony.sh').split('\n').filter(line => /^\(cargo test /.test(line)).join('\n')
      : read('justfile').match(/^_gate-epr-storage:\n((?:[ \t].*\n)+)/m)?.[1];
    targets = [...(recipe || '').matchAll(/--test ([\w-]+)/g)].map(match => match[1]);
  } else if (name === 'eprfs-live-corpus') {
    targets = read('genesis/orchestrator/gate-eprfs-live-corpus.sh')
      .match(/^for target in ([\w -]+); do$/m)?.[1].split(/\s+/);
  } else {
    return null;
  }
  if (!targets?.length) throw new Error(`Cannot determine named Cargo test targets for ${name}`);
  return new Set(targets);
}

// These three commands explicitly pass --workspace, even if default-members
// later narrows. For other dirs Cargo reports the selected package(s) itself.
const workspaceGates = new Set(['eprfs', 'eprfs-live-corpus', 'memory-ceremony']);

function testPaths(root, owner, dir, inventory, diagnostics) {
  const names = namedTargets(root, owner);
  const found = new Set();
  const paths = new Set();
  for (const directory of packageDirs[owner] || [dir]) {
    const manifest = relative(root, resolve(root, directory, 'Cargo.toml'));
    if (!inventory.manifests.has(manifest)) diagnostics.push(`${owner} references missing Cargo manifest ${manifest}`);
    const metadata = inventory.manifests.get(manifest);
    if (!metadata) continue;
    const members = workspaceGates.has(owner) ? metadata.workspace_members : metadata.workspace_default_members;
    for (const id of members) {
      const pkg = inventory.packages.get(id);
      if (!pkg) continue;
      const targets = pkg.targets.filter(t => !names || names.has(t.name));
      if (names && !targets.length) continue; // this named recipe runs no target of the package
      pkg.owners.add(owner);
      for (const target of targets) found.add(target.name);
      const sources = names ? [...targets.map(t => t.path), ...pkg.helpers] : pkg.sources;
      for (const path of sources) {
        pkg.claimed.add(path);
        paths.add(path);
      }
    }
  }
  for (const name of names || []) {
    if (!found.has(name)) diagnostics.push(`${owner} names missing or unexamined Cargo test target '${name}'`);
  }
  return paths;
}

export function findUnselectedTests(root, manifests, exceptions = [], options = {}) {
  const diagnostics = [];
  const deadline = options.deadline ?? auditDeadline(options);
  let inventory;
  try {
    inventory = cargoTestInventory(root, diagnostics, { ...options, deadline });
  } catch (error) {
    return { checked: 0, gaps: [], pending: [], stale: [], diagnostics: [error.message], manifestCount: 0 };
  }
  const gaps = [];
  const pendingCounts = new Map();
  let checked = 0;
  selection: for (const manifest of manifests) {
    // A gate borrows steps only from its own manifest. Use the ordinary graph
    // walk there for each path, so upstream propagation cannot stand in for ownership.
    const selected = new Map();
    for (const [owner, project] of Object.entries(manifest.content.gate?.projects || {})) {
      if (!project.run.cargo) continue;
      const awaitingRoll = exceptions.filter(e => e.owner === owner && !project.inputs?.sources?.includes(e.input));
      let paths;
      try {
        paths = testPaths(root, owner, project.dir, inventory, diagnostics);
      } catch (error) {
        diagnostics.push(`${owner}: ${error.message}`);
        continue;
      }
      for (const path of paths) {
        if (performance.now() >= deadline) break selection;
        checked++;
        if (!selected.has(path)) selected.set(path, walkGraph([manifest], [path]).projects.map(p => p.name));
        if (selected.get(path).includes(owner)) continue;
        const declaration = awaitingRoll.find(e => matchInputs({ sources: [e.input] }, [path], { includeGovernance: true }).length);
        if (declaration) {
          pendingCounts.set(declaration, (pendingCounts.get(declaration) || 0) + 1);
        } else {
          gaps.push({ owner, path });
        }
      }
    }
  }
  const pending = [...pendingCounts].map(([declaration, count]) => ({ ...declaration, count }));
  if (performance.now() >= deadline) {
    diagnostics.push('cannot finish Cargo coverage: overall Cargo audit deadline reached (rerun cargo-coverage)');
    return { checked, gaps, pending, stale: [], diagnostics, manifestCount: inventory.manifests.size };
  }
  const stale = exceptions.filter(declaration => !pendingCounts.has(declaration));
  const allowed = new Map((options.unowned || []).map(entry => [entry.package, entry]));
  for (const pkg of inventory.packages.values()) {
    const entry = allowed.get(pkg.path);
    allowed.delete(pkg.path);
    if (entry && (pkg.owners.size || !pkg.sources.size)) {
      diagnostics.push(`stale unowned declaration for ${pkg.path} (remove it from cargo-test-unowned.json)`);
    }
    const missing = [...pkg.sources].filter(path => !pkg.claimed.has(path));
    if (!missing.length) continue;
    if (!pkg.owners.size && entry?.reason?.trim() && entry.runsToday?.trim() && entry.testCount === pkg.targets.length) continue;
    diagnostics.push(`unowned Cargo test sources in ${pkg.path}: ${missing.join(', ')} (declare a gate owner or document the unowned package and its current test count)`);
  }
  for (const path of allowed.keys()) diagnostics.push(`unexamined or stale unowned declaration for ${path}`);
  if (performance.now() >= deadline) diagnostics.push('cannot finish Cargo coverage: overall Cargo audit deadline reached (rerun cargo-coverage)');
  return { checked, gaps, pending, stale, diagnostics, manifestCount: inventory.manifests.size };
}
