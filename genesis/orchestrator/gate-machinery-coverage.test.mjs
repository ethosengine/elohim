// Every local gate in the deployed registry contributes to the X1 coverage census.
// Attested gates read an upstream result and have no local recipe to inventory.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { rmSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { runLegs } from './gate-machinery-leg.mjs';
import { recipeProgramInventoryAt } from './gate-recipe-key.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';
import { blobAt, git, gitEnv, SUITE_DIR, SUITE_LIST, suiteInventory } from './suite-inventory.mjs';
import { loadSuite, namedPlan, runSteps } from './suite-run.mjs';
import { laneWidth } from './test-lanes.mjs';

const root = fileURLToPath(new URL('../..', import.meta.url));
// Gates inventoried at a time. The legs share nothing but this repository's object store.
const LANES = laneWidth();

// Check the actual runner argv as well as the committed inventory. Each test
// and reporter must be in the view the carrier holds to its execution root.
test('F3b named dispatch binds each test and the reporter to the keyed view', t => {
  const commit = git(['rev-parse', '--verify', 'HEAD^{commit}'], { cwd: root }).trim();
  const listText = blobAt(root, commit, SUITE_LIST);
  const suite = loadSuite(listText);
  const inventory = suiteInventory({ root, commit, listText });
  const steps = namedPlan(suite, { view: '/view', scratch: '/scratch' });
  const reporter = join(SUITE_DIR, 'suite-skips.mjs');
  const inputs = [SUITE_LIST, reporter];
  let index = 0;
  for (const [groupIndex, group] of suite.groups.entries()) {
    const files = group.files.filter(entry => entry.reads).map(entry => entry.file);
    if (!files.length) continue;
    const step = steps[index++];
    assert.equal(step.runner, 'node', 'audit new named runners before widening dispatch');
    assert.equal(step.cmd, process.execPath);
    assert.equal(step.skips, '/scratch/skips/group-' + groupIndex + '.jsonl');
    assert.deepEqual(step.args, [
      '--test', '--test-isolation=process', '--test-reporter=spec', '--test-reporter-destination=stdout',
      '--test-reporter=/view/' + reporter, '--test-reporter-destination=' + step.skips, ...files,
    ]);
    for (const file of files) {
      assert.match(file, /^[\w.][\w./-]*\.test\.mjs$/, file);
      inputs.push(join(SUITE_DIR, file));
    }
  }
  assert.equal(index, steps.length);
  assert.ok(index > 0);
  assert.equal(new Set(inputs).size, inputs.length, 'no duplicate resolved inputs');
  const project = loadGateRegistry(root).get('orchestrator');
  const programs = recipeProgramInventoryAt(root, commit, project.run.recipe, {
    project, file: join(SUITE_DIR, 'justfile'), env: gitEnv(),
  });
  const recorded = new Set(programs.inputs.map(([path]) => path));
  assert.deepEqual(inputs.filter(path => !recorded.has(path)), [], 'missing named programs');
  assert.equal(programs.unavailable, null, 'all named programs and literal imports must be readable');
  assert.match(programs.digest || '', /^[0-9a-f]{64}$/, programs.unresolved.join('; '));

  // Replay the committed superproject blobs in memory, changing just one object ID per
  // probe. Submodule pins stay out of this fixture; the real inventory above resolves them.
  const rows = new Map(inventory.entries.map(e => [e.path, e]));
  const digest = changed => suiteInventory({ root, commit, listText, spawn(_cmd, args) {
    if (args[0] === 'config') return { status: 1 }; // fixture has no submodules
    assert.equal(args[0], 'ls-tree');
    const stdout = [...rows.values()].map(({ mode, oid, path }) =>
      mode + ' blob ' + (path === changed ? '0'.repeat(oid.length) : oid) + '\t' + path + '\0').join('');
    return { status: 0, stdout };
  } }).digest;
  rows.set('docs/undeclared.md', { mode: '100644', oid: '1'.repeat(commit.length), path: 'docs/undeclared.md' });
  const baseline = digest();
  assert.equal(digest('docs/undeclared.md'), baseline, 'unrelated Markdown stays outside the view');
  for (const path of inputs) {
    assert.match(rows.get(path)?.mode ?? '', /^100(644|755)$/, path);
    assert.notEqual(digest(path), baseline, path);
  }
  t.diagnostic(`${inputs.length - 2} named tests in ${index} groups plus suite list and skip reporter`);
});

