// The gate bootstrap's repository-owned code and control data at a commit.
// Run this reader from trusted installed code. Its sibling declaration supplies the
// approved classifications. A change to an audited program needs a new review.
// This is a committed inventory. Worktree resolver contents and external executables
// still need the execution-root checks and toolchain controls before anything runs.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, readdirSync, readFileSync, realpathSync } from 'node:fs';
import { isAbsolute, posix } from 'node:path';

import { catBlobs } from './fleet-roll-guard.mjs';
import { literalImportClosure } from './gate-fence-scope.mjs';
import { isSiblingGovernancePath, manifestsAt, SIBLING_REUSE_GOVERNANCE_PATHS } from './gate-governance-paths.mjs';
import { gitEnv, treeEntries } from './suite-inventory.mjs';

const INVENTORY = 'genesis/orchestrator/gate-bootstrap-inventory.mjs';
const DECLARATION = 'genesis/orchestrator/gate-bootstrap-inventory.json';
const inventoryText = readFileSync(new URL(import.meta.url), 'utf8');
const declarationText = readFileSync(new URL('./gate-bootstrap-inventory.json', import.meta.url), 'utf8');
const declaration = JSON.parse(declarationText);
const FULL_OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const REGULAR = new Set(['100644', '100755']);
const BUFFER_LIMIT = 32 * 1024 * 1024;
// A gate waits for its committed inputs. Callers doing optional work cap each
// read to their remaining budget through `run`. This ceiling only bounds a hung Git.
const READ_TIMEOUT = 60_000;
const STYLE_POLICY = '.epr-meta/rust-style-policy.json';
const POOL_POLICY = 'genesis/agentic/pool-policy.json';
const byteOrder = (a, b) => a < b ? -1 : a > b ? 1 : 0;

// These can introduce an interpreter, executable or policy outside the declared
// repository lookup. Values are never reported. The normal external toolchain
// comes from the trusted device. PATH and lockfile installation are not certified here.
// EPR_STORE and BIN_STORE select the bin store the device-epr reader resolves a head from (F3 H6).
const LOOKUP_OVERRIDES = [
  'ARK_BIN', 'BASH_ENV', 'BIN_STORE', 'BRIT_BIN', 'BRIT_BUILD_REF', 'BRIT_BUILD_REF_BIN', 'CARGO_TARGET_POOL_POLICY',
  'ELOHIM_SHIFT_BERTH_ADDRESS', 'ELOHIM_SHIFT_BERTH_TOKEN', 'ENV', 'EPR_BIN', 'EPR_STORE', 'GATE_LIVE_BERTH_BIN',
  'GATE_ROOT', 'GATE_SLOT_PROC_ROOT', 'GH_BIN', 'JUST_DOTENV_COMMAND', 'JUST_JUSTFILE',
  'JUST_JUSTFILE_NAME', 'LD_AUDIT', 'LD_PRELOAD', 'NODE_OPTIONS', 'NODE_PATH',
  'REPO_ROOT', 'SHELLOPTS', 'TIMEOUT_BIN',
];
const pythonOverride = name => name.startsWith('PYTHON');
// Two PYTHON* settings change no import resolution in the one form checked here, never in a form
// the caller asserts. PYTHONDONTWRITEBYTECODE=1 only stops writes (C1 ruling R7). The carrier's
// bytecode prefix (H6) is accepted only for a carried run (GATE_RUN_KIND=carried; any other
// caller, an ordinary gate included, still refuses it), with writes off, as an absolute real path
// to an existing empty directory owned by this user at mode 0700, outside the checkout evaluated
// and outside any Git checkout (a carry worktree is one), every ancestor up to / a real directory
// owned by this user or root and not group- or other-writable unless sticky. Anything else refuses
// with the same override row.
// What the form protects against: a __pycache__ committed in the tree, and a stale or planted cache
// from outside the run, since Python then reads bytecode only from this directory, which starts
// empty and which no other user can replace. What it does not: the gate's own child processes run
// as the same user and can write bytecode there mid-run (the carrier's end check sees only the
// end). Nothing short of a second user or a namespace keeps a same-user process out, and the carry
// does not claim to contain hostile same-user code: a ref the grant covers is one its pusher could
// have pushed to dev.
const present = path => {
  try {
    lstatSync(path);
    return true;
  } catch (error) {
    if (error.code === 'ENOENT') return false;
    throw error;
  }
};
function carriedBytecodePrefix(path, root) {
  if (typeof path !== 'string' || !isAbsolute(path)) return false;
  try {
    if (realpathSync(path) !== path) return false;
    const uid = process.getuid?.();
    const leaf = lstatSync(path);
    if (!leaf.isDirectory() || leaf.uid !== uid || (leaf.mode & 0o7777) !== 0o700 || readdirSync(path).length) return false;
    const checkout = realpathSync(root);
    if (path === checkout || path.startsWith(`${checkout}/`)) return false;
    for (let dir = posix.dirname(path); ; dir = posix.dirname(dir)) {
      const stat = lstatSync(dir);
      if (!stat.isDirectory() || (stat.uid !== uid && stat.uid !== 0)) return false;
      if ((stat.mode & 0o022) && !(stat.mode & 0o1000)) return false;
      if (present(posix.join(dir, '.git'))) return false;
      if (dir === '/') return true;
    }
  } catch {
    return false;
  }
}
const pythonSettingRefused = (env, name, root) => {
  if (name === 'PYTHONDONTWRITEBYTECODE') return env[name] !== '1';
  if (name === 'PYTHONPYCACHEPREFIX') {
    return env.GATE_RUN_KIND !== 'carried' || env.PYTHONDONTWRITEBYTECODE !== '1'
      || !carriedBytecodePrefix(env[name], root);
  }
  return true;
};
const configuredLookup = name => LOOKUP_OVERRIDES.includes(name)
  || pythonOverride(name) || name === 'PATH' || name.startsWith('BASH_FUNC_') || name.startsWith('GATE_')
  || name.startsWith('JUST_');
