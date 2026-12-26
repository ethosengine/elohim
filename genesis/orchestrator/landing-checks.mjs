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
// Nothing here reads a checkout's documents or a remote-tracking ref, and only the row `forge-tip` below
// uses the network. A check that asks
// Git asks a fresh repository that borrows the objects of `root` and holds none of its refs,
// configuration or attributes. The compose gate walks files, so the ones it reads are written out there.
// (Some programs read files of this checkout when they are loaded, .ci-ignore for one: READ_WHEN_LOADED. Only
// --gates uses what they say. It compares them before it loads any program, and again before the gates' own.
// What another process changes after a comparison and puts back before the next one is not seen: nothing
// else may write to this checkout meanwhile.)
//
// Whose programs run. This file imports only Node's own modules. Before it loads any other program of
// genesis/orchestrator it compares every one of them, and itself, with the predecessor's bytes, and
// throws when one differs. What that does not cover: this file cannot vouch for itself, so whoever
// starts it must start the predecessor's; installed packages (picomatch, yaml), node, git, python3 and
// epr are this device's; and a process that lives on keeps the modules it loaded first. So a caller
// starts this as a new process for each pair, and does not import it.
//
// brit, rakia's reader, ark, python3, rustc and git are the ones that this device's PATH, PYTHONPATH, ARK_BIN
// and RUSTUP_HOME name, and nothing here checks them. The caller is trusted with that, and only with that:
// another brit or ark can give another list of gates, or another pair. The candidate has no say in it: in
// PATH, PYTHONPATH and RUSTUP_HOME a path that is not absolute is dropped, because it could lie in the tree
// being judged, and a relative ARK_BIN is looked for in this checkout. HOME and the places of the device's
// stores and scratch files are passed on too (checkEnv), and a program may look there. The caller's switches
// are not.
//
// REVIEWED holds the digests of the texts the three tables were written from. With any other text in
// the predecessor no pair passes, until a person has read the change and brought the tables up to date.
//
// By hand: node genesis/orchestrator/landing-checks.mjs [--root <repo>] <predecessor> <candidate>
// prints one JSON object. Exit 0: every row passes. 3: at least one does not. 2: no answer, which is
// a refusal too. It says nothing about a stop, about gates only with --gates, and about the lane and the
// forge only with --ref refs/heads/dev. Nothing calls this by default.
//
// With --ref <full ref> --gates the answer has the form that the admission reads, and no other key:
//   { answer: "landing-checks@1", predecessor, candidate, mayLand, why: [...],
//     checks: [{ name, status, detail }], gates: [{ project, closure, method, input } | { project, unavailable }] }
// `mayLand` is the first row alone: does the pair change only documents that may land. If not, `why`
// names them and `gates` is empty. If so, `gates` names every gate that the push's own selector chooses
// for the changed paths of the pair and of each commit in it, whatever the checks say. Exit 0 means that
// every check passes; it says nothing about a gate. An answer that may lack a gate is no answer: exit 2.
// Nor is one with a closure that names no Rust version, because no pass from a device with Rust can match it.
// The answer is for a landing on that ref, and --gates without --ref is no answer: exit 2, for every pair. An
// `epr` from before --ref asks so. It would take an answer without the rows below for a whole one, and it
// lets a permission for dev last 31 days. So it lands nothing by this program, on refs/trial/ neither.
// For refs/heads/dev two more rows follow, asked last, when the pair may land:
//   lane       the berth lease `dev-integration` is held by the session that asks, all devices agree, and it
//              has LANE_LEFT_S seconds or more to go
//   forge-tip  refs/heads/dev of the remote `origin`, read there and then, is the predecessor
// With --forge-away after the ref, `forge-tip` asks the opposite, on refs/trial/ too: it is a pass only when that read
// was made and gave no tip, and it names the cause. Any answer of the forge refuses, because then the ordinary command is
// the one to use. A read that could not be made says nothing about the forge and is `cannot-run`. That the forge gives no
// tip does not say why: a refused password looks the same as a forge that is gone.
// In this order, because a tip that is read while the lane is held stays the tip as long as every push keeps
// to the lane. Both are asked once. The caller then locks its flow log, and neither can be asked again under
// that lock: berth asks epr, which reads that log, and the forge can take many seconds. So the caller relies on
// this answer, and must run this before it takes the lock. LANE_LEFT_S covers the time from here to the move.
// A push that goes round the lane, or a lane given up in that time, is not seen; the forge refuses a
// push of two lines of dev that differ.
// The session is the one that berth finds: the caller hands its environment on. Whoever can start a
// program on this device can name another session, so the row keeps sessions apart and proves no person.
//
// These are the gates of dev's default push. A device that sets GATE_READ_SELECT=add runs more in its own push.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = import.meta.dirname;
const TOP = join(HERE, '../..');
const DIR = 'genesis/orchestrator';
const REF = 'refs/heads/dev';
/** The refs a landing may name, as `epr flow landing` takes them. */
const LANDABLE = /^refs\/(?:heads\/dev|trial\/[A-Za-z0-9][\w-]*)$/;

