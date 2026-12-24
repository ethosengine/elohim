#!/usr/bin/env node
// The push's own checks, for a landing on a receiving device. (Station F3-ready-off, rule 6.)
//
// A push runs checks outside its project gates (.husky/pre-push.bash). A receiver has no push, so this
// answers for them on exactly one predecessor and one candidate, given as full commit ids. First it
// asks whether the pair changes only documents a landing may change (landing-judge.mjs). If not, that
// one row is the answer and nothing else is read or run. If so, it runs the checks in CHECKS, one row
// each: `pass`, `refuse`, or `cannot-run` with its cause. Only a list of passes admits. NEVER and
// NOT_ASKED name every other check of the push, and why it cannot matter for such a pair.
//
// Nothing here reads a checkout's documents, a remote-tracking ref or the network. A check that asks
// Git asks a fresh repository that borrows the objects of `root` and holds none of its refs,
// configuration or attributes. The compose gate walks files, so the ones it reads are written out there.
// (ci-ignore.mjs reads the checkout's .ci-ignore when it is loaded; nothing here uses it.)
//
// Whose programs run. This file imports only Node's own modules. Before it loads any other program of
// genesis/orchestrator it compares every one of them, and itself, with the predecessor's bytes, and
// throws when one differs. What that does not cover: this file cannot vouch for itself, so whoever
// starts it must start the predecessor's; installed packages (picomatch, yaml), node, git, python3 and
// epr are this device's; and a process that lives on keeps the modules it loaded first. So a caller
// starts this as a new process for each pair, and does not import it.
//
// REVIEWED holds the digests of the texts the three tables were written from. With any other text in
// the predecessor no pair passes, until a person has read the change and brought the tables up to date.
//
// By hand: node genesis/orchestrator/landing-checks.mjs [--root <repo>] <predecessor> <candidate>
// prints one JSON object. Exit 0: every row passes. 3: at least one does not. 2: no answer, which is
// a refusal too. It says nothing about gates, the lane or a stop. Nothing calls this by default.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = import.meta.dirname;
const DIR = 'genesis/orchestrator';
const REF = 'refs/heads/dev';

const pass = (cause = '') => ({ status: 'pass', cause });
const refuse = cause => ({ status: 'refuse', cause });
const cannot = cause => ({ status: 'cannot-run', cause });
const tail = text => String(text ?? '').trim().split('\n').slice(-3).join(' | ').slice(0, 600);

/** A guard's rows: REFUSED refuses, WARN means the guard did not decide, and no row is a pass. */
export function fromGuard(rows) {
  const list = [].concat(rows ?? []);
  const why = some => some.map(row => row.why).filter(Boolean).join(' | ');
  const bad = list.filter(row => row.level === 'REFUSED');
  if (bad.length) return refuse(why(bad));
  const unsure = list.filter(row => row.level !== 'ok');
  return unsure.length ? cannot(why(unsure)) : pass(why(list));
}

/** The checks that can say no to a pair of documents, in order. */
export const CHECKS = Object.freeze({
  'fast-forward': ({ inGit, predecessor, candidate }) => {
    const { status } = inGit('merge-base', '--is-ancestor', predecessor, candidate);
    if (status === 1) return refuse('the candidate does not descend from the predecessor');
    return status === 0 ? pass() : cannot('the ancestry could not be read');
  },
  // Before such a tag goes out, a push asks berth whether another session holds the fleet or CI.
  'dispatch-tags': ({ inGit, predecessor, candidate }) => {
    const r = inGit('log', '--no-show-signature', '--format=%B', `${predecessor}..${candidate}`);
    if (r.status !== 0) return cannot('the commit messages could not be read');
    return /\[build:[a-z,-]+\]/i.test(r.stdout)
      ? cannot('a commit carries a [build:] tag, and who holds the fleet and CI is a lease, not part of the pair') : pass();
  },
  // Its `edge-image-key` rows only ever warn, and they read a checkout.
  'fleet-roll': ({ checkFleetRoll, guardEnv, entries, repo, spawn }) => fromGuard([].concat(
    checkFleetRoll({ env: guardEnv, changed: entries.map(entry => entry.path), root: repo, spawn }) ?? []).filter(row => row.check !== 'edge-image-key')),
  'doc-cut': ({ checkDocCut, guardEnv, repo, spawn }) => fromGuard(checkDocCut({ env: guardEnv, root: repo, spawn })),
  'rust-style': rustStyle,
  // Last: it writes files into the repository the checks above ask.
  'epr-meta-compose': composeGate,
});

