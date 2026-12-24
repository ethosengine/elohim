#!/usr/bin/env node
// Which changes of a candidate are changes to the judge? (Station F3-ready-off, rule 5.)
//
// A landing on a receiving device is judged by code and policy that device already holds. A
// candidate that changes them is refused there and goes by the ordinary push. This is the declared
// list and its one reader. It includes the paths sibling reuse already keys on
// (gate-governance-paths.mjs) and adds the rest here, so today's reuse decisions do not move.
//
// The changed paths are read from the two commits' trees, both sides of a rename and a deletion,
// never from a checkout. A path is free of the judge only when it lies in a declared area below and
// no rule names it. Everything else is the judge: a new top-level file, a symlink, a submodule pin
// (the selector reads the manifests of every pin), a mode change, a name that cannot be read.
//
// By hand: node genesis/orchestrator/landing-judge.mjs [--root <repo>] <predecessor> <candidate>
// prints one JSON object. Exit 0: the judge is untouched. 3: it is touched. 2: it could not be read,
// and the answer still says `judge: true`. Nothing calls this by default.
import { createHash } from 'node:crypto';
import { isUtf8 } from 'node:buffer';
import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isManifestPath, isSiblingGovernancePath } from './gate-governance-paths.mjs';
import { git, gitEnv } from './suite-inventory.mjs';

const HERE = import.meta.dirname;
const DIR = 'genesis/orchestrator';

/** Directories and files that judge a landing, beyond the sibling-reuse list. A `/` ends a directory. */
export const JUDGE_AREAS = Object.freeze([
  // The selector, the gate programs, the push's own checks, these tools and their tests.
  'genesis/orchestrator/', 'genesis/agentic/', 'genesis/seeder/', 'elohim/sdk/domains/elohim-agent/', 'bridges/k8s/',
  // What the rules are written against: the validator registry both compose-gate hosts read, the
  // frames, and the schemas compiled into epr; and the two ledgers a validator compares a change with.
  'elohim/sdk/schemas/', 'genesis/data/devices/archetype-resource-budgets.json', 'genesis/data/rakia/compute-capacity.json',
  // The roster this device reads.
  '.eprfs/',
  // Admission, the stop, grants and every crate the epr and ark binaries are built from
  // (landing-judge-closure.test.mjs walks their path dependencies, the files they include and the
  // files named above, and fails when one is missing here).
  'elohim/eprfs/', 'elohim/epr/', 'elohim/epr-index/', 'elohim/epr-rea/', 'elohim/ark/', 'elohim/placement/',
  'elohim/elohim-cache-core/', 'elohim/elohim-compute/', 'elohim/elohim-live-session/', 'elohim/elohim-settings/',
  'elohim/Cargo.toml', 'elohim/Cargo.lock', 'crates/consent-grant/', 'crates/elohim-address/',
  'crates/elohim-blob-store/', 'crates/elohim-host-contract/', 'crates/seam-contracts/', 'bridges/did/',
]);

/** Lower-case file names that are part of the judge wherever they lie: they say what a gate runs, or how. */
export const JUDGE_NAMES = Object.freeze([
  // What runs, and with which packages, compilers and lints.
  'justfile', '.justfile', 'package.json', 'pnpm-lock.yaml', 'pnpm-workspace.yaml', 'cargo.toml', 'cargo.lock', 'deny.toml',
  'rust-toolchain', 'rust-toolchain.toml', 'clippy.toml', '.clippy.toml', 'rustfmt.toml', '.rustfmt.toml', 'nextest.toml',
  'flake.nix', 'flake.lock', 'angular.json', 'pyproject.toml', 'setup.cfg', 'pytest.ini', 'conftest.py',
  '.gitattributes', '.gitmodules', '.editorconfig',
]);

/**
 * The same for families of names: `eslint.config.js`, `vite.config.ts`, `cucumber.mjs`, `.prettierrc.js`,
 * `.prettierignore`, `tsconfig.spec.json`, `Jenkinsfile`. An application's own `app.config.ts` is
 * caught too, and refused here: the name does not say which it is.
 */
