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
// A submodule pin no local object store holds is read through the forge (its .gitmodules GitHub
// repository, with gh, the way gate-attest.mjs reaches a pinned commit on its upstream). What a pin
// read by neither path means depends on who runs the guard, and the guard knows it by a POSITIVE
// signal, never by the absence of CI variables:
//   - under a gate on a device (pre-push, or `just gate`), gate-runner hands every recipe it runs
//     the push range as GATE_RANGE_HEAD and GATE_RANGE_BASE (gate-runner.mjs pushRangeEnv, the
//     integration base pushRange reads: the merge base with origin/dev, then dev). There a pin that
//     differs from GATE_RANGE_BASE and is read by neither path FAILS, naming the pin: a pin staged
//     with `brit add --gitlink` and never checked out cannot land unread, an unreachable forge is
//     not a pass for it, and a range with no base fails every unread pin;
//   - with no GATE_RANGE_HEAD (CI, which checks out no submodules and has no gh token, and runs no
//     gate-runner; or a hand `node --test`), every unread pin is printed as NOT READ, UNCHECKED and
//     the test does not fail: that run cannot tell a moved pin, and the landing gate already did.
// An unmoved pin read by neither is reported as NOT READ in both contexts, not passed silently.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, statSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { GH_TIMEOUT_MS, resolveGhBin } from './gate-attest.mjs';
import { pushRangeEnv } from './gate-runner.mjs';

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

// QUOTED_PINS (reader LOW-1): every line the config scan reads that selects the AVX-512 path but is
// kept out by its trailing `advisory-guard: quoted, not a build` mark, pinned one by one as its path
// and the sha256 of its trimmed text (quotedPinKey says why not a line number). The set as found at
// 21ea4a25d plus this suite's own NATIVE_FLAGS fixture: each is a quotation in a test (an assertion,
// a fixture, the guard's own patterns and messages) that builds nothing. Adding a pin, like widening
// ALLOWED_AFFECTED, is the integrator's ruling that the line quotes and does not build, never an edit
// here alone; the repository test fails on a marked occurrence missing here, and on a pin no line holds.
const C_BASELINE_PIN = 'genesis/orchestrator/c-baseline-pin.test.mjs';
const THIS_SUITE = 'genesis/orchestrator/dalek-advisory-guard.test.mjs';
export const QUOTED_PINS = [
  { path: C_BASELINE_PIN, sha: 'e85bafec522e682a', quotes: 'cpuLevelLines fixture, a cargo config with a native CPU' },
  { path: C_BASELINE_PIN, sha: '83d77778435bd9e8', quotes: 'targetCpuProblems fixture, a pool-policy override with a native CPU' },
  { path: C_BASELINE_PIN, sha: '1d1f57dd3d975d79', quotes: 'targetCpuProblems fixture, the run.cargo.rustflags of a manifest with a native CPU' },
  { path: THIS_SUITE, sha: 'd6bc13778ad2b464', quotes: 'ADVISORY_CONFIG: the backend-cfg pattern' },
  { path: THIS_SUITE, sha: '70641427f8007f52', quotes: 'ADVISORY_CONFIG: the avx512 target-feature pattern' },
  { path: THIS_SUITE, sha: 'c6b83cec42e49def', quotes: 'fixture: full-line comments quoting all three are not hits' },
  { path: THIS_SUITE, sha: '1177691dd729d5f0', quotes: 'fixture line 2: cargo config rustflags, native' },
  { path: THIS_SUITE, sha: 'd9e08c34e403c228', quotes: 'fixture line 3: RUSTFLAGS backend cfg' },
  { path: THIS_SUITE, sha: 'f36214dfeaf57cfa', quotes: 'fixture line 4: RUSTFLAGS avx512 target features' },
  { path: THIS_SUITE, sha: '94deba23f3a25c77', quotes: 'fixture line 6: RUSTFLAGS target_cpu znver4' },
  { path: THIS_SUITE, sha: '7a007fe7e03c90e8', quotes: 'fixture line 7: CARGO_ENCODED_RUSTFLAGS sapphirerapids' },
  { path: THIS_SUITE, sha: '8ccb0c5600a141b5', quotes: 'fixture line 8: a manifest env RUSTFLAGS icelake-server' },
  { path: THIS_SUITE, sha: '07e3b3ff9ca352c6', quotes: 'the expected [line, what] pairs of that fixture' },
  { path: THIS_SUITE, sha: '16eca353521f14ed', quotes: 'quoted fixture 1: a Python env line carrying the mark' },
  { path: THIS_SUITE, sha: '9864cf70882a9956', quotes: 'quoted fixture 2: a JS const carrying the mark' },
  { path: THIS_SUITE, sha: '35c7dff8c0536a65', quotes: 'quoted fixture 3: the mark inside a string' },
  { path: THIS_SUITE, sha: '26e1747fe91b33c5', quotes: 'quoted fixture 4: no mark' },
  { path: THIS_SUITE, sha: '0f29c2447933c77b', quotes: 'quoted fixture 5: the mark followed by more text' },
  { path: THIS_SUITE, sha: '0990a047243a4632', quotes: 'the expected quotedAdvisoryLines of those fixtures' },
  { path: THIS_SUITE, sha: '1a088b8215eee935', quotes: 'NATIVE_FLAGS, the one quoted selection of the LOW-1 fixtures' },
  { path: THIS_SUITE, sha: 'fcde0070b94f607b', quotes: 'the failure message of the repository test, first line' },
  { path: THIS_SUITE, sha: '719c1a1e6be425bc', quotes: 'the failure message of the repository test, second line' },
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
 * JavaScript, nix, Groovy, Jenkinsfiles, devfiles, GitHub workflows and actions, Dockerfiles in any
 * case, build manifests, pool-policy; package.json scripts are read by scanConfigs), so a script
 * that builds sweettest or the gate cannot escape by its location or its language. False positives
 * are kept out by what a line says (advisoryConfigLines), never by the file's extension.
 */
