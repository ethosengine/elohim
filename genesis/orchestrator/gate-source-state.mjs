// Native source closure: key material for eprfs gate evidence (gate-evidence.mjs). JS never walks Cargo.
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { RUSTUP_GUARD } from './gate-rustup-guard.mjs';
import { rawCid } from './scripts/brit-attest.mjs';

export function usesNativeClosure(project) {
  return project.dir === 'elohim/eprfs' || project.run?.cargo?.workspace === 'elohim/eprfs';
}

/** An evaluator older than the verb is the device's miss, not the closure's. */
function evaluatorMiss(bin, result) {
  if (result.error) return `native evaluator ${bin} did not run (${result.error.code || result.error.message})`;
  const stderr = String(result.stderr || '');
  if (/unknown command `bin`/.test(stderr)) {
    return `native evaluator ${bin} predates \`epr bin source-state\`; set EPR_BIN to a bin-store build from dev`;
  }
  return `native evaluator ${bin} exited ${result.status}: ${stderr.trim().split('\n')[0] || 'no stderr'}`;
}

/**
 * The environment of the keying read. The evaluator runs under the gate's pinned toolchain, never the
 * device's rustup default: the key names `toolchain`, so the closure it describes must be the one that
 * toolchain sees. EPR_FOLLOW_SIBLING is removed: it is a device's mode switch (epr-cli bin.rs, the
 * peer-first store for `source-state`), and peer-first reads its path set from bin-build-view.json
 * (device-runtime bin_store/source.rs), a different closure from the default. A carrier's watcher
 * never forwards it (held-tool-watch CARRY_WATCH_KEEP at 3538, applied in carry_watch_env at 3583),
 * so a lander that exported it keyed a closure no carrier could reproduce. The key is a function of
 * the tree, never of a device's mode. Every other variable still passes (no allow-list here yet).
 */
export function sourceStateEnv(env, toolchain) {
  const out = { ...env, RUSTUP_TOOLCHAIN: toolchain, ...RUSTUP_GUARD };
  delete out.EPR_FOLLOW_SIBLING;
  return out;
}

/** `{ key }` on a clean closure at the commit, else `{ miss }` naming why. Fails closed. */
export function nativeGateState(project, { root, env = process.env, run = spawnSync, toolchain, commit = env.GATE_COMMIT || 'HEAD' }) {
  if (!toolchain) return { miss: 'no toolchain declared' };
  const spawn = (bin, args, childEnv = env) =>
    run(bin, args, { cwd: root, env: childEnv, encoding: 'utf8', timeout: 90_000, maxBuffer: 16 * 1024 * 1024 });
  const git = args => {
    const result = spawn('git', args);
    return result.error || result.status !== 0 ? null : result.stdout;
  };
  const bin = env.EPR_BIN || 'epr';
  const evaluated = spawn(bin, ['bin', 'source-state', '--tool', 'epr', '--repo', root, '--json'], sourceStateEnv(env, toolchain));
  if (evaluated.error || evaluated.status !== 0) return { miss: evaluatorMiss(bin, evaluated) };
  let state;
  try {
    /** @type {import('../../elohim/sdk/storage-client-ts/src/generated/source-state.js').SourceState} */
    state = JSON.parse(evaluated.stdout);
  } catch { return { miss: `native evaluator ${bin} printed no source state` }; }
  // SourceState reserves "." for the conservative fallback. Keep it for
  // source consumers, but never certify it as a resolved Cargo closure.
  if (Array.isArray(state.closure) && state.closure.some(row => row?.path === '.')) {
    const miss = 'offline native resolution fell back to the whole checkout; check rustc and restore the cache outside the gate';
    const workspace = project.run?.cargo?.workspace ?? project.dir;
    // Only print a copyable command for a repository-relative workspace and a plain pin.
    if (typeof workspace !== 'string' || !workspace.split('/').every(part => /^[a-zA-Z0-9_][a-zA-Z0-9_.-]*$/.test(part))
        || !/^[a-zA-Z0-9_.-]+$/.test(toolchain)) return { miss };
    return { miss: miss + ' with (source genesis/agentic/bin/pool-lib.sh && '
      + `slot="$(worktree_slot_path "$(detect_family "$PWD")" ${workspace} dev "$PWD")" && `
      + `CARGO_TARGET_DIR="$slot" RUSTUP_TOOLCHAIN=${toolchain} RUSTFLAGS="" cargo fetch --locked --manifest-path ${workspace}/Cargo.toml)` };
  }
  if (state.clean !== true || state.status !== '') return { miss: 'source closure dirty' };
  if (typeof state.closureCid !== 'string' || !/^bafkr4i[a-z2-7]{52}$/.test(state.closureCid)) {
    // A pre-abd66bdb1 evaluator mints the closure as a raw sha2 CID (bafkrei…): name that, not "dirty".
    const seen = typeof state.closureCid === 'string' ? `${state.closureCid.slice(0, 7)}…` : String(state.closureCid);
    return { miss: `native evaluator ${bin} emitted closureCid ${seen}, not a byte CID (^bafkr4i); it predates abd66bdb1 — set EPR_BIN to a newer epr` };
  }
  if (!Array.isArray(state.closure) || !state.closure.length) return { miss: 'source closure is empty' };
  if (state.head !== git(['rev-parse', `${commit}^{commit}`])?.trim()) return { miss: 'source closure is not at the gated commit' };
  const manifestPath = project.manifestPath || `${project.dir}/build-manifest.json`;
  const bytes = git(['show', `${commit}:${manifestPath}`]);
  if (bytes === null || bytes !== readFileSync(resolve(root, manifestPath), 'utf8')) {
    return { miss: `${manifestPath} differs from the gated commit` };
  }
  return { key: { closureCid: state.closureCid, toolchain, manifest: rawCid(Buffer.from(bytes)) } };
}

/** The key alone; null on any miss. */
export function nativeGateKey(project, options) {
  return nativeGateState(project, options).key ?? null;
}
