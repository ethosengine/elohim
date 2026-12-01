// RUSTSEC-2026-0620 (curve25519-dalek, "Scalar Multiplication Arithmetic Bug in AVX-512 Backend",
// x86_64, crypto-failure; affected 1.1.0 through 5.0.0, patched >= 5.1.0). In the worst case a valid
// Ed25519 signature under an attacker-chosen public key reads as invalid. The other backends (serial,
// fiat, simd/AVX2) are unaffected. Where the AVX-512 path is compiled in differs by version:
//   - 4.x (4.1.3 is in several locks here, through third-party crates): only on NIGHTLY, with runtime
//     selection on a CPU with avx512ifma + avx512vl. Every build here is stable 1.100.0, so 4.x is not
//     what this guard refuses.
//   - 5.0.x: on STABLE rustc >= 1.89, given `--cfg curve25519_dalek_backend="avx512"`,
//     `target_feature=+avx512ifma,+avx512vl`, `-C target-cpu=native` on an AVX-512 host, or a named
//     target CPU that carries IFMA (znver4, sapphirerapids, icelake-server, tigerlake, ...).
// ed25519-dalek 3 asks only for curve25519-dalek ^5.0.0, so elohim-epr and consent-grant carry a direct
// `curve25519-dalek = "5.1"` floor. This guard holds both halves of the exposure shut:
//   1. no Cargo.lock resolves curve25519-dalek 5.0.x (pre-releases of 5.0 and of 5.1.0 included:
//      semver orders 5.1.0-pre.N before the patched 5.1.0): every TRACKED lock of this repository,
//      and every lock in each submodule's PINNED commit (read from the pinned objects, since a
//      gitlink lists none of its files), outside the named allowances below; and
//   2. no tracked build config or build script selects the AVX-512 path: no
//      `curve25519_dalek_backend`, no `target-cpu`/`target_cpu` of native or of a CPU with IFMA, no
//      avx512 target feature, in any form (RUSTFLAGS, CARGO_ENCODED_RUSTFLAGS, cargo config,
//      a manifest's run.cargo.env, pool-policy's cargo_env_overrides).
// A submodule pin whose objects this checkout does not hold is reported, not passed silently.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const read = rel => readFileSync(resolve(ROOT, rel), 'utf8');

// ALLOWANCES, accepted by the integrator on 2026-11-30 on three conditions (backlog
// genesis/data/timeline/backlog/steward-device-arrival-open-items.md, row 155):
//   1. each entry names one lock and one version, and the list is pinned exactly by the test
//      "the allowance names exactly ..." below: widening it is a ruling, not an edit;
//   2. the config half below fails if any tracked config or script that builds these selects the
//      AVX-512 backend (it scans every tracked build-type file, sweettest's builders included);
//   3. each carries a retire-when, and the stale check fails the guard once its lock no longer
//      resolves the named version, so the entry has to be deleted then.
// Each also records `judgedAt`, the full gitlink of every submodule holding a builder the config
// half cannot see, as the integrator judged it (MEDIUM-B of the adversarial read): the conductor is
// built by its own cargo config and flake at the elohim/holochain-conductor pin and by
// che-devworkspaces' edgenode Dockerfile and Jenkinsfile; sweettest's CI pods run the ci-builder-nix
// image, whose Dockerfile is che-devworkspaces' containers/ci-builder/ci-builder-nix (read at the pin,
// no selection). The test "every allowance stands at the pins it was judged at" fails when either
// gitlink moves: the allowance must then be re-judged at the new pins and judgedAt updated.
// Residual: CI builds those images from che-devworkspaces' own branch (the job's SCM), not from this
// gitlink, so judgedAt pins what was read, not what a running image was built from.
// Both reach 5.0.x only through third-party crates (holochain 0.7 -> kitsune2 0.5 -> iroh), built
// on stable with no AVX-512 config (half 2 holds that; che-devworkspaces' edgenode Dockerfile sets
// RUSTFLAGS="" at its pin a14b9bb39, read 2026-11-30, operator-owned and not edited here).
export const ALLOWED_AFFECTED = [
  {
    allowance: 'sweettest',
    lock: 'elohim/holochain/tests/sweettest/Cargo.lock',
    version: '5.0.0',
    via: 'holochain 0.7.0 -> holochain_p2p -> kitsune2 0.5.1 -> kitsune2_transport_iroh -> iroh 1.0.2 / iroh-base 1.1.0 -> ed25519-dalek 3.0.0-rc.0 (third-party)',
    retireWhen: 'the holochain this lock resolves takes an iroh whose ed25519-dalek resolves curve25519-dalek >= 5.1.0',
    judgedAt: { 'che-devworkspaces': 'a14b9bb39b5697b21d61305fe93b2ea30bf470d0' },
  },
  {
    allowance: 'holochain-conductor',
    lock: 'elohim/holochain-conductor:Cargo.lock',
    version: '5.0.0',
    via: 'holochain 0.7.0 -> kitsune2_bootstrap_srv / kitsune2_transport_iroh 0.5.0 -> iroh 1.0.3 / iroh-base 1.0.3 -> ed25519-dalek 3.0.0 (third-party)',
    retireWhen: 'the elohim/holochain-conductor pin resolves curve25519-dalek >= 5.1.0 in both of its locks',
    judgedAt: {
      'elohim/holochain-conductor': '993cf597a19b02f6f7186f9dd828f0f40c15b24b',
      'che-devworkspaces': 'a14b9bb39b5697b21d61305fe93b2ea30bf470d0',
    },
  },
  {
    allowance: 'holochain-conductor',
    lock: 'elohim/holochain-conductor:patches/kitsune2_transport_iroh/Cargo.lock',
    version: '5.0.0-rc.0',
    via: 'kitsune2_transport_iroh 0.5.0 (patch crate) -> iroh 1.0.2 / iroh-base 1.0.2 -> ed25519-dalek 3.0.0-rc.0 (third-party)',
    retireWhen: 'the elohim/holochain-conductor pin resolves curve25519-dalek >= 5.1.0 in both of its locks',
    judgedAt: {
      'elohim/holochain-conductor': '993cf597a19b02f6f7186f9dd828f0f40c15b24b',
      'che-devworkspaces': 'a14b9bb39b5697b21d61305fe93b2ea30bf470d0',
    },
  },
];