const pythonName = /^[\p{ID_Start}_][\p{ID_Continue}]*$/u;
const pythonModuleFile = name => {
  const stem = name.split('.')[0];
  return pythonName.test(stem) && /\.(?:py|pyc|so|pyd)$/.test(name) ? stem : null;
};

function isPythonLookup(relative, mode) {
  const [first, second, third] = relative.split('/');
  if (!second) return pythonModuleFile(first) !== null || (mode === '120000' && pythonName.test(first));
  if (first === '__pycache__' && !third) return pythonModuleFile(second) !== null;
  if (!pythonName.test(first)) return false;
  return (!third && pythonModuleFile(second) === '__init__')
    || (second === '__pycache__' && third && pythonModuleFile(third) === '__init__');
}

function inspectPythonTree(entries, prefix, observed, unresolved) {
  const { roots, auditedModules } = declaration.lookup.python;
  const allowed = new Set(Object.values(auditedModules).flat());
  // Bound filesystem lookup by all importable names, so transitive stdlib imports
  // do not need a version-specific mirror. The approved local package additionally
  // checks competing suffixes and cache files for the exact audited helper names.
  const localPackage = '.claude/scripts/_lib';
  const helperNames = new Set(auditedModules._lib.map(path => pythonModuleFile(posix.basename(path))));
  for (const { path, mode } of entries) {
    const absolute = `${prefix}${path}`;
    if (allowed.has(absolute)) continue; // these modes and bytes are verified below
    for (const { path: root } of roots) {
      const base = root === '.' ? '' : `${root}/`;
      const obstructsRoot = root === absolute || root.startsWith(`${absolute}/`);
      if (!obstructsRoot && (!absolute.startsWith(base) || !isPythonLookup(absolute.slice(base.length), mode))) continue;
      observed.add(absolute);
      unresolved.add(`committed bootstrap Python lookup: ${absolute}`);
    }
    if (!absolute.startsWith(`${localPackage}/`)) continue;
    const relative = absolute.slice(localPackage.length + 1);
    const [file, next = ''] = relative.split('/');
    const helper = file === '__pycache__' ? pythonModuleFile(next) : (pythonModuleFile(file) || file);
    if (!(helperNames.has(helper) && isPythonLookup(relative, mode))
        && !(mode === '120000' && relative === '__pycache__')) continue;
    observed.add(absolute);
    unresolved.add(`committed bootstrap Python lookup: ${absolute}`);
  }
}

/** The declared recipe contracts (H3) and audited programs, from the trusted declaration. */
export function recipeContracts() {
  return structuredClone(declaration.recipes || {});
}
export function cargoStepContracts() {
  return structuredClone(declaration.cargoSteps);
}
export function auditedPrograms() {
  return structuredClone(declaration.programs);
}