export function isBuildConfig(path) {
  const name = basename(path);
  return (
    /(^|\/)\.cargo\/config(\.toml)?$/.test(path) ||
    ['Cargo.toml', 'rust-toolchain', 'rust-toolchain.toml', 'nextest.toml', 'justfile', 'Justfile'].includes(name) ||
    ['build-manifest.json', 'pool-policy.json'].includes(name) ||
    /\.(sh|bash|nix|just|py|ts|mts|cts|js|mjs|cjs|groovy)$/.test(name) ||
    /^Jenkinsfile/.test(name) ||
    /^devfile.*\.ya?ml$/.test(name) ||
    // reader LOW-1: GitHub workflows and composite actions run shell steps with their own env.
    /(^|\/)\.github\/workflows\/[^/]+\.ya?ml$/.test(path) ||
    /(^|\/)\.github\/actions\/.+\/action\.ya?ml$/.test(path) ||
    // Dockerfile, Dockerfile.<x>, <x>.Dockerfile, in any case (dockerfile, DOCKERFILE.ci), never a .md about one.
    (/^dockerfile(\.[\w.-]+)?$/i.test(name) && !/\.md$/i.test(name)) ||
    /\.dockerfile$/i.test(name)
  );
}

/** A package.json, whose `scripts` entries (and nothing else in it) the config scan reads. */
export const isPackageJson = path => basename(path) === 'package.json';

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
// patterns and messages) says so in a trailing comment carrying QUOTED_MARK. The mark alone is not
// a variance: every marked occurrence must be one of QUOTED_PINS below (reader LOW-1), so a mark on
// a real build line, a new mark, or a marked line that moved to another file or changed is a red
// that names it, never a diagnostic nobody reads.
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

/**
 * The config scan over files given as { path, text }: `hits` are selections (as '<at>: <what>:
 * <line>'), `quoted` the marked occurrences ({ at, path, what, line }). A build config is read line by
 * line (at = path:n); a package.json only through its `scripts` entries, each read as one command
 * (at = path:scripts.<name>), and one that does not parse is a hit, since its scripts went unread.
 * Any other file is not read.
 */
export function scanConfigs(files) {
  const hits = [];
  const quoted = [];
  const take = (path, at, text) => {
    const marked = new Map(); // a marked line is one occurrence, whatever number of selections it quotes
    for (const h of selectingLines(text)) {
      if (!h.quoted) hits.push(`${at(h.n)}: ${h.what}: ${h.line}`);
      else if (marked.has(h.n)) marked.get(h.n).what += `, ${h.what}`;
      else marked.set(h.n, { at: at(h.n), path, what: h.what, line: h.line });
    }
    quoted.push(...marked.values());
  };
  for (const { path, text } of files) {
    if (isPackageJson(path)) {
      let scripts;
      try {
        scripts = JSON.parse(text).scripts ?? {};
      } catch (e) {
        hits.push(`${path}: unparseable package.json, its scripts unread: ${e.message}`);
        continue;
      }
      for (const [name, cmd] of Object.entries(scripts)) take(path, () => `${path}:scripts.${name}`, String(cmd));
    } else if (isBuildConfig(path)) {
      take(path, n => `${path}:${n}`, text);
    }
  }
  return { hits, quoted };
}