/**
 * Checks that only a changed path matching the pattern can select. No path a landing may change matches
 * one, and no commit of an allowed pair holds another path. landing-checks.test.mjs proves the first.
 */
export const NEVER = Object.freeze({
  'station-check': String.raw`(^|/)\.epr-meta/`,
  'habit-register': String.raw`\.habit\.md$|(^|/)\.epr-meta(/|$)|^genesis/manifests/habits\.yaml$|^\.claude/scripts/habits-project\.py$|^\.claude/scripts/_lib/epr_habits\.py$`,
  'ci-ignore-freshness': String.raw`(^|/)\.epr-meta(/|$)|^\.ci-ignore$`,
  't2-receipt': String.raw`^(elohim|doorway|app|scripts)/|^genesis/a2o/`,
  'cargo-deny': String.raw`(^|/)(Cargo\.toml|Cargo\.lock|rust-toolchain|rust-toolchain\.toml|build-manifest\.json|deny\.toml|\.gitmodules)$|(^|/)\.cargo/|^genesis/agentic/`,
  'cargo-lock': String.raw`(^|/)(Cargo\.toml|Cargo\.lock|rust-toolchain|rust-toolchain\.toml|build-manifest\.json|\.gitmodules)$|(^|/)\.cargo/|^genesis/agentic/`,
  'read-sets': String.raw`\.rs$|build-manifest\.json$`,
  'package-projections': String.raw`^\.epr-meta/elohim/|^\.claude/skills/|^\.claude/agents/|^\.claude/commands/|^\.claude/hooks/|^\.codex/|^\.agents/|^(CLAUDE|AGENTS)\.md$|^elohim/sdk/domains/mishpat/CLAUDE\.md$|^genesis/docs/superpowers/held/CLAUDE\.md$`,
  'hook-boundary-tests': String.raw`^\.claude/hooks/`,
  'agentic-library-harnesses': String.raw`^\.claude/scripts/`,
  'elohim-agent-test': String.raw`^elohim/sdk/domains/elohim-agent/|^elohim/sdk/schemas/scripts/test-elohim-agent-manifest\.mjs$`,
  'humans-presences': 'genesis/data/humans/|genesis/data/presences/',
  'cid-artifacts': '^genesis/docs/content/elohim-protocol/|^genesis/data/lamad/content/',
  'device-archetypes': 'genesis/data/devices/',
  'deployments-conformance': String.raw`genesis/orchestrator/data/deployments\.json|genesis/orchestrator/manifests/humans/|genesis/data/devices/archetype-resource-budgets\.json|genesis/seeder/src/validate-deployments\.ts`,
  'runtime-manifest-pins': String.raw`bridges/k8s/|elohim/ark/core/|genesis/orchestrator/data/deployments\.json|genesis/orchestrator/manifests/runtime/|genesis/data/devices/archetype-resource-budgets\.json|scripts/ci/conductor-split-budget\.sh`,
  'account-packages': String.raw`genesis/data/account-packages/|genesis/data/humans/|genesis/seeder/src/account-package\.ts`,
});

/** Checks that no path selects, and why the answer for a pair does not need them. */
export const NOT_ASKED = Object.freeze({
  submodules: 'every submodule pin is refused before any check',
  'security-paydown': 'advisory at its default (SECURITY_PAYDOWN=warn never refuses), and it reads a ledger only this device holds',
  'station-tick': 'advisory: it never refuses a push',
  'brit-advisory': 'advisory: it never refuses a push',
  'input-policy': 'a reading for the gates; it decides nothing',
  'ci-ignore': 'a filter that lets a push skip checks; here nothing is skipped by it',
  'project-selection': 'which gates a candidate needs is asked once, by the admission (rule 7)',
  sweettest: 'a project gate: the admission asks for its signed pass (rule 7)',
  preflight: 'its other rows ask whether this device could run a gate; a receiver runs none',
  'resource-check': 'whether this device could run a gate; a receiver runs none',
  'epr-landing': 'an act of the pushing device after its gates; it never refuses',
  'ark-release': 'an act of the pushing device after its gates; it never refuses',
  'handover-record': 'only for a push to refs/heads/self/',
  'lane-and-flow-store': 'whether berth and the flow store are there to take the lane: it belongs to a push to a shared branch, which landing-move.mjs refuses',
  'lane-readiness': 'whether the lane would be confirmed now: it belongs to a push to a shared branch, which landing-move.mjs refuses',
  'gate-stop': 'a stop asked for against the live gate run of a push: a receiver runs no gate, and landing-move.mjs refuses a shared branch',
  'integration-lease': 'the lease on the lane: it belongs to a push to a shared branch, which landing-move.mjs refuses',
});

