import { spawnSync } from 'node:child_process';
import { lstatSync } from 'node:fs';
import { basename, dirname, relative, resolve } from 'node:path';

// ls-files includes the index and unignored worktree additions. Its submodule
// entries are gitlinks, so a populated submodule and an empty one agree here.
function checkoutFiles(root) {
  const result = spawnSync('git', ['ls-files', '--cached', '--others', '--exclude-standard', '-z'], {
    cwd: root, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024,
  });
  if (result.status !== 0) throw new Error('cannot examine checkout: git ls-files failed (run from a Git worktree)');
  return [...new Set(result.stdout.split('\0').filter(path => path && !dirname(path).split('/').includes('target')))].sort();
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

export function cargoTestInventory(root, diagnostics, { cargo = 'cargo', timeoutMs = 15_000 } = {}) {
  const files = checkoutFiles(root);
  const manifests = new Map();
  const packages = new Map();
  for (const path of files.filter(path => basename(path) === 'Cargo.toml')) {
    if (!lstatSync(resolve(root, path), { throwIfNoEntry: false })) continue; // deleted in the worktree
    manifests.set(path, null);
    try {
      const metadata = cargoMetadata(root, path, cargo, timeoutMs);
      manifests.set(path, metadata);
      const pkg = metadata.packages.find(pkg => relative(root, pkg.manifest_path) === path);
      if (!pkg) continue; // virtual workspace manifest
      const tests = relative(root, resolve(root, dirname(path), 'tests'));
      const targets = pkg.targets.filter(t => t.kind.includes('test')).map(t => ({ name: t.name, path: relative(root, t.src_path) }));
      const sources = new Set(targets.map(t => t.path));
      const helpers = [];
      for (const file of files) {
        if (file !== tests && !file.startsWith(tests + '/')) continue;
        const stat = lstatSync(resolve(root, file), { throwIfNoEntry: false });
        if (!stat) continue;
        if (stat.isSymbolicLink()) {
          diagnostics.push(`cannot examine ${file}: symlink under ${tests} (replace it with the test source in this checkout)`);
          continue;
        }
        if (!file.endsWith('.rs') || !stat.isFile()) continue;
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
