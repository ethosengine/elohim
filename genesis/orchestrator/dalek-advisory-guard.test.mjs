// RUSTSEC-2026-0620 (curve25519-dalek, "Scalar Multiplication Arithmetic Bug in AVX-512 Backend",
// x86_64, crypto-failure; affected 1.1.0 through 5.0.0, patched >= 5.1.0). In the worst case a valid
// Ed25519 signature under an attacker-chosen public key reads as invalid. The other backends (serial,
// fiat, simd/AVX2) are unaffected. Where the AVX-512 path is compiled in differs by version:
//   - 4.x (4.1.3 is in several locks here, through third-party crates): only on NIGHTLY, with runtime
//     selection on a CPU with avx512ifma + avx512vl. Every build here is stable 1.100.0, so 4.x is not
//     what this guard refuses.
//   - 5.0.x: on STABLE rustc >= 1.89, given `--cfg curve25519_dalek_backend="avx512"`,
//     `target_feature=+avx512ifma,+avx512vl`, or `-C target-cpu=native` on an AVX-512 host.
// ed25519-dalek 3 asks only for curve25519-dalek ^5.0.0, so elohim-epr and consent-grant carry a direct
// `curve25519-dalek = "5.1"` floor. This guard holds both halves of the exposure shut:
//   1. no TRACKED Cargo.lock of this repository resolves curve25519-dalek 5.0.x (pre-releases of 5.0
//      and of 5.1.0 included: semver orders 5.1.0-pre.N before the patched 5.1.0), and
//   2. no tracked build config selects the AVX-512 path: no `curve25519_dalek_backend`, no
//      `target-cpu=native`, no avx512 target feature.
// Submodules (elohim/brit, sophia, che-devworkspaces, elohim/holochain-conductor, elohim/rakia) are
// gitlinks here, so `git ls-files` lists none of their files: they answer for their own locks.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { basename, dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const read = rel => readFileSync(resolve(ROOT, rel), 'utf8');

// ALLOWANCE, not a ruling: the one lock that resolves 5.0.x today, through third-party crates only.
// elohim/holochain/tests/sweettest/Cargo.lock: elohim_sweettest -> holochain 0.7.0 -> holochain_p2p
// -> kitsune2 0.5.1 -> kitsune2_transport_iroh -> iroh 1.0.2 / iroh-base 1.1.0 -> ed25519-dalek
// 3.0.0-rc.0 -> curve25519-dalek 5.0.0. It is a test harness built on stable with no AVX-512 config
// (half 2 below holds that). Listed here so the guard reports it on every run instead of hiding it;
// the integrator decides its cure. The allowance is exact: another version in that lock, or the lock
// no longer resolving 5.0.0 (then delete this entry), fails the guard.
export const ALLOWED_AFFECTED = [
  {
    lock: 'elohim/holochain/tests/sweettest/Cargo.lock',
    version: '5.0.0',
    via: 'holochain 0.7.0 -> holochain_p2p -> kitsune2 0.5.1 -> kitsune2_transport_iroh -> iroh 1.0.2 / iroh-base 1.1.0 -> ed25519-dalek 3.0.0-rc.0 (third-party)',
  },
];

// ---- pure checks (proved against fixtures below, then applied to the repository) ----

/** Every version a Cargo.lock records for the named package. */
export function lockedVersions(lock, name) {
  const versions = [];
  for (const block of lock.split(/^\[\[package\]\]\s*$/m).slice(1)) {
    const n = block.match(/^name\s*=\s*"([^"]+)"/m)?.[1];
    const v = block.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
    if (n === name && v) versions.push(v);
  }
  return versions;
}

/** Is this curve25519-dalek version one RUSTSEC-2026-0620 names and 5.x can select on stable? */
export function isAffectedCurve(version) {
  const m = /^(\d+)\.(\d+)\.(\d+)(-.+)?$/.exec(version);
  if (!m) return true; // an unparseable version is not shown to be patched
  const [major, minor, patch, pre] = [Number(m[1]), Number(m[2]), Number(m[3]), m[4]];
  if (major !== 5) return false;
  return minor === 0 || (minor === 1 && patch === 0 && pre !== undefined);
}

