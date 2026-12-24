#!/usr/bin/env node
// The push's own checks, for a landing on a receiving device. (Station F3-ready-off, rule 6.)
//
// A push runs checks outside its project gates (.husky/pre-push.bash). A receiver has no push, so
// this runs every one that applies on exactly one predecessor and one candidate, given as full
// commit ids, and answers one row each: `pass`, `refuse`, or `cannot-run` with its cause. Only a list
// of passes admits. Nothing here reads a checkout, a remote-tracking ref or the network. A check that
// asks Git asks a fresh bare repository that borrows the objects and holds no ref, no configuration
// and no attributes of `root`. A check that walks files walks the candidate's tree, written out from
// Git objects into a scratch directory.
//
// The candidate's version of a check never runs. runChecks throws unless the programs beside this
// file are the predecessor's bytes (requireOwnCode), whoever calls it. The scratch tree is walked only
// by programs in the judge list (landing-judge.mjs), and only when the candidate changes nothing on
// that list, so the programs in it are the predecessor's.
//
// CHECKS was written by reading the hook and the preflight it calls. REVIEWED holds the digests of
// the text that was read. Any other text is a `cannot-run` row here, so no pair passes, until a
// person has read the change and brought the table up to date. landing-checks.test.mjs then skips
// with that reason and stays green: an edit to the hook does not hold up an ordinary push.
// `hookSites` names the places it can recognise, to say where to look; it does not find every kind.
//
// By hand: node genesis/orchestrator/landing-checks.mjs [--root <repo>] <predecessor> <candidate>
// prints one JSON object. Exit 0: every row passes. 3: at least one does not. 2: no answer, which is
// a refusal too. Nothing calls this by default.
//
// For the move that will use it (rule 10, not built here): call runChecks for the pair, from a checkout
// of the predecessor, require `ok`, and only then take the locks and ask the final question. This answer says nothing about gates, the
// lane or a stop.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkDocCut } from './doc-cut-guard.mjs';
import { checkFleetRoll } from './fleet-roll-guard.mjs';
import { cargoInputChange } from './gate-preflight.mjs';
import { changedEntries, judgeEntry, objectEnv, pairFrom, requireOwnCode } from './landing-judge.mjs';
import { checkStationHistory } from './station-check-guard.mjs';
import { blobAt, git, linksOutside, treeEntries, writeBlobs } from './suite-inventory.mjs';

const HOOK = '.husky/pre-push.bash';
const PREFLIGHT = 'genesis/orchestrator/gate-preflight.mjs';
const REF = 'refs/heads/dev';
const TIMEOUT_MS = 300_000;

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

/** The answer of a program that walks the candidate's tree. `gap` finds an answer it did not give. */
function answer(result, gap = /ModuleNotFoundError|command not found|No such file or directory/) {
  const { status, error, signal, stdout = '', stderr = '' } = result;
  if (result.blocked) return cannot(result.blocked);
  if (error || status === null) return cannot(`it did not finish: ${error?.message ?? signal}`);
  if (gap.test(stderr)) return cannot(`it gave no full answer: ${tail(stderr)}`);
  return status === 0 ? pass(tail(stdout)) : refuse(tail(stderr) || tail(stdout));
}

const walks = (...argv) => ({ walk }) => answer(walk(argv));
const needs = what => (_, hit) => cannot(`${hit} selects it, and it needs ${what}`);
const SEEDER = "the seeder's installed packages, which no commit holds";
const CARGO = 'cargo and a toolchain, which no commit holds';

/**
 * One entry per check. `sites` are the places in the hook and the preflight it answers for. `run`
 * gives its row. With a `trigger`, the hook's own pattern (the test holds it to the hook's text), a
 * pair that changes no such path passes without running; `pattern` does the same where the push selects
 * by project. `skip` says why it does not apply here.
 */
