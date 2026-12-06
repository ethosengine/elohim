import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { relative, resolve } from 'node:path';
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

// Cargo itself resolves implicit tests/foo.rs and tests/foo/main.rs, explicit
// paths, autotests=false, and workspace members (including out-of-tree members).
// Metadata neither builds the crate nor consults the network or dependency cache.
function cargoInventory(root) {
  const cache = new Map();
  return dir => {
    const manifest = resolve(root, dir, 'Cargo.toml');
    if (!cache.has(manifest)) {
      cache.set(manifest, JSON.parse(execFileSync('cargo', [
        'metadata', '--locked', '--offline', '--no-deps', '--format-version', '1', '--manifest-path', manifest,
      ], { cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024 })));
    }
    return cache.get(manifest);
  };
}

// These three commands explicitly pass --workspace, even if default-members
// later narrows. For other dirs Cargo reports the selected package(s) itself.
const workspaceGates = new Set(['eprfs', 'eprfs-live-corpus', 'memory-ceremony']);

function testPaths(root, owner, dir, inventory) {
  const names = namedTargets(root, owner);
  const found = new Set();
  const paths = [];
  for (const directory of packageDirs[owner] || [dir]) {
    const metadata = inventory(directory);
    const members = workspaceGates.has(owner) ? metadata.workspace_members : metadata.workspace_default_members;
    for (const pkg of metadata.packages.filter(pkg => members.includes(pkg.id))) {
      for (const target of pkg.targets) {
        if (!target.kind.includes('test') || (names && !names.has(target.name))) continue;
        found.add(target.name);
        paths.push(relative(root, target.src_path));
      }
    }
  }
  for (const name of names || []) {
    if (!found.has(name)) throw new Error(`${owner} names missing Cargo test target '${name}'`);
  }
  return paths;
}

export function findUnselectedTests(root, manifests, exception) {
  const inventory = cargoInventory(root);
  const gaps = [];
  const pending = [];
  let checked = 0;
  // Expire the exact owner/path exceptions as soon as the reviewed Edge manifest changes.
  const edge = manifests.find(manifest => manifest.path === exception?.manifest);
  const beforeRoll = edge && createHash('sha256').update(JSON.stringify(edge.content)).digest('hex') === exception.before;
  for (const manifest of manifests) {
    // A gate borrows steps only from its own manifest. Use the ordinary graph
    // walk there for each path, so upstream propagation cannot stand in for ownership.
    const selected = new Map();
    for (const [owner, project] of Object.entries(manifest.content.gate?.projects || {})) {
      if (!project.run.cargo) continue;
      for (const path of testPaths(root, owner, project.dir, inventory)) {
        checked++;
        if (!selected.has(path)) selected.set(path, walkGraph([manifest], [path]).projects.map(p => p.name));
        if (selected.get(path).includes(owner)) continue;
        if (beforeRoll && exception.targets[owner]?.includes(path)) {
          pending.push({ owner, path, ref: exception.ref });
        } else {
          gaps.push({ owner, path });
        }
      }
    }
  }
  return { checked, gaps, pending };
}