test('F3b named dispatch filters files before constructing reporter options', () => {
  const files = ['suite-list.test.mjs', 'b.test.mjs'].map(file => ({ file, reads: [] }));
  const suite = { groups: [{ runner: 'node', files }] };
  const options = { view: '/tmp/job.test.root/checkout', scratch: '/tmp/job.test.root' };
  const [full] = namedPlan(suite, options);
  const [one] = namedPlan(suite, { ...options, only: files[0].file });
  assert.deepEqual(one.args, full.args.slice(0, -1));
  const run = runSteps([one], 'named', {
    cwd: join(root, SUITE_DIR), env: {}, spawn: () => ({ status: 0 }),
  });
  assert.equal(run.groups[0].files, 1, 'reporter flags are not test inputs');
  assert.throws(() => namedPlan(suite, { ...options, only: '--test' }), /not a named file/);
});

test('every registered local gate has a recipe inventory or an explicit coverage gap', async t => {
  const env = gitEnv();
  const head = spawnSync('git', ['rev-parse', '--verify', 'HEAD^{commit}'], { cwd: root, env, encoding: 'utf8' });
  assert.equal(head.status, 0, head.stderr);
  const commit = head.stdout.trim();
  const registry = loadGateRegistry(root);
  let local = 0;
  let attested = 0;
  const complete = [];
  const legs = [];
  for (const project of registry.values()) {
    const { kind, recipe } = project.run;
    if (kind === 'attested') { attested++; continue; }
    assert.ok(['just', 'root-just'].includes(kind) && recipe, project.name + ' needs a declared recipe reader');
    local++;
    const file = kind === 'just' ? join(project.dir, 'justfile') : 'justfile';
    legs.push({ kind: 'registered', name: project.name, root, commit, recipe, options: { project, file, env } });
  }
  const answers = await runLegs(legs, LANES);
  assert.equal(answers.length, local);
  for (const [index, project] of legs.entries()) {
    const { inventory, machinery } = answers[index];
    if (!inventory.digest) {
      assert.ok(inventory.unresolved.some(reason => typeof reason === 'string' && reason.length), project.name);
      continue;
    }
    assert.deepEqual(inventory.unresolved, [], project.name);
    // A resolved recipe can support equality only when the complete shared runner is readable here.
    assert.equal(machinery.programs.digest, inventory.digest, project.name);
    assert.equal(Boolean(machinery.digest), !machinery.unavailable && !machinery.unresolved.length, project.name);
    if (machinery.digest) {
      assert.match(machinery.digest, /^[0-9a-f]{64}$/);
      complete.push(project.name);
    }
  }
  assert.ok(local > 0);
  t.diagnostic(`${complete.length}/${local} local gate machinery inventories complete (${complete.join(', ') || 'none'}); ${attested} attested gates`);
});

// F3 slice 1, item 4: the carried-coverage floor. These gates' execution-root checks are COVERED at
// this commit; a change that withholds coverage from any of them fails here, not at a carrier's
// first decline. Raise the floor as gates join it; lowering it is a governance change.
// A measurement is not here: this suite's view does not hold its packages (gate-tree-view.mjs treeGraphs).
const COVERED_FLOOR = [
  'doorway', 'elohim-error', 'elohim-placement', 'elohim-settings', 'elohim-storage', 'eprfs', 'eprfs-live-corpus', 'epr-ts', 'genesis',
  'orchestrator', 'orchestrator-tree', 'reach-drift', 'rust-style-checker', 'schema-dna', 'seam-contracts', 'steward-node',
];

/** A carried gate's checks as the carrier makes them: held-tool-watch's carry_watch_env over this
 * process's environment and a real private bytecode prefix, then _carry_gate_env with the grant and
 * claim; for each floor gate, the watcher's own expectation call (_EXEC_ROOT_PROGRAM, with the
 * child environment exec_root_start builds). `inventoryEnv` is what that program hands the
 * inventory: the same environment without EPR_BIN and HELD_TOOL_CARRY_*. Not gitEnv(): that drops
 * the homes, the carried settings and the prefix, so it could pass while the watcher refuses. */
