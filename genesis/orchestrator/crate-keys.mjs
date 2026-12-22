import { createHash } from 'node:crypto';
import { dirname, relative } from 'node:path';

// Mirrors the eprfs gate's steps (genesis/orchestrator/gate-eprfs.sh, the root justfile's `_gate-eprfs`). Only Cargo workspace-wide steps can
// honestly attribute their closure key to every member; the other steps cover different tools.
export const EPRFS_RECIPE_STEP_COVERAGE = Object.freeze({
  fmt: 'workspace',
  precheck: null,
  lint: 'workspace',
  bins: null,
  ark: null,
  test: 'workspace',
});

function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value && typeof value === 'object') {
    return Object.fromEntries(Object.keys(value).sort().map(key => [key, canonical(value[key])]));
  }
  return value;
}

function digest(value) {
  return createHash('sha256').update(JSON.stringify(canonical(value))).digest('hex');
}

/**
 * The binaries a gate script builds from another Cargo workspace (`cargo build --manifest-path`), as
 * `[{ manifest, package, bin, names }]`. `names` are what a program can call the binary: each variable the
 * script exports with a path ending in `/debug/<bin>`, and that ending. A build of the gate's own workspace
 * is not listed: its bytes are the members' own trees. Throws on a build whose package or binary it cannot read.
 */
export function recipeBinaries(script) {
  const text = String(script ?? '').replace(/^\s*#.*$/gm, '').replace(/\\\n/g, ' ');
  const exported = [...text.matchAll(/^\s*export\s+([A-Za-z_]\w*)=(.*)$/gm)];
  return [...text.matchAll(/\bcargo\s+build\b(?:(?!:::|&&|[;|)\n]).)*/g)].flatMap(([command]) => {
    const flag = (...forms) => forms.map(form => new RegExp(`\\s${form}[=\\s]+(\\S+)`).exec(command)?.[1]).find(Boolean);
    const manifest = flag('--manifest-path');
    if (!manifest) return [];
    const [pkg, bin] = [flag('-p', '--package'), flag('--bin')];
    if (!pkg || !bin) throw new Error(`the recipe's build from ${manifest} names no package and binary`);
    const variables = exported.filter(([, , value]) => new RegExp(`/debug/${bin}["']?\\s*$`).test(value)).map(([, name]) => name);
    return [{ manifest, package: pkg, bin, names: variables.length ? [...variables, `debug/${bin}`] : [] }];
  });
}

/**
 * One shadow verdict key per Cargo workspace member. Workspace dependency keys compose
 * recursively, so a changed crate moves exactly itself and its reverse dependencies, including
 * the members that reach it only as a dev-dependency.
 *
 * `treeOf(dir)` answers for a package everything it is built from: its tree, and what the caller knows it
 * takes from elsewhere. `testBinaries` are programs the recipe builds for its tests, `{ digest, runBy(dir) }`:
 * a crate that reaches a package that can run one is keyed on it in the test phase.
 */
