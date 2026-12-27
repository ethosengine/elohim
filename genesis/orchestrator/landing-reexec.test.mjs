// CD-key-moves, second half: one reused verdict per dev landing is re-executed afterwards and
// compared; a re-execution that disagrees with its reused verdict is a red finding on that gate's
// key. Fixtures and temporary repositories only: no cargo, no real gate project, no push.
import { describe, test } from 'node:test';
import { strict as assert } from 'node:assert';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import {
  commitDistance, parseCandidates, runLandingReexec, selectCandidate,
} from './landing-reexec.mjs';
import { busyReason, runEnrichSample } from './enrich-sample.mjs';
import { gateEvidence } from './gate-evidence.mjs';
import { countExecutions, wouldSuffice } from './gate-grade.mjs';
import { offerReexecCandidate, reexecCandidate, startEnrichSample } from './gate-runner.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';

const sha = c => c.repeat(40);
const emptySession = reexecCandidate({}).session;
const LANDED = sha('c');
const row = (project, verdictCommit, extra = {}) => ({
  project, commit: LANDED, closure: `key-${project}`, verdictCommit, fromDevice: null, ...extra,
});

function gitIn(root) {
  return (...args) => {
    const result = spawnSync('git', ['-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.test', ...args],
      { cwd: root, encoding: 'utf8' });
    assert.equal(result.status, 0, result.stderr);
    return result.stdout.trim();
  };
}

describe('the candidate a reused gate offers', () => {
  const decision = { reuse: true, row: { commit: sha('a'), attestation: { builtAt: '2026-12-01T00:00:00Z' } } };

  test('names the landed commit, the reused closure and the commit the verdict was executed at', () => {
    assert.deepEqual(reexecCandidate({ project: { name: 'eprfs' }, gateCommit: LANDED, closure: 'k1', decision }), {
      v: 1, project: 'eprfs', commit: LANDED, closure: 'k1', verdictCommit: sha('a'), fromDevice: null, session: emptySession,
    });
    const sibling = { reuse: true, independence: 'sibling', row: { commit: sha('b'), device: 'did:key:sib' } };
    assert.equal(reexecCandidate({ project: { name: 'x' }, gateCommit: LANDED, closure: 'k', decision: sibling }).fromDevice,
      'did:key:sib');
  });

  test('under a push it is only appended: nothing starts, whatever the sample knob says', () => {
    const appended = [];
    const spawned = [];
    let output = '';
    const started = startEnrichSample({
      project: { name: 'eprfs' }, gateCommit: LANDED, closure: 'k1', decision, root: '/repo',
      env: { GATE_REEXEC_CANDIDATES: '/landing/reexec/run.jsonl', GATE_ENRICH_SAMPLE: 'on', GATE_READING_RUN_ID: 'r' },
      write: text => { output += text; },
    }, {
      spawn: (...args) => { spawned.push(args); return { pid: 1, unref() {} }; },
      append: (path, text) => appended.push([path, text]),
      markers: new Set(),
    });
    assert.equal(started, false);
    assert.equal(spawned.length, 0, 'no sample is started inside the hook');
    assert.equal(output, '');
    assert.equal(appended.length, 1);
    assert.equal(appended[0][0], '/landing/reexec/run.jsonl');
    assert.deepEqual(parseCandidates(appended[0][1]), [
      { project: 'eprfs', commit: LANDED, closure: 'k1', verdictCommit: sha('a'), fromDevice: null, session: emptySession },
    ]);
  });

  test('a failed append prints one line and decides nothing', () => {
    let output = '';
    const offered = offerReexecCandidate({
      project: { name: 'eprfs' }, gateCommit: LANDED, closure: 'k1', decision, path: '/nowhere/x.jsonl',
      write: text => { output += text; },
    }, { append: () => { throw new Error('EACCES'); } });
    assert.equal(offered, false);
    assert.equal(output, '[gate] eprfs reexec: candidate not offered (EACCES)\n');
  });
});

