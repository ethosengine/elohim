// Preflight and the containment suite must select the same executable.
import { spawnSync } from 'node:child_process';
import { accessSync, closeSync, constants, openSync, realpathSync, statSync, utimesSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(import.meta.url);
const checkout = resolve(dirname(here), '../..');

function isExecutable(path) {
  try { accessSync(path, constants.X_OK); return statSync(path).isFile(); } catch { return false; }
}

function isLauncher(path) {
  try { return basename(realpathSync(path)) === 'bin-launch'; } catch { return false; }
}

/** The pool evicts its oldest slot by when it was last built (pool-lib.sh slot_age_epoch), and a push
 *  only runs this ark. Renewing the slot's marker counts that use, so the clean-up takes others first.
 *  It protects nothing for ever, and a slot that cannot be written stays as it was. */
export function markSlotUsed(slot, now = new Date()) {
  const marker = join(slot, '.last-build');
  try { closeSync(openSync(marker, 'a')); utimesSync(marker, now, now); return true; } catch { return false; }
}

export function resolveArk({ root = checkout, env = process.env, executable = isExecutable } = {}) {
  if (env.ARK_BIN && executable(resolve(root, env.ARK_BIN))) return { path: resolve(root, env.ARK_BIN) };

  // run-local-gate.sh builds elohim-ark in the shared family slot, even in a linked checkout.
  const slot = spawnSync('/bin/bash', ['-c',
    'source "$1/genesis/agentic/bin/pool-lib.sh" && slot_path "$(detect_family "$1")" elohim dev',
    '_', root], { cwd: root, env, encoding: 'utf8' });
  const dir = slot.status === 0 && slot.stdout.trim();
  // The gate is about this checkout's ark. One on PATH stands in only where none was built, and
  // never when it is the bin store's launcher: that one runs whatever ark the device last landed.
  if (dir && executable(join(dir, 'debug/ark'))) return { path: join(dir, 'debug/ark'), slot: dir };
  const onPath = (env.PATH || '').split(':').filter(Boolean).map(entry => resolve(root, entry, 'ark'))
    .find(path => executable(path) && !isLauncher(path));
  if (onPath) return { path: onPath };
  if (!dir) return { why: 'cannot resolve the elohim dev pool slot for ' + root };
  const path = join(dir, 'debug/ark');
  return { why: 'no executable ark in ARK_BIN, PATH or ' + path };
}

if (process.argv[1] === here) {
  const result = resolveArk();
  if (result.path) console.log(result.path);
  else { console.error(result.why); process.exitCode = 1; }
}