// H3/finding 4: the cargo, rustc, rustdoc and rustup settings a cargo gate's launch environment may
// carry once run-local-gate.sh has applied its own (gate-bootstrap-inventory.json lookup.cargo.environment).
// This closes those families only. It is not a closed allow-list: any other name (CC, CXX, AR, linker
// names, LD_LIBRARY_PATH, PKG_CONFIG_PATH, OPENSSL_*, SCCACHE_*) passes unenumerated, and device compiler
// selection is trusted like PATH. What closes a carried launch environment is the watcher's keep-list
// (held-tool-watch CARRY_WATCH_KEEP). The lander runs this inventory under gitEnv() (gate-evidence.mjs
// execRootRefusal): it verifies the committed machinery, not the carrier's effective environment, which is
// the carrier's own statement.
function cargoEnvironmentRows(env, project, declared, unresolved) {
  const spec = declaration.lookup.cargo?.environment;
  if (!spec) {
    unresolved.add('bootstrap Cargo environment declaration is missing');
    return;
  }
  const pattern = new RegExp(spec.refusedPattern);
  const cflags = name => /^C(?:XX)?FLAGS_[A-Za-z0-9_]+$/.test(name);
  for (const name of Object.keys(declared)) {
    if (!spec.declared.includes(name) && !cflags(name) && !(name === 'CC_ENABLE_DEBUG_OUTPUT')) {
      unresolved.add(`bootstrap declared cargo environment outside the contract: ${name}`);
    }
  }
  const runner = new Set([...spec.runnerSet, ...Object.keys(declared),
    ...(Object.hasOwn(project.run.cargo, 'rustflags') ? ['RUSTFLAGS'] : [])]);
  for (const [name, value] of Object.entries(env)) {
    if (value == null || value === '' || !pattern.test(name)) continue;
    if (spec.device.includes(name) || runner.has(name) || spec.only?.[name] === value) continue;
    unresolved.add(`bootstrap cargo setting in the launch environment: ${name}`);
  }
  if (!declared[spec.pinned]) unresolved.add(`bootstrap declared cargo environment does not pin ${spec.pinned}`);
}

/** Every directory that holds an entry of the tree. */
function committedDirectories(tree) {
  const found = new Set();
  for (const path of tree.keys()) {
    for (let at = path.lastIndexOf('/'); at > 0; at = path.lastIndexOf('/', at - 1)) {
      const dir = path.slice(0, at);
      if (found.has(dir)) break; // its own parents are in already
      found.add(dir);
    }
  }
  return found;
}

// H6/H3: from each cargo working directory up to the checkout root, the commit holds no cargo
// configuration or toolchain file other than pinned configs for this recipe, no symlinked or
// non-directory `.cargo`, and every component of the working directory is a committed directory.
function committedCargoRows(tree, directories, cwds, observed, unresolved, cargo) {
  const names = [...cargo.configNames, ...cargo.toolchainNames];
  const checked = new Set();
  for (const cwd of cwds) {
    const parts = cwd === '.' ? [] : cwd.split('/');
    if (parts.some(part => !part || part === '.' || part === '..')) {
      unresolved.add(`cargo working directory undescribed: ${cwd}`);
      continue;
    }
    for (let depth = 1; depth <= parts.length; depth++) {
      const component = parts.slice(0, depth).join('/');
      if (tree.has(component)) {
        observed.add(component);
        unresolved.add(`cargo working directory is not a committed directory: ${component}`);
      }
    }
    for (let depth = parts.length; depth >= 0; depth--) {
      const dir = parts.slice(0, depth).join('/');
      if (checked.has(dir)) continue;
      checked.add(dir);
      const dot = dir ? `${dir}/.cargo` : '.cargo';
      if (tree.has(dot)) {
        observed.add(dot);
        unresolved.add(`committed cargo configuration directory is not a directory: ${dot}`);
      }
      for (const name of names) {
        const path = dir ? `${dir}/${name}` : name;
        if (!tree.has(path) && !directories.has(path)) continue;
        for (const [entry, row] of tree) {
          if (entry !== path && !entry.startsWith(`${path}/`)) continue;
          if (entry === path && cargo.audited.includes(path) && row.type === 'blob' && REGULAR.has(row.mode)) continue;
          observed.add(entry);
          unresolved.add(`committed cargo lookup: ${entry}`);
        }
      }
    }
  }
}

