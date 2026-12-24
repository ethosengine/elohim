#!/usr/bin/env node
// Move one branch of this device to an admitted candidate. (Station F3-ready-off, rule 10.)
//
// In order, and any step that is not a clear yes refuses:
//   1. the branch is a plain one, not dev or main, holds the predecessor, and no worktree has it open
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
// Once `commit` has gone to Git, the answer is one of four:
//   moved          Git said that it is done. This run moved the branch, even when somebody has moved it
//                  on since or it cannot be read; `tip` is what was read afterwards, or null.
//   already-there  Git's word was lost, and the branch is at the candidate. `moved` is null, because this
//                  run or another may have put it there.
//   refused        Git reported a failure, and the branch is still at the predecessor.
//   unknown        anything else, with `moved: null`. The move may have happened, and `why` says what
//                  was seen. A person has to look, for example in the branch's reflog.
// A second run looks only at where the branch is now, and not at what a run before it did. At the
// candidate it answers `already-there` with `moved: false`, and no `why`. At the predecessor it starts afresh, also when somebody took a
// finished landing back. Anywhere else it refuses, although the first run may have moved the branch.
//
// It moves the branch and nothing else. A worktree that has the branch checked out would keep its old
// files, and the next commit there would undo the landing, so such a branch is refused. A checkout takes
// no lock on the branch: one that opens it between the second reading and the move is not seen.
//
// Whose programs run. This compares landing-checks.mjs with the predecessor's bytes before it starts it,
// and that program compares every other one, this file included. epr, git and node are this device's.
// `EPR_BIN` is not passed on: the launcher would run the epr it names. The launcher also keeps a session on
// the release it began with, and the answer does not name its release. So a session that began before a
// release that repairs `admit-update` must be started again before it lands anything.
//
// By hand: node genesis/orchestrator/landing-move.mjs [--root <repo>] --ref <refs/heads/branch>
//   --predecessor <commit> --candidate <commit> --receiver <did> --device <did> --grant <cid>
//   --project <P> --closure <K>
// with full commit ids. `--receiver` is this device, as the caller knows it: an answer that names another
// one is refused, and nothing here works the did out. `--device` signed the green. It and the last three
// are what `admit-update` asks for: it judges one project's green, and only a signed result counts here.
// It prints one JSON object: { state, moved, why?, ref, predecessor, candidate, tip, asked, answer,
// notHeard, gapMs?, openMs? }. Exit 0: `moved` or `already-there`. 3: `refused`. 4: `unknown`. 2: it
// broke, and `error` says how. Nothing calls this by default.
import { spawn, spawnSync } from 'node:child_process';
import { realpathSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as pause } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

// The switch. While these two are refused, no landing on a shared branch goes this way. Taking this line
// out is the steward's act alone. Any case, because on some disks `Dev` and `dev` are one file.
const NOT_YET = /^refs\/heads\/(dev|main)$/i;

const CHECKS = 'genesis/orchestrator/landing-checks.mjs';
const ASK_MS = 15_000;
const PAUSE_MS = 500;
const LEAST_MS = 1000; // No question starts with less time than this.
const OID = /^(?:[0-9a-f]{40}|[0-9a-f]{64})$/;
const QUESTION = ['receiver', 'device', 'grant', 'project', 'closure'];
const head = text => String(text ?? '').split('\n').filter(line => line.trim()).slice(0, 2).join(' | ').slice(0, 400);
const parsed = text => { try { return JSON.parse(text); } catch { return null; } };

/** This process's environment without Git's own variables, which a hook that calls this sets, and without a named epr. */
const cleanEnv = () => ({ ...Object.fromEntries(Object.entries(process.env).filter(([name]) => !name.startsWith('GIT_') && name !== 'EPR_BIN')), GIT_NO_REPLACE_OBJECTS: '1' });