/**
 * The texts the tables were written from, each without blank lines and lines that are only a comment.
 * Not seen here: a program the hook already calls that starts to refuse for a new reason.
 */
export const REVIEWED = Object.freeze({
  '.husky/pre-push.bash': '9212a6cd152aefd6e98108df38ec4d96c97c0b2c0473f5cf08447c537c2e336c',
  [`${DIR}/gate-preflight.mjs`]: '690b2db88a213629201c3350f3cdf8ea0b1d3b175149fb484ca774689a7be469',
  [`${DIR}/scripts/t2-receipt.sh`]: 'fb4941254e4451b82f2acb7eb7a9f26af4157dcdf3d139e3dd7948b16b4c2ec6',
});

/** The digest REVIEWED holds of the text at `path`. */
export const reviewedDigest = (path, text) => createHash('sha256').update(text.split('\n')
  .filter(line => line.trim() && !line.trim().startsWith(path.endsWith('.mjs') ? '//' : '#')).join('\n')).digest('hex');

// Beside the one setting that objectEnv gives Git in the same way.
const NO_RENAMES = { GIT_CONFIG_COUNT: '2', GIT_CONFIG_KEY_1: 'diff.renames', GIT_CONFIG_VALUE_1: 'false' };

/**
 * The compose gate, with its count of the files the native evaluator answered for. For a push this
 * gate passes on its own errors, and on a file that evaluator timed out or crashed on. Here an answer
 * it did not give is no pass, so the count must be every file the pair adds or changes. The count is
 * enough: an allowed name is spelled alike by Git, Python and epr, so an answer is for the file it names.
 * Git finds no renames for it, or a document that moves into another directory would escape the rules
 * for a new one there. An ordinary push still does find them.
 */
function composeGate({ writeFor, spawn, repo, predecessor, candidate, entries }) {
  writeFor(entries);
  const { status, error, signal, stdout, stderr } = spawn('python3',
    ['.claude/scripts/epr-meta-git-gate.py', '--count-native', '--range', `${predecessor}..${candidate}`], { cwd: repo, encoding: 'utf8' }, NO_RENAMES);
  if (error || status === null) return cannot(`it did not finish: ${error?.message ?? signal}`);
  if (/internal error|native evaluator (?:bootstrapping|\(`epr`\) could not)|ModuleNotFoundError|No such file or directory/.test(stderr)) return cannot(`it gave no full answer: ${tail(stderr)}`);
  if (status !== 0) return refuse(tail(stderr) || tail(stdout));
  const expected = entries.filter(entry => entry.after).length;
  const count = /^native evaluator answered for (\d+) of (\d+) changed files$/m.exec(stdout);
  if (!count) return cannot('it did not say how many files the native evaluator answered for');
  return Number(count[1]) === expected && Number(count[2]) === expected ? pass(count[0])
    : cannot(`the native evaluator answered for ${count[1]} of ${count[2]} files, and the pair adds or changes ${expected}`);
}

