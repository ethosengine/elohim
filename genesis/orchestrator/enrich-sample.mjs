#!/usr/bin/env node
// Detached, decision-free sampling of one reused gate verdict.

import {
  closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, readdirSync, readlinkSync, rmSync, statSync, writeFileSync, writeSync,
} from 'node:fs';
import { spawnSync } from 'node:child_process';
import { basename, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { readStat, snapshot } from './gate-stop.mjs';
import { pinOf, pinSource, siblingCheckouts, submoduleCommand } from './submodule-source.mjs';

const SAMPLE_PREFIX = 'enrich-sample-';
const DEFAULT_DEADLINE_SECONDS = 3600;
// Every sample builds in this one cargo pool family. A detached worktree would otherwise name a
// fresh family after its own directory, and each sample would leave a cold slot behind.
export const SAMPLE_POOL_FAMILY = 'enrich-sample';
// The sampled gate runs at the lowest CPU priority, so a push that starts beside it is not slowed
// by it more than the scheduler must.
export const SAMPLE_NICE = ['nice', '-n', '19'];
/** Each command that takes the sample away again has this long, whatever the run has left of the deadline. */
const CLEANUP_MS = 60_000;
const STOP_WAIT_MS = 10_000;

function oneLine(value, flag) {
  const text = String(value ?? '').trim();
  if (!text || /[\r\n]/.test(text)) throw new Error(`${flag} needs nonempty one-line text`);
  return text;
}

export function parseArgs(argv) {
  const values = {};
  for (let index = 0; index < argv.length; index += 2) {
    const flag = argv[index];
    if (!['--project', '--commit', '--closure', '--from-device', '--verdict-commit', '--root'].includes(flag)) {
      throw new Error(`unknown argument ${flag || '(empty)'}`);
    }
    if (index + 1 >= argv.length) throw new Error(`${flag} needs a value`);
    values[flag.slice(2).replaceAll('-', '_')] = oneLine(argv[index + 1], flag);
  }
  for (const flag of ['project', 'commit', 'closure', 'root']) {
    if (!values[flag]) throw new Error(`--${flag} is required`);
  }
  return values;
}

function safePart(value) {
  return value.replace(/[^A-Za-z0-9._-]+/g, '-').replace(/^-+|-+$/g, '') || 'sample';
}

function secondsText(milliseconds) {
  const seconds = Math.max(0, milliseconds / 1000);
  return Number.isInteger(seconds) ? String(seconds) : String(Number(seconds.toFixed(3)));
}

function statusOf(result) {
  return result?.status ?? result?.signal ?? result?.error?.message ?? 'not-started';
}

function deadlineMilliseconds(env) {
  const raw = String(env.GATE_ENRICH_SAMPLE_TIMEOUT_SECONDS ?? '').trim();
  const seconds = raw ? Number(raw) : DEFAULT_DEADLINE_SECONDS;
  return Number.isFinite(seconds) && seconds > 0 ? Math.ceil(seconds * 1000) : DEFAULT_DEADLINE_SECONDS * 1000;
}

function timedOut(result) {
  return result?.timedOut === true || result?.error?.code === 'ETIMEDOUT';
}

class SampleDeadline extends Error {
  constructor() {
    super('timeout');
    this.name = 'SampleDeadline';
  }
}

class SampleNotComparable extends Error {
  constructor(message) {
    super(message);
    this.name = 'SampleNotComparable';
  }
}

/** The living processes whose environment holds `mark`, and all that descend from one. */
function processesOf(mark) {
  const table = snapshot(), found = new Set();
  for (const pid of table.keys()) {
    try { if (readFileSync(`/proc/${pid}/environ`).includes(mark)) found.add(pid); } catch { /* gone, or not ours to read */ }
  }
  for (let grew = true; grew;) {
    grew = false;
    for (const { pid, ppid } of table.values()) if (!found.has(pid) && found.has(ppid)) { found.add(pid); grew = true; }
  }
  return [...found].map(pid => table.get(pid)).filter(({ state }) => state !== 'Z' && state !== 'X');
}

/**
 * Ends what a killed command of the sampler has left, and returns the pids that stayed. A gate's recipe leads a
 * session of its own (gate-tap.mjs), so neither the command's end nor its process group reaches it.
 */
function endOwn(mark) {
  for (const until = Date.now() + STOP_WAIT_MS; ;) {
    const left = processesOf(mark);
    if (!left.length || Date.now() > until) return left.map(({ pid }) => pid);
    for (const { pid, start } of left) {
      if (readStat(pid)?.start === start) try { process.kill(pid, 'SIGKILL'); } catch { /* gone */ }
    }
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
  }
}

function errorKindAndLine(error) {
  const kind = String(error?.name || error?.constructor?.name || typeof error)
    .replace(/[\r\n]+/g, ' ').trim() || 'unknown';
  const message = String(error?.message ?? error).replace(/[\r\n]+/g, ' ').trim() || 'no message';
  return `${kind}: ${message}`;
}

// What makes the device busy for a sample: a build, a gate, or another sample. The sample is
// skipped, never queued: its caller comes again.
const BUSY = [
  ['a cargo build', ['-x', 'cargo']],
  ['a rustc compile', ['-x', 'rustc']],
  ['a gate run', ['-f', 'gate-runner[.]mjs']],
  ['another sample', ['-f', 'enrich-sample[.]mjs']],
  ['another landing re-execution', ['-f', 'landing-reexec[.]mjs']],
];

function processInfo(pid) {
  return { executable: readlinkSync(`/proc/${pid}/exe`),
    argv: readFileSync(`/proc/${pid}/cmdline`, 'utf8').split('\0').slice(0, -1) };
}

// pgrep is only a shortlist. A shell, editor or node -e quoting the command
// has no script entry point for this job. Never split arguments on spaces.
function runningScript({ executable, argv }, script) {
  if (executable !== process.execPath && !/^node(?:js)?(?:[-.]?v?\d+(?:\.\d+)*)?$/.test(basename(executable))) return false;
  let i = 1;
  while (argv[i]?.startsWith('-')) {
    const flag = argv[i++];
    if (flag === '--') break;
    if (['-e', '--eval', '-p', '--print'].includes(flag) || /^--(eval|print)=/.test(flag)) return false;
    if (['-r', '--require', '--import', '--loader', '--experimental-loader', '--conditions', '-C',
      '--env-file', '--env-file-if-exists', '--input-type', '--title', '--inspect-port',
      '--icu-data-dir', '--openssl-config', '--redirect-warnings', '--diagnostic-dir',
      '--trace-event-categories', '--trace-event-file-pattern', '--report-directory',
      '--report-filename', '--heapsnapshot-signal', '--experimental-policy', '--experimental-default-type'].includes(flag)) i++;
  }
  return argv[i] && basename(argv[i]) === script;
}

/** Why the device is busy now, or null. Its own process never counts. */
export function busyReason({ spawn = spawnSync, selfPid = process.pid, inspect = processInfo } = {}) {
  for (const [what, args] of BUSY) {
    const result = spawn('pgrep', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'], timeout: 5_000 });
    if (result?.error || ![0, 1].includes(result?.status)) return `device busy: pgrep could not answer (${String(result?.error?.message || result?.signal || 'no status').replace(/[\r\n]+/g, ' ')})`;
    for (const pid of String(result.stdout ?? '').split(/\s+/).filter(Boolean)) {
      if (Number(pid) === selfPid) continue;
      try {
        if (args[0] === '-f' && !runningScript(inspect(pid), args[1].replace('[.]', '.'))) continue;
      } catch (error) {
        if (['ENOENT', 'ESRCH'].includes(error.code)) continue;
        return `device busy: cannot inspect pid ${pid}`;
      }
      return `device busy: ${what} is running (pid ${pid})`;
    }
  }
  return null;
}

export async function runEnrichSample(options, {
  env = process.env,
  spawn = spawnSync,
  clock = () => Date.now(),
  sleep = milliseconds => new Promise(resolveSleep => setTimeout(resolveSleep, milliseconds)),
} = {}) {
  const root = resolve(options.root);
  const project = oneLine(options.project, '--project');
  const commit = oneLine(options.commit, '--commit');
  const closure = oneLine(options.closure, '--closure');
  const fromDevice = options.from_device ? oneLine(options.from_device, '--from-device') : null;
  // The commit the reused verdict was executed at. A landing re-executes the reused verdict on the
  // commit that landed, which shares the verdict's closure and may be another commit; without this
  // flag the verdict must have been executed at the commit sampled, as before.
  const verdictCommit = options.verdict_commit ? oneLine(options.verdict_commit, '--verdict-commit') : commit;
  // A late run (gate-late-news.mjs) brings the CID of the verdict itself, or null for "none". Its answer is
  // the closure that ran, so another one than the verdict's is no error, and is no comparison either.
  const given = Object.hasOwn(options, 'verdict');
  const commit12 = safePart(commit.slice(0, 12));
  const projectPart = safePart(project);
  const timeoutMs = deadlineMilliseconds(env);
  const startedAt = clock();
  const deadline = startedAt + timeoutMs;
  // Keep one slice of the single deadline for the not-comparable record and cleanup after a kill.
  const reserveMs = Math.min(10_000, Math.max(100, Math.floor(timeoutMs / 10)));
  const workDeadline = deadline - reserveMs;
  const sampleId = `${SAMPLE_PREFIX}${commit12}-${projectPart}-${process.pid}`;
  const samplePath = join(root, '.worktrees', sampleId);
  const scratchRoot = join(root, '.eprfs', 'status', 'enrich-sample');
  mkdirSync(scratchRoot, { recursive: true });
  const scratchPath = mkdtempSync(join(scratchRoot, `${sampleId}-`));
  const logPath = join(scratchPath, 'sample.log');

  const log = openSync(logPath, 'a', 0o600);
  // Best effort: on a full disk the worktree has to go all the same.
  const line = text => { try { writeSync(log, `${new Date(clock()).toISOString()} ${text}\n`); } catch { /* unsaid */ } };
  const mark = `GATE_SAMPLE_MARK=${basename(scratchPath)}`;
  const run = (command, args, runOptions = {}) => {
    const {
      deadline: commandDeadline = workDeadline,
      timeout: requestedTimeout = Infinity,
      ...spawnOptions
    } = runOptions;
    const left = commandDeadline - clock();
    if (left <= 0) {
      const result = { status: null, error: { code: 'ETIMEDOUT', message: 'sample deadline expired' }, timedOut: true };
      line(`$ ${command} ${args.join(' ')}`);
      line('exit timeout');
      return result;
    }
    line(`$ ${command} ${args.join(' ')}`);
    const result = spawn(command, args, {
      cwd: spawnOptions.cwd || root,
      stdio: spawnOptions.stdio || ['ignore', log, log],
      ...spawnOptions,
      env: { ...(spawnOptions.env || env), GATE_SAMPLE_MARK: basename(scratchPath) },
      timeout: Math.max(1, Math.floor(Math.min(requestedTimeout, left))),
      killSignal: 'SIGKILL',
    });
    if (result?.error?.code === 'ETIMEDOUT') result.timedOut = true;
    line(`exit ${timedOut(result) ? 'timeout' : statusOf(result)}`);
    if (timedOut(result) || result?.signal) {
      const left = endOwn(mark);
      if (left.length) line(`still running after ${STOP_WAIT_MS / 1000} s: pid ${left.join(', ')}`);
    }
    return result;
  };
  const requireSuccess = (result, label) => {
    if (timedOut(result)) throw new SampleDeadline();
    if (result?.status !== 0) throw new SampleNotComparable(`${label} failed (${statusOf(result)})`);
  };
  const removeOwned = path => {
    if (!path.startsWith(`${join(root, '.worktrees', SAMPLE_PREFIX)}`)
        && !path.startsWith(`${join(scratchRoot, SAMPLE_PREFIX)}`)) {
      throw new Error(`refusing to remove non-sampler path ${path}`);
    }
    rmSync(path, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  };
  /**
   * Takes away a worktree of the sampler, in whatever state it was left, and what Git knows of it. False, and it stays,
   * while a program of its sample still runs there. A later sample takes it away.
   */
  const removeWorktree = path => {
    const living = processesOf(`GATE_SAMPLE_MARK=${basename(path)}-`);
    if (living.length) {
      line(`kept worktree ${basename(path)}: of its sample still run: pid ${living.map(({ pid }) => pid).join(', ')}`);
      return false;
    }
    // Forced twice, because Git locks one while it is added.
    const remove = () => run('git', ['-C', root, 'worktree', 'remove', '--force', '--force', path], { deadline: clock() + CLEANUP_MS });
    const { status } = remove();
    removeOwned(path);
    // Git refuses a half-made one. Once the folder is gone, it drops the entry.
    if (status !== 0) remove();
    return true;
  };

  const observed = [];
  let worktreeBegun = false;
  let named = null;
  let method = `enrich-sample:${commit12}:method-unavailable`;
  let outcome = 'not-comparable';
  let reason = 'setup failed before execution';
  let gateSeconds = null;
  let enriched = false;
  let ranClosure = null;
  try {
    line(`sample project=${project} commit=${commit} closure=${closure}${verdictCommit === commit ? '' : ` verdict-commit=${verdictCommit}`}${fromDevice ? ` from-device=${fromDevice}` : ''}`);

    // A crashed sampler owns only these two prefixes. Age is judged against this sample's one
    // declared deadline, so a still-live sample is never swept early.
    const staleBefore = startedAt - timeoutMs;
    const worktreesRoot = join(root, '.worktrees');
    if (existsSync(worktreesRoot)) {
      for (const entry of readdirSync(worktreesRoot, { withFileTypes: true })) {
        if (!entry.isDirectory() || !entry.name.startsWith(SAMPLE_PREFIX)) continue;
        const path = join(worktreesRoot, entry.name);
        if (path === samplePath || statSync(path).mtimeMs >= staleBefore) continue;
        if (removeWorktree(path)) line(`swept stale worktree ${entry.name}`);
      }
    }
    for (const entry of readdirSync(scratchRoot, { withFileTypes: true })) {
      if (!entry.isDirectory() || !entry.name.startsWith(SAMPLE_PREFIX)) continue;
      const path = join(scratchRoot, entry.name);
      if (path === scratchPath || statSync(path).mtimeMs >= staleBefore) continue;
      removeOwned(path);
      line(`swept stale scratch ${entry.name}`);
    }

    if (given) {
      named = { verdict: options.verdict, closure, commit: verdictCommit };
    } else {
      const resolveArgs = [
        'flow', 'enrich', '--project', project, '--closure', closure,
        ...(fromDevice ? ['--from-device', fromDevice] : []),
        '--resolve-only', '--json', '--root', root,
      ];
      const resolved = run(env.EPR_BIN || 'epr', resolveArgs, {
        cwd: root, stdio: ['ignore', 'pipe', log], encoding: 'utf8',
      });
      requireSuccess(resolved, 'verdict lookup');
      try { named = JSON.parse(String(resolved.stdout || '')); }
      catch { throw new SampleNotComparable('verdict lookup returned invalid JSON'); }
      if (named.project !== project || named.closure !== closure || named.commit !== verdictCommit || !named.verdict) {
        throw new SampleNotComparable('verdict lookup did not name the requested project, closure, and commit');
      }
    }
    line(`named verdict=${named.verdict} closure=${named.closure}`);

    const justOid = run('git', ['-C', root, 'rev-parse', `${commit}:justfile`], {
      stdio: ['ignore', 'pipe', log], encoding: 'utf8',
    });
    requireSuccess(justOid, 'justfile method lookup');
    const runnerOid = run('git', ['-C', root, 'rev-parse', `${commit}:genesis/orchestrator/gate-runner.mjs`], {
      stdio: ['ignore', 'pipe', log], encoding: 'utf8',
    });
    requireSuccess(runnerOid, 'gate-runner method lookup');
    method = `justfile:${String(justOid.stdout).trim()},gate-runner:${String(runnerOid.stdout).trim()}`;
    // The record copies the verdict's own commit; a re-execution on another commit says where.
    if (commit !== named.commit) method += `,at:${commit}`;

    while (true) {
      const cargo = run('pgrep', ['-x', 'cargo'], { stdio: 'ignore' });
      const rustc = run('pgrep', ['-x', 'rustc'], { stdio: 'ignore' });
      if (timedOut(cargo) || timedOut(rustc)) throw new SampleDeadline();
      if (cargo.status !== 0 && rustc.status !== 0) break;
      const wait = Math.min(1000, workDeadline - clock());
      if (wait <= 0) throw new SampleDeadline();
      line(`build processes still active; waiting ${wait} ms`);
      await sleep(wait);
    }

    worktreeBegun = true;
    const added = run('git', ['-C', root, 'worktree', 'add', '--detach', samplePath, commit]);
    requireSuccess(added, 'worktree add');

    // A linked worktree has no submodule objects of its own, and a plain update clones each one from
    // the network: 26 MB in 22 minutes on 2026-12-22, for objects this device already holds. A pin
    // held nowhere here ends the sample as not comparable.
    const read = (command, args, readOptions) => run(command, args, { stdio: ['ignore', 'pipe', log], ...readOptions });
    for (const module of ['elohim/brit', 'elohim/rakia', 'sophia']) {
      const pin = pinOf(samplePath, module, read);
      const main = pin && pinSource(module, pin, { candidates: [root, ...siblingCheckouts(samplePath, read)], spawn: read });
      if (!main) throw new SampleNotComparable(`submodule prep: no checkout on this device holds ${module} at ${pin || 'its pin'}`);
      const [command, ...args] = submoduleCommand(module, { main });
      requireSuccess(run(command, args, { cwd: samplePath }), 'submodule prep');
    }
    const installed = run('pnpm', ['install', '--frozen-lockfile'], { cwd: samplePath });
    requireSuccess(installed, 'pnpm install');

    const resultPath = join(scratchPath, 'gate-result.jsonl');
    const gateStarted = clock();
    const gateEnv = { ...env };
    // A sample is never a push: it offers no landing candidate of its own and writes in no push's record.
    // Nor does it start late news, which may be what started it.
    delete gateEnv.GATE_REEXEC_CANDIDATES;
    delete gateEnv.GATE_PUSH_RECORD;
    delete gateEnv.GATE_CONFLICTS;
    const gate = run(SAMPLE_NICE[0], [...SAMPLE_NICE.slice(1), 'just', 'gate', project], {
      cwd: samplePath,
      env: {
        ...gateEnv,
        CARGO_TARGET_POOL_FAMILY: SAMPLE_POOL_FAMILY,
        GATE_RECORD: 'off',
        GATE_EVIDENCE: 'off',
        GATE_ENRICH_SAMPLE: 'off',
        GATE_DEFER: 'off',
        GATE_READING: 'off',
        GATE_TASK: 'off',
        GATE_PREFLIGHT: 'off',
        GATE_SAMPLE_RESULT: resultPath,
      },
    });
    gateSeconds = secondsText(clock() - gateStarted);
    // A target may expand to several projects. Keep their identities even on interruption.
    let resultError;
    try {
      for (const row of readFileSync(resultPath, 'utf8').trim().split('\n')) observed.push(JSON.parse(row));
      line(`observed ${JSON.stringify(observed)}`);
    } catch (error) {
      resultError = new Error(`gate did not report a completed execution (${errorKindAndLine(error)})`);
    }
    if (timedOut(gate)) throw new SampleDeadline();
    if (gate?.signal) throw new SampleNotComparable(`killed: ${gate.signal}`);
    if (gate?.status === null || gate?.status === undefined) {
      throw new SampleNotComparable(`gate setup failed (${statusOf(gate)})`);
    }

    if (resultError) throw resultError;
    const matches = observed.filter(row => row?.project === project);
    if (matches.length !== 1) throw new SampleNotComparable(`expected one result for ${project}, found ${matches.length}`);
    const [actual] = matches;
    if (actual.executed !== true) throw new SampleNotComparable(actual.reason || 'gate was skipped');
    if (actual.signal) throw new SampleNotComparable(`killed: ${actual.signal}`);
    if (actual.v !== 1 || !Number.isInteger(actual.status) || actual.status < 0 || actual.status >= 128) {
      throw new SampleNotComparable('invalid or interrupted gate result');
    }
    if (actual.commit !== commit) {
      throw new SampleNotComparable('gate executed a different project or commit');
    }
    ranClosure = actual.closure || null;
    if (!given && actual.closure !== closure) {
      throw new SampleNotComparable(`closure differs: verdict ${closure}, execution ${actual.closure || 'unavailable'}`);
    }
    if (Object.hasOwn(options, 'expectedSession')) {
      if (!options.expectedSession || !actual.session) throw new SampleNotComparable('session inputs unavailable');
      if (actual.session !== options.expectedSession) throw new SampleNotComparable('session inputs differ');
      line('session inputs match the gate at landing');
    }
    if (actual.recordable !== true) throw new SampleNotComparable(actual.reason || 'execution was not recordable');

    const dirty = run('git', ['-C', samplePath, 'status', '--porcelain', '--untracked-files=normal'], {
      stdio: ['ignore', 'pipe', log], encoding: 'utf8',
    });
    requireSuccess(dirty, 'post-run worktree check');
    if (String(dirty.stdout || '').trim()) throw new SampleNotComparable('dirty tree after execution');
    // The gate names the commit it began at.
    const at = run('git', ['-C', samplePath, 'rev-parse', 'HEAD'], { stdio: ['ignore', 'pipe', log], encoding: 'utf8' });
    requireSuccess(at, 'post-run commit check');
    if (String(at.stdout).trim() !== commit) throw new SampleNotComparable('the checkout moved during execution');

    // A sibling failure can make just exit nonzero even when our project passed.
    if (gate.status >= 128 || (gate.status !== 0 && actual.status === 0 &&
        !observed.some(row => row?.executed && row.commit === commit && row.status > 0 && row.status < 128))) {
      throw new SampleNotComparable(`unexplained gate exit ${gate.status}`);
    }
    outcome = actual.status === 0 ? 'green' : 'red';
    reason = null;
  } catch (error) {
    outcome = 'not-comparable';
    reason = error instanceof SampleDeadline
      ? 'timeout'
      : error instanceof SampleNotComparable
        ? oneLine(error.message, 'sample failure')
        : `unexpected ${errorKindAndLine(error)}`;
    line(`sample stopped: ${reason}`);
  }

  if (given ? options.verdict && ranClosure === closure : named) {
    const enrichArgs = [
      'flow', 'enrich', '--verdict', named.verdict,
      '--kind', 're-executed', '--outcome', outcome, '--method', method,
      ...(reason ? ['--reason', reason] : []),
      ...(gateSeconds === null ? [] : ['--seconds', gateSeconds]),
      '--json', '--root', root,
    ];
    const appended = run(env.EPR_BIN || 'epr', enrichArgs, { cwd: root, deadline });
    enriched = appended.status === 0;
    if (!enriched) line(`enrichment refused (${statusOf(appended)}); the gate decision remains unchanged`);
    else line(`enrichment appended outcome=${outcome}${reason ? ` reason=${reason}` : ''}`);
  }

  if (worktreeBegun) {
    try {
      removeWorktree(samplePath);
    } catch (error) {
      line(`worktree removal failed (${String(error?.message || error).replace(/[\r\n]+/g, ' ')})`);
    }
  }
  // Scratch is swept on later runs. Keep a compact comparison alongside it.
  try {
    writeFileSync(`${scratchPath}.json`, JSON.stringify({
      project, commit, closure, verdictCommit, observed, outcome, reason, enriched,
    }) + '\n', { flag: 'wx', mode: 0o600 });
  } catch (error) {
    // The enrichment has already been attempted. A full disk may also prevent logging.
    try { line(`comparison summary unavailable (${error.code || 'write failed'})`); } catch { /* best effort */ }
  } finally {
    closeSync(log);
  }
  return { outcome, reason, closure: ranClosure, seconds: gateSeconds, enriched, logPath, samplePath };
}

export async function main(argv = process.argv.slice(2), dependencies = {}) {
  try {
    const options = parseArgs(argv);
    await runEnrichSample(options, dependencies);
  } catch (error) {
    // A malformed detached request has no trustworthy root for a log. It still cannot affect a gate.
    process.stderr.write(`enrich-sample: ${String(error?.message || error).replace(/[\r\n]+/g, ' ')}\n`);
  }
  return 0;
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  await main();
  process.exitCode = 0;
}