export const CHECKS = Object.freeze([
  { id: 'judge', sites: ['leg:submodules', 'exit:Attested submodules checked out'],
    // The hook asks whether a moved pin is gated. Here every pin move is a change to the judge.
    run: ({ touched }) => (touched.length ? refuse(touched.map(({ path, why }) => `${path}: ${why}`).join(' | ')) : pass()) },
  { id: 'fast-forward', sites: ['exit:Phase L: land in the CAS window'],
    run: ({ spawnGit, predecessor, candidate }) => {
      const { status } = spawnGit('merge-base', '--is-ancestor', predecessor, candidate);
      if (status === 1) return refuse('the candidate does not descend from the predecessor');
      return status === 0 ? pass() : cannot('the ancestry could not be read');
    } },
  { id: 'dispatch-tags', sites: ['exit:Read-shadow push ledger end'],
    // Before such a tag goes out, a push asks berth whether another session holds the fleet or CI.
    run: ({ spawnGit, predecessor, candidate }) => {
      const r = spawnGit('log', '--no-show-signature', '--format=%B', `${predecessor}..${candidate}`);
      if (r.status !== 0) return cannot('the commit messages could not be read');
      return /\[build:[a-z,-]+\]/i.test(r.stdout)
        ? cannot('a commit carries a [build:] tag, and who holds the fleet and CI is a lease, not part of the pair') : pass();
    } },
  { id: 'fleet-roll', sites: ['leg:fleet-roll', 'preflight:fleetRollRows'],
    // Its `edge-image-key` rows only ever warn, and they read a checkout.
    run: ({ guardEnv, changed, root, spawn }) => fromGuard([].concat(checkFleetRoll({ env: guardEnv, changed, root, spawn }) ?? [])
      .filter(row => row.check !== 'edge-image-key')) },
  { id: 'doc-cut', sites: ['leg:doc-cut', 'preflight:docCutRows'],
    run: ({ guardEnv, root, spawn }) => fromGuard(checkDocCut({ env: guardEnv, root, spawn })) },
  { id: 'station-check', sites: ['leg:station-check', 'preflight:stationCheckRows'],
    run: ({ guardEnv, root, spawn }) => fromGuard(checkStationHistory({ env: guardEnv, root, spawn })) },
  { id: 'rust-style', sites: ['leg:rust-style'], run: rustStyle },
  { id: 'epr-meta-compose', sites: ['leg:epr-meta-compose'],
    run: composeGate },
  { id: 'habit-register', sites: ['leg:habit-register'],
    trigger: String.raw`\.habit\.md$|(^|/)\.epr-meta(/|$)|^genesis/manifests/habits\.yaml$|^\.claude/scripts/habits-project\.py$|^\.claude/scripts/_lib/epr_habits\.py$`,
    run: walks('python3', '.claude/scripts/habits-project.py', '--check') },
  { id: 'ci-ignore-freshness', sites: ['leg:ci-ignore-freshness'], trigger: String.raw`(^|/)\.epr-meta(/|$)|^\.ci-ignore$`,
    run: walks('python3', '.claude/scripts/ci-ignore-projector.py', '--verify') },
  { id: 't2-receipt', sites: ['leg:t2-receipt', 'exit:T2 receipt (mandatory for serving paths on a push to dev or main)'],
    run: ({ walk, changed, candidate, list }) => {
      const row = answer(walk(['bash', 'genesis/orchestrator/scripts/t2-receipt.sh', '--changed', list('changed', changed),
        '--targets', list('targets', [REF]), '--revs', list('revs', [candidate])]));
      // Receipts are device files and notes, so a refusal here says only that the pair holds none.
      return row.status === 'refuse' ? cannot(`a serving path needs a household receipt, which is not part of the pair: ${row.cause}`) : row;
    } },
  { id: 'cargo-deny', sites: ['preflight:checkCargoDeny'], run: cargoInput(/(^|\/)deny\.toml$/) },
  { id: 'cargo-lock', sites: ['preflight:checkCargoLocks'], run: cargoInput(null) },
  { id: 'read-sets', sites: ['preflight:checkReadSets'], pattern: String.raw`\.rs$|build-manifest\.json$`,
    run: needs('the read audit of a selected gate, which walks a checkout') },
  { id: 'package-projections', sites: ['leg:package-projections'],
    trigger: String.raw`^\.epr-meta/elohim/|^\.claude/skills/|^\.claude/agents/|^\.claude/commands/|^\.claude/hooks/|^\.codex/|^\.agents/|^(CLAUDE|AGENTS)\.md$|^elohim/sdk/domains/mishpat/CLAUDE\.md$|^genesis/docs/superpowers/held/CLAUDE\.md$`,
    run: needs('an installed package (ajv), which no commit holds') },
  { id: 'hook-boundary-tests', sites: ['leg:hook-boundary-tests'], trigger: String.raw`^\.claude/hooks/`,
    run: needs("the candidate's own hooks and tests to run") },
  { id: 'agentic-library-harnesses', trigger: String.raw`^\.claude/scripts/`,
    sites: ['leg:agentic-library-harnesses', "exit:agentic-library harnesses (the governance instruments' own tests)"],
    run: needs("the candidate's own library and tests to run") },
  { id: 'elohim-agent-test', sites: ['leg:elohim-agent-test'],
    trigger: String.raw`^elohim/sdk/domains/elohim-agent/|^elohim/sdk/schemas/scripts/test-elohim-agent-manifest\.mjs$`,
    run: needs('installed packages, which no commit holds') },
  { id: 'humans-presences', sites: ['leg:humans-presences'], trigger: 'genesis/data/humans/|genesis/data/presences/', run: needs(SEEDER) },
  { id: 'cid-artifacts', sites: ['leg:cid-artifacts'],
    trigger: '^genesis/docs/content/elohim-protocol/|^genesis/data/lamad/content/', run: needs(SEEDER) },
  { id: 'device-archetypes', sites: ['leg:device-archetypes'], trigger: 'genesis/data/devices/', run: needs(SEEDER) },
  { id: 'deployments-conformance', sites: ['leg:deployments-conformance'],
    trigger: String.raw`genesis/orchestrator/data/deployments\.json|genesis/orchestrator/manifests/humans/|genesis/data/devices/archetype-resource-budgets\.json|genesis/seeder/src/validate-deployments\.ts`,
    run: needs(SEEDER) },
  { id: 'runtime-manifest-pins', sites: ['leg:runtime-manifest-pins'],
    trigger: String.raw`bridges/k8s/|elohim/ark/core/|genesis/orchestrator/data/deployments\.json|genesis/orchestrator/manifests/runtime/|genesis/data/devices/archetype-resource-budgets\.json|scripts/ci/conductor-split-budget\.sh`,
    run: needs(CARGO) },
  { id: 'account-packages', sites: ['leg:account-packages'],
    trigger: String.raw`genesis/data/account-packages/|genesis/data/humans/|genesis/seeder/src/account-package\.ts`, run: needs(SEEDER) },

  { id: 'security-paydown', sites: ['leg:security-paydown'],
    skip: 'advisory at its default (SECURITY_PAYDOWN=warn never refuses), and it reads a ledger only this device holds' },
  { id: 'edge-image-key', sites: [], skip: 'advisory: rows of the fleet-roll check that only warn, read from a checkout' },
  { id: 'station-tick', sites: ['leg:station-tick', 'preflight:stationTickRows'], skip: 'advisory: it never refuses a push' },
  { id: 'brit-advisory', sites: ['leg:brit-advisory'], skip: 'advisory: it never refuses a push' },
  { id: 'input-policy', sites: ['leg:input-policy'], skip: 'a reading for the gates; it decides nothing' },
  { id: 'ci-ignore', sites: ['leg:ci-ignore'], skip: 'a filter that lets a push skip checks; here every check sees every path' },
  { id: 'project-selection', sites: ['leg:project-selection', 'exit:Project Detection (manifest-driven)'],
    skip: 'which gates a candidate needs is asked once, by the admission (rule 7)' },
  { id: 'gates', sites: ['leg:sweettest', 'exit:Carry: collected'], skip: 'project gates: the admission asks for their signed passes (rule 7)' },
  { id: 'gate-prerequisites', skip: 'whether this device could run a gate; a receiver runs none',
    sites: ['leg:preflight', 'leg:resource-check', 'preflight:checkEprBin', 'preflight:checkSubmodules', 'preflight:checkSubmodulePins',
      'preflight:checkTmpdir', 'preflight:checkNodeModules', 'preflight:DIST_CHECKS', 'preflight:checkArk', 'preflight:checkCBaselineOffer',
      'preflight:checkEvidenceRecordable'] },
  { id: 'device-acts', sites: ['leg:epr-landing', 'leg:ark-release'], skip: 'acts of the pushing device after its gates; they never refuse' },
  { id: 'hand-over', sites: ['leg:handover-record', 'exit:Brit advisory (Stage 1a)'], skip: 'only for a push to refs/heads/self/' },
  { id: 'hook-plumbing', skip: 'how the hook starts, stops, holds its leases and reports; it asks nothing about the pair but whether it can be read, which is asked before any row here',
    sites: ['exit:Anchor Git context before gates change directory', 'exit:Device epr: end', 'exit:Gate step reading helper',
      'exit:Berth: integration claims', 'exit:Live run open', 'exit:Rust style range end', 'exit:Fleet roll end', 'exit:Doc cut end',
      'exit:Station check end'] },
]);

