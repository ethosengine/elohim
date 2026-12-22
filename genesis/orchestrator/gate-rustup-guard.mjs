// A check never acquires a toolchain. `rustc`, `cargo` and `rustup which` are rustup proxies, and a
// proxy asked for a toolchain that is not installed downloads it unless RUSTUP_AUTO_INSTALL=0 is in
// its environment. Every orchestrator process that starts one spreads RUSTUP_GUARD last, so a
// caller's own value never wins. The hooks and the shell entrypoints export the same variable.
// It is a plain child variable: never in the declared cargo env, never in a key.
import { spawnSync } from 'node:child_process';

export const RUSTUP_GUARD = Object.freeze({ RUSTUP_AUTO_INSTALL: '0' });

/**
 * Whether rustup answers and does not list `pin`. A rustup that predates RUSTUP_AUTO_INSTALL ignores it,
 * so the key reads ask this before a proxy runs under the pin. It is false whenever nothing shows the pin
 * is absent: no pin, no rustup (a compiler from elsewhere, or no Rust at all), or output that is no list.
 */
export function pinMissing(pin, env = process.env, spawn = spawnSync) {
  if (!pin) return false;
  const asked = { ...env, ...RUSTUP_GUARD };
  delete asked.RUSTUP_TOOLCHAIN;
  delete asked.GATE_CARGO_ENV;
  try {
    const listed = spawn('rustup', ['toolchain', 'list'], { encoding: 'utf8', env: asked, timeout: 10000 });
    const names = listed.status === 0 ? String(listed.stdout || '').split('\n').map(line => line.split(/\s+/)[0]).filter(Boolean) : [];
    return names.length > 0 && names.every(name => /^[\w.-]+$/.test(name)) && !names.some(name => name === pin || name.startsWith(`${pin}-`));
  } catch {
    return false;
  }
}