const pass = (cause = '') => ({ status: 'pass', cause });
const refuse = cause => ({ status: 'refuse', cause });
const cannot = cause => ({ status: 'cannot-run', cause });
const absolute = list => String(list ?? '').split(':').filter(isAbsolute); // A relative entry would name a directory of the tree being judged.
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
  // CI acts on words in square brackets: it builds, runs, deploys, seeds or skips by them, and some lift a guard. A push
  // asks berth first whether another session holds the fleet or CI. The words live in many pipelines and grow, so
  // this names the one that may pass, and not the ones that may not.
  'dispatch-tags': ({ inGit, predecessor, candidate }) => {
    const r = inGit('log', '--no-show-signature', '--format=%B', `${predecessor}..${candidate}`);
    if (r.status !== 0) return cannot('the commit messages could not be read');
    const words = (r.stdout.match(/\[\s*\p{L}[^\]]*\]/gu) ?? []).filter(word => word.toLowerCase() !== '[doc:cut]');
    return words.length
      ? cannot(`a commit message says ${words.slice(0, 3).join(' ').replace(/\s+/g, ' ').replace(/[^ -~]/g, '?').slice(0, 120)}, and CI can act on a word in square brackets: only [doc:cut] may land this way. Reword it, or land it with a push`) : pass();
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
  'reviewed-texts': 'advisory: it never refuses a push, and here a text that nobody read refuses by itself',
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
  'lane-and-flow-store': 'whether berth and the flow store are there to take the lane: with --ref refs/heads/dev the row `lane` asks berth itself and refuses when it cannot answer; no other ref has a lane',
  'lane-readiness': 'whether a claim on the lane would be confirmed now: with --ref refs/heads/dev the row `lane` asks for one that is confirmed already; no other ref has a lane',
  'gate-stop': 'a stop asked for against the live gate run of a push: a receiver runs no gate, and a stop on landings is judged by the admission',
  'integration-lease': 'the lease on the lane: with --ref refs/heads/dev the row `lane` asks for it; nothing here takes it or gives it back, and no other ref has a lane',
});

/**
 * The texts the tables were written from, each without blank lines and lines that are only a comment. One that
 * follows a line ending in `\\` stays: there it ends the command, so it is no mere comment.
 * Not seen here: a program the hook already calls that starts to refuse for a new reason.
 */
export const REVIEWED = Object.freeze({
  '.husky/pre-push.bash': '5e0412bf6830d6304c597fb1ea9cd5968ca82039d14a80e2e3a2d9a307d8848c',
  [`${DIR}/gate-preflight.mjs`]: 'f33b2b4eda85658b6171993310f398745ea30899c4ee6b01fdc2511b3c9bc2e0',
  [`${DIR}/scripts/t2-receipt.sh`]: 'fb4941254e4451b82f2acb7eb7a9f26af4157dcdf3d139e3dd7948b16b4c2ec6',
});

/**
 * The digest REVIEWED holds of the text at `path`. It reads lines, not the language: a line that starts with
 * the comment mark inside a quoted program or text is passed over too, so a change of it is not seen here.
 */
export const reviewedDigest = (path, text) => createHash('sha256').update(text.split('\n')
  .filter((line, i, all) => all[i - 1]?.endsWith('\\') || (line.trim() && !line.trim().startsWith(path.endsWith('.mjs') ? '//' : '#'))).join('\n')).digest('hex');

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

/** What gate-evidence.mjs calls the version of a rustc that ended well and said nothing. */
const SAID_NOTHING = createHash('sha256').digest('hex');