/**
 * The pin of one marked occurrence: its path and the sha256 (first 16 hex) of its trimmed line.
 * Path plus the line's own bytes, not a line number: an unrelated edit above it leaves the pin
 * standing, while a mark added anywhere, a marked line changed in any byte but its indentation, or one
 * moved to another file is a new occurrence. (A marked line moved within its own file, unchanged,
 * keeps its pin: it still quotes the same thing in the same file.)
 */
export const quotedPinKey = (path, line) => `${path}#${createHash('sha256').update(line.trim()).digest('hex').slice(0, 16)}`;

/**
 * Compare the marked occurrences found with the pins (each { path, sha }), as multisets: `unpinned`
 * names every occurrence beyond its pin's count, `stale` every pin no occurrence holds any more.
 */
export function unpinnedQuoted(quoted, pins) {
  const want = new Map();
  for (const { path, sha } of pins) want.set(`${path}#${sha}`, (want.get(`${path}#${sha}`) || 0) + 1);
  const found = new Map();
  for (const q of quoted) {
    const key = quotedPinKey(q.path, q.line);
    found.set(key, [...(found.get(key) || []), q]);
  }
  const unpinned = [];
  for (const [key, occurrences] of found) {
    if (occurrences.length > (want.get(key) || 0)) {
      for (const q of occurrences) unpinned.push(`${q.at}: ${q.what}: ${q.line} (pin ${key})`);
    }
  }
  const stale = [];
  for (const [key, count] of want) {
    if ((found.get(key)?.length || 0) < count) stale.push(key);
  }
  return { unpinned, stale };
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

/** `owner/repo` of a GitHub submodule url (https, ssh or scp form), or null for any other forge. */
export function forgeRepoOf(url) {
  const m = /^(?:https:\/\/github\.com\/|ssh:\/\/git@github\.com\/|git@github\.com:)([\w.-]+)\/([\w.-]+?)(?:\.git)?\/?$/.exec(
    String(url || '').trim(),
  );
  return m ? `${m[1]}/${m[2]}` : null;
}

/** .gitmodules' url for each submodule path. */
function gitmoduleUrls() {
  const urls = new Map();
  if (!existsSync(resolve(ROOT, '.gitmodules'))) return urls;
  for (const section of read('.gitmodules').split(/^\s*\[submodule\b.*$/m).slice(1)) {
    const path = /^\s*path\s*=\s*(\S+)\s*$/m.exec(section)?.[1];
    const url = /^\s*url\s*=\s*(\S+)\s*$/m.exec(section)?.[1];
    if (path && url) urls.set(path, url);
  }
  return urls;
}

/** One forge read, `gh api <path>`, bounded as gate-attest.mjs bounds its reads: { ok, json } or { ok: false, reason }. */
function ghApi(path) {
  const gh = resolveGhBin(process.env);
  if (!gh) return { ok: false, reason: 'gh not found' };
  const r = spawnSync(gh, ['api', path], { encoding: 'utf8', timeout: GH_TIMEOUT_MS, maxBuffer: 256 * 1024 * 1024 });
  if (r.error?.code === 'ETIMEDOUT') return { ok: false, reason: `gh timed out after ${GH_TIMEOUT_MS / 1000}s` };
  if (r.status !== 0) return { ok: false, reason: (r.stderr || '').trim().split('\n')[0] || r.error?.message || 'gh exited non-zero' };
  try {
    return { ok: true, json: JSON.parse(r.stdout) };
  } catch {
    return { ok: false, reason: `unparsable response to ${path}` };
  }
}

/**
 * Every Cargo.lock in `repo` at `pin`, read through the forge: the commit's recursive tree, then
 * each lock's blob. A truncated tree, a failed read or an undecodable blob is no reading at all
 * ({ reason }), never a partial one.
 */
export function forgePinnedLocks(repo, pin, { api = ghApi } = {}) {
  const tree = api(`repos/${repo}/git/trees/${pin}?recursive=1`);
  if (!tree.ok) return { reason: tree.reason };
  if (tree.json?.truncated) return { reason: `the forge truncated ${repo}'s tree at ${pin.slice(0, 12)}` };
  if (!Array.isArray(tree.json?.tree)) return { reason: `no tree in the forge's answer for ${repo}@${pin.slice(0, 12)}` };
  const locks = [];
  for (const entry of tree.json.tree) {
    if (entry?.type !== 'blob' || basename(String(entry.path)) !== 'Cargo.lock') continue;
    const blob = api(`repos/${repo}/git/blobs/${entry.sha}`);
    if (!blob.ok) return { reason: blob.reason };
    if (blob.json?.encoding !== 'base64' || typeof blob.json?.content !== 'string') {
      return { reason: `${repo}:${entry.path}: the forge answered no base64 content` };
    }
    locks.push({ file: entry.path, text: Buffer.from(blob.json.content, 'base64').toString('utf8') });
  }
  return { locks };
}

/**
 * One pin's Cargo.locks, as { locks: [{ lock: '<path>:<file>', text }], via } or { reason }: from a
 * local object store that holds the pinned commit first, else through the forge.
 */
export function readPinLocks({ path, pin, url }, { local = submoduleReader, api = ghApi } = {}) {
  const git = local(path, pin);
  if (git) {
    const locks = git(['ls-tree', '-r', '-z', '--name-only', pin])
      .split('\0')
      .filter(file => basename(file) === 'Cargo.lock')
      .map(file => ({ lock: `${path}:${file}`, text: git(['show', `${pin}:${file}`]) }));
    return { locks, via: 'a local object store' };
  }
  const repo = forgeRepoOf(url);
  if (!repo) return { reason: `no local object store holds it, and its url (${url || 'none'}) names no GitHub repository` };
  const read = forgePinnedLocks(repo, pin, { api });
  if (!read.locks) return { reason: `no local object store holds it, and the forge read of ${repo} failed: ${read.reason}` };
  return { locks: read.locks.map(({ file, text }) => ({ lock: `${path}:${file}`, text })), via: `the forge (${repo})` };
}

/**
 * The push range a device's gate handed this run (gate-runner.mjs pushRangeEnv), as { head, base }
 * with base null when gate-runner resolved none; null when no gate-runner launched this run (CI, or a
 * hand run): GATE_RANGE_HEAD is the positive signal, and only gate-runner sets it.
 */
export function gateRangeOf(env) {
  const head = String(env.GATE_RANGE_HEAD || '').trim();
  if (!head) return null;
  return { head, base: String(env.GATE_RANGE_BASE || '').trim() || null };
}

/**
 * The gitlink paths whose pin differs from the base's: `gitlinkAt(base, path)` answers the base's
 * pin or null (no such gitlink there: a new pin, so moved). The pins are the index's, so a gitlink
 * staged and not yet committed (`brit add --gitlink`) counts as moved too.
 */
export function movedPins(base, pins, gitlinkAt) {
  return new Set(pins.filter(({ path, pin }) => gitlinkAt(base, path) !== pin).map(({ path }) => path));
}

/**
 * The pins read by neither path, judged in their context: with no device range (`range` null) none
 * fails and each is reported unchecked; under a device range with no base every one fails; under a
 * device range with a base, a pin in `moved` fails and the rest are reported.
 */
export function judgeUnreadPins(unread, { range, moved = new Set() }) {
  if (!range) return { checked: false, failing: [], reported: [...unread] };
  const failing = [];
  const reported = [];
  for (const pin of unread) {
    if (!range.base) failing.push({ ...pin, why: 'the gate on this device found no integration base (origin/dev or dev), so whether it moved is unknown' });
    else if (moved.has(pin.path)) failing.push({ ...pin, why: `it moved since the integration base ${range.base.slice(0, 12)}` });
    else reported.push(pin);
  }
  return { checked: true, failing, reported };
}

/** Every Cargo.lock in each submodule's pinned commit, as { lock: '<path>:<file>', text }, the pins read and how, and the pins read by neither path. */
function pinnedLocks() {
  const locks = [];
  const read = [];
  const unread = [];
  const urls = gitmoduleUrls();
  for (const { path, pin } of gitlinks()) {
    const got = readPinLocks({ path, pin, url: urls.get(path) });
    if (!got.locks) {
      unread.push({ path, pin, reason: got.reason });
      continue;
    }
    read.push({ path, pin, via: got.via });
    locks.push(...got.locks);
  }
  return { locks, read, unread };
}

/** The pin `path` has at `base` in this checkout, or null when it is no gitlink there. */
function gitlinkAtBase(base, path) {
  try {
    return execFileSync('git', ['rev-parse', `${base}:${path}`], { cwd: ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  } catch {
    return null;
  }
}

/** Each affected curve25519-dalek resolution in the given locks, as { lock, version }. */
export function affectedIn(locks) {
  const found = [];
  for (const { lock, text } of locks) {
    for (const version of lockedVersions(text, 'curve25519-dalek')) {
      if (isAffectedCurve(version)) found.push({ lock, version });
    }
  }
  return found;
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

test('fixture: under a device gate an unread moved pin fails; with no gate range it is reported, unchecked', () => {
  const pin = 'a'.repeat(40);
  const base = 'b'.repeat(40);
  const unread = [{ path: 'elohim/brit', pin, reason: 'no local object store holds it, and the forge read failed: gh not found' }];
  // The context comes from the environment gate-runner hands a recipe, and only from it.
  assert.equal(gateRangeOf({}), null);
  assert.equal(gateRangeOf({ CI: 'true', JENKINS_URL: 'https://jenkins', BUILD_ID: '7' }), null);
  assert.deepEqual(gateRangeOf({ GATE_RANGE_HEAD: 'c'.repeat(40), GATE_RANGE_BASE: base }), { head: 'c'.repeat(40), base });
  assert.deepEqual(gateRangeOf({ GATE_RANGE_HEAD: 'c'.repeat(40), GATE_RANGE_BASE: '' }), { head: 'c'.repeat(40), base: null });
  // The base's gitlinks decide what moved: a different pin, or no gitlink at the base.
  const atBase = { 'elohim/brit': 'f'.repeat(40), sophia: 's'.repeat(40) };
  const gitlinkAt = (b, path) => (b === base ? atBase[path] ?? null : null);
  const pins = [{ path: 'elohim/brit', pin }, { path: 'sophia', pin: 's'.repeat(40) }, { path: 'new/pin', pin }];
  assert.deepEqual([...movedPins(base, pins, gitlinkAt)], ['elohim/brit', 'new/pin']);

  // Device context (pre-push or `just gate`): a moved unread pin fails, naming it.
  const device = gateRangeOf({ GATE_RANGE_HEAD: 'c'.repeat(40), GATE_RANGE_BASE: base });
  const moved = judgeUnreadPins(unread, { range: device, moved: movedPins(base, pins, gitlinkAt) });
  assert.equal(moved.checked, true);
  assert.deepEqual(moved.failing.map(p => p.path), ['elohim/brit']);
  assert.match(moved.failing[0].why, /moved since the integration base bbbbbbbbbbbb/);
  // ... an unmoved one is reported ...
  const unmoved = judgeUnreadPins(unread, { range: device, moved: new Set(['sophia']) });
  assert.deepEqual([unmoved.failing, unmoved.reported.map(p => p.path)], [[], ['elohim/brit']]);
  // ... and a device range with no base cannot say, so every unread pin fails.
  const noBase = judgeUnreadPins(unread, { range: gateRangeOf({ GATE_RANGE_HEAD: 'c'.repeat(40) }), moved: new Set() });
  assert.deepEqual(noBase.failing.map(p => p.path), ['elohim/brit']);

  // CI or a hand run (no GATE_RANGE_HEAD): the same moved pin is reported unchecked and fails nothing.
  for (const env of [{}, { CI: 'true', JENKINS_URL: 'https://jenkins' }]) {
    const ci = judgeUnreadPins(unread, { range: gateRangeOf(env), moved: new Set(['elohim/brit']) });
    assert.deepEqual([ci.checked, ci.failing, ci.reported.map(p => p.path)], [false, [], ['elohim/brit']], JSON.stringify(env));
  }
});

test('fixture: gate-runner hands a recipe its push range, with an empty base when none resolves', () => {
  const answers = { 'origin/dev': { status: 1, stdout: '' }, dev: { status: 0, stdout: `${'b'.repeat(40)}\n` } };
  const asked = [];
  const spawn = (cmd, args) => {
    asked.push([cmd, ...args]);
    return args[0] === 'merge-base' ? answers[args[2]] : { status: 1, stdout: '' };
  };
  assert.deepEqual(pushRangeEnv({ root: '/fixture-range-env-a', gateCommit: 'c'.repeat(40), spawn }), {
    GATE_RANGE_HEAD: 'c'.repeat(40),
    GATE_RANGE_BASE: 'b'.repeat(40),
  });
  // pushRange's order: origin/dev first, then dev; nothing else is read.
  assert.deepEqual(asked, [
    ['git', 'merge-base', 'c'.repeat(40), 'origin/dev'],
    ['git', 'merge-base', 'c'.repeat(40), 'dev'],
  ]);
  const none = () => ({ status: 1, stdout: '' });
  assert.deepEqual(pushRangeEnv({ root: '/fixture-range-env-b', gateCommit: 'c'.repeat(40), spawn: none }), {
    GATE_RANGE_HEAD: 'c'.repeat(40),
    GATE_RANGE_BASE: '',
  });
});

test('fixture: a pin no local store holds is read through the forge and scanned', () => {
  const pin = 'c'.repeat(40);
  const lockText = '[[package]]\nname = "curve25519-dalek"\nversion = "5.0.0"\n';
  const calls = [];
  const api = path => {
    calls.push(path);
    if (path === `repos/ethosengine/holochain/git/trees/${pin}?recursive=1`) {
      return {
        ok: true,
        json: {
          truncated: false,
          tree: [
            { path: 'Cargo.lock', type: 'blob', sha: 'l1' },
            { path: 'patches/x/Cargo.lock', type: 'blob', sha: 'l2' },
            { path: 'Cargo.toml', type: 'blob', sha: 't1' },
            { path: 'patches', type: 'tree', sha: 'd1' },
          ],
        },
      };
    }
    if (/\/git\/blobs\/l[12]$/.test(path)) {
      return { ok: true, json: { encoding: 'base64', content: Buffer.from(lockText).toString('base64') } };
    }
    return { ok: false, reason: `HTTP 404 ${path}` };
  };
  const got = readPinLocks(
    { path: 'elohim/holochain-conductor', pin, url: 'https://github.com/ethosengine/holochain.git' },
    { local: () => null, api },
  );
  assert.equal(got.via, 'the forge (ethosengine/holochain)');
  assert.deepEqual(calls.filter(c => c.includes('/blobs/')), ['repos/ethosengine/holochain/git/blobs/l1', 'repos/ethosengine/holochain/git/blobs/l2']);
  assert.deepEqual(affectedIn(got.locks), [
    { lock: 'elohim/holochain-conductor:Cargo.lock', version: '5.0.0' },
    { lock: 'elohim/holochain-conductor:patches/x/Cargo.lock', version: '5.0.0' },
  ]);
  // A local store that holds the pin is read first, and the forge is not asked.
  const before = calls.length;
  const local = () => args => (args[0] === 'ls-tree' ? 'Cargo.lock\0' : lockText);
  assert.equal(readPinLocks({ path: 'p', pin, url: 'https://github.com/ethosengine/holochain.git' }, { local, api }).via, 'a local object store');
  assert.equal(calls.length, before);
  // No reading at all, never a partial one: a failed read, a truncated tree, a url off GitHub.
  assert.match(readPinLocks({ path: 'p', pin: 'd'.repeat(40), url: 'https://github.com/o/r' }, { local: () => null, api }).reason, /HTTP 404/);
  const truncated = () => ({ ok: true, json: { truncated: true, tree: [] } });
  assert.match(readPinLocks({ path: 'p', pin, url: 'git@github.com:o/r.git' }, { local: () => null, api: truncated }).reason, /truncated/);
  const blobFails = path => (path.includes('/trees/') ? api(path) : { ok: false, reason: 'gh timed out after 60s' });
  assert.match(
    readPinLocks({ path: 'p', pin, url: 'https://github.com/ethosengine/holochain' }, { local: () => null, api: blobFails }).reason,
    /timed out/,
  );
  assert.match(readPinLocks({ path: 'p', pin, url: 'https://gitlab.com/o/r.git' }, { local: () => null, api }).reason, /names no GitHub repository/);
  assert.deepEqual(
    ['https://github.com/ethosengine/brit.git', 'git@github.com:ethosengine/rakia.git', 'ssh://git@github.com/o/r', 'https://example.com/o/r'].map(forgeRepoOf),
    ['ethosengine/brit', 'ethosengine/rakia', 'o/r', null],
  );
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
    // reader LOW-1: groovy, GitHub workflows and actions, and any Dockerfile in any case.
    'genesis/orchestrator/build-graph.groovy', 'genesis/orchestrator/scripts/deploy-helpers.groovy',
    '.github/workflows/init.yml', '.github/workflows/ci.yaml', 'sub/.github/workflows/x.yml',
    '.github/actions/setup/action.yml', 'a/dockerfile', 'a/DOCKERFILE', 'a/dockerfile.ci', 'a/Dockerfile.ci-builder.v2',
    'a/storage.dockerfile',
  ]) {
    assert.equal(isBuildConfig(p), true, p);
  }
  for (const p of [
    'docs/devfile.md', 'docs/Dockerfiles.md', 'docs/Dockerfile.md', 'docs/dockerfile.MD', 'cargo/config.toml', 'Cargo.lock',
    'genesis/a2o/reports/x.json', 'a/b.pyc', 'a/b.d.ts.map', 'a/notes.txt', 'a/package.json', 'a/.dockerignore',
    '.github/workflows/README.md', '.github/CODEOWNERS', 'a/my_dockerfile_notes.json',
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

// One quoted selection the fixtures below build their lines from, so each fixture line quotes it by
// name and only this line carries (and pins) the mark.
const NATIVE_FLAGS = 'RUSTFLAGS="-C target-cpu=native"'; // advisory-guard: quoted, not a build

test('fixture (reader LOW-1): a marked line outside the pinned set is a red that names it', () => {
  const cargoConfig = { path: 'x/.cargo/config.toml', text: `[env]\n${NATIVE_FLAGS} # ${QUOTED_MARK}\n` };
  const { hits, quoted } = scanConfigs([cargoConfig]);
  assert.deepEqual(hits, [], 'the mark keeps the line out of the hits; the pin decides whether it may');
  const key = quotedPinKey(cargoConfig.path, `${NATIVE_FLAGS} # ${QUOTED_MARK}`);
  const pin = { path: cargoConfig.path, sha: key.split('#')[1] };
  // No pin: red, naming path:line and the line.
  const none = unpinnedQuoted(quoted, []);
  assert.equal(none.unpinned.length, 1);
  assert.match(none.unpinned[0], /^x\/\.cargo\/config\.toml:2: a target CPU of native or one with IFMA: RUSTFLAGS=.* \(pin x\/\.cargo\/config\.toml#[0-9a-f]{16}\)$/);
  // Pinned: clear, and an unrelated edit above it leaves the pin standing.
  assert.deepEqual(unpinnedQuoted(quoted, [pin]), { unpinned: [], stale: [] });
  const shifted = scanConfigs([{ ...cargoConfig, text: `# a note\n[build]\n${cargoConfig.text}` }]).quoted;
  assert.deepEqual(unpinnedQuoted(shifted, [pin]), { unpinned: [], stale: [] });
  // A second copy of the pinned line: the extra occurrence reds.
  const twice = scanConfigs([{ ...cargoConfig, text: `${cargoConfig.text}${NATIVE_FLAGS} # ${QUOTED_MARK}\n` }]).quoted;
  assert.equal(unpinnedQuoted(twice, [pin]).unpinned.length, 2);
  // Changed, or moved to another file: unpinned and the old pin stale.
  const changed = scanConfigs([{ ...cargoConfig, text: `${NATIVE_FLAGS} -Copt-level=3 # ${QUOTED_MARK}\n` }]).quoted;
  assert.deepEqual(unpinnedQuoted(changed, [pin]).stale, [key]);
  assert.equal(unpinnedQuoted(changed, [pin]).unpinned.length, 1);
  const moved = scanConfigs([{ path: 'y/.cargo/config.toml', text: cargoConfig.text }]).quoted;
  assert.deepEqual(unpinnedQuoted(moved, [pin]).stale, [key]);
  assert.match(unpinnedQuoted(moved, [pin]).unpinned[0], /^y\/\.cargo\/config\.toml:2: /);
});

test('fixture (reader LOW-1): groovy, a workflow, a package.json script and any-case Dockerfile are scanned', () => {
  const files = [
    { path: 'genesis/orchestrator/build-graph.groovy', text: `def build() {\n  sh "${NATIVE_FLAGS} cargo build"\n}\n` },
    { path: '.github/workflows/ci.yml', text: `jobs:\n  b:\n    steps:\n      - run: ${NATIVE_FLAGS} cargo build\n` },
    { path: '.github/actions/setup/action.yaml', text: `runs:\n  steps:\n    - run: export ${NATIVE_FLAGS}\n` },
    { path: 'app/x/package.json', text: JSON.stringify({ description: NATIVE_FLAGS, scripts: { lint: 'eslint .', build: `${NATIVE_FLAGS} cargo build` } }, null, 2) },
    { path: 'steward/dockerfile', text: `FROM rust\nRUN ${NATIVE_FLAGS} cargo build\n` },
    { path: 'a/DOCKERFILE.ci', text: `ENV ${NATIVE_FLAGS}\n` },
    { path: 'a/storage.dockerfile', text: `ENV ${NATIVE_FLAGS}\n` },
    { path: 'a/broken/package.json', text: '{ "scripts": ' },
    { path: 'docs/dockerfile.md', text: `ENV ${NATIVE_FLAGS}\n` },
  ];
  const cpu = 'a target CPU of native or one with IFMA';
  assert.deepEqual(scanConfigs(files).hits.map(h => h.split(': ').slice(0, 2).join(': ')), [
    `genesis/orchestrator/build-graph.groovy:2: ${cpu}`,
    `.github/workflows/ci.yml:4: ${cpu}`,
    `.github/actions/setup/action.yaml:3: ${cpu}`,
    `app/x/package.json:scripts.build: ${cpu}`,
    `steward/dockerfile:2: ${cpu}`,
    `a/DOCKERFILE.ci:1: ${cpu}`,
    `a/storage.dockerfile:1: ${cpu}`,
    'a/broken/package.json: unparseable package.json, its scripts unread',
  ]);
  // A package.json script that ends in a shell comment carrying the mark is a marked occurrence, so it
  // needs a pin like any other.
  const marked = scanConfigs([{ path: 'p/package.json', text: JSON.stringify({ scripts: { b: `${NATIVE_FLAGS} cargo build # ${QUOTED_MARK}` } }) }]);
  assert.deepEqual(marked.hits, []);
  assert.match(unpinnedQuoted(marked.quoted, []).unpinned[0], /^p\/package\.json:scripts\.b: /);
});

// ---- the repository ----

test('no tracked Cargo.lock resolves curve25519-dalek 5.0.x outside the listed allowance (RUSTSEC-2026-0620)', t => {
  const tracked = trackedFiles().filter(path => basename(path) === 'Cargo.lock');
  assert.ok(tracked.length > 0, 'git ls-files found no Cargo.lock to scan');
  const { locks: pinned, read: readPins, unread } = pinnedLocks();
  for (const { path, pin, via } of readPins.filter(p => !p.via.startsWith('a local'))) {
    t.diagnostic(`READ THROUGH THE FORGE: submodule ${path} at its pin ${pin.slice(0, 12)}, from ${via}`);
  }
  const range = gateRangeOf(process.env);
  const moved = range?.base && unread.length ? movedPins(range.base, gitlinks(), gitlinkAtBase) : new Set();
  const { checked, failing, reported } = judgeUnreadPins(unread, { range, moved });
  for (const { path, pin, reason } of reported) {
    t.diagnostic(
      checked
        ? `NOT READ: submodule ${path} at its pin ${pin.slice(0, 12)} (unmoved since the integration base): ${reason}`
        : `NOT READ, UNCHECKED: submodule ${path} at its pin ${pin.slice(0, 12)}: ${reason}. No gate-runner push range ` +
            `(GATE_RANGE_HEAD unset: CI or a hand run), so this run cannot tell whether the pin moved and does not fail; ` +
            `a pre-push or \`just gate\` on a device fails a moved pin read by neither path`,
    );
  }
  assert.deepEqual(
    failing.map(({ path, pin, why, reason }) => `${path} at ${pin}: ${why}; ${reason}`),
    [],
    'RUSTSEC-2026-0620: a submodule pin that moved since the integration base must have its Cargo.locks read before it ' +
      'lands (check the submodule out, or let gh reach the forge); an unread moved pin is not a pass',
  );
  const found = affectedIn([...tracked.map(lock => ({ lock, text: read(lock) })), ...pinned]);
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
  const scanned = trackedFiles().filter(p => isBuildConfig(p) || isPackageJson(p));
  assert.ok(scanned.some(p => basename(p) === 'Cargo.toml'), 'git ls-files found no Cargo.toml to scan');
  assert.ok(scanned.some(p => /^Jenkinsfile/.test(basename(p))), 'git ls-files found no Jenkinsfile to scan');
  assert.ok(scanned.some(p => p.endsWith('.groovy')), 'git ls-files found no .groovy to scan');
  assert.ok(scanned.some(isPackageJson), 'git ls-files found no package.json to scan');
  const { hits, quoted } = scanConfigs(scanned.map(path => ({ path, text: read(path) })));
  for (const q of quoted) t.diagnostic(`QUOTED, not a build (pinned mark): ${q.at}: ${q.what}`);
  assert.deepEqual(
    hits,
    [],
    `RUSTSEC-2026-0620: a tracked build config selects the AVX-512 backend (curve25519_dalek_backend, ` + // advisory-guard: quoted, not a build
      `target-cpu=native or an avx512 target feature), which 5.0.x compiles in on stable.\nhits:\n${hits.join('\n')}\n` + // advisory-guard: quoted, not a build
      `scanned (${scanned.length})`,
  );
  const { unpinned, stale } = unpinnedQuoted(quoted, QUOTED_PINS);
  assert.deepEqual(
    unpinned,
    [],
    `RUSTSEC-2026-0620 (reader LOW-1): a line carries the \`${QUOTED_MARK}\` mark but is not one of the pinned ` +
      `occurrences in QUOTED_PINS. The mark is no variance on its own: this occurrence needs a ruling (the ` +
      `integrator's) that it quotes a selection and builds nothing, and only then a pin; if it is a real build ` +
      `line, remove the mark and the selection.\n${unpinned.join('\n')}`,
  );
  assert.deepEqual(stale, [], `a pinned marked occurrence is gone or its line changed; delete its pin:\n${stale.join('\n')}`);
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