/** The hook's own question, asked with the predecessor's hook text. The rule file names documents of its own. */
function rustStyle({ hook, predecessor, candidate, repo, spawn }) {
  // Found by its code: a comment is no part of the reviewed text.
  const block = /^RUST_STYLE_DISCIPLINE=""$[\s\S]*?^rust_style_range_untouched\(\) \{$[\s\S]*?^\}$/m.exec(hook)?.[0];
  if (!block) return cannot("the predecessor's hook holds no style range question");
  const ask = 'if rust_style_range_untouched "$1" "$2"; then echo untouched; else echo "touched: $RUST_STYLE_TOUCHED"; fi';
  const r = spawn('bash', ['-c', `${block}\n${ask}`, 'rust-style', predecessor, candidate], { cwd: repo, encoding: 'utf8' });
  if (r.status === 0 && r.stdout === 'untouched\n') return pass('the range changes no input of the style check');
  return cannot(`${tail(r.stdout) || 'the range could not be read'}; the style checker needs cargo and a toolchain, which no commit holds`);
}

/** Every program beside this file, and those in `scripts/`. */
const ownPrograms = () => ['', 'scripts/'].flatMap(dir => readdirSync(join(HERE, dir))
  .filter(file => file.endsWith('.mjs') && !file.endsWith('.test.mjs')).sort().map(file => dir + file));