/**
 * The text the table above was written from: the whole hook, and the body of the preflight's
 * runPreflight, without blank lines and lines that are only a comment. When one changes, read what
 * changed, give CHECKS a row for any new or wider refusal, and then put the new digest here.
 * What this does not see: a program the hook already calls that starts to refuse for a new reason.
 */
export const REVIEWED = Object.freeze({
  hook: '9212a6cd152aefd6e98108df38ec4d96c97c0b2c0473f5cf08447c537c2e336c',
  preflight: '5f6aadec221046455191598c18ce895447dab073a2558016ea2b61196c592daa',
});

const preflightBody = preflight => /^export function runPreflight\([\s\S]*?^}/m.exec(preflight)?.[0];

/** The digests REVIEWED holds, of these two texts. */
export function reviewedDigests(hook, preflight) {
  const digest = (text, comment) => createHash('sha256')
    .update(String(text).split('\n').filter(line => line.trim() && !comment.test(line)).join('\n')).digest('hex');
  return { hook: digest(hook, /^\s*#/), preflight: digest(preflightBody(preflight), /^\s*\/\//) };
}

/** The places in the two files that this reader recognises as able to turn a push away. */
export function hookSites(hook, preflight) {
  const sites = new Set();
  const legs = /^GATE_READING_LEGS=\$'(.*)'$/m.exec(hook)?.[1];
  const body = preflightBody(preflight);
  if (!legs || !body) throw new Error("the push's own list of checks could not be read");
  for (const leg of legs.split(String.raw`\n`)) sites.add(`leg:${leg.split(String.raw`\t`)[0]}`);
  let section = '(top)';
  for (const line of hook.split('\n')) {
    section = /^# ── (.+?)(?: ─+)?$/.exec(line)?.[1] ?? section;
    if (/^\s*#/.test(line)) continue;
    const named = /\b(?:leg_red|gate_step_reading (?:\d+|"\$\w+")) ([a-z][\w-]*)/.exec(line);
    if (named) sites.add(`leg:${named[1]}`);
    if (/\bexit [1-9]\d*\b|\bphase_l_refuse "|\bexit "?\$/.test(line)) sites.add(`exit:${section}`);
  }
  for (const [, name] of body.matchAll(/timed\(\(\) => (\w+)\(/g)) if (name !== 'check') sites.add(`preflight:${name}`);
  for (const [, name] of body.matchAll(/\.\.\.(\w+)\.flatMap/g)) sites.add(`preflight:${name}`);
  return sites;
}

/** What the table does not answer for, each as one line: a place it does not name, or a text nobody reviewed. */
export function unnamedSites(hook, preflight) {
  const named = new Set(CHECKS.flatMap(check => check.sites));
  const digests = reviewedDigests(hook, preflight);
  return [...[...hookSites(hook, preflight)].filter(site => !named.has(site)),
    ...Object.keys(REVIEWED).filter(name => digests[name] !== REVIEWED[name]).map(name => `unreviewed:${name}`)];
}

/**
 * The compose gate, with its count of the files the native evaluator answered for. For a push this
 * gate passes on its own errors, and on a file that evaluator timed out or crashed on. Here an answer
 * it did not give is no pass, so the count must be every file the pair adds or changes.
 */
function composeGate({ walk, predecessor, candidate, entries }) {
  const result = walk(['python3', '.claude/scripts/epr-meta-git-gate.py', '--count-native', '--range', `${predecessor}..${candidate}`]);
  const row = answer(result, /internal error|native evaluator (?:bootstrapping|\(`epr`\) could not)|ModuleNotFoundError/);
  if (row.status !== 'pass') return row;
  const expected = entries.filter(entry => entry.after).length;
  const count = /^native evaluator answered for (\d+) of (\d+) changed files$/m.exec(result.stdout);
  if (count && Number(count[1]) === expected && Number(count[2]) === expected) return row;
  return cannot(count ? `the native evaluator answered for ${count[1]} of ${count[2]} files, and the pair adds or changes ${expected}`
    : 'it did not say how many files the native evaluator answered for');
}

/** The hook's own question, asked with the predecessor's hook text: does the range change a style input? */
function rustStyle({ hook, predecessor, candidate, root, spawn }) {
  const block = /^# ── Rust style: which[\s\S]*?^# ── Rust style range end/m.exec(hook)?.[0];
  if (!block) return cannot("the predecessor's hook holds no style range question");
  const ask = 'if rust_style_range_untouched "$1" "$2"; then echo untouched; else echo "touched: $RUST_STYLE_TOUCHED"; fi';
  const r = spawn('bash', ['-c', `${block}\n${ask}`, 'rust-style', predecessor, candidate], { cwd: root, encoding: 'utf8' });
  if (r.status === 0 && r.stdout === 'untouched\n') return pass('the range changes no input of the style check');
  return cannot(`${tail(r.stdout) || 'the range could not be read'}; the style checker needs ${CARGO}`);
}

function cargoInput(extra) {
  return ({ changed, root, predecessor }) => {
    const hit = cargoInputChange(changed, { root, extra, read: () => blobAt(root, predecessor, '.gitmodules', objectEnv()) });
    return hit ? cannot(`${hit} selects it, and it needs ${CARGO}`) : pass('no changed path selects it');
  };
}

/** A fresh repository that borrows the objects of `root`, and nothing else: no ref, configuration or attributes. */
function borrowingRepo({ root, dest, bare, env }) {
  mkdirSync(dest);
  git(['init', '-q', '--template=', ...(bare ? ['--bare'] : [])], { cwd: dest, env });
  // Without this, Git reads the caller's own attributes file, which can hide a document from a diff.
  git(['config', 'core.attributesFile', '/dev/null'], { cwd: dest, env });
  const objects = git(['rev-parse', '--path-format=absolute', '--git-path', 'objects'], { cwd: root, env }).trim();
  const info = join(dest, bare ? 'objects/info' : '.git/objects/info');
  mkdirSync(info, { recursive: true });
  writeFileSync(join(info, 'alternates'), `${objects}\n`);
  return dest;
}

/** The candidate's whole tree in such a repository, with the candidate as its HEAD. */
function writeTree({ root, candidate, dest, env }) {
  borrowingRepo({ root, dest, bare: false, env });
  git(['update-ref', '--no-deref', 'HEAD', candidate], { cwd: dest, env });
  git(['read-tree', candidate], { cwd: dest, env });
  const entries = treeEntries(root, candidate, env);
  const unsafe = entries.find(({ path }) => path.split('/').some(part => ['', '.', '..', '.git'].includes(part.toLowerCase())));
  if (unsafe) throw new Error(`the candidate holds an unsafe path: ${unsafe.path}`);
  // Files first, so no write follows a link.
  for (const link of [false, true]) {
    const part = entries.filter(entry => entry.type === 'blob' && (entry.mode === '120000') === link);
    for (let at = 0; at < part.length; at += 512) writeBlobs(root, part.slice(at, at + 512), dest, env);
  }
  for (const { path } of entries.filter(entry => entry.type === 'commit')) mkdirSync(join(dest, path), { recursive: true });
}

/** What a check may see of this process: where programs and the device's stores are, and no switch. */
function checkEnv(outer) {
  const base = objectEnv();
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
 * Every row for one pair: `{ predecessor, candidate, ok, rows, notApplicable }`. `ok` is true only
 * when each row is a pass. It throws, and the caller refuses, when the programs here are not the
 * predecessor's or the pair cannot be read.
 */
export function runChecks({ root, predecessor, candidate, env: outer = process.env }) {
  requireOwnCode({ root, predecessor });
  const entries = changedEntries({ root, predecessor, candidate });
  const changed = entries.map(entry => entry.path);
  const touched = entries.map(entry => ({ path: entry.path, why: judgeEntry(entry) })).filter(entry => entry.why);
  const hook = blobAt(root, predecessor, HOOK, objectEnv());
  const unnamed = unnamedSites(hook, blobAt(root, predecessor, PREFLIGHT, objectEnv()));
  const env = checkEnv(outer);
  const spawn = (bin, args, options = {}) => spawnSync(bin, args, { timeout: TIMEOUT_MS, maxBuffer: 256 * 1024 * 1024, ...options, env });
  const scratch = mkdtempSync(join(outer.TMPDIR || tmpdir(), 'landing-checks-'));
  const tree = join(scratch, 'tree');
  let written = false;
  const walk = argv => {
    if (touched.length) return { blocked: 'the candidate changes the judge, so its tree could bring its own version of this check' };
    if (!written) {
      writeTree({ root, candidate, dest: tree, env });
      if (linksOutside(tree).length) return { blocked: 'the candidate holds a link that leads outside its tree' };
      written = true;
    }
    return spawn(argv[0], argv.slice(1), { cwd: tree, encoding: 'utf8' });
  };
  const context = {
    root: join(scratch, 'pair.git'), predecessor, candidate, entries, changed, touched, hook, spawn, walk,
    list: (name, lines) => { const file = join(scratch, name); writeFileSync(file, `${lines.join('\n')}\n`); return file; },
    spawnGit: (...args) => spawn('git', args, { cwd: context.root, encoding: 'utf8' }),
    guardEnv: { ...env, GATE_PUSH_REFS: `${REF} ${candidate} ${predecessor}`, GATE_PUSH_TARGETS: REF },
  };
  const rowOf = check => {
    const pattern = check.trigger ?? check.pattern;
    const hit = pattern && changed.find(path => new RegExp(pattern).test(path));
    if (pattern && !hit) return pass('no changed path selects it');
    try { return check.run(context, hit); } catch (error) { return cannot(String(error?.message || error).split('\n')[0]); }
  };
  try {
    borrowingRepo({ root, dest: context.root, bare: true, env });
    const rows = [
      ...unnamed.map(site => ({ check: site, ...cannot("the predecessor's push holds a check, or a text, that this list was not written from") })),
      ...CHECKS.filter(check => !check.skip).map(check => ({ check: check.id, ...rowOf(check) })),
    ];
    return { predecessor, candidate, ok: rows.every(row => row.status === 'pass'), rows,
      notApplicable: CHECKS.filter(check => check.skip).map(({ id, skip }) => ({ check: id, why: skip })) };
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  let out;
  try {
    const pair = pairFrom(process.argv.slice(2), 'landing-checks.mjs');
    out = runChecks(pair);
    process.exitCode = out.ok ? 0 : 3;
  } catch (error) {
    out = { ok: false, error: String(error?.message || error).split('\n')[0] };
    process.exitCode = 2;
  }
  process.stdout.write(`${JSON.stringify(out)}\n`);
}