/** Every program beside this file, and those in `scripts/`. */
const ownPrograms = () => ['', 'scripts/'].flatMap(dir => readdirSync(join(HERE, dir))
  .filter(file => file.endsWith('.mjs') && !file.endsWith('.test.mjs')).sort().map(file => dir + file));

/** The files that the gate programs read beside themselves as soon as they are loaded, from the checkout they lie in. */
export const READ_WHEN_LOADED = Object.freeze(['.ci-ignore', '.gitmodules', `${DIR}/gate-bootstrap-inventory.json`, `${DIR}/scripts/build-note-epochs.json`, `${DIR}/attested-submodules.txt`]);

/** Throws unless each of those programs, and each of `more`, has the predecessor's bytes. It uses nothing but Node and Git. */
export function requireOwnCode({ root, predecessor, more = [] }) {
  if (!/^(?:[0-9a-f]{40}|[0-9a-f]{64})$/.test(String(predecessor))) throw new Error(`not a full commit id: ${predecessor}`);
  // An empty PATH would name the directory it runs in.
  const env = { PATH: absolute(process.env.PATH).join(':') || '/dev/null', GIT_NO_REPLACE_OBJECTS: '1', GIT_NO_LAZY_FETCH: '1', GIT_CONFIG_NOSYSTEM: '1', GIT_CONFIG_GLOBAL: '/dev/null',
    GIT_CONFIG_COUNT: '1', GIT_CONFIG_KEY_0: 'safe.directory', GIT_CONFIG_VALUE_0: '*' };
  const listed = spawnSync('git', ['ls-tree', '-r', '-z', '--full-tree', predecessor, '--', `${DIR}/`, ...more], { cwd: root, env, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
  if (listed.status !== 0) throw new Error(`the predecessor's programs could not be read: ${tail(listed.stderr) || listed.error?.message}`);
  const held = new Map(listed.stdout.split('\0').filter(Boolean).map(entry => entry.split('\t')).map(([head, path]) => [path, head.split(' ')[2]]));
  for (const [name, path] of [...ownPrograms().map(name => [name, `${DIR}/${name}`]), ...more.map(path => [path, path])]) {
    const bytes = readFileSync(join(TOP, path));
    const oid = held.get(path);
    const own = createHash(oid?.length === 64 ? 'sha256' : 'sha1').update(`blob ${bytes.length}\0`).update(bytes).digest('hex');
    if (own !== oid) throw new Error(`${name} here is not the predecessor's: run this from a checkout of ${predecessor.slice(0, 12)}`);
  }
}

/** What a check may see of this process: where programs and the device's stores are, and no switch. */
function checkEnv(base, outer) {
  const env = { ...base, PATH: [...absolute(outer.PATH), ...base.PATH.split(':')].join(':'), PYTHONDONTWRITEBYTECODE: '1' };
  if (absolute(outer.PYTHONPATH).length) env.PYTHONPATH = absolute(outer.PYTHONPATH).join(':');
  if (isAbsolute(outer.RUSTUP_HOME ?? '')) env.RUSTUP_HOME = outer.RUSTUP_HOME;
  for (const name of ['HOME', 'TMPDIR', 'EPR_STORE', 'BIN_STORE', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_STATE_HOME', 'XDG_CACHE_HOME']) {
    if (outer[name]) env[name] = outer[name];
  }
  return env;
}

/**
 * What the lane row runs and reads of this checkout before epr answers it, but for one file; each is compared
 * with the predecessor's. Berth also reads genesis/agentic/pool-policy.json. That is this device's own
 * setting, so it is not compared. Where it cannot be read or does not put the lane under the steward, berth
 * says so and the row is `cannot-run`.
 */
export const LANE_PROGRAMS = Object.freeze(['genesis/agentic/bin/berth', 'genesis/agentic/agent-runtimes.json',
  ...['__init__', 'deadline', 'epr_client', 'session'].map(name => `.claude/scripts/_lib/${name}.py`)]);
const LANE = 'dev-integration';
/** Between this answer and the end of the move epr reads its log, waits for the lock and holds it for 23 s at most. */
const LANE_LEFT_S = 120;

/** Whether the session that asks holds the lane. It only reads: it neither takes the lane nor renews it. */
function laneRow({ root, predecessor, outer }) {
  requireOwnCode({ root, predecessor, more: LANE_PROGRAMS });
  // Berth finds the session by these names and by the processes above it, and its store by the last two.
  const { runtimes } = JSON.parse(readFileSync(join(TOP, 'genesis/agentic/agent-runtimes.json'), 'utf8'));
  const names = [...runtimes.flatMap(runtime => runtime.sessionEnv), 'ELOHIM_SESSION_ID', 'ELOHIM_SESSION_OWNER_PID', 'ELOHIM_DEVICE_KEY_FILE', 'CLAUDE_CONFIG_DIR'];
  const { PYTHONPATH, ...env } = { ...checkEnv({ PATH: '/usr/bin:/bin' }, outer), ...Object.fromEntries(names.filter(name => outer[name]).map(name => [name, outer[name]])) };
  const berth = (...args) => spawnSync(join(TOP, 'genesis/agentic/bin/berth'), args, { cwd: TOP, env, encoding: 'utf8', timeout: 60_000, killSignal: 'SIGKILL', stdio: ['ignore', 'pipe', 'pipe'] });
  const cure = `the session that lands must hold it: berth claim ${LANE}`;
  const asked = berth('claim', LANE, '--check');
  if (asked.status === 3) return refuse(`${tail(asked.stderr)}; ${cure}`);
  const session = new RegExp(`^${LANE}: effective for (\\S+)\\n$`).exec(asked.stdout)?.[1];
  if (asked.status !== 0 || !session) return cannot(`${tail(asked.stderr) || `berth gave no answer: ${asked.error?.message ?? asked.signal ?? `exit ${asked.status}`}`}; ${cure}`);
  const held = berth('who', LANE);
  let lease;
  try { lease = held.status === 0 ? JSON.parse(held.stdout) : null; } catch { /* no lease was read */ }
  if (lease?.holder !== session || !(lease.expires_at === null || Number.isFinite(lease.expires_at))) return cannot(`how long ${session} holds the lane could not be read: ${tail(held.stderr) || tail(held.stdout)}`);
  const left = lease.expires_at === null ? Infinity : Math.floor(lease.expires_at - Date.now() / 1000);
  return left >= LANE_LEFT_S ? pass(`held by ${session}`) : refuse(`the lane is held by ${session} for ${left} more seconds, and a landing needs ${LANE_LEFT_S}: claim it again to renew it`);
}

const FORGE_S = 15;

/**
 * What the forge says of `ref`, read there and then: `{ tip }`, null when it has no such ref; `{ silent: <why> }` when it was asked
 * and gave no answer; `{ unasked: <why> }` when it could not be asked. The remote-tracking ref is not asked, because it says what
 * was once read.
 */
function askForge({ root, outer, ref }) {
  // The device's own ways to reach the forge are needed: its Git configuration, credentials, proxy and agent.
  const env = { ...Object.fromEntries(Object.entries(outer).filter(([name]) => !name.startsWith('GIT_'))), PATH: checkEnv({ PATH: '/usr/bin:/bin' }, outer).PATH, GIT_TERMINAL_PROMPT: '0' };
  const options = { cwd: root, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] };
  // Without such a remote Git would take the name for a directory.
  if (spawnSync('git', ['config', '--get', 'remote.origin.url'], options).status !== 0) return { unasked: 'this repository has no remote named origin' };
  // `timeout` ends the helpers that Git starts too, and takes the terminal away from them, so none waits for a password.
  const r = spawnSync('timeout', ['-k', '2', String(FORGE_S), 'git', 'ls-remote', 'origin', ref], { ...options, timeout: (FORGE_S + 5) * 1000, killSignal: 'SIGKILL' });
  // `timeout` ends with 124 when the time was up, and with 125 to 127 when it or Git did not start. 137: Git had to be killed.
  if (r.status !== 0) return { [r.error || r.status === null || (r.status >= 125 && r.status <= 127) ? 'unasked' : 'silent']: `the forge could not be read${r.status === 124 ? ` within ${FORGE_S} seconds` : `: ${String(r.stderr ?? '').split('\n').filter(line => line.trim()).slice(0, 2).join(' | ').slice(0, 400) || r.error?.message || `exit ${r.status}`}`}` };
  const lines = r.stdout.split('\n').slice(0, -1).map(line => /^([0-9a-f]{40}|[0-9a-f]{64})\t(\S+)$/.exec(line));
  if (lines.includes(null)) return { unasked: 'the forge could not be read: what Git printed is no list of refs' };
  // Git gives every ref whose name ends in this one.
  return { tip: lines.find(([, , name]) => name === ref)?.[1] ?? null };
}

/** Whether the forge's dev is the predecessor. */
function forgeRow({ root, predecessor, outer }) {
  const { tip, silent, unasked } = askForge({ root, outer, ref: REF });
  if (tip === undefined) return cannot(silent ?? unasked);
  if (!tip) return cannot(`the forge has no ${REF}`);
  return tip === predecessor ? pass() : refuse(`the forge's ${REF} is at ${tip.slice(0, 12)}, and this landing builds on ${predecessor.slice(0, 12)}`);
}

/** Whether the forge gives no tip of `ref` now. Only then may a landing go on without it. */
export function awayRow({ root, outer, ref }) {
  const { tip, silent, unasked } = askForge({ root, outer, ref });
  if (unasked) return cannot(unasked);
  if (silent) return pass(silent);
  return refuse(`the forge answers: ${tip ? `its ${ref} is at ${tip.slice(0, 12)}` : `it has no ${ref}`}. Use the ordinary command, without --forge-away`);
}

/** The rows that only a landing on dev has, in the order they are asked. */
export const DEV_ROWS = Object.freeze({ lane: laneRow, 'forge-tip': forgeRow });

/** Makes `repo` a fresh repository that borrows the objects of `root`. `git` is suite-inventory's. */
function borrow({ git, root, repo, env }) {
  git(['init', '-q', '--template='], { cwd: repo, env });
  // Without this, Git reads the caller's own attributes file, which can hide a document from a diff.
  git(['config', 'core.attributesFile', '/dev/null'], { cwd: repo, env });
  mkdirSync(join(repo, '.git/objects/info'), { recursive: true });
  writeFileSync(join(repo, '.git/objects/info/alternates'), git(['rev-parse', '--path-format=absolute', '--git-path', 'objects'], { cwd: root, env }));
}

/**
 * Every row for one pair: `{ predecessor, candidate, ok, rows, notApplicable }`. `ok` is true only when
 * each row is a pass. It throws, and the caller refuses, when the programs here are not the
 * predecessor's or the pair cannot be read. `reviewedForTests` lets a test bring its own small hook with
 * its own digests; the command line cannot give it.
 */
export const runChecks = async asked => (await checkPair(asked)).checked;

/** `{ checked, paths, refused }`: that answer, and what the judge said of the pair. */
async function checkPair({ root, predecessor, candidate, env: outer = process.env, reviewedForTests = REVIEWED, more }) {
  requireOwnCode({ root, predecessor, more });
  const [{ judgePair, objectEnv }, { blobAt, git, treeEntries, writeBlobs }, { checkDocCut }, { checkFleetRoll }] = await Promise.all(
    ['./landing-judge.mjs', './suite-inventory.mjs', './doc-cut-guard.mjs', './fleet-roll-guard.mjs'].map(name => import(name)));
  const { entries, paths, refused } = judgePair({ root, predecessor, candidate });
  const answer = rows => ({ paths, refused, checked: { predecessor, candidate, ok: rows.every(row => row.status === 'pass'), rows,
    notApplicable: [...Object.keys(NEVER).map(check => ({ check, why: 'only other paths select it' })), ...Object.entries(NOT_ASKED).map(([check, why]) => ({ check, why }))] } });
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
    borrow({ git, root, repo, env });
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

/**
 * The gates that a push of this pair to dev must pass, each as `{ project, closure, method, input }` for
 * the candidate, or `{ project, unavailable: <why> }`. It throws where it could miss one.
 *
 * The hook gives the paths of its range to `gate-runner.mjs --changed-file-list`; this asks the same
 * function, and with the paths of every commit between too. More paths never select fewer gates. What
 * selection reads is written out from the predecessor.
 */
async function gatesFor({ root, predecessor, candidate, paths, outer }) {
  requireOwnCode({ root, predecessor, more: READ_WHEN_LOADED });
  const [{ gateChildEnv, projectsForChanges }, { SOURCE_VIEW_PROJECTS, prepareTask, resolveArk, taskEnabled }, { gateKeyMaterial }, inventory, { objectEnv }] = await Promise.all(
    ['./gate-runner.mjs', './gate-task.mjs', './gate-evidence.mjs', './suite-inventory.mjs', './landing-judge.mjs'].map(name => import(name)));
  const { copyClosure, git, moduleStore, packageClosure, treeEntries, updateNoneSubmodules, writeBlobs } = inventory;
  const parent = realpathSync(outer.TMPDIR || tmpdir());
  // Git reads the ceiling below as a list of paths with colons between them.
  if (parent.includes(':')) throw new Error(`which gates are needed cannot be said: the scratch directory has a colon in its path: ${parent}`);
  const scratch = mkdtempSync(join(parent, 'landing-gates-'));
  // Outside a repository brit walks the files it is given. A repository above would show it its own instead.
  const env = { ...checkEnv(objectEnv(), outer), GIT_CEILING_DIRECTORIES: scratch, GATE_RECIPE_SELECT: 'off', GATE_INPUTS: 'off' };
  const spawn = (bin, args, options = {}) => spawnSync(bin, args, { ...options, env: options.env ?? env });
  const isManifest = ({ type, path }) => type === 'blob' && /(^|\/)build-manifest\.json$/.test(path);
  try {
    // A pin's own manifests are part of the build graph, as in a checkout with its submodules.
    const entries = treeEntries(root, predecessor, env);
    const none = updateNoneSubmodules({ root, commit: predecessor, env });
    const pins = entries.filter(entry => entry.type === 'commit' && !none.has(entry.path)).map(({ path, oid }) => {
      const store = moduleStore(root, path, oid, env);
      if (!store) throw new Error(`which gates are needed cannot be said: ${path} at ${oid.slice(0, 12)} is in no object store here; run: git submodule update --init ${path}`);
      return { path, store, manifests: treeEntries(store, oid, env).filter(isManifest) };
    });
    const write = (dest, wanted) => {
      mkdirSync(dest, { recursive: true });
      writeBlobs(root, entries.filter(entry => entry.type === 'blob' && wanted(entry)), dest, env);
      for (const { path, store, manifests } of pins) writeBlobs(store, manifests, join(dest, path), env);
    };
    const tree = join(scratch, 'tree');
    write(tree, isManifest);
    let unsure = null;
    const chosen = projectsForChanges(tree, paths, { env, oracle: 'rakia', spawn, log: () => {}, inputsLog: () => {},
      onOracle: (asked, why) => { unsure = asked ? null : why; } });
    if (unsure !== null) throw new Error(`which gates are needed cannot be said: ${unsure}`);

    /** A repository at the candidate with the files that a key and a Task are made from. Allowed documents change none of them. */
    let made;
    const candidateRepo = () => {
      if (made) return made;
      const repo = join(scratch, 'repo');
      write(repo, entry => isManifest(entry) || /^genesis\/(orchestrator|agentic)\//.test(entry.path));
      borrow({ git, root, repo, env });
      for (const { path, store } of pins) {
        mkdirSync(dirname(join(repo, '.git/modules', path)), { recursive: true });
        symlinkSync(git(['rev-parse', '--path-format=absolute', '--git-common-dir'], { cwd: store, env }).trim(), join(repo, '.git/modules', path));
      }
      const { modules } = JSON.parse(readFileSync(join(repo, inventory.SUITE_LIST), 'utf8'));
      copyClosure(packageClosure(TOP, modules), repo, { root: TOP });
      return made = repo;
    };
    let noRust;
    const pairOf = project => {
      if (project.run.kind === 'attested') return { unavailable: 'an attested pin: its answer is the check of the pinned commit at its own forge, and this gate has no closure' };
      if (project.name === 'eprfs-live-corpus') return { unavailable: 'no method and input: a green of this gate is signed only for a granted carry, and that receipt is bound to its driver and closure' };
      if (!taskEnabled(project, env) || !SOURCE_VIEW_PROJECTS.includes(project.name)) return { unavailable: 'no method and input: this gate does not run as a native source-view Task, and nothing else signs them' };
      const ark = resolveArk({ root: TOP, env: { ...env, ...(outer.ARK_BIN && { ARK_BIN: outer.ARK_BIN }) }, spawn });
      if (ark.why) return { unavailable: ark.why };
      const repo = candidateRepo();
      const childEnv = gateChildEnv(project, env, repo);
      const evidence = gateKeyMaterial(project, { env: childEnv, root: repo, commit: candidate, cargoEnv: JSON.parse(childEnv.GATE_CARGO_ENV || '{}'), spawn });
      if (!evidence.key) return { unavailable: evidence.line };
      if ([null, undefined, '', SAID_NOTHING].includes(JSON.parse(evidence.material).rustc)) noRust = project.name;
      // As gate-runner.mjs asks for what this device's own Task would be keyed on. The same arguments
      // too: landing-checks.test.mjs compares the two lists.
      const cargo = project.run.cargo ?? {};
      const args = [repo, project.name, project.dir, project.run.kind, project.run.recipe, cargo.workspace || '', cargo.targetDir || '', cargo.profile || 'dev',
        Object.hasOwn(cargo, 'rustflags') ? cargo.rustflags : '__inherit__'];
      const task = prepareTask(project, { root: repo, env: { ...env, ARK_BIN: ark.bin }, childEnv: {}, args, evidence, spawn, device: null, write: () => {}, warn: () => {},
        reuse: { mode: null, enabled: false, selfId: null, dirty: false, commit: candidate } });
      const { method, input } = task.derivation ?? {};
      if (task.why || !task.nativeRun || typeof method !== 'string' || typeof input !== 'string') return { unavailable: task.why || 'the prepared Task is not a native source-view Task' };
      return { closure: evidence.key, method, input };
    };
    const gates = chosen.map(project => {
      try { return { project: project.name, ...pairOf(project) }; } catch (error) { return { project: project.name, unavailable: String(error?.message || error).split('\n')[0] }; }
    });
    if (noRust) throw new Error(`the closure of ${noRust} cannot be said: no Rust version here. rustc -vV gave none; it is looked for on PATH, and its toolchains in RUSTUP_HOME or under HOME`);
    return gates;
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

/**
 * The answer in the admission's form: the rows of `runChecks`, those of DEV_ROWS when `ref` is dev, and
 * the gates. When it is asked for the time the forge is `away`, awayRow is the row `forge-tip`, for each ref. It throws where there is no answer.
 */
export async function landingAnswer({ root, predecessor, candidate, ref, away = false, env = process.env, reviewedForTests }) {
  if (!LANDABLE.test(ref ?? '')) throw new Error(`no landing goes to ${ref}: name ${REF} or one name under refs/trial/`);
  const { checked: { rows }, paths, refused } = await checkPair({ root, predecessor, candidate, env, reviewedForTests, more: READ_WHEN_LOADED });
  const mayLand = refused.length === 0;
  const gates = mayLand ? await gatesFor({ root, predecessor, candidate, paths, outer: env }) : [];
  // Last, because naming the gates can take minutes.
  if (mayLand) {
    for (const [check, ask] of Object.entries({ ...(ref === REF && DEV_ROWS), ...(away && { 'forge-tip': awayRow }) })) {
      try { rows.push({ check, ...ask({ root, predecessor, outer: env, ref }) }); } catch (error) { rows.push({ check, ...cannot(String(error?.message || error).split('\n')[0]) }); }
    }
  }
  return { ok: rows.every(row => row.status === 'pass'), answer: { answer: 'landing-checks@1', predecessor, candidate, mayLand, why: refused,
    checks: rows.map(({ check, status, cause }) => ({ name: check, status, detail: cause })), gates } };
}

// By real path: through a linked directory the names differ, and nothing would run, with exit 0.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  let out;
  try {
    const args = process.argv.slice(2);
    const root = resolve(args[0] === '--root' ? args.splice(0, 2)[1] ?? '' : join(HERE, '../..'));
    const ref = args[0] === '--ref' ? args.splice(0, 2)[1] ?? '' : undefined;
    const away = ref !== undefined && args[0] === '--forge-away' && Boolean(args.shift());
    const gates = args[0] === '--gates' && Boolean(args.shift());
    if (args.length !== 2 || (ref !== undefined) !== gates) throw new Error('usage: landing-checks.mjs [--root <repo>] [--ref <full ref> [--forge-away] --gates] <predecessor commit> <candidate commit> (full ids)');
    const asked = { root, predecessor: args[0], candidate: args[1], ref, away };
    const { ok, answer } = gates ? await landingAnswer(asked) : await runChecks(asked).then(answer => ({ ok: answer.ok, answer }));
    out = answer;
    process.exitCode = ok ? 0 : 3;
  } catch (error) {
    out = { ok: false, error: String(error?.message || error).split('\n')[0] };
    process.exitCode = 2;
  }
  process.stdout.write(`${JSON.stringify(out)}\n`);
}
