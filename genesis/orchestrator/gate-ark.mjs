// Preflight and the containment suite must select the same executable.
import { spawnSync } from 'node:child_process';
import { accessSync, constants, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(import.meta.url);
const checkout = resolve(dirname(here), '../..');

function isExecutable(path) {
  try { accessSync(path, constants.X_OK); return statSync(path).isFile(); } catch { return false; }
}

export function resolveArk({ root = checkout, env = process.env, executable = isExecutable } = {}) {
  const candidates = [env.ARK_BIN, ...(env.PATH || '').split(':').filter(Boolean).map(dir => join(dir, 'ark'))];
  for (const path of candidates) {
    if (path && executable(resolve(root, path))) return { path: resolve(root, path) };
  }

  // run-local-gate.sh builds elohim-ark in the shared family slot, even in a linked checkout.
  const slot = spawnSync('/bin/bash', ['-c',
    'source "$1/genesis/agentic/bin/pool-lib.sh" && slot_path "$(detect_family "$1")" elohim dev',
    '_', root], { cwd: root, env, encoding: 'utf8' });
  const dir = slot.status === 0 && slot.stdout.trim();
  if (!dir) return { why: 'cannot resolve the elohim dev pool slot for ' + root };
  const path = join(dir, 'debug/ark');
  return executable(path) ? { path } : { why: 'no executable ark in ARK_BIN, PATH or ' + path };
}

if (process.argv[1] === here) {
  const result = resolveArk();
  if (result.path) console.log(result.path);
  else { console.error(result.why); process.exitCode = 1; }
}
