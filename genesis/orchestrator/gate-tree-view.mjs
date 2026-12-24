// Build a disposable checkout without checkout filters, linked worktree
// configuration, user hooks or a shared index. Only Git objects are borrowed.
// A test can inspect history without inheriting the user's branches and notes.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { runTop } from './suite-env.mjs';
import {
  blobAt, checkLockVersions, closureDigest, copyClosure, git, gitEnv, linksOutside,
  moduleStore, packageClosure, treeEntries, updateNoneSubmodules, writeBlobs,
} from './suite-inventory.mjs';
import { checkTsAncestors, tsGates, tsPackages } from './gate-typescript.mjs';

const dir = 'genesis/orchestrator';
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const env = { ...gitEnv(), GIT_GRAFT_FILE: '/dev/null', GIT_ALLOW_PROTOCOL: '' };
const required = {
  '.': ['husky', 'ajv', 'ajv-formats', 'js-yaml', 'picomatch', 'yaml', 'tsx', 'multiformats', '@ipld/dag-cbor',
    '@holochain/client', '@msgpack/msgpack'],
  [dir]: ['yaml'],
  'genesis/a2o': ['@holochain/client', '@msgpack/msgpack'],
};
const shims = {
  '.husky/_/h': '70200b200ca709b0622784f93839a5b2872333a917a09afddefd7dc2d8cdc680',
  '.husky/_/commit-msg': '34fe496008be71d8fdd446b2cce81e4bb0406109c130eafc583fbd9fe33244e2',
};
const packagesPin = '284e9e326516a24067258256fbda5c8ce9798319291a434b97999647c081c0c8';

export function treePackages(root, lock) {
  const closure = packageClosure(root, required);
  checkLockVersions(closure, lock, { root });
  return { closure, digest: closureDigest(closure, root, { omitBin: true }) };
}

/**
 * The installed package graphs this view copies, each held to its pin. A measurement's packages are
 * not among them: no tree test runs one, and its launcher holds them to their pin when it runs.
 */
export function treeGraphs(root, lock) {
  const graphs = [{ project: 'orchestrator-tree', pin: packagesPin, ...treePackages(root, lock) },
    ...tsGates.filter(gate => !gate.measure)
      .map(gate => ({ project: gate.project, pin: gate.packages, ...tsPackages(root, gate, lock) }))];
  for (const { project, pin, digest } of graphs) {
    if (digest !== pin) throw new Error('unreviewed tree dependency graph of ' + project);
  }
  return graphs;
}

const lib = dir + '/node_modules/npm-groovy-lint/lib/java/groovy/lib';
const jarPin = 'f50225091c65c82d6fd40b3a5dbe037977fdf995c07b800c54b42afcdb65726b';
function jars(root) {
  const names = readdirSync(join(root, lib)).filter(name => name.endsWith('.jar')).sort();
  const files = names.map(name => [name, readFileSync(join(root, lib, name))]);
  if (sha(JSON.stringify(files.map(([name, bytes]) => [name, sha(bytes)]))) !== jarPin) {
    throw new Error('unreviewed tree Groovy classpath');
  }
  return files;
}

// Carrier installs never run lifecycle scripts. Reproduce only the two
// fixture shims using the reviewed Husky distribution, never a live hook.
export function shimBytes(root, path) {
  const bytes = path === '.husky/_/h' ? readFileSync(join(root, 'node_modules/husky/husky'))
    : Buffer.from('#!/usr/bin/env sh\n. "$(dirname "$0")/h"');
  if (sha(bytes) !== shims[path]) throw new Error('unreviewed hook shim: ' + path);
  return bytes;
}