/** One `git update-ref` transaction. If its input ends before `commit`, Git gives it up. */
function openTransaction(root, env) {
  const git = spawn('git', ['update-ref', '-m', 'landing-move', '--no-deref', '--stdin'], { cwd: root, env, timeout: 60_000 });
  let said = '';
  git.stderr.on('data', text => { said += text; });
  git.stdin.on('error', () => {}); // Git ended first; the missing answer shows it.
  const ended = new Promise(done => { git.on('close', (code, signal) => done({ code, signal })).on('error', () => done({})); });
  const lines = createInterface({ input: git.stdout })[Symbol.asyncIterator]();
  return {
    /** Sends the commands and says whether Git answered exactly these lines. */
    async say(commands, answers) {
      git.stdin.write(`${commands.join('\n')}\n`);
      for (const answer of answers) if ((await lines.next()).value !== answer) return false;
      return true;
    },
    /** Closes the input. A Git that was killed has not reported a failure: it said nothing. */
    async end() {
      git.stdin.end();
      const { code, signal } = await ended;
      return { failed: code > 0, said: head(said) || (signal ? `it was ended by ${signal}` : `exit ${code}`) };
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

/** `checksForTests` lets a test name another checks program; the command line cannot give it. */
export async function move({ root, ref, predecessor, candidate, receiver, device, grant, project, closure, checksForTests }) {
  const env = cleanEnv();
  const result = { state: 'refused', moved: false, ref, predecessor, candidate, tip: null, asked: 0, answer: null, notHeard: null };
  const git = (...args) => spawnSync('git', args, { cwd: root, env, encoding: 'utf8' });
  let openIn;
  /** Why the branch is not a direct one at `result.tip`; or nothing. It sets that tip, and `openIn`. */
  const readRef = () => {
    const r = git('for-each-ref', '--format=%(refname)%00%(objectname)%00%(symref)%00%(worktreepath)', ref);
    const [name, tip, target, worktree] = r.stdout?.replace(/\n$/, '').split('\0') ?? [];
    result.tip = null;
    if (r.status !== 0 || name !== ref) return `the branch could not be read, or is not there: ${head(r.stderr) || ref}`;
    result.tip = tip;
    openIn = worktree && `a worktree has the branch checked out: ${worktree}`;
    return target && `the branch is a symbolic ref to ${target}`;
  };
  const refuse = why => ({ ...result, why });
  /** The same after a step that took time: another run may have finished this landing meanwhile. */
  const refuseNow = why => (!readRef() && result.tip === candidate ? { ...result, state: 'already-there' } : refuse(why));

  if (!/^refs\/heads\/[\w.+/-]+$/.test(ref)) return refuse('name one full branch ref');
  if (NOT_YET.test(ref)) return refuse("dev and main are not moved this way yet: switching that on is the steward's act");
  if (![predecessor, candidate].every(id => OID.test(id)) || predecessor === candidate) return refuse('name two different commits by their full ids');
  if (!receiver || receiver === device) return refuse('say which device this is, by its did: it is not the one that signed');
  const unfit = readRef();
  if (!unfit && result.tip === candidate) return { ...result, state: 'already-there' };
  if (unfit || result.tip !== predecessor) return refuse(unfit || 'the branch is not at the predecessor');
  if (openIn) return refuse(openIn);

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
      if (!await change.say(['start', `update ${ref} ${candidate} ${predecessor}`, 'prepare'], ['start: ok', 'prepare: ok'])) {
        return refuseNow(`Git did not lock the branch at the predecessor: ${(await change.end()).said}`);
      }
      // Git has compared the tip, but it lets a symbolic ref through and would put a plain branch in its
      // place, and it does not mind a worktree.
      const changed = readRef() || openIn;
      if (changed) return refuse(changed);
      const opened = performance.now();
      if (deadline - opened < LEAST_MS) return refuse(`no time is left for a question: all of them end within ${ASK_MS / 1000} seconds${said ? `. The last answer: ${said.why}` : ''}`);
      said = ask({ root, env, asked, timeout: Math.floor(deadline - opened) });
      const answered = performance.now();
      Object.assign(result, { asked: result.asked + 1, answer: said.answer, notHeard: said.answer?.notHeard ?? null });
      if (said.yes) {
        if (answered > deadline) return refuse(`the yes came too late: all questions end within ${ASK_MS / 1000} seconds`);
        const done = await change.say(['commit'], ['commit: ok']);
        const now = performance.now();
        const { failed, said: last } = done ? {} : await change.end();
        const unread = readRef();
        if (!done) {
          const why = `Git did not say that the move is done: ${last}`;
          if (!unread && result.tip === candidate) return { ...result, state: 'already-there', moved: null, why };
          if (!unread && result.tip === predecessor && failed) return refuse(why);
          return { ...result, state: 'unknown', moved: null, why: `${why}. The move may have happened: ${unread || `the branch is at ${result.tip} now`}` };
        }
        const ms = from => Math.round((now - from) * 10) / 10;
        return { ...result, state: 'moved', moved: true, gapMs: ms(answered), openMs: ms(opened) };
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
    const names = ['ref', 'predecessor', 'candidate', ...QUESTION];
    const { values } = parseArgs({ options: Object.fromEntries(['root', ...names].map(name => [name, { type: 'string' }])) });
    const absent = names.filter(name => !values[name]);
    if (absent.length) throw new Error(`usage: landing-move.mjs [--root <repo>] ${names.map(name => `--${name} <value>`).join(' ')}; not given: ${absent.join(', ')}`);
    const picked = Object.fromEntries(names.map(name => [name, values[name]]));
    out = await move({ ...picked, root: resolve(values.root ?? join(import.meta.dirname, '../..')) });
    process.exitCode = { refused: 3, unknown: 4 }[out.state] ?? 0;
  } catch (error) {
    out = { state: 'refused', moved: false, error: String(error?.message || error).split('\n')[0] };
    process.exitCode = 2;
  }
  process.stdout.write(`${JSON.stringify(out)}\n`);
}