describe('selection: the reused verdict whose last real execution is oldest', () => {
  test('damaged and duplicate rows are dropped, others kept', () => {
    const good = JSON.stringify({ v: 1, ...row('a', sha('1')) });
    const text = [good, good, 'not json', JSON.stringify({ v: 2, ...row('b', sha('1')) }),
      JSON.stringify({ v: 1, ...row('c', 'short') }), JSON.stringify({ v: 1, ...row('bad name', sha('1')) }), ''].join('\n');
    assert.deepEqual(parseCandidates(text).map(r => r.project), ['a']);
  });

  test('the most commits between verdict and landing wins; a different commit is never chosen', () => {
    const distances = { [sha('1')]: 1, [sha('2')]: 7, [sha('3')]: 3 };
    const rows = [row('near', sha('1')), row('far', sha('2')), row('mid', sha('3')),
      { ...row('elsewhere', sha('2')), commit: sha('d') }];
    const chosen = selectCandidate(rows, { landed: LANDED, distance: c => distances[c] });
    assert.equal(chosen.candidate.project, 'far');
    assert.equal(chosen.distance, 7);
    assert.equal(chosen.of, 3);
  });

  test('the answer does not depend on input order; ties go to project, then closure, own before sibling', () => {
    const rows = [
      row('b', sha('1')), row('a', sha('1'), { closure: 'z' }), row('a', sha('1'), { closure: 'y', fromDevice: 'did:key:s' }),
      row('a', sha('1'), { closure: 'y' }), row('u', sha('9')),
    ];
    const distance = c => (c === sha('9') ? null : 2);
    const answers = new Set();
    for (let turn = 0; turn < 20; turn += 1) {
      const shuffled = [...rows].sort(() => Math.random() - 0.5);
      const { candidate } = selectCandidate(shuffled, { landed: LANDED, distance });
      answers.add(JSON.stringify(candidate));
    }
    assert.deepEqual([...answers].map(text => JSON.parse(text)), [row('a', sha('1'), { closure: 'y' })]);
  });

  test('a verdict commit this device cannot count from sorts after every counted one', () => {
    const chosen = selectCandidate([row('a', sha('1')), row('b', sha('2'))],
      { landed: LANDED, distance: c => (c === sha('1') ? null : 0) });
    assert.equal(chosen.candidate.project, 'b');
    assert.equal(selectCandidate([row('a', sha('1'))], { landed: LANDED, distance: () => null }).candidate.project, 'a');
  });

  test('no candidate at the landed commit selects nothing', () => {
    assert.deepEqual(selectCandidate([], { landed: LANDED, distance: () => 0 }),
      { candidate: null, why: 'no gate was reused at the landed commit' });
  });

  test('distance is counted in the commit graph of a real repository', t => {
    const root = mkdtempSync(resolve(tmpdir(), 'landing-reexec-graph-'));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const git = gitIn(root);
    git('init', '-q');
    const commits = [];
    for (const n of [1, 2, 3, 4]) {
      writeFileSync(join(root, 'f'), `${n}\n`);
      git('add', 'f');
      git('commit', '-qm', `c${n}`);
      commits.push(git('rev-parse', 'HEAD'));
    }
    assert.equal(commitDistance(root, commits[0], commits[3]), 3);
    assert.equal(commitDistance(root, commits[3], commits[3]), 0);
    assert.equal(commitDistance(root, sha('e'), commits[3]), null, 'an unknown commit is not countable');
  });
});

describe('the device is busy: skip, never wait', () => {
  test('only the executable and script entry point count, even with matching shell text', () => {
    for (const script of ['gate-runner', 'enrich-sample', 'landing-reexec']) {
      const path = '/with spaces/genesis/orchestrator/' + script + '.mjs';
      const spawn = (_, args) => ({ status: 0, stdout: args[1].startsWith(script) ? '41\n42\n' : '' });
      const busy = (executable, ...args) => busyReason({ spawn, selfPid: 1,
        inspect: pid => pid === '41' ? { executable: '/bin/bash', argv: ['bash', '-c', 'node ' + path] }
          : { executable, argv: ['node', ...args] } });
      assert.equal(busy('/bin/bash', path), null);
      assert.equal(busy('/bin/node', '-e', path), null);
      assert.equal(busy('/bin/node', 'other.mjs', path), null);
      assert.match(busy('/bin/node-24', '--title', 'gate', path), /pid 42/);
      assert.match(busy('/bin/node', '--import', 'hook', path), /pid 42/);
    }
  });
  test('a running build, gate or sample is named; this process is not', () => {
    const answers = { cargo: '', rustc: '4242\n' };
    const spawn = (command, args) => ({ status: 0, stdout: answers[args[1]] ?? '' });
    assert.equal(busyReason({ spawn, selfPid: 1 }), 'device busy: a rustc compile is running (pid 4242)');
    const self = (command, args) => ({ status: 0, stdout: args.at(-1).includes('landing-reexec') ? '77\n' : '' });
    assert.equal(busyReason({ spawn: self, selfPid: 77 }), null);
    assert.match(busyReason({ spawn: () => ({ status: null, error: { message: 'ENOENT' } }) }), /pgrep could not answer/);
  });
});