function blobId(bytes, width) {
  const body = Buffer.from(bytes);
  return createHash(width === 40 ? 'sha1' : 'sha256')
    .update(`blob ${body.length}\0`).update(body).digest('hex');
}

/**
 * Inspect the shared bootstrap for the normal typed local/Task recipe dispatch.
 * `run` is the caller's bounded local Git runner. `env` describes the requested
 * execution lookup; it is deliberately not forwarded to Git. A partial result
 * still names readable committed inputs, but has no digest.
 */
export function bootstrapInventoryAt(root, commit, { env = {}, spawn = spawnSync, run, project, cargoCwds: recipeCargoCwds = [] } = {}) {
  const inputs = new Map();
  const observed = new Set();
  const unresolved = new Set();
  // The directories the runner's slot preflight runs cargo in (run-local-gate.sh: the declared
  // workspace when it holds a committed Cargo.toml, else the project directory). The carrier holds
  // each one's ancestry to the cargo lookup declaration on disk at both ends of a carried run.
  const cargoCwds = new Set();
  const lookup = structuredClone(declaration.lookup);
  let unavailable = false;
  const finish = () => {
    const rows = [...inputs.values()].sort(([a], [b]) => byteOrder(a, b));
    return {
      paths: [...new Set([...rows.map(([path]) => path), ...observed])].sort(byteOrder),
      inputs: rows,
      unresolved: [...unresolved].sort(byteOrder),
      unavailable,
      lookup,
      cargoCwds: [...cargoCwds].sort(byteOrder),
      digest: unresolved.size || unavailable ? null
        : createHash('sha256').update(JSON.stringify(rows)).digest('hex'),
    };
  };
  if (!FULL_OID.test(commit || '')) {
    unavailable = true;
    unresolved.add('bootstrap inventory requires a full commit ID');
    return finish();
  }
  if (project?.run && !['root-just', 'just'].includes(project.run.kind)) {
    unresolved.add('bootstrap dispatch supports typed local recipes only');
  }
  // The runner's slot preflight filters cargo's member list with `python3 -I -S` once the declared
  // pin is exported (run-local-gate.sh, a pinned row); an older declaration still refuses.
  if (project?.run?.cargo && declaration.lookup.python.cargoPreflightSupported !== true) {
    unresolved.add('bootstrap Cargo preflight Python lookup is unsupported');
  }
  for (const name of LOOKUP_OVERRIDES) {
    if (env[name]) unresolved.add(`bootstrap lookup override: ${name}`);
  }
  for (const name of Object.keys(env)) {
    if (env[name] && pythonOverride(name) && pythonSettingRefused(env, name, root)) unresolved.add(`bootstrap lookup override: ${name}`);
  }
  if (Object.keys(env).some(name => name.startsWith('BASH_FUNC_'))) {
    unresolved.add('bootstrap lookup override: exported shell function');
  }
  // Keep in step with sourceViewMode without importing the execution path into bootstrap.
  if (((env.GATE_SOURCE_VIEW || '').trim() || 'on') !== 'on') {
    unresolved.add('bootstrap lookup override: GATE_SOURCE_VIEW');
  }
  if (env.GATE_ENRICH_SAMPLE === 'on' && env.GATE_RUN_KIND !== 'carried') {
    unresolved.add('bootstrap lookup override: GATE_ENRICH_SAMPLE');
  }

  const local = {
    ...gitEnv(), GIT_NO_REPLACE_OBJECTS: '1', GIT_NO_LAZY_FETCH: '1',
    GIT_GRAFT_FILE: '/dev/null', GIT_ALLOW_PROTOCOL: '',
  };
  const read = (bin, args, options) => (run || spawn)(bin, args, {
    ...options, env: local, killSignal: 'SIGKILL',
    maxBuffer: Math.min(options?.maxBuffer ?? BUFFER_LIMIT, BUFFER_LIMIT),
    timeout: Math.min(options?.timeout ?? READ_TIMEOUT, READ_TIMEOUT),
  });
  try {
    const kind = read('git', ['cat-file', '-t', commit], { cwd: root, encoding: 'utf8' });
    if (kind?.status !== 0 || String(kind.stdout).trim() !== 'commit') {
      throw new Error('bootstrap commit unavailable');
    }
    const tree = new Map(treeEntries(root, commit, local, read).map(entry => [entry.path, entry]));
    const directories = committedDirectories(tree);
    const workspace = project?.run?.cargo?.workspace;
    if (workspace) {
      const manifest = tree.get(`${workspace}/Cargo.toml`);
      cargoCwds.add(manifest?.type === 'blob' ? workspace : project.dir);
    }
    // A recipe contract's cargo working directories (gate-recipe-key.mjs) are held the same way.
    // Only a bound recipe can opt into its own workspace profile. Hold its mode and
    // bytes like the root config and give the watcher the same path for both disk checks.
    const programs = { ...declaration.programs };
    for (const cwd of new Set(recipeCargoCwds)) {
      cargoCwds.add(cwd);
      if (!Object.hasOwn(lookup.cargo.workspaceConfigs, cwd)) continue;
      const config = lookup.cargo.workspaceConfigs[cwd];
      const dir = config.directory ?? cwd;
      if (dir !== cwd && !cwd.startsWith(dir + '/')) {
        unresolved.add('cargo configuration outside the recipe ancestry: ' + dir);
        continue;
      }
      const path = dir + '/.cargo/config.toml';
      programs[path] = config;
      lookup.cargo.audited.push(path);
    }
    if (cargoCwds.size) committedCargoRows(tree, directories, [...cargoCwds], observed, unresolved, lookup.cargo);
    // pnpm expected entries are installed by trusted tooling. The commit may not
    // fill any of these resolver locations, including by replacing a parent.
    const nodeLookup = declaration.lookup.node;
    const installed = [nodeLookup.store, ...nodeLookup.packages.flatMap(pkg => [pkg.link, ...pkg.shadowPaths])];
    // The tree suite asks Node to import tsx from the recipe cwd. The JVM
    // expands the Groovy wildcard directly under that directory's package link.
    // A committed parent, including a symlink, can redirect either lookup.
    if (project?.name === 'orchestrator-tree') {
      installed.push('genesis/orchestrator/node_modules/npm-groovy-lint');
      for (const prefix of ['genesis/orchestrator/', 'genesis/', '']) installed.push(prefix + 'node_modules/tsx');
    }
    for (const lookup of installed) {
      // Only an entry at the lookup, below it, or in place of one of its parents can fill it.
      const parents = lookup.split('/').map((_, i, parts) => parts.slice(0, i).join('/'));
      if (!tree.has(lookup) && !directories.has(lookup) && !parents.some(path => tree.has(path))) continue;
      for (const path of tree.keys()) {
        if (!(path === lookup || path.startsWith(`${lookup}/`) || lookup.startsWith(`${path}/`))) continue;
        observed.add(path);
        unresolved.add(`committed bootstrap package lookup: ${lookup}`);
      }
    }
    // A committed module directory can shadow the store, including via a
    // package-name file or a symlink in a nested fixture's ancestry.
    if (['orchestrator', 'orchestrator-tree'].includes(project?.name)) {
      for (const path of tree.keys()) {
        if (!path.split('/').includes('node_modules')) continue;
        observed.add(path);
        unresolved.add(`committed suite package lookup: ${path}`);
      }
    }
    const selected = new Set([
      INVENTORY, DECLARATION, ...Object.keys(programs), ...Object.keys(declaration.data),
      ...SIBLING_REUSE_GOVERNANCE_PATHS.filter(path => !path.includes('*')),
    ]);
    const ark = declaration.lookup.ark;
    for (const [path, entry] of tree) {
      if (path === ark.familyOverride || path.startsWith(`${ark.familyOverride}/`)) {
        observed.add(path);
        unresolved.add(`committed bootstrap Ark family lookup: ${path}`);
      }
      if (path === ark.root || ark.root.startsWith(`${path}/`)) {
        observed.add(path);
        unresolved.add('committed file obstructs the Ark freshness lookup');
      }
      if (entry.type === 'commit' && entry.mode === '160000') {
        inputs.set(path, [path, entry.mode, entry.oid]);
      } else if (isSiblingGovernancePath(path) || path.split('/').at(-1) === 'build-manifest.json'
          || (path.startsWith(`${ark.root}/`) && ark.suffixes.some(suffix => path.endsWith(suffix)))) {
        selected.add(path);
      }
    }
    for (const path of selected) {
      const entry = tree.get(path);
      if (!entry || entry.type !== 'blob' || !REGULAR.has(entry.mode)) {
        observed.add(path);
        unresolved.add(`missing or non-regular bootstrap input: ${path}`);
        continue;
      }
      inputs.set(path, [path, entry.mode, entry.oid]);
    }
    const blobs = catBlobs(read, root, [...inputs.values()].filter(([, mode]) => REGULAR.has(mode)).map(([, , oid]) => oid));
    const texts = new Map();
    for (const [path, [, mode, oid]] of inputs) {
      if (!REGULAR.has(mode)) continue;
      const text = blobs.get(oid);
      if (typeof text === 'string' && blobId(text, oid.length) === oid) texts.set(path, text);
      else unresolved.add(`unreadable bootstrap blob: ${path}`);
    }
    const source = path => texts.get(path) ?? null;
    manifestsAt(root, commit, read, new Map(), {
      entries: [...tree.values()], blobs,
      observeTree: (entries, prefix) => inspectPythonTree(entries, prefix, observed, unresolved),
    });
    if (source(DECLARATION) !== declarationText || inputs.get(DECLARATION)?.[1] !== '100644') {
      unresolved.add('committed bootstrap declaration differs from the trusted declaration');
    }
    if (source(INVENTORY) !== inventoryText || inputs.get(INVENTORY)?.[1] !== '100644') {
      unresolved.add('committed bootstrap reader differs from the trusted reader');
    }
    const discipline = JSON.parse(source(STYLE_POLICY) || 'null')?.discipline;
    if (!discipline || ['policy', 'guide', 'method'].some(name => !selected.has(discipline[name]?.path))) {
      unresolved.add('Rust style policy has an undeclared discipline input');
    }
    const policy = JSON.parse(source(POOL_POLICY) || 'null');
    const overrides = policy?.cargo_env_overrides || {};
    const applicable = project?.name ? [overrides['*'], overrides[project.name]] : Object.values(overrides);
    const targets = Object.values(policy?.declared_targets || {}).filter(target =>
      target?.workspaces?.includes(project?.run?.cargo?.workspace));
    for (const policyEnv of [...applicable, ...targets.map(target => target.env), project?.run?.cargo?.env]) {
      for (const name of Object.keys(policyEnv || {})) {
        if (configuredLookup(name)) unresolved.add(`bootstrap lookup override in declared cargo environment: ${name}`);
      }
    }
    if (project?.run?.cargo) {
      // The declared map as gate-runner.mjs gateChildEnv builds it: the "*" pin, the project's
      // override, the manifest's run.cargo.env, then the declared target's C flags and env.
      const declared = { ...(overrides['*'] || {}), ...(overrides[project.name] || {}), ...(project.run.cargo.env || {}) };
      for (const [triple, target] of Object.entries(policy?.declared_targets || {})) {
        if (triple.startsWith('_') || !target?.workspaces?.includes(project.run.cargo.workspace)) continue;
        const suffix = triple.replace(/-/g, '_');
        if (typeof target.cflags === 'string') Object.assign(declared, { [`CFLAGS_${suffix}`]: target.cflags, [`CXXFLAGS_${suffix}`]: target.cflags });
        Object.assign(declared, target.env || {});
      }
      cargoEnvironmentRows(env, project, declared, unresolved);
    }
    for (const [path, { mode, sha256, site }] of Object.entries(programs)) {
      const text = source(path);
      if (text !== null && (inputs.get(path)[1] !== mode ||
          createHash('sha256').update(text).digest('hex') !== sha256)) {
        unresolved.add(`unaudited bootstrap program: ${path} (${site})`);
      }
    }
    const resolveImport = (from, specifier) => {
      const target = posix.normalize(posix.join(posix.dirname(from), specifier));
      if (!/^[\w./-]+\.(?:m?js)$/.test(target) || target.startsWith('../') || target.startsWith('/')) {
        unresolved.add(`unsupported bootstrap import in ${from}`);
        return null;
      }
      return target;
    };
    for (const path of literalImportClosure(declaration.importRoots, source, resolveImport)) {
      if (path !== INVENTORY && !Object.hasOwn(declaration.programs, path)) {
        unresolved.add(`undeclared bootstrap import: ${path}`);
      }
    }
  } catch (error) {
    unavailable = true;
    unresolved.add(String(error.message).split('\n')[0]);
  }
  return finish();
}