const JUDGE_NAME = /\.just$|\.config\.[a-z]+$|^cucumber\.|^\.[\w-]+rc(\.|$)|^\.[\w-]+ignore$|^tsconfig[\w.-]*\.json$|^jenkinsfile|\.groovy$/;

/** The areas a candidate may change without changing the judge, unless a rule above names the path. */
export const FREE_AREAS = Object.freeze([
  'app/', 'bridges/', 'crates/', 'docs/', 'doorway/', 'elohim/', 'steward/', 'genesis/a2o/', 'genesis/assets/',
  'genesis/blobs/', 'genesis/data/', 'genesis/docs/', 'genesis/plans/', 'genesis/research/',
  // The generated projection of the habit atoms: a landing that adds a line to an atom moves it too.
  'genesis/manifests/habits.yaml',
]);

/** A habit's atom and its stations file are its ledger. No gate or check runs what they say. */
const LEDGER = /(^|\/)\.epr-meta\/[^/]+\.(habit|stations)\.md$/;

const within = (path, areas) => areas.find(area => (area.endsWith('/') ? path.startsWith(area) : path === area));

/** Why `path` belongs to the judge, or null when it does not. */
export function judgePath(path) {
  // eslint-disable-next-line no-control-regex
  if (typeof path !== 'string' || !path || /[\x00-\x1f\x7f\\\ufffd]/.test(path)
    || path.split('/').some(part => ['', '.', '..', '.git', 'node_modules'].includes(part.toLowerCase()))) return 'a path that cannot be classified';
  // `just` and case-folding file systems read other spellings of the same name.
  for (const name of new Set([path, path.toLowerCase()])) {
    if (isSiblingGovernancePath(name)) return 'a path sibling reuse is governed by';
    if (isManifestPath(name)) return 'a build manifest';
    if (LEDGER.test(path)) continue;
    const area = within(name, JUDGE_AREAS);
    if (area) return `in ${area}`;
    const parts = name.split('/');
    const base = parts.at(-1);
    if (JUDGE_NAMES.includes(base) || JUDGE_NAME.test(base)) return 'a file that says what a gate runs';
    if (parts.slice(0, -1).includes('scripts')) return 'in a directory of scripts';
    if (parts.includes('.cargo')) return 'cargo configuration';
    if (parts.includes('.epr-meta')) return 'governance rules';
  }
  return LEDGER.test(path) || within(path, FREE_AREAS) ? null : 'outside every area declared free of the judge';
}

const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const PLAIN = new Set(['100644', '100755']);

/** The environment every read here uses: no caller GIT_*, no grafts, replacements or system attributes, no transport. */
export const objectEnv = () => ({ ...gitEnv(), GIT_GRAFT_FILE: '/dev/null', GIT_ATTR_NOSYSTEM: '1', GIT_ALLOW_PROTOCOL: '' });

/** `[{ path, before, after }]` for every entry that differs between the two commits' trees. */
export function changedEntries({ root, predecessor, candidate }) {
  for (const oid of [predecessor, candidate]) {
    if (!OID.test(String(oid))) throw new Error(`not a full commit id: ${oid}`);
    if (git(['cat-file', '-t', oid], { cwd: root, env: objectEnv() }).trim() !== 'commit') throw new Error(`not a commit: ${oid}`);
  }
  const out = git(['diff-tree', '-r', '-z', '--raw', '--no-abbrev', '--no-renames', '--no-ext-diff', '--ignore-submodules=none',
    predecessor, candidate, '--'], { cwd: root, env: objectEnv(), encoding: 'buffer' });
  const tokens = [];
  for (let at = 0; at < out.length;) {
    const end = out.indexOf(0, at);
    if (end < 0) throw new Error('the tree difference ended inside a record');
    tokens.push(out.subarray(at, end));
    at = end + 1;
  }
  if (tokens.length % 2) throw new Error('the tree difference ended inside a record');
  const entries = [];
  for (let i = 0; i < tokens.length; i += 2) {
    const head = /^:(\d{6}) (\d{6}) ([0-9a-f]+) ([0-9a-f]+) [A-Z]\d*$/.exec(tokens[i].toString('latin1'));
    if (!head) throw new Error('the tree difference holds a record this reader does not know');
    const side = (mode, oid) => (mode === '000000' ? null : { mode, oid });
    // A name that is not UTF-8 keeps the replacement character judgePath refuses.
    const bytes = tokens[i + 1];
    entries.push({ path: isUtf8(bytes) ? bytes.toString() : `${bytes.toString()}\ufffd`, before: side(head[1], head[3]), after: side(head[2], head[4]) });
  }
  return entries;
}

