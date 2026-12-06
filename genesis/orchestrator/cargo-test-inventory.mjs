import { spawnSync } from 'node:child_process';
import { lstatSync } from 'node:fs';
import { basename, dirname, relative, resolve } from 'node:path';

// A single monotonic deadline covers discovery, metadata for every package and
// gate selection. Each child gets at most the remaining time.
export function auditDeadline({ budgetMs = 90_000 } = {}) {
  return performance.now() + budgetMs;
}

export function remainingMs(deadline, subject, cap = Infinity) {
  const left = Math.ceil(deadline - performance.now());
  if (left <= 0) throw new Error(`cannot examine ${subject}: overall Cargo audit deadline reached (rerun cargo-coverage)`);
  return Math.min(cap, left);
}

export function trackedFiles(root, { deadline, git = 'git', listingTimeoutMs = 5_000 }, args = []) {
  const timeout = remainingMs(deadline, 'checkout', listingTimeoutMs);
  const result = spawnSync(git, ['ls-files', '--cached', '--stage', '-z', ...args], {
    cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024, timeout, killSignal: 'SIGKILL',
  });
  if (result.error?.code === 'ETIMEDOUT') throw new Error(`cannot examine checkout: git ls-files timed out after ${timeout} ms (retry the tracked file listing)`);
  if (result.status !== 0) throw new Error('cannot examine checkout: git ls-files failed (run from a Git worktree)');
  const files = new Map();
  for (const record of result.stdout.split('\0')) {
    if (!record) continue;
    const tab = record.indexOf('\t');
    files.set(record.slice(tab + 1), record.slice(0, 6));
  }
  return files;
}

function cargoMetadata(root, path, cargo, timeoutMs) {
  const args = ['metadata', '--locked', '--offline', '--no-deps', '--format-version', '1', '--manifest-path', path];
  const result = spawnSync(cargo, args, {
    cwd: root, encoding: 'utf8', maxBuffer: 32 * 1024 * 1024, timeout: timeoutMs, killSignal: 'SIGKILL',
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
  const { cargo = 'cargo', timeoutMs = 15_000, deadline } = options;
  const files = trackedFiles(root, options);
  const manifests = new Map();
  const packages = new Map();
  for (const path of [...files.keys()].filter(path => basename(path) === 'Cargo.toml')) {
    if (!lstatSync(resolve(root, path), { throwIfNoEntry: false })) continue; // deleted in the worktree
    manifests.set(path, null);
    try {
      const metadata = cargoMetadata(root, path, cargo, remainingMs(deadline, path, timeoutMs));
      manifests.set(path, metadata);
      const pkg = metadata.packages.find(pkg => relative(root, pkg.manifest_path) === path);
      if (!pkg) continue; // virtual workspace manifest
      const tests = relative(root, resolve(root, dirname(path), 'tests'));
      // Cargo also auto-discovers tests generated on disk. Only the tracked
      // sources can travel with this revision.
      const targets = pkg.targets.filter(t => t.kind.includes('test'))
        .map(t => ({ name: t.name, path: relative(root, t.src_path) })).filter(t => files.has(t.path));
      const sources = new Set(targets.map(t => t.path));
      const helpers = [];
      for (const [file, mode] of files) {
        if (file !== tests && !file.startsWith(tests + '/')) continue;
        const stat = lstatSync(resolve(root, file), { throwIfNoEntry: false });
        if (mode === '120000' || stat?.isSymbolicLink()) {
          diagnostics.push(`cannot examine ${file}: symlink under ${tests} (replace it with the test source in this checkout)`);
          continue;
        }
        if (!file.endsWith('.rs') || !stat?.isFile()) continue;
        sources.add(file);
        // Top-level tests/*.rs are targets, even if another target imports a sibling
        // with mod. Below that level, every Rust file is shared by the package's gates.
        if (dirname(file) !== tests) helpers.push(file);
      }
      packages.set(pkg.id, { path, targets, sources, helpers, claimed: new Set(), owners: new Set() });
    } catch (error) {
      diagnostics.push(error.message);
    }
  }
  return { manifests, packages };
}