function watcherRun(t, commit) {
  const program = [
    'import json, os, runpy, sys',
    'from concurrent.futures import ThreadPoolExecutor',
    'from unittest import mock',
    'W = runpy.run_path(sys.argv[1])',
    'root, commit, projects = sys.argv[2], sys.argv[3], json.loads(sys.argv[4])',
    'pycache = W["_private_pycache"]()',
    'with mock.patch.dict(os.environ, W["carry_watch_env"](os.environ, pycache), clear=True):',
    '    env = W["_carry_gate_env"](os.path.join(root, ".no-device-head-epr"))',
    'env.update({"GATE_CARRY_GRANT": "bafyreigrant", "GATE_CARRY_COMMITMENT": "bafyreicommitment"})',
    'def expectation(project):',
    '    child = dict(env)',
    '    child.update({"HELD_TOOL_CARRY_PROJECT": project, "HELD_TOOL_CARRY_TRUSTED_ROOT": root,',
    '                  "HELD_TOOL_CARRY_CANDIDATE_COMMIT": commit, "HELD_TOOL_CARRY_EXEC_ROOT": commit})',
    '    try:',
    '        return W["_json_call"](W["run_command"], W["_node_eval_argv"](W["_EXEC_ROOT_PROGRAM"]),',
    '                               timeout=600, cwd=root, env=child)',
    '    except RuntimeError as error:',
    '        return {"ok": False, "why": str(error)}',
    'with ThreadPoolExecutor(int(sys.argv[5])) as pool:',
    '    answers = dict(zip(projects, pool.map(expectation, projects)))',
    'print(json.dumps({"env": env, "pycache": pycache, "answers": answers, "left": sorted(os.listdir(pycache))}))',
  ].join('\n');
  const r = spawnSync('python3', ['-I', '-c', program, join(root, 'genesis/agentic/bin/held-tool-watch'), root, commit,
    JSON.stringify(COVERED_FLOOR), String(LANES)], { encoding: 'utf8', env: process.env, maxBuffer: 1 << 26 });
  assert.equal(r.status, 0, r.stderr);
  const out = JSON.parse(r.stdout.trim().split('\n').pop());
  t.after(() => rmSync(out.pycache, { recursive: true, force: true }));
  assert.equal(out.env.PYTHONPYCACHEPREFIX, out.pycache);
  assert.deepEqual(out.left, [], 'the checks leave the private prefix empty');
  const inventoryEnv = Object.fromEntries(Object.entries(out.env)
    .filter(([name]) => !name.startsWith('HELD_TOOL_CARRY_') && name !== 'EPR_BIN'));
  return { env: inventoryEnv, answers: out.answers };
}

test('the coverage floor: each floor gate has a complete machinery inventory and a COVERED expectation at HEAD, as the watcher reads it and in gitEnv()', async t => {
  const head = spawnSync('git', ['rev-parse', '--verify', 'HEAD^{commit}'], { cwd: root, env: gitEnv(), encoding: 'utf8' });
  assert.equal(head.status, 0, head.stderr);
  const commit = head.stdout.trim();
  const registry = loadGateRegistry(root);
  const watcher = watcherRun(t, commit);
  for (const name of COVERED_FLOOR) {
    const answer = watcher.answers[name];
    assert.equal(answer?.ok, true, `the watcher's expectation call, ${name}: ${answer?.why}`);
    assert.equal(answer.execRoot, commit);
  }
  const legs = [];
  for (const [label, env] of [['the watcher\'s carried environment', watcher.env], ['gitEnv()', gitEnv()]]) {
    for (const name of COVERED_FLOOR) {
      const project = registry.get(name);
      assert.ok(project, `${name} is registered`);
      const file = project.run.kind === 'just' ? join(project.dir, 'justfile') : 'justfile';
      legs.push({ kind: 'floor', label, name, root, commit, recipe: project.run.recipe, options: { project, file, env } });
    }
  }
  const answers = await runLegs(legs, LANES);
  assert.equal(answers.length, 2 * COVERED_FLOOR.length);
  for (const [index, { label, name }] of legs.entries()) {
    const { machinery, expectation } = answers[index];
    assert.match(machinery.digest || '', /^[0-9a-f]{64}$/, `${label}, ${name}: ${machinery.unavailable || machinery.unresolved.join('; ')}`);
    assert.equal(expectation.ok, true, `${label}, ${name}: ${expectation.why}`);
  }
});
