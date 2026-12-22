// Where a linked checkout takes its submodules from: another checkout on this device that holds the
// pinned commit. Kept apart from worktree-prep.mjs because the gate bootstrap imports it.
import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { join, resolve } from 'node:path';

export function submoduleCommand(module, { main, exists = existsSync }) {
  // --reference alone still clones the remote URL. Use the local checkout as the clone
  // source too, forbid network protocols and refuse an unavailable pin instead of fetching.
  const args = ['git', ...LOCAL_ONLY];
  let reference;
  if (main) {
    reference = join(main, module);
    if (!exists(join(reference, '.git'))) throw new Error(`local submodule objects unavailable: ${reference}; initialize it in the main checkout first`);
    args.push('-c', `submodule.${module}.url=${reference}`);
  }
  args.push('submodule', 'update', '--init', '--no-fetch');
  if (reference) args.push('--reference', reference);
  return [...args, '--', module];
}

export const LOCAL_ONLY = ['-c', 'protocol.allow=never', '-c', 'protocol.file.allow=always'];

/** The commit `module` is pinned to at HEAD (its gitlink), or null when it cannot be read. */
export function pinOf(root, module, spawn = spawnSync) {
  const r = spawn('git', ['-C', root, 'ls-tree', 'HEAD', '--', module], { encoding: 'utf8' });
  const match = r.status === 0 && /^160000 commit ([0-9a-f]{40,64})\t/.exec(String(r.stdout));
  return match ? match[1] : null;
}

/** Every other checkout of this repository (the main one and each linked worktree), never `root`. */
export function siblingCheckouts(root, spawn = spawnSync) {
  const r = spawn('git', ['-C', root, 'worktree', 'list', '--porcelain'], { encoding: 'utf8' });
  if (r.status !== 0) return [];
  return String(r.stdout).split('\n')
    .filter(line => line.startsWith('worktree '))
    .map(line => resolve(line.slice('worktree '.length)))
    .filter(path => path !== resolve(root));
}

/**
 * Row 11 (a): the first checkout in `candidates` whose copy of `module` holds commit `pin`, or
 * null. Read with `cat-file -e` in that checkout's submodule; nothing is fetched or written.
 */
export function pinSource(module, pin, { candidates, spawn = spawnSync, exists = existsSync }) {
  for (const candidate of candidates) {
    const dir = join(candidate, module);
    if (!exists(join(dir, '.git'))) continue;
    const held = spawn('git', ['-C', dir, 'cat-file', '-e', `${pin}^{commit}`], { encoding: 'utf8' });
    if (held.status === 0) return candidate;
  }
  return null;
}