/** Is this tracked path a build config the AVX-512 selection could live in? */
export function isBuildConfig(path) {
  const name = basename(path);
  return (
    /(^|\/)\.cargo\/config(\.toml)?$/.test(path) ||
    name === 'Cargo.toml' ||
    name === 'rust-toolchain' ||
    name === 'rust-toolchain.toml' ||
    /^Jenkinsfile/.test(name) ||
    /^scripts\/ci\/[^/]+\.sh$/.test(path) ||
    /^genesis\/orchestrator\/[^/]+\.sh$/.test(path) ||
    name.endsWith('.nix') ||
    (/^Dockerfile(\.[\w-]+)?$/.test(name) && !name.endsWith('.md')) ||
    name.endsWith('.Dockerfile')
  );
}

const ADVISORY_CONFIG = [
  { what: 'curve25519_dalek_backend', re: /curve25519_dalek_backend/ },
  { what: 'target-cpu=native', re: /target-cpu\s*=\s*["']?native/ },
  { what: 'an avx512 target feature', re: /\+avx512|target[-_]features?\b.*avx512/i },
];

/** Lines outside full-line comments (#, //, block-comment bodies) that select the AVX-512 path. */
export function advisoryConfigLines(text) {
  const hits = [];
  text.split('\n').forEach((line, i) => {
    if (/^\s*(#|\/\/|\/\*|\*)/.test(line)) return;
    for (const { what, re } of ADVISORY_CONFIG) {
      if (re.test(line)) hits.push({ n: i + 1, what, line: line.trim() });
    }
  });
  return hits;
}

function trackedFiles() {
  return execFileSync('git', ['ls-files', '-z'], { cwd: ROOT, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
    .split('\0')
    .filter(Boolean)
    .filter(path => existsSync(resolve(ROOT, path)) && statSync(resolve(ROOT, path)).isFile());
}

// ---- the checks proved against fixtures ----

test('fixture: affected curve25519-dalek versions are 5.0.x and the pre-releases of 5.1.0', () => {
  for (const v of ['5.0.0', '5.0.0-pre.1', '5.0.0-rc.0', '5.0.1', '5.1.0-pre.0', 'not-a-version']) {
    assert.equal(isAffectedCurve(v), true, v);
  }
  for (const v of ['5.1.0', '5.1.1', '5.2.0', '6.0.0', '4.1.3', '3.2.0']) assert.equal(isAffectedCurve(v), false, v);
});

test('fixture: lock versions are read per package', () => {
  const lock = [
    'version = 4',
    '',
    '[[package]]',
    'name = "curve25519-dalek"',
    'version = "4.1.3"',
    '',
    '[[package]]',
    'name = "curve25519-dalek"',
    'version = "5.0.0"',
    '',
    '[[package]]',
    'name = "curve25519-dalek-derive"',
    'version = "0.1.1"',
    '',
  ].join('\n');
  assert.deepEqual(lockedVersions(lock, 'curve25519-dalek'), ['4.1.3', '5.0.0']);
});

test('fixture: build-config selection and advisory lines', () => {
  for (const p of [
    '.cargo/config.toml', 'x/.cargo/config', 'a/Cargo.toml', 'rust-toolchain', 'elohim/epr/rust-toolchain.toml',
    'Jenkinsfile', 'elohim/holochain/dna/Jenkinsfile', 'scripts/ci/build.sh', 'genesis/orchestrator/hc-mesh.sh',
    'elohim/epr/flake.nix', 'steward/node/Dockerfile', 'a/Dockerfile.mesh', 'x/storage.Dockerfile',
  ]) {
    assert.equal(isBuildConfig(p), true, p);
  }
  for (const p of [
    'genesis/orchestrator/rust-toolchain-pin.test.mjs', 'scripts/ci/sub/x.sh', 'genesis/orchestrator/scripts/x.sh',
    'docs/Dockerfiles.md', 'docs/Dockerfile.md', 'cargo/config.toml', 'Cargo.lock', 'genesis/a2o/reports/x.json',
  ]) {
    assert.equal(isBuildConfig(p), false, p);
  }
  assert.deepEqual(advisoryConfigLines('# given target-cpu=native or +avx512ifma\n// curve25519_dalek_backend\n'), []);
  const hits = advisoryConfigLines(
    [
      '[build]',
      'rustflags = ["-C", "target-cpu=native"]',
      'RUSTFLAGS="--cfg curve25519_dalek_backend=\\"avx512\\""',
      'export RUSTFLAGS="-C target-feature=+avx512ifma,+avx512vl"',
      'ENV CFLAGS=-march=x86-64',
    ].join('\n'),
  );
  assert.deepEqual(
    hits.map(h => [h.n, h.what]),
    [[2, 'target-cpu=native'], [3, 'curve25519_dalek_backend'], [4, 'an avx512 target feature']],
  );
});

// ---- the repository ----

test('no tracked Cargo.lock resolves curve25519-dalek 5.0.x outside the listed allowance (RUSTSEC-2026-0620)', t => {
  const locks = trackedFiles().filter(path => basename(path) === 'Cargo.lock');
  assert.ok(locks.length > 0, 'git ls-files found no Cargo.lock to scan');
  const found = [];
  for (const lock of locks) {
    for (const version of lockedVersions(read(lock), 'curve25519-dalek')) {
      if (isAffectedCurve(version)) found.push({ lock, version });
    }
  }
  const allowed = f => ALLOWED_AFFECTED.some(a => a.lock === f.lock && a.version === f.version);
  for (const a of ALLOWED_AFFECTED.filter(a => found.some(f => f.lock === a.lock && f.version === a.version))) {
    t.diagnostic(`ALLOWED, open: ${a.lock} resolves curve25519-dalek ${a.version} via ${a.via}`);
  }
  const unlisted = found.filter(f => !allowed(f)).map(f => `${f.lock}: curve25519-dalek ${f.version}`);
  assert.deepEqual(
    unlisted,
    [],
    `RUSTSEC-2026-0620: curve25519-dalek 5.0.x selects its miscalculating AVX-512 backend on stable rustc; ` +
      `resolve 5.1.0 or later (a direct \`curve25519-dalek = "5.1"\` floor does it).\n${unlisted.join('\n')}`,
  );
  const stale = ALLOWED_AFFECTED.filter(a => !found.some(f => f.lock === a.lock && f.version === a.version)).map(
    a => `${a.lock}: curve25519-dalek ${a.version}`,
  );
  assert.deepEqual(stale, [], `the allowance names a resolution the lock no longer holds; delete it:\n${stale.join('\n')}`);
});

test('no tracked build config selects the curve25519-dalek AVX-512 backend (RUSTSEC-2026-0620)', () => {
  const scanned = trackedFiles().filter(isBuildConfig);
  assert.ok(scanned.some(p => basename(p) === 'Cargo.toml'), 'git ls-files found no Cargo.toml to scan');
  assert.ok(scanned.some(p => /^Jenkinsfile/.test(basename(p))), 'git ls-files found no Jenkinsfile to scan');
  const hits = [];
  for (const path of scanned) {
    for (const { n, what, line } of advisoryConfigLines(read(path))) hits.push(`${path}:${n}: ${what}: ${line}`);
  }
  assert.deepEqual(
    hits,
    [],
    `RUSTSEC-2026-0620: a tracked build config selects the AVX-512 backend (curve25519_dalek_backend, ` +
      `target-cpu=native or an avx512 target feature), which 5.0.x compiles in on stable.\nhits:\n${hits.join('\n')}\n` +
      `scanned (${scanned.length})`,
  );
});