export function crateKeys({
  metadata,
  treeOf,
  toolchain,
  lockDigest,
  outsideReadsDigest,
  workspaceConfigDigest,
  recipeDigest,
  cargoEnv,
  step,
  testBinaries = [],
}) {
  if (!metadata?.workspace_members || !metadata?.packages || !metadata?.resolve?.nodes) return {};
  const members = new Set(metadata.workspace_members);
  const allPackages = new Map(metadata.packages.map(pkg => [pkg.id, pkg]));
  const packages = new Map(metadata.packages.filter(pkg => members.has(pkg.id)).map(pkg => [pkg.id, pkg]));
  const nodes = new Map(metadata.resolve.nodes.map(node => [node.id, node]));
  if (packages.size !== members.size) return {};
  if (!workspaceConfigDigest) throw new Error('workspace configuration digest absent');
  if (!recipeDigest) throw new Error('recipe digest absent');

  // Cargo forbids cycles among normal and build dependencies, but a dev-dependency may close one
  // (eprfs-serve dev-depends on itself with its `testing` feature). So each member has a library
  // key over its own tree, its features and its normal/build workspace dependencies' library keys
  // (acyclic, recursive), and its step key adds the library keys of its dev-only workspace
  // dependencies, minus itself, whose tree the library key already holds.
  const devOnly = dep => Array.isArray(dep.dep_kinds) && dep.dep_kinds.length > 0
    && dep.dep_kinds.every(kind => kind?.kind === 'dev');
  const held = new Map();
  const visiting = new Set();
  const libraryKeyOf = id => {
    if (held.has(id)) return held.get(id);
    if (visiting.has(id)) throw new Error(`workspace dependency cycle at ${id}`);
    const pkg = packages.get(id);
    if (!pkg) throw new Error(`workspace member metadata absent for ${id}`);
    visiting.add(id);
    const node = nodes.get(id) || { deps: [], features: [] };
    const dependencies = (node.deps || [])
      .filter(dep => members.has(dep.pkg) && !devOnly(dep))
      .map(dep => libraryKeyOf(dep.pkg))
      .sort();
    const tree = treeOf(dirname(pkg.manifest_path));
    if (!tree) throw new Error(`tree absent for ${pkg.name}`);
    const key = digest({
      tree,
      features: [...(node.features || [])].sort(),
      dependencies,
    });
    visiting.delete(id);
    held.set(id, key);
    return key;
  };
  const nonMemberClosure = id => {
    const reached = [];
    // A member that only a path package outside the workspace depends on is in no library key here.
    const membersThrough = new Set();
    const visited = new Set();
    const walk = dependencyId => {
      if (visited.has(dependencyId)) return;
      visited.add(dependencyId);
      const node = nodes.get(dependencyId);
      if (!node) throw new Error(`resolved dependency metadata absent for ${dependencyId}`);
      if (!members.has(dependencyId)) {
        const pkg = allPackages.get(dependencyId);
        if (!pkg) throw new Error(`package metadata absent for ${dependencyId}`);
        const dependency = {
          id: dependencyId,
          features: [...(node.features || [])].sort(),
        };
        if (pkg.source == null) {
          // Cargo path IDs contain the absolute checkout. Bind the same package
          // by its relative manifest location on each admitted device.
          if (metadata.workspace_root) {
            dependency.id = JSON.stringify([pkg.name, pkg.version, relative(metadata.workspace_root, pkg.manifest_path)]);
          }
          const tree = treeOf(dirname(pkg.manifest_path));
          if (!tree) throw new Error(`tree absent for non-member path dependency ${pkg.name}`);
          dependency.tree = tree;
        }
        reached.push(dependency);
        for (const dep of node.deps || []) {
          if (members.has(dep.pkg) && dep.pkg !== id && !devOnly(dep)) membersThrough.add(dep.pkg);
        }
      }
      for (const dep of node.deps || []) walk(dep.pkg);
    };
    walk(id);
    return {
      visited,
      digest: digest({
        packages: reached.sort((a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
        members: [...membersThrough].map(libraryKeyOf).sort(),
      }),
    };
  };
  const binariesOf = visited => {
    const dirs = [...visited].map(id => allPackages.get(id)).filter(pkg => pkg.source == null)
      .map(pkg => dirname(pkg.manifest_path));
    return testBinaries.filter(binary => dirs.some(dir => binary.runBy(dir))).map(binary => binary.digest).sort();
  };
  const keyOf = id => {
    const node = nodes.get(id) || { deps: [] };
    const devDependencies = (node.deps || [])
      .filter(dep => members.has(dep.pkg) && dep.pkg !== id && devOnly(dep))
      .map(dep => libraryKeyOf(dep.pkg))
      .sort();
    const closure = nonMemberClosure(id);
    return digest({
      step,
      toolchain,
      cargoEnv: cargoEnv || {},
      lockDigest,
      outsideReadsDigest,
      workspaceConfigDigest,
      recipeDigest,
      library: libraryKeyOf(id),
      devDependencies,
      nonMemberClosure: closure.digest,
      // Only the test phase runs a built program; its name is the recipe's own step name.
      ...(step.endsWith(':test') ? { testBinaries: binariesOf(closure.visited) } : {}),
    });
  };

  return Object.fromEntries([...packages.values()]
    .sort((a, b) => a.name.localeCompare(b.name))
    .map(pkg => [pkg.name, keyOf(pkg.id)]));
}

// A separate Brit step per crate. No workspace lookup uses this namespace.
// Bind all workspace-wide phases together. A partial or failed run says nothing
// about any crate. Time belongs to the workspace and is never multiplied here.
export function crateAttestations(rows, metadata) {
  if (!rows?.length || !metadata?.workspace_members?.length) return [];
  const phases = Object.keys(EPRFS_RECIPE_STEP_COVERAGE).filter(k => EPRFS_RECIPE_STEP_COVERAGE[k]);
  const names = metadata.packages.filter(p => metadata.workspace_members.includes(p.id)).map(p => p.name);
  if (new Set(names).size !== metadata.workspace_members.length || names.length !== metadata.workspace_members.length ||
      rows.length !== phases.length * names.length) return [];
  const byStep = new Map(rows.map(r => [r.step, r]));
  const result = [];
  for (const name of names.sort()) {
    if (!/^[a-zA-Z0-9_-]+$/.test(name)) return [];
    const keys = {};
    for (const phase of phases) {
      const row = byStep.get('eprfs:' + phase + ':' + name);
      if (row?.status !== 'green' || row.parent !== 'eprfs:' + phase ||
          row.synthesized !== false || row.outcome !== 'ran' || !/^[a-f0-9]{64}$/.test(row.key)) return [];
      keys[phase] = row.key;
    }
    result.push({ name: 'eprfs-crate-shadow-' + name, key: digest({ version: 1, name, keys }) });
  }
  return result;
}
