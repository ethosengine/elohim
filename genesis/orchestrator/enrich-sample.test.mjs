import { describe, test } from 'node:test';
import { strict as assert } from 'node:assert';
import { existsSync, fstatSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { spawn, spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import { runEnrichSample, SAMPLE_NICE, SAMPLE_POOL_FAMILY } from './enrich-sample.mjs';
import { gateEvidence } from './gate-evidence.mjs';
import { readStat } from './gate-stop.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';

const COMMIT = '0123456789abcdef0123456789abcdef01234567';
const VERDICT = `bafyrei${'a'.repeat(52)}`;
const JUST_OID = '1'.repeat(40);
const RUNNER_OID = '2'.repeat(40);

// The sampled gate is `nice -n 19 just gate <project>`.
const isGate = call => call.command === SAMPLE_NICE[0] && call.args[SAMPLE_NICE.length - 1] === 'just';

function fixture(t, {
  gateStatus = 0,
  enrichStatus = 0,
  fromDevice = null,
  actualClosure = 'closure-a',
  actualRecordable = true,
  gateReports = true,
  dirty = '',
  headAfter = COMMIT,
  pnpmStatus = 0,
  gateTimeout = false,
  gateThrows = false,
  existingSummary = false,
  rows = row => [row],
  namedCommit = COMMIT,
  verdictCommit = null,
  expectedSession,
  pinHeld = true,
  verdict,
} = {}) {
  const root = mkdtempSync(resolve(tmpdir(), 'enrich-sample-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  heldSubmodules(root);
  const calls = [];
  let now = Date.now();
  const spawn = (command, args, options = {}) => {
    const call = { command, args, options };
    calls.push(call);
    if (command === 'pgrep') return { status: 1 };
    if (isGate(call)) {
      if (existingSummary) writeFileSync(`${resolve(options.env.GATE_SAMPLE_RESULT, '..')}.json`, 'prior');
      if (gateThrows) throw new TypeError('gate exploded\nwith a second line');
      now += 4_500;
      if (gateTimeout) return { status: null, error: { code: 'ETIMEDOUT', message: 'timed out' } };
      if (gateReports) {
        writeFileSync(options.env.GATE_SAMPLE_RESULT, rows({
          v: 1,
          project: 'orchestrator',
          commit: COMMIT,
          closure: actualClosure,
          executed: true,
          status: gateStatus,
          signal: null,
          recordable: actualRecordable,
          reason: actualRecordable ? null : 'working tree was dirty or unreadable before execution',
        }).map(row => JSON.stringify(row)).join('\n'));
      }
      return { status: gateStatus };
    }
    if (command === 'fixture-epr' && args.includes('--resolve-only')) {
      return { status: 0, stdout: JSON.stringify({
        verdict: VERDICT,
        project: 'orchestrator',
        closure: 'closure-a',
        commit: namedCommit,
        device: 'did:key:fixture',
      }) };
    }
    if (command === 'fixture-epr') return { status: enrichStatus };
    if (command === 'pnpm') return { status: pnpmStatus };
    if (command === 'git' && args.at(-1) === 'HEAD') return { status: 0, stdout: `${headAfter}\n` };
    if (command === 'git' && args.includes('rev-parse')) {
      return { status: 0, stdout: `${args.at(-1).endsWith(':justfile') ? JUST_OID : RUNNER_OID}\n` };
    }
    if (command === 'git' && args.includes('status')) return { status: 0, stdout: dirty };
    if (command === 'git' && args.includes('ls-tree')) return pinRow(args);
    if (command === 'git' && args.includes('cat-file')) return { status: pinHeld ? 0 : 1 };
    if (command === 'git') return { status: 0 };
    throw new Error(`unexpected command ${command}`);
  };
  return {
    root,
    calls,
    run: (extraEnv = {}) => runEnrichSample({
      project: 'orchestrator', commit: COMMIT, closure: 'closure-a',
      ...(expectedSession === undefined ? {} : { expectedSession }),
      ...(verdict === undefined ? {} : { verdict }),
      ...(fromDevice ? { from_device: fromDevice } : {}),
      ...(verdictCommit ? { verdict_commit: verdictCommit } : {}), root,
    }, {
      env: { EPR_BIN: 'fixture-epr', GATE_REEXEC_CANDIDATES: '/landing/reexec/run.jsonl', GATE_PUSH_RECORD: '/landing/push-record/run', GATE_CONFLICTS: 'on', ...extraEnv }, spawn, clock: () => now, sleep: async ms => { now += ms; },
    }),
  };
}

/** A sample over a real repository with real processes. `answer` may stand in for a command. */
function realSample(t, extraEnv = {}) {
  const root = mkdtempSync(resolve(tmpdir(), 'enrich-sample-real-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const git = (...args) => {
    const said = spawnSync('git', ['-c', 'user.name=F', '-c', 'user.email=f@example.test', '-C', root, ...args], { encoding: 'utf8' });
    assert.equal(said.status, 0, said.stderr);
    return said.stdout.trim();
  };
  git('init', '-q');
  mkdirSync(join(root, 'genesis/orchestrator'), { recursive: true });
  for (const path of ['justfile', 'genesis/orchestrator/gate-runner.mjs']) writeFileSync(join(root, path), 'x\n');
  git('add', '.');
  git('commit', '-qm', 'x');
  heldSubmodules(root);
  const commit = git('rev-parse', 'HEAD');
  return {
    root, git,
    run: answer => runEnrichSample({ project: 'fixture', commit, closure: 'c', verdict: null, root }, {
      env: { ...process.env, EPR_BIN: 'fixture-epr', ...extraEnv },
      spawn: (command, args, options) => answer(command, args, options) ?? (
        command === 'pgrep' ? { status: 1 } : command === 'pnpm' || args.includes('submodule') || args.includes('cat-file') ? { status: 0 }
          : args.includes('ls-tree') ? pinRow(args) : spawnSync(command, args, options)),
    }),
  };
}

const PIN = 'd'.repeat(40);

function heldSubmodules(root) {
  for (const module of ['elohim/brit', 'elohim/rakia', 'sophia']) mkdirSync(join(root, module, '.git'), { recursive: true });
}

function pinRow(args) {
  return { status: 0, stdout: `160000 commit ${PIN}\t${args.at(-1)}\n` };
}

function resolveCall(calls) {
  return calls.find(call => call.command === 'fixture-epr' && call.args.includes('--resolve-only'));
}

function enrichCall(calls) {
  return calls.find(call => call.command === 'fixture-epr' && !call.args.includes('--resolve-only'));
}

describe('detached enrichment sample', () => {
  for (const missing of ['candidate', 'gate result']) {
    test(`a missing session digest in the ${missing} makes a landing incomparable`, async t => {
      const digest = 'a'.repeat(64);
      const sample = fixture(t, {
        expectedSession: missing === 'candidate' ? null : digest,
        rows: row => [missing === 'gate result' ? row : { ...row, session: digest }],
      });
      const result = await sample.run();
      assert.equal(result.outcome, 'not-comparable');
      assert.equal(result.reason, 'session inputs unavailable');
      assert.equal(result.enriched, true);
      assert.ok(enrichCall(sample.calls).args.includes('not-comparable'));
    });
  }

  test('submodules come from this device, with the network refused', async t => {
    const sample = fixture(t);
    assert.equal((await sample.run()).outcome, 'green');
    const updates = sample.calls.filter(call => call.command === 'git' && call.args.includes('submodule'));
    assert.deepEqual(updates.map(call => call.args.at(-1)), ['elohim/brit', 'elohim/rakia', 'sophia']);
    for (const { args, options } of updates) {
      const module = args.at(-1);
      assert.ok(args.includes('protocol.allow=never') && args.includes('--no-fetch'), args.join(' '));
      assert.ok(args.includes(`submodule.${module}.url=${join(sample.root, module)}`), args.join(' '));
      assert.match(options.cwd, /\.worktrees\/enrich-sample-/);
    }
  });

  test('a pin no checkout here holds is not comparable, and nothing is fetched', async t => {
    const sample = fixture(t, { pinHeld: false });
    const result = await sample.run();
    assert.equal(result.outcome, 'not-comparable');
    assert.match(result.reason, new RegExp(`no checkout on this device holds elohim/brit at ${PIN}`));
    assert.ok(!sample.calls.some(call => call.args.includes('submodule') || isGate(call)));
  });

  test('an unavailable summary preserves the original file and successful enrichment', async t => {
    const { run, calls } = fixture(t, { existingSummary: true });
    const result = await run();
    assert.equal(result.outcome, 'green');
    assert.equal(result.enriched, true);
    assert.equal(readFileSync(`${resolve(result.logPath, '..')}.json`, 'utf8'), 'prior');
    assert.match(readFileSync(result.logPath, 'utf8'), /comparison summary unavailable \(EEXIST\)/);
    assert.throws(() => fstatSync(enrichCall(calls).options.stdio[1]), { code: 'EBADF' });
  });

  for (const [gateStatus, outcome] of [[0, 'green'], [3, 'red']]) {
    test(`gate exit ${gateStatus} records ${outcome} only after naming the verdict and matching closure`, async t => {
      const sample = fixture(t, { gateStatus });
      const result = await sample.run();
      assert.equal(result.outcome, outcome);
      assert.equal(result.seconds, '4.5');
      const resolved = resolveCall(sample.calls);
      const gateIndex = sample.calls.findIndex(isGate);
      assert.ok(sample.calls.indexOf(resolved) < gateIndex, 'the immutable verdict is named before execution');
      const call = enrichCall(sample.calls);
      assert.ok(call, 'the native enrichment writer is called');
      assert.deepEqual(call.args.slice(0, 5), ['flow', 'enrich', '--verdict', VERDICT, '--kind']);
      assert.equal(call.args[call.args.indexOf('--outcome') + 1], outcome);
      assert.equal(call.args[call.args.indexOf('--method') + 1],
        `justfile:${JUST_OID},gate-runner:${RUNNER_OID}`);
      assert.equal(call.args[call.args.indexOf('--seconds') + 1], '4.5');
      assert.ok(!call.args.includes('--reason'));
      const just = sample.calls[gateIndex];
      assert.equal(just.options.env.GATE_RECORD, 'off');
      assert.equal(just.options.env.GATE_EVIDENCE, 'off');
      assert.equal(just.options.env.GATE_TASK, 'off');
      assert.equal(just.options.env.GATE_READING, 'off');
      assert.deepEqual(just.args, [...SAMPLE_NICE.slice(1), 'just', 'gate', 'orchestrator']);
      assert.equal(just.options.env.CARGO_TARGET_POOL_FAMILY, SAMPLE_POOL_FAMILY);
      assert.equal('GATE_REEXEC_CANDIDATES' in just.options.env, false);
      assert.equal('GATE_PUSH_RECORD' in just.options.env, false);
      assert.equal('GATE_CONFLICTS' in just.options.env, false);
    });
  }

  for (const [name, rows, expected] of [
    ['failed sibling', row => [{ ...row, status: 0 }, { ...row, project: 'orchestrator-tree' }], 'green'],
    ['passed sibling', row => [row, { ...row, project: 'orchestrator-tree', status: 0 }], 'red'],
    ['wrong half', row => [{ ...row, project: 'orchestrator-tree' }], 'not-comparable'],
    ['duplicate', row => [row, row], 'not-comparable'],
    ['wrong commit', row => [{ ...row, commit: JUST_OID }], 'not-comparable'],
    ['interrupted', row => [{ ...row, signal: 'SIGTERM' }], 'not-comparable'],
    ['no status', row => [{ ...row, status: null }], 'not-comparable'],
  ]) {
    test(`expanded target: ${name}`, async t => {
      const result = await fixture(t, { gateStatus: 1, rows }).run();
      assert.equal(result.outcome, expected);
      const scratch = resolve(result.logPath, '..');
      rmSync(scratch, { recursive: true });
      const summary = JSON.parse(readFileSync(`${scratch}.json`, 'utf8'));
      assert.equal(summary.project, 'orchestrator');
      assert.deepEqual(summary.observed.map(r => r.project), rows({ project: 'orchestrator' }).map(r => r.project));
      assert.equal(summary.reason, result.reason);
    });
  }

  test('a landing re-executes on the landed commit a verdict executed at another commit of the same closure', async t => {
    const executedAt = 'f'.repeat(40);
    const sample = fixture(t, { gateStatus: 3, namedCommit: executedAt, verdictCommit: executedAt });
    const result = await sample.run();
    assert.equal(result.outcome, 'red', result.reason);
    const call = enrichCall(sample.calls);
    assert.equal(call.args[call.args.indexOf('--verdict') + 1], VERDICT);
    assert.equal(call.args[call.args.indexOf('--method') + 1],
      `justfile:${JUST_OID},gate-runner:${RUNNER_OID},at:${COMMIT}`, 'the method says where it re-executed');
    assert.match(readFileSync(result.logPath, 'utf8'), new RegExp(`verdict-commit=${executedAt}`));
  });

  test('a verdict that is given is not looked up, and only a run of its own closure is written beside it', async t => {
    const run = async options => {
      const sample = fixture(t, { gateStatus: 3, ...options });
      const { outcome, closure, enriched } = await sample.run();
      assert.equal(resolveCall(sample.calls), undefined);
      return { said: [outcome, closure, enriched], enrich: enrichCall(sample.calls)?.args };
    };
    const same = await run({ verdict: VERDICT, verdictCommit: 'f'.repeat(40) });
    assert.deepEqual(same.said, ['red', 'closure-a', true]);
    assert.equal(same.enrich[same.enrich.indexOf('--verdict') + 1], VERDICT);
    assert.match(same.enrich[same.enrich.indexOf('--method') + 1], new RegExp(`,at:${COMMIT}$`));
    const other = await run({ verdict: VERDICT, actualClosure: 'closure-b' });
    assert.deepEqual([other.said, other.enrich], [['red', 'closure-b', false], undefined]);
    const none = await run({ verdict: null });
    assert.deepEqual([none.said, none.enrich], [['red', 'closure-a', false], undefined]);
    const unmade = await run({ verdict: VERDICT, pnpmStatus: 7 });
    assert.deepEqual([unmade.said, unmade.enrich], [['not-comparable', null, false], undefined]);
  });

  test('without --verdict-commit a verdict executed at another commit is not comparable', async t => {
    const sample = fixture(t, { namedCommit: 'f'.repeat(40) });
    const result = await sample.run();
    assert.equal(result.outcome, 'not-comparable');
    assert.equal(result.reason, 'verdict lookup did not name the requested project, closure, and commit');
    assert.equal(sample.calls.some(isGate), false, 'nothing ran');
  });

  test('a named --verdict-commit the lookup does not match runs nothing', async t => {
    const sample = fixture(t, { verdictCommit: 'e'.repeat(40) });
    const result = await sample.run();
    assert.equal(result.outcome, 'not-comparable');
    assert.equal(sample.calls.some(isGate), false);
  });

  test('a sibling source is used only to resolve the immutable verdict', async t => {
    const sibling = 'did:key:sibling';
    const sample = fixture(t, { fromDevice: sibling });
    await sample.run();
    const resolved = resolveCall(sample.calls);
    assert.equal(resolved.args[resolved.args.indexOf('--from-device') + 1], sibling);
    assert.ok(!enrichCall(sample.calls).args.includes('--from-device'));
  });

  for (const [name, options, reason] of [
    ['closure drift', { actualClosure: 'closure-b' }, 'closure differs: verdict closure-a, execution closure-b'],
    ['dirty checkout', { dirty: ' M tracked-file\n' }, 'dirty tree after execution'],
    ['moved checkout', { headAfter: 'e'.repeat(40) }, 'the checkout moved during execution'],
    ['unrecordable execution', { actualRecordable: false }, 'working tree was dirty or unreadable before execution'],
    ['setup failure', { pnpmStatus: 7 }, 'pnpm install failed (7)'],
  ]) {
    test(`${name} records not-comparable with its one-line reason`, async t => {
      const sample = fixture(t, options);
      const result = await sample.run();
      assert.equal(result.outcome, 'not-comparable');
      assert.equal(result.reason, reason);
      const call = enrichCall(sample.calls);
      assert.equal(call.args[call.args.indexOf('--outcome') + 1], 'not-comparable');
      assert.equal(call.args[call.args.indexOf('--reason') + 1], reason);
    });
  }

  test('an unexpected exception is recorded with its kind and one-line message', async t => {
    const sample = fixture(t, { gateThrows: true });
    const result = await sample.run();
    assert.equal(result.outcome, 'not-comparable');
    assert.equal(result.reason, 'unexpected TypeError: gate exploded with a second line');
    const call = enrichCall(sample.calls);
    assert.equal(call.args[call.args.indexOf('--outcome') + 1], 'not-comparable');
    assert.equal(call.args[call.args.indexOf('--reason') + 1], result.reason);
  });

  test('a missing gate result is recorded as an unexpected error, not an ordinary refusal', async t => {
    const sample = fixture(t, { gateReports: false });
    const result = await sample.run();
    assert.equal(result.outcome, 'not-comparable');
    assert.match(result.reason,
      /^unexpected Error: gate did not report a completed execution \(Error: ENOENT:/);
    const call = enrichCall(sample.calls);
    assert.equal(call.args[call.args.indexOf('--reason') + 1], result.reason);
  });

  test('a sampled reused green is comparable through the real gate runner and stub recipe', async t => {
    const root = mkdtempSync(resolve(tmpdir(), 'enrich-sample-e2e-'));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const put = (path, text, options = {}) => {
      const absolute = resolve(root, path);
      mkdirSync(resolve(absolute, '..'), { recursive: true });
      writeFileSync(absolute, text, options);
    };
    const git = (...args) => {
      const result = spawnSync('git', [
        '-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.test', ...args,
      ], { cwd: root, encoding: 'utf8' });
      assert.equal(result.status, 0, result.stderr);
      return result.stdout.trim();
    };
    const gateRunner = resolve(import.meta.dirname, 'gate-runner.mjs');
    put('justfile', `gate target:
    @GATE_ROOT="{{justfile_directory()}}" node ${JSON.stringify(gateRunner)} --target "{{target}}"

_fixture-gate:
    @test -z "\${GATE_SAMPLE_RESULT:-}"
`);
    put('build-manifest.json', `${JSON.stringify({
      manifestVersion: '1.0',
      pipeline: 'fixture-pipeline',
      steps: { build: { inputs: { sources: ['fixture.txt'], buildProcess: [] } } },
      gate: { projects: { fixture: {
        dir: '.', steps: ['build'],
        run: { kind: 'root-just', recipe: '_fixture-gate' },
      }, 'fixture-tree': {
        dir: '.', steps: ['build'],
        run: { kind: 'root-just', recipe: '_fixture-gate' },
      } } },
    }, null, 2)}\n`);
    put('fixture.txt', 'fixture input\n');
    put('genesis/orchestrator/gate-runner.mjs', readFileSync(gateRunner, 'utf8'));
    put('genesis/orchestrator/run-local-gate.sh',
      readFileSync(resolve(import.meta.dirname, 'run-local-gate.sh'), 'utf8'));
    put('bin/brit', `#!/bin/sh
printf '%s\n' '{"fingerprints":[{"step":"build","fingerprint":"fixture-fingerprint"}]}'
`, { mode: 0o755 });
    put('bin/brit-build-ref', '#!/bin/sh\nprintf \'%s\\n\' \'[]\'\n', { mode: 0o755 });
    git('init', '-q');
    git('add', '.');
    git('commit', '-qm', 'fixture');
    const commit = git('rev-parse', 'HEAD');
    const gateEnv = {
      ...process.env,
      BRIT_BIN: resolve(root, 'bin/brit'),
      BRIT_BUILD_REF_BIN: resolve(root, 'bin/brit-build-ref'),
      GATE_RECORD: 'off',
      GATE_EVIDENCE: 'off',
      GATE_TASK: 'off',
      GATE_READING: 'off',
      GATE_PREFLIGHT: 'off',
      GATE_READ_SHADOW: 'off',
      GATE_GRADE: 'off',
      GATE_INPUTS: 'off',
      GATE_RECIPE_KEY: 'off',
      GATE_ORACLE: 'path',
      GATE_TAP: 'off',
    };
    const project = loadGateRegistry(root).get('fixture');
    const evidence = gateEvidence(project, {
      env: gateEnv, root, commit, cargoEnv: {}, spawn: spawnSync, warn: () => {},
    });
    assert.ok(evidence.key, evidence.line);
    assert.equal(evidence.dirty, false, evidence.line);

    mkdirSync(resolve(root, '.worktrees'), { recursive: true });
    heldSubmodules(root);
    const reusedGreen = { verdict: VERDICT, outcome: 'green', closure: evidence.key };
    const eprCalls = [];
    const spawn = (command, args, options = {}) => {
      if (command === 'fixture-epr') {
        eprCalls.push(args);
        if (args.includes('--resolve-only')) {
          return { status: 0, stdout: JSON.stringify({
            verdict: reusedGreen.verdict,
            project: 'fixture',
            closure: reusedGreen.closure,
            commit,
            device: 'did:key:fixture',
          }) };
        }
        return { status: 0 };
      }
      if (command === 'pgrep') return { status: 1 };
      if (command === 'pnpm') return { status: 0 };
      if (command === 'git' && args.includes('ls-tree') && ['elohim/brit', 'elohim/rakia', 'sophia'].includes(args.at(-1))) return pinRow(args);
      if (command === 'git' && args.includes('cat-file') && args.at(-1) === `${PIN}^{commit}`) return { status: 0 };
      if (command === 'git' && args.includes('submodule')) return { status: 0 };
      return spawnSync(command, args, options);
    };
    const sampled = await runEnrichSample({
      project: 'fixture', commit, closure: reusedGreen.closure, root,
    }, { env: { ...gateEnv, EPR_BIN: 'fixture-epr' }, spawn });

    assert.equal(sampled.outcome, reusedGreen.outcome,
      `${sampled.reason}\n${readFileSync(sampled.logPath, 'utf8')}`);
    assert.equal(sampled.reason, null);
    const sampledResult = resolve(sampled.logPath, '../gate-result.jsonl');
    assert.equal(existsSync(sampledResult), true, 'the sampled gate wrote gate-result.jsonl');
    const [executed, sibling] = readFileSync(sampledResult, 'utf8').trim().split('\n').map(row => JSON.parse(row));
    assert.equal(executed.project, 'fixture');
    assert.equal(sibling.project, 'fixture-tree');
    assert.equal(executed.closure, reusedGreen.closure);
    assert.equal(executed.status, 0);
    assert.equal(executed.recordable, true);
    const enrichment = eprCalls.find(args => !args.includes('--resolve-only'));
    assert.ok(enrichment, 'the comparable enrichment is recorded');
    assert.equal(enrichment[enrichment.indexOf('--verdict') + 1], reusedGreen.verdict);
    assert.equal(enrichment[enrichment.indexOf('--outcome') + 1], reusedGreen.outcome);
    assert.ok(!enrichment.includes('--reason'));
  });

  test('one deadline kills the gate and records not-comparable(timeout)', async t => {
    const sample = fixture(t, { gateTimeout: true });
    const result = await sample.run({ GATE_ENRICH_SAMPLE_TIMEOUT_SECONDS: '30' });
    assert.equal(result.outcome, 'not-comparable');
    assert.equal(result.reason, 'timeout');
    const gate = sample.calls.find(isGate);
    assert.equal(gate.options.killSignal, 'SIGKILL');
    assert.ok(gate.options.timeout <= 27_000, 'the final slice remains for record and cleanup');
    const call = enrichCall(sample.calls);
    assert.equal(call.args[call.args.indexOf('--reason') + 1], 'timeout');
  });

  test('a gate that is cut leaves no process of its own, touches no other, and its worktree goes though the time is up', async t => {
    const sample = realSample(t, { GATE_ENRICH_SAMPLE_TIMEOUT_SECONDS: '4' });
    const pids = join(sample.root, 'pids'), other = spawn('sleep', ['60'], { stdio: 'ignore' });
    t.after(() => other.kill('SIGKILL'));
    const result = await sample.run((command, args, options) => {
      if (command === 'nice') {
        // As gate-tap does it: the recipe leads a session of its own, and one of its programs drops the environment.
        return spawnSync('bash', ['-c', `setsid bash -c 'env -i sleep 61 & echo $! $$ > ${pids}; wait' & wait`], options);
      }
      return null;
    });
    assert.equal(result.reason, 'timeout');
    const living = readFileSync(pids, 'utf8').trim().split(' ').filter(pid => readStat(pid) && readStat(pid).state !== 'Z');
    for (const pid of living) process.kill(Number(pid), 'SIGKILL');
    assert.deepEqual(living, []);
    assert.equal(other.exitCode ?? other.signalCode, null);
    assert.equal(existsSync(result.samplePath), false);
    assert.equal(sample.git('worktree', 'list').split('\n').length, 1);
  });

  test('a worktree stays while a program of its sample still runs, and the sample says so; a later one takes it away', async t => {
    const sample = realSample(t);
    let left = null;
    t.after(() => left?.kill('SIGKILL'));
    const result = await sample.run((command, args, options) => {
      if (command !== 'nice') return null;
      // It outlives its gate, which ends well.
      left = spawn('sleep', ['60'], { stdio: 'ignore', env: options.env });
      return { status: 0 };
    });
    assert.equal(existsSync(result.samplePath), true);
    assert.match(readFileSync(result.logPath, 'utf8'), new RegExp(`kept worktree \\S+: of its sample still run: pid ${left.pid}\\n`));
    const old = new Date(Date.now() - 24 * 3600 * 1000), later = () => { utimesSync(result.samplePath, old, old); return sample.run(command => (command === 'nice' ? { status: 0 } : null)); };
    await later();
    assert.equal(existsSync(result.samplePath), true, 'it still runs');
    const gone = new Promise(done => left.on('exit', done));
    left.kill('SIGKILL');
    await gone;
    await later();
    assert.equal(existsSync(result.samplePath), false);
    assert.equal(sample.git('worktree', 'list').split('\n').length, 1);
  });

  test('a worktree whose making was cut goes too, with its lock and its entry in Git', async t => {
    const sample = realSample(t);
    const result = await sample.run((command, args, options) => {
      if (!args.includes('add')) return null;
      const made = spawnSync(command, args, options);
      assert.equal(made.status, 0);
      sample.git('worktree', 'lock', '--reason', 'initializing', args.at(-2));
      rmSync(join(args.at(-2), '.git'));
      return { status: null, signal: 'SIGKILL', error: { code: 'ETIMEDOUT' } };
    });
    assert.equal(result.reason, 'timeout');
    assert.equal(existsSync(result.samplePath), false);
    assert.equal(sample.git('worktree', 'list').split('\n').length, 1, readFileSync(result.logPath, 'utf8'));
  });

  test('stale sampler worktree and scratch are swept by prefix before execution', async t => {
    const sample = fixture(t);
    const staleWorktree = join(sample.root, '.worktrees', 'enrich-sample-stale-worktree');
    const staleScratch = join(sample.root, '.eprfs', 'status', 'enrich-sample', 'enrich-sample-stale-scratch');
    mkdirSync(staleWorktree, { recursive: true });
    mkdirSync(staleScratch, { recursive: true });
    const old = new Date(Date.now() - 2 * 3600 * 1000);
    utimesSync(staleWorktree, old, old);
    utimesSync(staleScratch, old, old);
    await sample.run();
    const sweep = sample.calls.find(call => call.command === 'git'
      && call.args.includes('worktree') && call.args.at(-1) === staleWorktree);
    assert.ok(sweep, 'the stale registered worktree is removed through git first');
    assert.equal(existsSync(staleWorktree), false);
    assert.equal(existsSync(staleScratch), false);
  });

  test('a refused final enrichment does not affect cleanup or the sampled outcome', async t => {
    const sample = fixture(t, { enrichStatus: 3 });
    const result = await sample.run();
    assert.equal(result.outcome, 'green', 'the sampled gate still ran');
    assert.equal(result.enriched, false);
    assert.match(readFileSync(result.logPath, 'utf8'), /enrichment refused \(3\)/);
    assert.ok(sample.calls.some(call => call.command === 'git'
      && call.args.includes('worktree') && call.args.includes('remove')));
  });

  test('the sample worktree is removed even when the gate is red', async t => {
    const sample = fixture(t, { gateStatus: 3 });
    await sample.run();
    const remove = sample.calls.find(call => call.command === 'git'
      && call.args.includes('worktree') && call.args.includes('remove'));
    assert.ok(remove);
    assert.ok(remove.args.includes('--force'));
    assert.match(remove.args.at(-1), /\.worktrees\/enrich-sample-0123456789ab-orchestrator-\d+$/);
  });
});

test('GATE_RECORD=off skips the eprfs recipe ingest and crossing producer put', () => {
  // A sampled re-execution runs `just gate eprfs` with GATE_RECORD=off. The recipe's own tail would
  // otherwise ingest into the device bin store and cross an `epr artifact put`, both authoritative.
  // The recipe runs genesis/orchestrator/eprfs-ingest.sh (F3 slice 1); the guard lives there.
  const justfile = readFileSync(resolve(import.meta.dirname, '../../justfile'), 'utf8');
  const start = justfile.indexOf('\n_eprfs-ingest-around mode:');
  assert.ok(start >= 0, 'the _eprfs-ingest-around recipe exists');
  assert.match(justfile.slice(start, justfile.indexOf('\n\n', start + 1)), /bash genesis\/orchestrator\/eprfs-ingest\.sh \{\{mode\}\}/);
  const recipe = readFileSync(resolve(import.meta.dirname, 'eprfs-ingest.sh'), 'utf8')
    .split('\n').filter(line => !line.trimStart().startsWith('#')).join('\n');
  const guard = recipe.indexOf('"${GATE_RECORD:-on}" == off');
  assert.ok(guard >= 0, 'the recipe checks GATE_RECORD');
  for (const write of ['bin --tool epr ingest', 'eprfs-produce.sh']) {
    const at = recipe.indexOf(write);
    assert.ok(at > guard, `${write} runs only after the GATE_RECORD=off branch`);
  }
});