// ---- pure checks (proved against fixtures below, then applied to the repository) ----

/**
 * The allowances whose judged-at gitlinks no longer match `pins` (a Map of path to the current
 * gitlink), as '<allowance>: <path> judged at <sha>, now <sha or absent>', one per allowance and path.
 */
export function allowancesToRejudge(allowances, pins) {
  const lines = new Set();
  for (const a of allowances) {
    for (const [path, judged] of Object.entries(a.judgedAt || {})) {
      const now = pins.get(path);
      if (now !== judged) lines.add(`${a.allowance}: ${path} judged at ${judged}, now ${now || 'absent'}`);
    }
  }
  return [...lines];
}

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

/**
 * Is this tracked path a build config or build script the AVX-512 selection could live in? Every
 * build-type file and every script that can set RUSTFLAGS, CARGO_* or the backend cfg for a build,
 * wherever it sits (cargo config, toolchain files, justfiles, shell, Python, TypeScript and
 * JavaScript, nix, Jenkinsfiles, devfiles, Dockerfiles, build manifests, pool-policy), so a script
 * that builds sweettest or the gate cannot escape by its location or its language. False positives
 * are kept out by what a line says (advisoryConfigLines), never by the file's extension.
 */
export function isBuildConfig(path) {
  const name = basename(path);
  return (
    /(^|\/)\.cargo\/config(\.toml)?$/.test(path) ||
    ['Cargo.toml', 'rust-toolchain', 'rust-toolchain.toml', 'nextest.toml', 'justfile', 'Justfile'].includes(name) ||
    ['build-manifest.json', 'pool-policy.json'].includes(name) ||
    /\.(sh|bash|nix|just|py|ts|mts|cts|js|mjs|cjs)$/.test(name) ||
    /^Jenkinsfile/.test(name) ||
    /^devfile.*\.ya?ml$/.test(name) ||
    (/^Dockerfile(\.[\w-]+)?$/.test(name) && !name.endsWith('.md')) ||
    name.endsWith('.Dockerfile')
  );
}

// LLVM's x86 CPUs whose feature set carries avx512ifma, which the 5.0.x backend selects on.
const IFMA_CPUS = [
  'cannonlake', 'icelake-client', 'icelake-server', 'tigerlake', 'rocketlake', 'sapphirerapids',
  'emeraldrapids', 'graniterapids', 'graniterapids-d', 'diamondrapids', 'znver4', 'znver5',
];