/** Why one changed entry is a change to the judge, or null. */
export function judgeEntry({ path, before, after }) {
  const modes = [before?.mode, after?.mode].filter(Boolean);
  if (modes.includes('160000')) return 'a submodule pin: the selector reads the manifests of every pin';
  if (modes.includes('120000')) return 'a symlink: the path does not say which bytes it names';
  if (modes.some(mode => !PLAIN.has(mode))) return `an unknown file mode: ${modes.join(' to ')}`;
  if (before && after && before.mode !== after.mode) return `a mode change: ${modes.join(' to ')}`;
  return judgePath(path);
}

/**
 * The reader. `judge` is true when any change is one to the judge; each is named with its reason.
 * It throws, and the caller refuses, when this list is not the predecessor's or the pair cannot be read.
 */
export function judgeTouched({ root, predecessor, candidate }) {
  requireOwnCode({ root, predecessor });
  const entries = changedEntries({ root, predecessor, candidate });
  const touched = entries.map(entry => ({ path: entry.path, why: judgeEntry(entry) })).filter(entry => entry.why);
  return { predecessor, candidate, changed: entries.length, judge: touched.length > 0, touched };
}

/** The programs beside this file, and those they load from `scripts/`. */
const ownPrograms = () => ['', 'scripts/'].flatMap(dir => readdirSync(join(HERE, dir))
  .filter(file => file.endsWith('.mjs') && !file.endsWith('.test.mjs')).sort().map(file => dir + file));

/**
 * Throws unless the code running here is the predecessor's: every program is compared with the
 * predecessor's tree, so a checkout that holds the candidate, an older commit or an edit never judges
 * a landing. judgeTouched and runChecks both ask it first, so no caller can forget to.
 */
export function requireOwnCode({ root, predecessor }) {
  if (!OID.test(String(predecessor))) throw new Error(`not a full commit id: ${predecessor}`);
  const held = new Map(git(['ls-tree', '-r', '-z', '--full-tree', predecessor, '--', `${DIR}/`], { cwd: root, env: objectEnv() }).split('\0').filter(Boolean)
    .map(entry => [entry.slice(entry.indexOf('\t') + 1), entry.slice(0, entry.indexOf('\t')).split(' ')[2]]));
  for (const name of ownPrograms()) {
    const bytes = readFileSync(join(HERE, name));
    const oid = held.get(`${DIR}/${name}`);
    const own = createHash(oid?.length === 64 ? 'sha256' : 'sha1').update(`blob ${bytes.length}\0`).update(bytes).digest('hex');
    if (own !== oid) throw new Error(`${name} here is not the predecessor's: run this from a checkout of ${predecessor.slice(0, 12)}`);
  }
}

/** `{ root, predecessor, candidate }` from argv, or a usage error. */
export function pairFrom(argv, name) {
  const args = [...argv];
  let root = resolve(HERE, '../..');
  const at = args.indexOf('--root');
  if (at >= 0) root = resolve(args.splice(at, 2)[1] ?? '');
  if (args.length !== 2 || args.some(arg => !OID.test(arg))) throw new Error(`usage: ${name} [--root <repo>] <predecessor commit> <candidate commit> (full ids)`);
  return { root, predecessor: args[0], candidate: args[1] };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  let answer;
  try {
    const pair = pairFrom(process.argv.slice(2), 'landing-judge.mjs');
    answer = judgeTouched(pair);
    process.exitCode = answer.judge ? 3 : 0;
  } catch (error) {
    answer = { judge: true, error: String(error?.message || error).split('\n')[0] };
    process.exitCode = 2;
  }
  process.stdout.write(`${JSON.stringify(answer)}\n`);
}