export function treeViewInventory(root, commit, spawn = spawnSync) {
  if (!/^(?:[a-f0-9]{40}|[a-f0-9]{64})$/.test(commit)) throw new Error('invalid tree gate commit');
  const entries = treeEntries(root, commit, env, spawn);
  if (!entries.length) throw new Error('empty tree gate commit');
  for (const { path, mode } of entries) {
    if (!['100644', '100755', '120000', '160000'].includes(mode) ||
        path.split('/').some(part => ['', '.', '..', '.git', 'node_modules'].includes(part)) || path.startsWith('.husky/_/')) {
      throw new Error('unsafe tree entry: ' + path);
    }
  }
  // The registry walks ordinary submodules. Read their manifests at the
  // gitlink, never from an installed (possibly dirty) submodule checkout.
  // Even update=none pins need an object store for the bootstrap audit.
  const none = updateNoneSubmodules({ root, commit, env, spawn });
  const pins = entries.filter(row => row.mode === '160000').map(({ path, oid }) => {
    const store = moduleStore(root, path, oid, env, spawn);
    if (!store) throw new Error('missing pinned submodule: ' + path);
    const manifests = none.has(path) ? [] : treeEntries(store, oid, env, spawn).filter(entry =>
      entry.type === 'blob' && entry.mode !== '120000' && /(^|\/)build-manifest\.json$/.test(entry.path));
    return { path, oid, store, manifests };
  });
  const graphs = treeGraphs(root, blobAt(root, commit, 'pnpm-lock.yaml', env, spawn));
  for (const path of Object.keys(shims)) shimBytes(root, path);
  jars(root);
  return { entries, graphs, pins, digest: sha(JSON.stringify({
    commit, entries, shims, jarPin, packages: graphs.map(row => row.digest),
    pins: pins.map(({ path, oid, manifests }) => ({ path, oid, manifests })),
  })) };
}

function borrowObjects(source, dest, bare) {
  const objects = git(['rev-parse', '--path-format=absolute', '--git-path', 'objects'], { cwd: source, env }).trim();
  if (!objects.startsWith('/') || /[\r\n]/.test(objects)) throw new Error('invalid object directory');
  mkdirSync(dest, { recursive: true });
  git(['init', '-q', '--template=', ...(bare ? ['--bare'] : [])], { cwd: dest, env });
  const info = join(dest, bare ? '' : '.git', 'objects/info');
  mkdirSync(info, { recursive: true });
  writeFileSync(join(info, 'alternates'), objects + '\n', { flag: 'wx' });
}

export function stageTree(root, dest, commit) {
  checkTsAncestors(dest);
  const { entries, graphs, pins } = treeViewInventory(root, commit);
  borrowObjects(root, dest, false);
  git(['update-ref', '--no-deref', 'HEAD', commit], { cwd: dest, env });
  git(['read-tree', commit], { cwd: dest, env });
  const blobs = entries.filter(row => row.type === 'blob');
  for (let at = 0; at < blobs.length; at += 512) writeBlobs(root, blobs.slice(at, at + 512), dest, env);
  if (linksOutside(dest).length) throw new Error('tree links outside view');
  for (const { path, store, manifests } of pins) {
    mkdirSync(join(dest, path));
    borrowObjects(store, join(dest, '.git/modules', path), true);
    writeBlobs(store, manifests, join(dest, path), env);
  }
  mkdirSync(join(dest, '.husky/_'), { recursive: true });
  for (const path of Object.keys(shims)) writeFileSync(join(dest, path), shimBytes(root, path), { flag: 'wx', mode: 0o755 });
  for (const { closure } of graphs) copyClosure(closure, dest, { root, omitBin: true });
  mkdirSync(join(dest, lib), { recursive: true });
  for (const [name, bytes] of jars(root)) writeFileSync(join(dest, lib, name), bytes, { flag: 'wx' });
  if (linksOutside(dest).length) throw new Error('dependency outside tree view');
  treeGraphs(dest, readFileSync(join(dest, 'pnpm-lock.yaml'), 'utf8'));
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const scratch = mkdtempSync(join(runTop(), 'tree-'));
  try {
    const dest = join(scratch, 'view');
    stageTree(resolve(import.meta.dirname, '../..'), dest, process.env.GATE_TREE_COMMIT);
    const child = spawnSync(process.execPath, ['suite-run.mjs', 'tree'], {
      cwd: join(dest, dir), stdio: 'inherit', env: process.env,
    });
    if (child.error) throw child.error;
    process.exitCode = child.status ?? 1;
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}
