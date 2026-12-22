import { spawnSync } from 'node:child_process';
import { lstatSync } from 'node:fs';
import { basename, dirname, join, relative, resolve } from 'node:path';
import { RUSTUP_GUARD } from './gate-rustup-guard.mjs';

// A single monotonic deadline covers discovery, metadata for every package and
// gate selection. Each child gets at most the remaining time.
export function auditDeadline({ budgetMs = 300_000 } = {}) {
  return performance.now() + budgetMs;
}

export function remainingMs(deadline, subject, cap = Infinity) {
  const left = Math.ceil(deadline - performance.now());
  if (left <= 0) throw new Error(`cannot examine ${subject}: overall Cargo audit deadline reached (rerun cargo-coverage)`);
  return Math.min(cap, left);
}

// List the commit named by the checkout, independent of staging and local build
// output. A populated submodule is read at its parent's committed gitlink.
export function trackedFiles(root, { deadline, git = 'git', listingTimeoutMs = 10_000 }, recurse = false) {
  const listingDeadline = Math.min(deadline, performance.now() + listingTimeoutMs);
  const files = new Map();
  function list(prefix, revision) {
    const timeout = remainingMs(listingDeadline, prefix || 'checkout');
    const result = spawnSync(git, ['ls-tree', '-rz', '--full-tree', revision], {
      cwd: resolve(root, prefix), encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, timeout, killSignal: 'SIGKILL',
    });
    if (result.error?.code === 'ETIMEDOUT') throw new Error(`cannot examine ${prefix || 'checkout'}: git ls-tree timed out after ${timeout} ms (retry the committed tree listing)`);
    if (result.status !== 0) throw new Error(`cannot examine ${prefix || 'checkout'}: git ls-tree failed (check that ${revision} is available)`);
    for (const record of result.stdout.split('\0')) {
      if (!record) continue;
      const tab = record.indexOf('\t');
      const [mode, , oid] = record.slice(0, tab).split(' ');
      const path = join(prefix, record.slice(tab + 1));
      if (mode === '160000') {
        if (recurse && lstatSync(resolve(root, path, '.git'), { throwIfNoEntry: false })) list(path, oid);
      } else files.set(path, mode);
    }
  }
  list('', 'HEAD');
  return files;
}

export function checkSource(root, path, mode) {
  const fail = reason => { throw new Error(`cannot examine ${path}: ${reason} (restore the committed regular file)`); };
  if (mode === '120000') fail('symlink in the committed tree');
  // lstat on a leaf alone follows any symlink in a parent directory.
  let parent = root;
  for (const component of path.split('/').slice(0, -1)) {
    parent = join(parent, component);
    const dir = lstatSync(parent, { throwIfNoEntry: false });
    if (!dir?.isDirectory()) fail(`parent ${relative(root, parent)} is missing or is not a directory`);
  }
  const stat = lstatSync(resolve(root, path), { throwIfNoEntry: false });
  if (!stat) fail('committed file is missing from the checkout');
  if (stat.isSymbolicLink()) fail('symlink in the checkout');
  if (!stat.isFile()) fail('committed regular file has a different type in the checkout');
}

function cargoMetadata(root, path, cargo, timeoutMs) {
  const args = ['metadata', '--locked', '--offline', '--no-deps', '--format-version', '1', '--manifest-path', path];
  const result = spawnSync(cargo, args, {
    cwd: root, env: { ...process.env, ...RUSTUP_GUARD }, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024, timeout: timeoutMs, killSignal: 'SIGKILL',
  });
  const fail = (reason, cure) => { throw new Error(`cannot examine ${path}: ${reason} (${cure})`); };
  if (result.error?.code === 'ENOENT') fail('cargo is unavailable', 'install Cargo and put it on PATH');
  if (result.error?.code === 'ETIMEDOUT') fail(`cargo metadata timed out after ${timeoutMs} ms`, `try cargo ${args.join(' ')}`);
  if (result.error || result.status !== 0) {
    const detail = result.stderr?.trim().split(/\r?\n/).filter(Boolean).at(-1)?.trim();
    fail(detail || result.error?.code || `cargo exited ${result.status ?? result.signal}`, `run cargo ${args.join(' ')} and resolve the error`);
  }
  let metadata;
  try {
    metadata = JSON.parse(result.stdout);
  } catch {
    fail('cargo metadata returned invalid JSON', `run cargo ${args.join(' ')} and inspect its output`);
  }
  if (![metadata?.packages, metadata?.workspace_members, metadata?.workspace_default_members].every(Array.isArray)) {
    fail('cargo metadata omitted workspace members or packages', 'use the pinned Cargo toolchain');
  }
  return metadata;
}

export function cargoTestInventory(root, diagnostics, options) {
  const { cargo = 'cargo', timeoutMs = 30_000, deadline } = options;
  const files = trackedFiles(root, options);
  const manifests = new Map();
  const packages = new Map();
  const paths = [...files.keys()].filter(path => basename(path) === 'Cargo.toml');
  for (const path of paths) {
    if (performance.now() >= deadline) break;
    manifests.set(path, null);
    const tests = join(dirname(path), 'tests');
    const sources = new Set();
    const helpers = [];
    // Check the committed test tree independently: a missing target can make
    // Cargo reject the manifest before it can enumerate the package.
    for (const file of files.keys()) {
      if (file !== tests && !file.startsWith(tests + '/')) continue;
      try { checkSource(root, file, files.get(file)); }
      catch (error) { diagnostics.push(error.message); continue; }
      if (!file.endsWith('.rs')) continue;
      sources.add(file);
      // Top-level tests/*.rs are targets even if imported with mod; nested Rust
      // files are shared by every gate running tests in this package.
      if (dirname(file) !== tests) helpers.push(file);
    }
    try {
      checkSource(root, path, files.get(path));
      const metadata = cargoMetadata(root, path, cargo, remainingMs(deadline, path, timeoutMs));
      manifests.set(path, metadata);
      const pkg = metadata.packages.find(pkg => relative(root, pkg.manifest_path) === path);
      if (!pkg) continue; // virtual workspace manifest
      // Cargo also auto-discovers tests generated on disk. Only the committed
      // sources can travel with this revision.
      const targets = pkg.targets.filter(t => t.kind.includes('test'))
        .map(t => ({ name: t.name, path: relative(root, t.src_path) })).filter(t => files.has(t.path));
      for (const target of targets) {
        if (target.path.startsWith(tests + '/') && target.path.endsWith('.rs')) continue;
        try { checkSource(root, target.path, files.get(target.path)); sources.add(target.path); }
        catch (error) { diagnostics.push(error.message); }
      }
      packages.set(pkg.id, { path, targets, sources, helpers, claimed: new Set(), owners: new Set() });
    } catch (error) {
      diagnostics.push(error.message);
    }
  }
  if (performance.now() >= deadline) {
    const unexamined = paths.filter(path => !manifests.get(path));
    if (unexamined.length) diagnostics.push(`overall Cargo audit deadline reached; unexamined manifests: ${unexamined.join(', ')} (rerun cargo-coverage)`);
  }
  return { manifests, packages };
}
