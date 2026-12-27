#!/usr/bin/env node
// Move one branch of this device to an admitted candidate. (Station F3-ready-off, rule 10.)
//
// In order, and any step that is not a clear yes refuses:
//   1. the branch is a plain one, or one name under refs/trial/; it is not main, and it is dev only
//      in the ref part alone (below); it holds the
//      predecessor, and no worktree has it open. Both ids are commits that are here
//   2. the push's own checks pass for the pair (landing-checks.mjs, started as a new process)
//   3. Git takes the lock on the branch, in one ref transaction from predecessor to candidate
//   4. under that lock the branch is read again: it is still a direct one that no worktree has open
//   5. under that lock `epr flow carry admit-update` is asked whether the candidate may move it now
//   6. the transaction commits, and the branch is read back
// The question is put under the lock because epr reads only its own records and needs no ref lock. So
// no Git process can move the branch between the answer and the move; Git's own check refuses a move
// made before. A writer that goes round Git's lock is not seen.
//
// What an answer cannot know. A stop, void or red that reaches this device after epr has read its
// records does not stop this one move. `gapMs` is the time from epr's answer to Git's word that the
// move is done. `openMs` starts when epr was started, so it covers all that epr could have missed.
//
// Only the answer `halt-view-unknown` is asked again, because the view is incomplete while a new head
// is folded. The lock is let go for the pause. All questions together end within 15 seconds, by a clock
// that nobody can set. It is read before each question and again before the commit: a yes that comes
// later moves nothing. That clock stands still while the device sleeps, so each question is also timed by
// the wall clock. `gapMs` and `openMs` do not count sleep: below those 15 seconds, or in the instant
// after the answer, a sleep is not seen.
//
// An interrupt before the commit moves nothing: Git sees its input close, and drops its lock. If Git
// itself is killed outright, its lock file stays and every later run refuses and names it; nothing here
// removes it.
//
// Once `commit` has gone to Git, the answer is one of three, and never `refused`:
//   moved          Git said that it is done. This run moved the branch, even when somebody has moved it
//                  on since or it cannot be read; `tip` is what was read afterwards, or null.
//   already-there  Git's word was lost, and the branch is at the candidate. `moved` is null, because this
//                  run or another may have put it there.
//   unknown        anything else, with `moved: null`. The move may have happened, also when Git reported a
//                  failure and the branch is at the predecessor: Git can fail after it moved the branch, and
//                  somebody else can take it back. `why` says what was seen. A person has to look, for
//                  example in the branch's reflog.
// A second run looks only at where the branch is now, and not at what a run before it did. At the
// candidate it answers `already-there` with `moved: false`, and no `why`. At the predecessor it starts afresh, also when somebody took a
// finished landing back. Anywhere else it refuses, although the first run may have moved the branch.
//
// It moves the branch and nothing else. A worktree that has the branch checked out would keep its old
// files, and the next commit there would undo the landing, so such a branch is refused. A checkout takes
// no lock on the branch: one that opens it between the second reading and the move is not seen. Nor is a
// worktree in the middle of a bisect or a rebase of the branch, because its HEAD names a commit then.
// A branch that `dev` or `main`, in any letter case, is a link to is refused too, because the shared branch
// would move with it. Git's lock is on this branch and not on such a link, so a link that is made after the
// second reading is not seen.
//
// Whose programs run. This compares landing-checks.mjs with the predecessor's bytes before it starts it,
// and that program compares every other one, this file included. epr, git and node are this device's.
// `EPR_BIN` is not passed on: the launcher would run the epr it names. The launcher also keeps a session on
// the release it began with, and the answer does not name its release. So a session that began before a
// release that repairs `admit-update` must be started again before it lands anything.
//
// By hand: node genesis/orchestrator/landing-move.mjs [--root <repo>] --ref <refs/heads/branch or refs/trial/name>
//   --predecessor <commit> --candidate <commit> --receiver <did> --device <did> --grant <cid>
//   --project <P> --closure <K>
// with full commit ids. `--receiver` is this device, as the caller knows it: an answer that names another
// one is refused, and nothing here works the did out. `--device` signed the green. It and the last three
// are what `admit-update` asks for: it judges one project's green, and only a signed result counts here.
// It prints one JSON object: { state, moved, why?, ref, predecessor, candidate, tip, asked, answer,
// notHeard, gapMs?, openMs? }. Exit 0: `moved` or `already-there`. 3: `refused`. 4: `unknown`. 2: it
// broke, and `error` says how. Nothing calls this by default.
//
// The ref part alone: landing-move.mjs --ref-only [--root <repo>] --ref <ref> --predecessor <commit>
//   --candidate <commit>
// It does steps 1, 3, 4 and 6 with the same code, and the same answers without `asked`, `answer` and
// `notHeard`. It asks nobody whether the candidate may land: its caller has done that, and holds the
// exclusive lock of the flow log meanwhile. An epr or a check started here could wait for the lock that
// the caller holds. So this starts Git and nothing else, and that Git runs no hook and fetches nothing.
// Only this form moves refs/heads/dev, for `epr flow landing move`: that asks for the grant, the offer, the
// checks, the gates, the stops and the policy's `berth.landing.mode` before it starts this. The full form asks
// `admit-update`, which is not enough for dev, so there dev stays refused. main is refused in both.
// It asks for the version first, before any question about a commit: a Git before 2.45 cannot be told to
// fetch nothing, so it is refused, also when the branch is at the candidate already. Hooks in a directory are
// switched off. A reference-transaction hook that Git's configuration names cannot be, so with one there
// nothing is moved; one that is configured after that look is not seen. The full form does run the hooks, and
// takes any Git.
// A normal stop (SIGTERM), Ctrl-C (SIGINT) and a terminal that goes away (SIGHUP) are all one: each moves
// nothing when this process has taken it before its last look, right before the commit is sent. One that comes in that last instant, or later, changes nothing. In every case
// this ends only after its Git has ended, so whoever waited for it finds no lock file, and no move that
// is still on its way. The answer is printed as ever and says whether the ref moved. The Git that moves it runs
// in a session of its own, because a terminal gives Ctrl-C to every process of its group. Do not kill it outright: what Git does then is seen by nobody.
// A stop in the first moments, before Node runs this file, ends it with no answer and no exit code. No Git
// was started then, but the caller cannot tell. So no answer always means `unknown`: look at the branch.
import { spawn, spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { isAbsolute, join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { setImmediate as turn, setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

// The shared branches. Which form may move which of them is the steward's act alone. Any case, because on
// some disks `Dev` and `dev` are one file.
// The links to a branch are looked for with it too, and that look has to stay. It takes two spellings of a
// name for one branch everywhere, so where they are two, a link from dev to the other one refuses as well.
const SHARED = /^refs\/heads\/(dev|main)$/i;
/** The one shared branch that is moved, in this spelling only, and by the ref part alone. */
const LANDED = 'refs/heads/dev';
/** A branch, or one plain name under refs/trial/, where a landing is tried. */
const REF = /^refs\/(?:heads\/[\w.+/-]+|trial\/\w[\w.+-]*)$/;

const CHECKS = 'genesis/orchestrator/landing-checks.mjs';
const ASK_MS = 15_000;
const PAUSE_MS = 500;
const LEAST_MS = 1000; // No question starts with less time than this.
const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const QUESTION = ['receiver', 'device', 'grant', 'project', 'closure'];
const head = text => String(text ?? '').split('\n').filter(line => line.trim()).slice(0, 2).join(' | ').slice(0, 400);
const parsed = text => { try { return JSON.parse(text); } catch { return null; } };

/**
 * This process's environment without Git's own variables, which a hook that calls this sets, and without a named epr.
 * A relative entry of PATH is dropped, because it would name a directory of the repository. An empty PATH would name it too.
 */
const cleanEnv = () => ({ ...Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith('GIT_') && name !== 'EPR_BIN')),
  PATH: String(process.env.PATH ?? '').split(':').filter(isAbsolute).join(':') || '/dev/null', GIT_NO_REPLACE_OBJECTS: '1' });

/**
 * One `git update-ref` transaction. If its input ends before `commit`, Git gives it up. `settings` come before the
 * command. With `detached`, a stop that a terminal gives to this whole process group does not reach that Git.
 */
function openTransaction(root, env, settings = [], detached = false) {
  const git = spawn('git', [...settings, 'update-ref', '-m', 'landing-move', '--no-deref', '--stdin'], { cwd: root, env, timeout: 60_000, detached });
  let said = '';
  git.stderr.on('data', text => { said += text; });
  git.stdin.on('error', () => {}); // Git ended first; the missing answer shows it.
  const ended = new Promise(done => { git.on('close', (code, signal) => done({ code, signal })).on('error', () => done({})); });
  const lines = createInterface({ input: git.stdout })[Symbol.asyncIterator]();
  return {
    /** Sends the commands and says whether Git answered exactly these lines. */
    async say(commands, answers) {
      git.stdin.write(`${commands.join('\n')}\n`);
      try {
        for (const answer of answers) if ((await lines.next()).value !== answer) return false;
        return true;
      } catch {
        return false; // The pipe broke. Git's word is lost, and what it did is not known.
      }
    },
    /** Closes the input, waits for Git, and returns its last words. */
    async end() {
      git.stdin.end();
      const { code, signal } = await ended;
      return head(said) || (signal ? `it was ended by ${signal}` : `exit ${code}`);
    },
  };
}

/** One question to epr: `{ yes, again, why, answer }`. */
function ask({ root, env, asked, timeout }) {
  const started = Date.now();
  const r = spawnSync('epr', ['flow', 'carry', 'admit-update', '--device', asked.signer, '--grant', asked.grant, '--project', asked.project,
    '--closure', asked.closure, '--commit', asked.commit, '--ref', asked.ref, '--root', root, '--json'],
  { cwd: root, env, encoding: 'utf8', timeout, killSignal: 'SIGKILL', maxBuffer: 16 * 1024 * 1024, stdio: ['ignore', 'pipe', 'pipe'] });
  const ended = Date.now();
  const answer = parsed(r.stdout);
  const no = (why, again = false) => ({ yes: false, again, why, answer });
  if (r.error || r.status === null) return no(`epr gave no answer: ${r.error?.message ?? r.signal}`);
  if (![0, 1].includes(r.status) || !answer) return no(`epr gave no answer: exit ${r.status}: ${head(r.stderr)}`);
  const other = Object.keys(asked).filter(name => answer[name] !== asked[name]);
  if (other.length) return no(`epr's answer is not for this question: ${other.join(', ')}`);
  if (r.status === 1 && answer.admit === false) {
    return no(`epr refused: ${answer.reason}: ${[].concat(answer.checks ?? []).join('; ')}`, answer.reason === 'halt-view-unknown');
  }
  const asOf = typeof answer.asOf === 'string' ? Date.parse(answer.asOf) : NaN;
  const wanting = Object.entries({
    'exit status': r.status === 0,
    admit: answer.admit === true,
    reason: answer.reason === 'admitted',
    checks: Array.isArray(answer.checks) && answer.checks.length === 0,
    halts: answer.halts === 'clear',
    basis: answer.basis === 'computed', // `channel` is no more than the signer's own statement.
    asOf: asOf >= started && asOf <= ended,
  }).filter(([, good]) => !good).map(([name]) => name);
  if (wanting.length) return no(`epr's answer is not a clear yes: ${wanting.join(', ')}`);
  // The clock of the limit stands still while the device sleeps; this one does not.
  if (ended - started > ASK_MS) return no(`the yes came too late: by the wall clock the question took more than ${ASK_MS / 1000} seconds`);
  return { yes: true, answer };
}

const runGit = (root, env, ...args) => spawnSync('git', args, { cwd: root, env, encoding: 'utf8' });

/** Why this Git could fetch in the ref part; or nothing. */
function oldGit(root, env) {
  const { stdout: version } = runGit(root, env, 'version');
  const [, major, minor] = /^git version (\d+)\.(\d+)(?![^.\s])/.exec(version) ?? [];
  if (!(major > 2 || (major === '2' && minor >= 45))) return `Git 2.45 or later is needed, and this one says: ${head(version) || 'nothing'}`;
}

/** Why Git's configuration could run a hook in the ref part; or nothing. */
function namedHook(root, env) {
  const events = runGit(root, env, 'config', '-z', '--get-regexp', String.raw`^hook\..*\.event$`);
  if (events.status === 1) return; // Git's word for none.
  if (events.status !== 0) return `Git's configuration could not be read: ${head(events.stderr)}`;
  const named = events.stdout.split('\0').find(entry => entry.endsWith('\nreference-transaction'));
  return named && `Git's configuration names a hook that would run in the move: ${named.split('\n')[0]}`;
}

/** The part of a move that both forms share. It starts Git and nothing else, and it fills in `result`. `alone`: the ref part alone. */
function refMove({ root, env, result, alone = false }) {
  const { ref, predecessor, candidate } = result;
  /** Why the branch may not be moved from where `readRef` found it; or nothing. */
  let openIn;
  /** The same for a name under refs/trial/: Git's %(worktreepath) is empty for a ref that is not under refs/heads/. */
  const trialOpenIn = () => {
    const r = runGit(root, env, 'worktree', 'list', '--porcelain', '-z');
    if (r.status !== 0) return `the worktrees could not be read: ${head(r.stderr)}`;
    const open = r.stdout.split('\0\0').map(entry => entry.split('\0')).find(entry => entry.includes(`branch ${ref}`));
    return open && `a worktree has the branch checked out: ${open[0].slice('worktree '.length)}`;
  };
  /** Why the branch is not a direct one at `result.tip`; or nothing. It sets that tip, and `openIn`. */
  const readRef = () => {
    const r = runGit(root, env, 'for-each-ref', '--format=%(refname)%00%(objectname)%00%(symref)%00%(worktreepath)', ref, 'refs/heads/*');
    const refs = r.stdout?.split('\n').map(line => line.split('\0')) ?? [];
    const [name, tip, target, worktree] = refs.find(([name]) => name === ref) ?? [];
    const shared = refs.find(([name, , target]) => target?.toLowerCase() === ref.toLowerCase() && SHARED.test(name))?.[0];
    result.tip = null;
    if (r.status !== 0 || !name) return `the branch could not be read, or is not there: ${head(r.stderr) || ref}`;
    result.tip = tip;
    openIn = () => {
      if (shared) return `${shared} is a link to this branch and would move with it`;
      if (worktree) return `a worktree has the branch checked out: ${worktree}`;
      if (!ref.startsWith('refs/heads/')) return trialOpenIn();
    };
    return target && `the branch is a symbolic ref to ${target}`;
  };
  const refuse = why => ({ ...result, why });
  /** The same after a step that took time: another run may have finished this landing meanwhile. */
  const refuseNow = why => (!readRef() && result.tip === candidate ? { ...result, state: 'already-there' } : refuse(why));
  return {
    refuse,
    refuseNow,
    /** The refusal when this ref or this pair may not be moved at all; or nothing. */
    named() {
      if (!REF.test(ref)) return refuse('name one full branch ref');
      if (SHARED.test(ref) && !(alone && ref === LANDED)) return refuse(`${ref} is not moved this way: only refs/heads/dev is, and only by a landing (--ref-only). More than that is the steward's act`);
      if (![predecessor, candidate].every(id => OID.test(id)) || predecessor === candidate) return refuse('name two different commits by their full ids');
    },
    /** The answer when there is nothing to move, or no way to; or nothing. */
    ready() {
      const unfit = readRef();
      if (unfit) return refuse(unfit);
      // Zeroes would delete the branch, and under refs/trial/ Git takes any object. A tag's commit has another id.
      const commits = runGit(root, env, 'rev-parse', `${predecessor}^{commit}`, `${candidate}^{commit}`);
      if (commits.stdout !== `${predecessor}\n${candidate}\n`) return refuse('the predecessor and the candidate must both be commits that are in this repository');
      if (result.tip === candidate) return { ...result, state: 'already-there' };
      if (result.tip !== predecessor) return refuse('the branch is not at the predecessor');
      const open = openIn();
      if (open) return refuse(open);
    },
    /** Git takes its lock in `change`, and the branch is read again under it. The answer when that fails; or nothing. */
    async lock(change) {
      if (!await change.say(['start', `update ${ref} ${candidate} ${predecessor}`, 'prepare'], ['start: ok', 'prepare: ok'])) {
        return refuseNow(`Git did not lock the branch at the predecessor: ${await change.end()}`);
      }
      // Git has compared the tip, but it lets a symbolic ref through and would put a plain branch in its
      // place, and it does not mind a worktree.
      const changed = readRef() || openIn();
      if (changed) return refuse(changed);
    },
    /** Commits `change` and says what is known afterwards. `atOnce` is asked as soon as Git has said that it is done. */
    async commit(change, atOnce = () => ({})) {
      const done = await change.say(['commit'], ['commit: ok']);
      const more = done && atOnce();
      const last = done || await change.end();
      const unread = readRef();
      if (done) return { ...result, state: 'moved', moved: true, ...more };
      const why = `Git did not say that the move is done: ${last}`;
      if (!unread && result.tip === candidate) return { ...result, state: 'already-there', moved: null, why };
      return { ...result, state: 'unknown', moved: null, why: `${why}. The move may have happened: ${unread || `the branch is at ${result.tip} now`}` };
    },
  };
}

/** The ref part alone. `stop` is an AbortSignal: once it is given, nothing is committed any more. */
export async function moveRef({ root, ref, predecessor, candidate, stop }) {
  const env = { ...cleanEnv(), GIT_NO_LAZY_FETCH: '1' };
  const branch = refMove({ root, env, alone: true, result: { state: 'refused', moved: false, ref, predecessor, candidate, tip: null } });
  const misnamed = branch.named();
  if (misnamed) return misnamed;
  // Before the first question about a commit: an older Git would fetch one that is missing.
  const old = oldGit(root, env);
  if (old) return branch.refuse(old);
  const early = branch.ready();
  if (early) return early;
  const hook = namedHook(root, env);
  if (hook) return branch.refuseNow(hook);
  // A hook could wait for the lock that the caller holds, and nothing here could end that.
  const change = openTransaction(root, env, ['-c', 'core.hooksPath=/dev/null'], true);
  try {
    const no = await branch.lock(change);
    if (no) return no;
    // A stop that came while a Git was waited for has not been seen yet. Node sees it between two of these.
    await turn();
    await turn();
    if (stop?.aborted) return branch.refuse('it was stopped before the commit');
    return await branch.commit(change);
  } finally {
    await change.end();
  }
}

/** `checksForTests` lets a test name another checks program; the command line cannot give it. */
export async function move({ root, ref, predecessor, candidate, receiver, device, grant, project, closure, checksForTests }) {
  const env = cleanEnv();
  const result = { state: 'refused', moved: false, ref, predecessor, candidate, tip: null, asked: 0, answer: null, notHeard: null };
  const git = (...args) => runGit(root, env, ...args);
  const branch = refMove({ root, env, result });
  const { refuse, refuseNow } = branch;

  const misnamed = branch.named();
  if (misnamed) return misnamed;
  if (!receiver || receiver === device) return refuse('say which device this is, by its did: it is not the one that signed');
  const early = branch.ready();
  if (early) return early;

  const own = join(import.meta.dirname, 'landing-checks.mjs');
  const [here, held] = [git('hash-object', '--no-filters', own), git('rev-parse', '--verify', `${predecessor}:${CHECKS}`)];
  if (here.status !== 0 || held.status !== 0 || here.stdout !== held.stdout) return refuse("landing-checks.mjs here is not the predecessor's: run this from a checkout of the predecessor");
  const checked = spawnSync(process.execPath, [checksForTests ?? own, '--root', root, predecessor, candidate],
    { cwd: root, env, encoding: 'utf8', timeout: 1_800_000, maxBuffer: 64 * 1024 * 1024 });
  const checks = parsed(checked.stdout);
  const every = [].concat(checks?.rows ?? []);
  const rows = every.filter(row => row?.status !== 'pass').map(row => `${row?.check}: ${row?.cause}`);
  if (checked.status !== 0 || checks?.ok !== true || !every.length || rows.length || checks.predecessor !== predecessor || checks.candidate !== candidate) {
    return refuseNow(`the push's own checks did not pass: ${rows.join(' | ') || checks?.error || head(checked.stderr) || `exit ${checked.status ?? checked.signal}`}`);
  }

  const asked = { receiver, signer: device, grant, project, closure, commit: candidate, ref };
  const deadline = performance.now() + ASK_MS;
  let said;
  for (;;) {
    const change = openTransaction(root, env);
    try {
      const no = await branch.lock(change);
      if (no) return no;
      const opened = performance.now();
      if (deadline - opened < LEAST_MS) return refuse(`no time is left for a question: all of them end within ${ASK_MS / 1000} seconds${said ? `. The last answer: ${said.why}` : ''}`);
      said = ask({ root, env, asked, timeout: Math.floor(deadline - opened) });
      const answered = performance.now();
      Object.assign(result, { asked: result.asked + 1, answer: said.answer, notHeard: said.answer?.notHeard ?? null });
      if (said.yes) {
        if (answered > deadline) return refuse(`the yes came too late: all questions end within ${ASK_MS / 1000} seconds`);
        return await branch.commit(change, () => {
          const now = performance.now();
          const ms = from => Math.round((now - from) * 10) / 10;
          return { gapMs: ms(answered), openMs: ms(opened) };
        });
      }
      if (!said.again || answered + PAUSE_MS + LEAST_MS > deadline) return refuse(said.why);
    } finally {
      await change.end();
    }
    await pause(PAUSE_MS);
  }
}

// By real path: through a linked directory the names differ, and nothing would run, with exit 0.
if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  let out;
  try {
    const alone = process.argv.includes('--ref-only');
    const names = ['ref', 'predecessor', 'candidate', ...(alone ? [] : QUESTION)];
    const { values } = parseArgs({ options: { ...Object.fromEntries(['root', ...names].map(name => [name, { type: 'string' }])), ...(alone && { 'ref-only': { type: 'boolean' } }) } });
    const absent = names.filter(name => !values[name]);
    if (absent.length) throw new Error(`usage: landing-move.mjs ${alone ? '--ref-only ' : ''}[--root <repo>] ${names.map(name => `--${name} <value>`).join(' ')}; not given: ${absent.join(', ')}`);
    const picked = { ...Object.fromEntries(names.map(name => [name, values[name]])), root: resolve(values.root ?? join(import.meta.dirname, '../..')) };
    const stopped = new AbortController();
    // Every one is taken, or a second would end this before its Git.
    if (alone) for (const signal of ['SIGTERM', 'SIGINT', 'SIGHUP']) process.on(signal, () => stopped.abort());
    out = await (alone ? moveRef({ ...picked, stop: stopped.signal }) : move(picked));
    process.exitCode = { refused: 3, unknown: 4 }[out.state] ?? 0;
  } catch (error) {
    out = { state: 'refused', moved: false, error: String(error?.message || error).split('\n')[0] };
    process.exitCode = 2;
  }
  process.stdout.write(`${JSON.stringify(out)}\n`);
}