describe('one landing', () => {
  function setup(t, rows, { busy = false } = {}) {
    const root = mkdtempSync(resolve(tmpdir(), 'landing-reexec-run-'));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const dir = join(root, 'landing', 'reexec');
    mkdirSync(dir, { recursive: true });
    const candidates = join(dir, 'pre-push-run.jsonl');
    writeFileSync(candidates, rows.map(r => `${JSON.stringify({ v: 1, ...r })}\n`).join(''));
    const samples = [];
    const spawn = (command, args) => {
      if (command === 'pgrep') return busy && args[1] === 'cargo' ? { status: 0, stdout: '99\n' } : { status: 1, stdout: '' };
      if (command === 'git' && args.includes('rev-list')) return { status: 0, stdout: '2\n' };
      if (command === 'git' && args.includes('--git-common-dir')) return { status: 1, stdout: '' };
      throw new Error(`unexpected ${command} ${args.join(' ')}`);
    };
    const output = [];
    const run = (outcome, overrides = {}) => runLandingReexec({
      candidates, landed: LANDED, root, result: 'landed', target: 'dev', ...overrides,
    }, {
      env: { GATE_REEXEC_CANDIDATES: candidates, GATE_PUSH_RECORD: '/landing/push-record/run', GATE_REEXEC: 'on', ...(overrides.env || {}) },
      spawn,
      sample: async (options, deps) => {
        samples.push({ options, env: deps.env });
        return { outcome, reason: outcome === 'not-comparable' ? 'timeout' : null, enriched: true, logPath: '/log' };
      },
      write: text => output.push(text),
    });
    return { root, candidates, samples, output, run };
  }

  for (const [why, overrides] of [
    ['the knob is off', { env: { GATE_REEXEC: 'off' } }],
    ['the knob is unset', { env: { GATE_REEXEC: undefined } }],
    ['the push did not land', { result: 'did-not-land' }],
    ['the landing was not on dev', { target: 'main' }],
  ]) {
    test(`${why}: nothing is sampled and the candidates file is removed`, async t => {
      const fx = setup(t, [row('eprfs', sha('1'))]);
      const result = await fx.run('green', overrides);
      assert.equal(result.state, 'skipped');
      assert.equal(fx.samples.length, 0);
      assert.equal(existsSync(fx.candidates), false);
    });
  }

  test('no reused gate: nothing is sampled', async t => {
    const fx = setup(t, []);
    const result = await fx.run('green');
    assert.equal(result.line, '[reexec] skipped: no gate was reused at the landed commit');
    assert.equal(fx.samples.length, 0);
  });

  test('a busy device is skipped, not waited on', async t => {
    const fx = setup(t, [row('eprfs', sha('1'))], { busy: true });
    const result = await fx.run('green');
    assert.equal(result.state, 'skipped');
    assert.match(result.line, /skipped eprfs: device busy: a cargo build is running \(pid 99\)/);
    assert.equal(fx.samples.length, 0);
  });

  test('the chosen verdict is re-executed on the landed commit with its own verdict commit and source', async t => {
    const fx = setup(t, [row('eprfs', sha('1'), { fromDevice: 'did:key:sib' })]);
    const result = await fx.run('green');
    assert.equal(result.state, 'green');
    assert.equal(fx.samples.length, 1);
    assert.deepEqual(fx.samples[0].options, {
      project: 'eprfs', commit: LANDED, closure: 'key-eprfs', verdict_commit: sha('1'),
      from_device: 'did:key:sib', root: fx.root, expectedSession: null,
    });
    assert.equal('GATE_REEXEC_CANDIDATES' in fx.samples[0].env, false, 'the sample offers no candidates of its own');
    assert.equal('GATE_PUSH_RECORD' in fx.samples[0].env, false, 'and writes in no record');
    assert.match(result.line, /agrees with the reused green on key key-eprfs/);
  });

  test('a disagreement is one RED finding line naming the gate and its key', async t => {
    const fx = setup(t, [row('eprfs', sha('1'))]);
    const result = await fx.run('red');
    assert.equal(result.state, 'red');
    assert.equal(result.line, `[reexec] RED finding on eprfs key key-eprfs: re-executed at ${LANDED.slice(0, 12)}, `
      + `it disagrees with the reused green executed at ${sha('1').slice(0, 12)}; recorded as attestation-enrichment@1; log /log`);
    assert.deepEqual(fx.output, [`${result.line}\n`]);
  });

  test('stale candidate files of pushes that never landed are swept; fresh ones stay', async t => {
    const fx = setup(t, [row('eprfs', sha('1'))]);
    const stale = join(fx.root, 'landing', 'reexec', 'old.jsonl');
    const fresh = join(fx.root, 'landing', 'reexec', 'other-push.jsonl');
    writeFileSync(stale, '');
    writeFileSync(fresh, '');
    const old = new Date(Date.now() - 48 * 3600 * 1000);
    utimesSync(stale, old, old);
    await fx.run('green');
    assert.equal(existsSync(stale), false);
    assert.equal(existsSync(fresh), true);
  });
});