/** Throws unless each of those programs has the predecessor's bytes. It uses nothing but Node and Git. */
function requireOwnCode({ root, predecessor }) {
  if (!/^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(String(predecessor))) throw new Error(`not a full commit id: ${predecessor}`);
  const env = { PATH: process.env.PATH, GIT_NO_REPLACE_OBJECTS: '1', GIT_NO_LAZY_FETCH: '1', GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null',
    GIT_CONFIG_COUNT: '1', GIT_CONFIG_KEY_0: 'safe.directory', GIT_CONFIG_VALUE_0: '*' };
  const listed = spawnSync('git', ['ls-tree', '-r', '-z', '--full-tree', predecessor, '--', `${DIR}/`], { cwd: root, env, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (listed.status !== 0) throw new Error(`the predecessor's programs could not be read: ${tail(listed.stderr) || listed.error?.message}`);
  const held = new Map(listed.stdout.split('\0').filter(Boolean).map(entry => entry.split('\t')).map(([head, path]) => [path, head.split(' ')[2]]));
  for (const name of ownPrograms()) {
    const bytes = readFileSync(join(HERE, name));
    const oid = held.get(`${DIR}/${name}`);
    const own = createHash(oid?.length === 64 ? 'sha256' : 'sha1').update(`blob ${bytes.length}\0`).update(bytes).digest('hex');
    if (own !== oid) throw new Error(`${name} here is not the predecessor's: run this from a checkout of ${predecessor.slice(0, 12)}`);
  }
}

/** What a check may see of this process: where programs and the device's stores are, and no switch. */
function checkEnv(base, outer) {
  // A relative entry would name a directory of the tree being judged.
  const absolute = list => String(list ?? '').split(':').filter(isAbsolute);
  const env = { ...base, PATH: [...absolute(outer.PATH), ...base.PATH.split(':')].join(':'), PYTHONDONTWRITEBYTECODE: '1' };
  if (absolute(outer.PYTHONPATH).length) env.PYTHONPATH = absolute(outer.PYTHONPATH).join(':');
  for (const name of ['HOME', 'TMPDIR', 'EPR_STORE', 'BIN_STORE', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_STATE_HOME', 'XDG_CACHE_HOME']) {
    if (outer[name]) env[name] = outer[name];
  }
  return env;
}

/**
 * Every row for one pair: `{ predecessor, candidate, ok, rows, notApplicable }`. `ok` is true only when
 * each row is a pass. It throws, and the caller refuses, when the programs here are not the
 * predecessor's or the pair cannot be read. `reviewedForTests` lets a test bring its own small hook with
 * its own digests; the command line cannot give it.
 */
export async function runChecks({ root, predecessor, candidate, env: outer = process.env, reviewedForTests = REVIEWED }) {
  requireOwnCode({ root, predecessor });
  const [{ judgePair, objectEnv }, { blobAt, git, treeEntries, writeBlobs }, { checkDocCut }, { checkFleetRoll }] = await Promise.all(
    ['./landing-judge.mjs', './suite-inventory.mjs', './doc-cut-guard.mjs', './fleet-roll-guard.mjs'].map(name => import(name)));
  const answer = rows => ({ predecessor, candidate, ok: rows.every(row => row.status === 'pass'), rows,
    notApplicable: [...Object.keys(NEVER).map(check => ({ check, why: 'only other paths select it' })), ...Object.entries(NOT_ASKED).map(([check, why]) => ({ check, why }))] });
  const { entries, refused } = judgePair({ root, predecessor, candidate });
  const documents = { check: 'documents-only', ...(refused.length ? refuse(refused.join(' | ')) : pass()) };
  if (refused.length) return answer([documents]);
  /** The predecessor's text, or null when it is not there or cannot be read. */
  const textOf = path => { try { return blobAt(root, predecessor, path, objectEnv()); } catch { return null; } };
  const texts = Object.fromEntries(Object.keys(reviewedForTests).map(path => [path, textOf(path)]));
  const unread = Object.keys(texts).filter(path => texts[path] === null || reviewedDigest(path, texts[path]) !== reviewedForTests[path]);
  if (unread.length) {
    return answer([documents, ...unread.map(path => ({ check: `unreviewed:${path}`, ...cannot('it changed or went away since the list of checks here was written from it: read the change, then bring the list and its digest up to date') }))]);
  }

  const env = checkEnv(objectEnv(), outer);
  const spawn = (bin, args, options = {}, more = {}) => spawnSync(bin, args, { timeout: 300_000, maxBuffer: 256 * 1024 * 1024, ...options, env: { ...env, ...more } });
  const repo = mkdtempSync(join(outer.TMPDIR || tmpdir(), 'landing-checks-'));
  /** The files the compose gate reads: its programs and registries, and beside and above each document, files and rules. */
  const writeFor = documentsChanged => {
    const above = new Set(['']);
    for (const { path } of documentsChanged) for (let dir = dirname(path); dir !== '.'; dir = dirname(dir)) above.add(`${dir}/`);
    const wanted = path => /^(\.claude|elohim\/sdk\/schemas)\//.test(path)
      || above.has(path.slice(0, path.lastIndexOf('/') + 1)) || above.has(/^(.*?)\.epr-meta\//.exec(path)?.[1]);
    const files = treeEntries(root, candidate, env).filter(entry => entry.type === 'blob' && wanted(entry.path));
    // Files first, so no write follows a link.
    for (const link of [false, true]) writeBlobs(root, files.filter(entry => (entry.mode === '120000') === link), repo, env);
  };
  try {
    git(['init', '-q', '--template='], { cwd: repo, env });
    // Without this, Git reads the caller's own attributes file, which can hide a document from a diff.
    git(['config', 'core.attributesFile', '/dev/null'], { cwd: repo, env });
    mkdirSync(join(repo, '.git/objects/info'), { recursive: true });
    writeFileSync(join(repo, '.git/objects/info/alternates'), git(['rev-parse', '--path-format=absolute', '--git-path', 'objects'], { cwd: root, env }));
    const context = {
      repo, predecessor, candidate, entries, spawn, writeFor, checkDocCut, checkFleetRoll, hook: texts['.husky/pre-push.bash'],
      inGit: (...args) => spawn('git', args, { cwd: repo, encoding: 'utf8' }),
      guardEnv: { ...env, GATE_PUSH_REFS: `${REF} ${candidate} ${predecessor}`, GATE_PUSH_TARGETS: REF },
    };
    return answer([documents, ...Object.entries(CHECKS).map(([check, run]) => {
      try { return { check, ...run(context) }; } catch (error) { return { check, ...cannot(String(error?.message || error).split('\n')[0]) }; }
    })]);
  } finally {
    rmSync(repo, { recursive: true, force: true });
  }
}

// By real path: through a linked directory the names differ, and nothing would run, with exit 0.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  let out;
  try {
    const args = process.argv.slice(2);
    const root = resolve(args[0] === '--root' ? args.splice(0, 2)[1] ?? '' : join(HERE, '../..'));
    if (args.length !== 2) throw new Error('usage: landing-checks.mjs [--root <repo>] <predecessor commit> <candidate commit> (full ids)');
    out = await runChecks({ root, predecessor: args[0], candidate: args[1] });
    process.exitCode = out.ok ? 0 : 3;
  } catch (error) {
    out = { ok: false, error: String(error?.message || error).split('\n')[0] };
    process.exitCode = 2;
  }
  process.stdout.write(`${JSON.stringify(out)}\n`);
}