const ADVISORY_CONFIG = [
  { what: 'curve25519_dalek_backend', re: /curve25519_dalek_backend/ }, // advisory-guard: quoted, not a build
  {
    what: 'a target CPU of native or one with IFMA',
    re: new RegExp(`target[-_]cpu\\s*=\\s*["']?(native|${IFMA_CPUS.join('|')})(?![\\w-])`, 'i'),
  },
  { what: 'an avx512 target feature', re: /\+avx512|target[-_]features?\b.*avx512/i }, // advisory-guard: quoted, not a build
];

// A line that QUOTES a selection without making it (a test fixture, an assertion, the guard's own
// patterns and messages) says so in a trailing comment carrying QUOTED_MARK; every such line is
// printed by the repository test, so a mark on a real build line is visible, never silent.
const QUOTED_MARK = 'advisory-guard: quoted, not a build';
const QUOTED_RE = new RegExp(`(#|//)\\s*${QUOTED_MARK}\\s*$`);
const isQuoted = line => QUOTED_RE.test(line);

function selectingLines(text) {
  const hits = [];
  text.split('\n').forEach((line, i) => {
    if (/^\s*(#|\/\/|\/\*|\*)/.test(line)) return;
    for (const { what, re } of ADVISORY_CONFIG) {
      if (re.test(line)) hits.push({ n: i + 1, what, line: line.trim(), quoted: isQuoted(line) });
    }
  });
  return hits;
}

/**
 * Lines outside full-line comments (#, //, block-comment bodies) that select the AVX-512 path, the
 * lines marked as quoting one excepted. Residual, not solved here: the check is per line, so a
 * selection assembled over several lines (a variable built up and expanded later, an array joined
 * into RUSTFLAGS, a value read from another file or the environment) is not seen.
 */
export function advisoryConfigLines(text) {
  return selectingLines(text).filter(h => !h.quoted).map(({ n, what, line }) => ({ n, what, line }));
}

/** The lines that match a selection but carry the quoted mark. */
export function quotedAdvisoryLines(text) {
  return selectingLines(text).filter(h => h.quoted).map(({ n, what, line }) => ({ n, what, line }));
}

function trackedFiles() {
  return execFileSync('git', ['ls-files', '-z'], { cwd: ROOT, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
    .split('\0')
    .filter(Boolean)
    .filter(path => existsSync(resolve(ROOT, path)) && statSync(resolve(ROOT, path)).isFile());
}

// A git environment a hook may carry (GIT_DIR, GIT_INDEX_FILE, ...) would point a read inside a
// submodule back at the superproject, so the submodule reads run without it.
const SUBMODULE_ENV = Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith('GIT_')));

/** HEAD's submodule gitlinks, as { path, pin }. */
function gitlinks() {
  return execFileSync('git', ['ls-files', '-s', '-z'], { cwd: ROOT, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 })
    .split('\0')
    .map(entry => /^160000 ([0-9a-f]{40}) \d\t(.+)$/.exec(entry))
    .filter(Boolean)
    .map(m => ({ path: m[2], pin: m[1] }));
}

/**
 * A reader of the submodule's object store that holds its pinned commit, or null: the checked-out
 * submodule, the absorbed store under <common git dir>/modules, or the main checkout's submodule
 * (a worktree of the superproject usually has its submodules uninitialised).
 */
function submoduleReader(path, pin) {
  const common = execFileSync('git', ['rev-parse', '--path-format=absolute', '--git-common-dir'], {
    cwd: ROOT,
    encoding: 'utf8',
  }).trim();
  const candidates = [
    existsSync(join(ROOT, path, '.git')) && ['-C', resolve(ROOT, path)],
    existsSync(resolve(common, 'modules', path)) && [`--git-dir=${resolve(common, 'modules', path)}`],
    existsSync(join(dirname(common), path, '.git')) && ['-C', resolve(dirname(common), path)],
  ].filter(Boolean);
  for (const at of candidates) {
    const git = args =>
      execFileSync('git', [...at, ...args], {
        env: SUBMODULE_ENV,
        encoding: 'utf8',
        maxBuffer: 256 * 1024 * 1024,
        stdio: ['ignore', 'pipe', 'pipe'],
      });
    try {
      git(['cat-file', '-e', `${pin}^{commit}`]);
      return git;
    } catch {
      // this store does not hold the pin; try the next
    }
  }
  return null;
}

/** Every Cargo.lock in each submodule's pinned commit, as { lock: '<path>:<file>', text }, and the pins not held here. */
function pinnedLocks() {
  const locks = [];
  const unread = [];
  for (const { path, pin } of gitlinks()) {
    const git = submoduleReader(path, pin);
    if (!git) {
      unread.push({ path, pin });
      continue;
    }
    for (const file of git(['ls-tree', '-r', '-z', '--name-only', pin]).split('\0')) {
      if (basename(file) === 'Cargo.lock') locks.push({ lock: `${path}:${file}`, text: git(['show', `${pin}:${file}`]) });
    }
  }
  return { locks, unread };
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

test('fixture: an allowance whose judged-at gitlink moved must be re-judged', () => {
  const allowances = [
    { allowance: 'c', judgedAt: { a: '1'.repeat(40), b: '2'.repeat(40) } },
    { allowance: 'c', judgedAt: { a: '1'.repeat(40), b: '2'.repeat(40) } },
    { allowance: 's' },
  ];
  assert.deepEqual(allowancesToRejudge(allowances, new Map([['a', '1'.repeat(40)], ['b', '2'.repeat(40)]])), []);
  assert.deepEqual(allowancesToRejudge(allowances, new Map([['a', '3'.repeat(40)], ['b', '2'.repeat(40)]])), [
    `c: a judged at ${'1'.repeat(40)}, now ${'3'.repeat(40)}`,
  ]);
  assert.deepEqual(allowancesToRejudge(allowances, new Map([['a', '1'.repeat(40)]])), [`c: b judged at ${'2'.repeat(40)}, now absent`]);
});

test('fixture: build-config selection and advisory lines', () => {
  for (const p of [
    '.cargo/config.toml', 'x/.cargo/config', 'a/Cargo.toml', 'rust-toolchain', 'elohim/epr/rust-toolchain.toml',
    'Jenkinsfile', 'elohim/holochain/dna/Jenkinsfile', 'scripts/ci/build.sh', 'genesis/orchestrator/hc-mesh.sh',
    'elohim/epr/flake.nix', 'steward/node/Dockerfile', 'a/Dockerfile.mesh', 'x/storage.Dockerfile',
    'scripts/ci/sub/x.sh', 'genesis/orchestrator/scripts/x.sh', '.husky/pre-push.bash', 'justfile',
    'elohim/holochain/dna/node-registry/justfile', 'elohim/holochain/tests/sweettest/.config/nextest.toml',
    'devfile.yaml', 'genesis/orchestrator/gate-runner.mjs', 'a/build-manifest.json', 'genesis/agentic/pool-policy.json',
    // LOW-C: every script that can set RUSTFLAGS or CARGO_* for a build, whatever its language.
    'genesis/orchestrator/rust-toolchain-pin.test.mjs', 'genesis/orchestrator/gate-evidence.mjs',
    'scripts/ci/publish_eprfs.py', 'genesis/agentic/x.py', 'genesis/a2o/scripts/look.ts', 'a/b.mts', 'a/b.cts',
    'a/b.js', 'a/b.cjs',
  ]) {
    assert.equal(isBuildConfig(p), true, p);
  }
  for (const p of [
    'docs/devfile.md', 'docs/Dockerfiles.md', 'docs/Dockerfile.md', 'cargo/config.toml', 'Cargo.lock',
    'genesis/a2o/reports/x.json', 'a/b.pyc', 'a/b.d.ts.map', 'a/notes.txt',
  ]) {
    assert.equal(isBuildConfig(p), false, p);
  }
  assert.deepEqual(advisoryConfigLines('# given target-cpu=native or +avx512ifma\n// curve25519_dalek_backend\n'), []); // advisory-guard: quoted, not a build
  const hits = advisoryConfigLines(
    [
      '[build]',
      'rustflags = ["-C", "target-cpu=native"]', // advisory-guard: quoted, not a build
      'RUSTFLAGS="--cfg curve25519_dalek_backend=\\"avx512\\""', // advisory-guard: quoted, not a build
      'export RUSTFLAGS="-C target-feature=+avx512ifma,+avx512vl"', // advisory-guard: quoted, not a build
      'ENV CFLAGS=-march=x86-64',
      'RUSTFLAGS="-C target_cpu=znver4"', // advisory-guard: quoted, not a build
      'export CARGO_ENCODED_RUSTFLAGS="-C\x1ftarget-cpu=sapphirerapids"', // advisory-guard: quoted, not a build
      '      "RUSTFLAGS": "-Ctarget-cpu=icelake-server",', // advisory-guard: quoted, not a build
      'RUSTFLAGS="-C target-cpu=znver3 -C target-cpu=x86-64-v3 -C target-cpu=haswell"',
    ].join('\n'),
  );
  const cpu = 'a target CPU of native or one with IFMA';
  assert.deepEqual(
    hits.map(h => [h.n, h.what]),
    [[2, cpu], [3, 'curve25519_dalek_backend'], [4, 'an avx512 target feature'], [6, cpu], [7, cpu], [8, cpu]], // advisory-guard: quoted, not a build
  );
  // A line is kept out by what it says: a trailing comment marking it as a quotation, in any comment
  // syntax; the mark anywhere else (inside the string, mid-line) does not.
  const mark = 'advisory-guard: quoted, not a build';
  const quoted = [
    `os.environ["RUSTFLAGS"] = "-C target-cpu=native"  # ${mark}`, // advisory-guard: quoted, not a build
    `const flags = '--cfg curve25519_dalek_backend="avx512"'; // ${mark}`, // advisory-guard: quoted, not a build
    `env.RUSTFLAGS = '-C target-cpu=znver4 // ${mark}' + extra;`, // advisory-guard: quoted, not a build
    `subprocess.run(["cargo", "build"], env={"RUSTFLAGS": "-C target-cpu=native"})`, // advisory-guard: quoted, not a build
    `process.env.CARGO_ENCODED_RUSTFLAGS = '-C\\x1ftarget-feature=+avx512ifma'; // ${mark} and more`, // advisory-guard: quoted, not a build
  ].join('\n');
  assert.deepEqual(advisoryConfigLines(quoted).map(h => [h.n, h.what]), [[3, cpu], [4, cpu], [5, 'an avx512 target feature']]);
  assert.deepEqual(quotedAdvisoryLines(quoted).map(h => [h.n, h.what]), [[1, cpu], [2, 'curve25519_dalek_backend']]); // advisory-guard: quoted, not a build
});

// ---- the repository ----

test('no tracked Cargo.lock resolves curve25519-dalek 5.0.x outside the listed allowance (RUSTSEC-2026-0620)', t => {
  const tracked = trackedFiles().filter(path => basename(path) === 'Cargo.lock');
  assert.ok(tracked.length > 0, 'git ls-files found no Cargo.lock to scan');
  const { locks: pinned, unread } = pinnedLocks();
  for (const { path, pin } of unread) {
    t.diagnostic(`NOT READ: submodule ${path} at its pin ${pin.slice(0, 12)}: no object store here holds it`);
  }
  const found = [];
  for (const { lock, text } of [...tracked.map(lock => ({ lock, text: read(lock) })), ...pinned]) {
    for (const version of lockedVersions(text, 'curve25519-dalek')) {
      if (isAffectedCurve(version)) found.push({ lock, version });
    }
  }
  const allowed = f => ALLOWED_AFFECTED.some(a => a.lock === f.lock && a.version === f.version);
  for (const a of ALLOWED_AFFECTED.filter(a => found.some(f => f.lock === a.lock && f.version === a.version))) {
    t.diagnostic(
      `ALLOWED (row 155, ${a.allowance}): ${a.lock} resolves curve25519-dalek ${a.version} via ${a.via}; ` +
        `retire when ${a.retireWhen}`,
    );
  }
  const unlisted = found.filter(f => !allowed(f)).map(f => `${f.lock}: curve25519-dalek ${f.version}`);
  assert.deepEqual(
    unlisted,
    [],
    `RUSTSEC-2026-0620: curve25519-dalek 5.0.x selects its miscalculating AVX-512 backend on stable rustc; ` +
      `resolve 5.1.0 or later (a direct \`curve25519-dalek = "5.1"\` floor does it).\n${unlisted.join('\n')}`,
  );
  // A pinned lock this checkout could not read is neither stale nor present: it was reported above.
  const unreadable = a => unread.some(({ path }) => a.lock.startsWith(`${path}:`));
  const stale = ALLOWED_AFFECTED.filter(
    a => !unreadable(a) && !found.some(f => f.lock === a.lock && f.version === a.version),
  ).map(
    a => `${a.lock}: curve25519-dalek ${a.version}`,
  );
  assert.deepEqual(stale, [], `the allowance names a resolution the lock no longer holds; delete it:\n${stale.join('\n')}`);
});

test('no tracked build config selects the curve25519-dalek AVX-512 backend (RUSTSEC-2026-0620)', t => {
  const scanned = trackedFiles().filter(isBuildConfig);
  assert.ok(scanned.some(p => basename(p) === 'Cargo.toml'), 'git ls-files found no Cargo.toml to scan');
  assert.ok(scanned.some(p => /^Jenkinsfile/.test(basename(p))), 'git ls-files found no Jenkinsfile to scan');
  const hits = [];
  for (const path of scanned) {
    const text = read(path);
    for (const { n, what, line } of advisoryConfigLines(text)) hits.push(`${path}:${n}: ${what}: ${line}`);
    for (const { n, what } of quotedAdvisoryLines(text)) t.diagnostic(`QUOTED, not a build (by its own mark): ${path}:${n}: ${what}`);
  }
  assert.deepEqual(
    hits,
    [],
    `RUSTSEC-2026-0620: a tracked build config selects the AVX-512 backend (curve25519_dalek_backend, ` + // advisory-guard: quoted, not a build
      `target-cpu=native or an avx512 target feature), which 5.0.x compiles in on stable.\nhits:\n${hits.join('\n')}\n` + // advisory-guard: quoted, not a build
      `scanned (${scanned.length})`,
  );
});

test('the allowance names exactly the lock-and-version pairs ruled in row 155 (RUSTSEC-2026-0620)', () => {
  // Widening this list is the integrator's ruling, recorded in the backlog row first, never an edit here alone.
  assert.deepEqual(
    ALLOWED_AFFECTED.map(a => [a.allowance, a.lock, a.version]),
    [
      ['sweettest', 'elohim/holochain/tests/sweettest/Cargo.lock', '5.0.0'],
      ['holochain-conductor', 'elohim/holochain-conductor:Cargo.lock', '5.0.0'],
      ['holochain-conductor', 'elohim/holochain-conductor:patches/kitsune2_transport_iroh/Cargo.lock', '5.0.0-rc.0'],
    ],
  );
  const conductorPins = {
    'elohim/holochain-conductor': '993cf597a19b02f6f7186f9dd828f0f40c15b24b',
    'che-devworkspaces': 'a14b9bb39b5697b21d61305fe93b2ea30bf470d0',
  };
  assert.deepEqual(
    ALLOWED_AFFECTED.map(a => a.judgedAt),
    [{ 'che-devworkspaces': 'a14b9bb39b5697b21d61305fe93b2ea30bf470d0' }, conductorPins, conductorPins],
  );
  for (const a of ALLOWED_AFFECTED) {
    assert.ok(a.via && a.retireWhen, `${a.lock}: an allowance names its path and its retire-when`);
  }
});

test('every allowance stands at the pins it was judged at (RUSTSEC-2026-0620 MEDIUM-B)', () => {
  const rejudge = allowancesToRejudge(ALLOWED_AFFECTED, new Map(gitlinks().map(({ path, pin }) => [path, pin])));
  assert.deepEqual(
    rejudge,
    [],
    `a gitlink holding a builder the config scan cannot see has moved since the allowance was judged: the ` +
      `allowance must be re-judged at the new pin (read its cargo config, flake, Dockerfile and Jenkinsfile for ` +
      `the AVX-512 selections) and its judgedAt updated, by the integrator's ruling (row 155):\n${rejudge.join('\n')}`,
  );
});

test('every tracked script and config that builds sweettest is in the config scan (RUSTSEC-2026-0620)', () => {
  const scanned = new Set(trackedFiles().filter(isBuildConfig));
  for (const path of [
    '.husky/pre-push.bash',
    'justfile',
    'elohim/holochain/dna/Jenkinsfile',
    'elohim/holochain/tests/sweettest/Cargo.toml',
    'elohim/holochain/tests/sweettest/.config/nextest.toml',
    'elohim/holochain/tests/sweettest/scripts/build-nextest-filter.sh',
    'genesis/agentic/bin/pool-lib.sh',
  ]) {
    assert.ok(scanned.has(path), `${path} builds or configures sweettest and must be scanned`);
  }
});