test('a reused green that fails when re-executed on the landed commit is a red finding on that key; one that passes agrees', async t => {
  // The landed commit has the verdict commit's tree, so its key is the verdict's and reuse stands
  // in. The recipe also reads a file outside the repository, which no key can see. When that file
  // has changed since the verdict, the real re-execution on the landed commit fails: a disagreement.
  const root = mkdtempSync(resolve(tmpdir(), 'landing-reexec-e2e-'));
  const outside = mkdtempSync(resolve(tmpdir(), 'landing-reexec-host-'));
  t.after(() => {
    rmSync(root, { recursive: true, force: true });
    rmSync(outside, { recursive: true, force: true });
  });
  const behaviour = join(outside, 'behaviour.txt');
  const put = (path, text, options = {}) => {
    const absolute = resolve(root, path);
    mkdirSync(resolve(absolute, '..'), { recursive: true });
    writeFileSync(absolute, text, options);
  };
  const git = gitIn(root);
  const gateRunner = resolve(import.meta.dirname, 'gate-runner.mjs');
  put('justfile', `gate target:
    @GATE_ROOT="{{justfile_directory()}}" node ${JSON.stringify(gateRunner)} --target "{{target}}"

_fixture-gate:
    @env | grep -E '^(ELOHIM_SESSION_ID|ELOHIM_SESSION_OWNER_PID|FIXTURE_BEHAVIOUR)=' | sort > "$FIXTURE_BEHAVIOUR.session"
    @test "$(cat "$FIXTURE_BEHAVIOUR")" = ok
`);
  put('build-manifest.json', `${JSON.stringify({
    manifestVersion: '1.0',
    pipeline: 'fixture-pipeline',
    steps: { build: { inputs: { sources: ['fixture/fixture.txt'], buildProcess: [] } } },
    gate: { projects: { fixture: {
      dir: 'fixture', steps: ['build'],
      run: { kind: 'root-just', recipe: '_fixture-gate' },
    } } },
  }, null, 2)}\n`);
  put('fixture/fixture.txt', 'fixture input\n');
  put('genesis/orchestrator/gate-runner.mjs', readFileSync(gateRunner, 'utf8'));
  put('genesis/orchestrator/run-local-gate.sh', readFileSync(resolve(import.meta.dirname, 'run-local-gate.sh'), 'utf8'));
  put('bin/brit', `#!/bin/sh
printf '%s\n' '{"fingerprints":[{"step":"build","fingerprint":"fixture-fingerprint"}]}'
`, { mode: 0o755 });
  put('bin/brit-build-ref', '#!/bin/sh\nprintf \'%s\\n\' \'[]\'\n', { mode: 0o755 });
  put('.gitignore', '.worktrees/\n.eprfs/\n');
  git('init', '-q');
  git('add', '.');
  git('commit', '-qm', 'verdict commit');
  const verdictCommit = git('rev-parse', 'HEAD');
  git('commit', '-q', '--allow-empty', '-m', 'landed commit: same tree');
  const landed = git('rev-parse', 'HEAD');

  const gateEnv = {
    ...process.env,
    BRIT_BIN: resolve(root, 'bin/brit'),
    BRIT_BUILD_REF_BIN: resolve(root, 'bin/brit-build-ref'),
    GATE_RECORD: 'off', GATE_EVIDENCE: 'off', GATE_TASK: 'off', GATE_READING: 'off', GATE_PREFLIGHT: 'off',
    GATE_READ_SHADOW: 'off', GATE_GRADE: 'off', GATE_INPUTS: 'off', GATE_RECIPE_KEY: 'off', GATE_ORACLE: 'path',
    GATE_TAP: 'off', FIXTURE_BEHAVIOUR: behaviour,
  };
  const project = loadGateRegistry(root).get('fixture');
  const keyAt = commit => gateEvidence(project, { env: gateEnv, root, commit, cargoEnv: {}, spawn: spawnSync, warn: () => {} });
  const atLanded = keyAt(landed);
  assert.ok(atLanded.key, atLanded.line);
  assert.equal(atLanded.dirty, false, atLanded.line);
  assert.equal(keyAt(verdictCommit).key, atLanded.key, 'the landed commit shares the verdict\'s key, so reuse stands in');

  const VERDICT = `bafyrei${'b'.repeat(52)}`;
  const candidates = join(root, '.git', 'landing', 'reexec', 'pre-push-e2e.jsonl');
  mkdirSync(resolve(candidates, '..'), { recursive: true });
  const offer = childEnv => writeFileSync(candidates, `${JSON.stringify(reexecCandidate({
    project, gateCommit: landed, closure: atLanded.key, childEnv,
    decision: { reuse: true, row: { commit: verdictCommit, attestation: { builtAt: '2026-12-01T00:00:00Z' } } },
  }))}\n`);

  const PIN = 'd'.repeat(40);
  const MODULES = ['elohim/brit', 'elohim/rakia', 'sophia'];
  for (const module of MODULES) mkdirSync(join(root, module, '.git'), { recursive: true });
  const eprCalls = [];
  const spawn = (command, args, options = {}) => {
    if (command === 'pgrep') return { status: 1, stdout: '' };
    if (command === 'fixture-epr') {
      eprCalls.push(args);
      if (args.includes('--resolve-only')) {
        return { status: 0, stdout: JSON.stringify({
          verdict: VERDICT, project: 'fixture', closure: atLanded.key, commit: verdictCommit, device: 'did:key:fixture',
        }) };
      }
      return { status: 0 };
    }
    if (command === 'pnpm') return { status: 0 };
    // The fixture has no submodules: answer the pin reads as if this device held each one.
    if (command === 'git' && args.includes('ls-tree') && MODULES.includes(args.at(-1))) {
      return { status: 0, stdout: `160000 commit ${PIN}\t${args.at(-1)}\n` };
    }
    if (command === 'git' && args.at(-1) === `${PIN}^{commit}`) return { status: 0 };
    if (command === 'git' && args.includes('submodule')) {
      // Ask Git which checkout the update would use.
      const top = spawnSync('git', ['rev-parse', '--show-toplevel'], { ...options, stdio: 'pipe', encoding: 'utf8' });
      assert.equal(top.stdout.trim(), options.cwd);
      assert.ok(options.cwd.startsWith(join(root, '.worktrees', 'enrich-sample-')), options.cwd);
      return { status: 0 };
    }
    return spawnSync(command, args, options);
  };
  const lines = [];
  delete gateEnv.ELOHIM_SESSION_ID;
  delete gateEnv.ELOHIM_SESSION_OWNER_PID;
  const land = (session = {}, original = {}) => {
    offer(original);
    eprCalls.length = 0;
    return runLandingReexec({ candidates, landed, root, result: 'landed', target: 'dev' }, {
      env: {
        ...gateEnv, ...session, EPR_BIN: 'fixture-epr', GATE_REEXEC: 'on',
        GIT_DIR: join(root, '.git'), GIT_WORK_TREE: root,
        GIT_INDEX_FILE: join(root, '.git', 'index'), GIT_PREFIX: 'hook/',
        GATE_FENCE_ANSWER: '/gone/fence-answer.json', GATE_FENCE_ANSWER_SHA256: 'f'.repeat(64),
      },
      spawn,
      sample: (options, deps) => {
        assert.deepEqual(Object.keys(deps.env).filter(key => key.startsWith('GATE_FENCE_ANSWER')), []);
        return runEnrichSample(options, { ...deps, spawn });
      },
      write: text => lines.push(text),
    });
  };

  writeFileSync(behaviour, 'ok\n');
  const agrees = await land();
  assert.equal(agrees.state, 'green', lines.join(''));
  const green = eprCalls.find(args => !args.includes('--resolve-only'));
  assert.equal(green[green.indexOf('--outcome') + 1], 'green');

  const inputs = () => readFileSync(`${behaviour}.session`, 'utf8');
  assert.equal(inputs(), `FIXTURE_BEHAVIOUR=${behaviour}\n`);
  // Exercise the landing agent's actual save/restore block with a nonempty
  // caller, then observe the inputs inside the detached gate recipe.
  const caller = { ELOHIM_SESSION_ID: 'ordinary', ELOHIM_SESSION_OWNER_PID: String(process.pid) };
  const hook = readFileSync(resolve(import.meta.dirname, '../../.husky/pre-push.bash'), 'utf8');
  const block = hook.match(/  local -a sample_session=.*?export ELOHIM_SESSION_ID=.*?\n/s);
  assert.ok(block);
  const restored = spawnSync('bash', ['-c', `restore() {
${block[0]}
    env "\${sample_session[@]}" env -0
  }
  restore dummy pre-push-123-456-789`], { env: { ...gateEnv, ...caller }, encoding: 'utf8' });
  assert.equal(restored.status, 0, restored.stderr);
  const session = Object.fromEntries(restored.stdout.split('\0')
    .filter(entry => /^ELOHIM_SESSION_(ID|OWNER_PID)=/.test(entry)).map(entry => entry.split('=')));
  assert.deepEqual(session, caller);
  const direct = spawnSync('just', ['gate', 'fixture'], {
    cwd: root, env: { ...gateEnv, ...caller }, encoding: 'utf8',
  });
  assert.equal(direct.status, 0, direct.stderr);
  const original = inputs();
  assert.equal(original, `ELOHIM_SESSION_ID=ordinary\nELOHIM_SESSION_OWNER_PID=${process.pid}\nFIXTURE_BEHAVIOUR=${behaviour}\n`);
  rmSync(`${behaviour}.session`);
  assert.equal((await land(session, caller)).state, 'green', lines.join(''));
  assert.equal(inputs(), original);
  for (const changed of [{ ELOHIM_SESSION_OWNER_PID: String(process.ppid) }, { ELOHIM_SESSION_ID: 'other' }]) {
    const mismatch = await land({ ...caller, ...changed }, caller);
    assert.equal(mismatch.state, 'not-comparable', mismatch.line);
    assert.match(mismatch.line, /session inputs differ/);
    const unavailable = eprCalls.find(args => !args.includes('--resolve-only'));
    assert.equal(unavailable[unavailable.indexOf('--outcome') + 1], 'not-comparable');
  }

  const dead = await land({ ...caller, ELOHIM_SESSION_OWNER_PID: '2147483647' });
  assert.equal(dead.state, 'not-comparable');
  assert.match(dead.line, /owner unavailable/);
  const worker = { ELOHIM_SESSION_ID: 'pre-push-123-456-789', ELOHIM_SESSION_OWNER_PID: '123' };
  const legacy = await land(worker);
  assert.equal(legacy.state, 'not-comparable');
  assert.match(legacy.line, /worker replaced caller session/);
  assert.equal(eprCalls.length, 0);
  writeFileSync(behaviour, 'broken\n');
  const result = await land(session, caller);

  assert.equal(result.state, 'red', lines.join(''));
  assert.match(result.line, new RegExp(`^\\[reexec\\] RED finding on fixture key ${atLanded.key}: re-executed at ${landed.slice(0, 12)}`));
  const enrichment = eprCalls.find(args => !args.includes('--resolve-only'));
  assert.ok(enrichment, 'the comparison is recorded through the native writer');
  assert.equal(enrichment[enrichment.indexOf('--verdict') + 1], VERDICT);
  assert.equal(enrichment[enrichment.indexOf('--outcome') + 1], 'red');
  assert.match(enrichment[enrichment.indexOf('--method') + 1], new RegExp(`,at:${landed}$`));
  assert.equal(existsSync(candidates), false, 'the candidates file is consumed');

  // The record enrich.rs writes carries the verdict's project and closure; the grade reader of the
  // next run of this gate on this key lists it as a disagreement and the proposed table says no.
  const tally = countExecutions({
    project: 'fixture', key: atLanded.key,
    enrichments: [{ kind: 're-executed', outcome: 'red', project: 'fixture', closure: atLanded.key, device: 'did:key:fixture' }],
  });
  assert.equal(tally.disagreements.length, 1);
  assert.match(tally.disagreements[0], /^re-executed enrichment red/);
  assert.equal(wouldSuffice('leaf', tally).suffice, 'no');
});
