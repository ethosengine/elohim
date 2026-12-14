// Every local gate in the deployed registry contributes to the X1 coverage census.
// Attested gates read an upstream result and have no local recipe to inventory.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { rmSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { gateMachineryInventoryAt, recipeProgramInventoryAt } from './gate-recipe-key.mjs';
import { loadGateRegistry } from './pipeline-registry.mjs';
import { gitEnv } from './suite-inventory.mjs';

const root = fileURLToPath(new URL('../..', import.meta.url));

test('every registered local gate has a recipe inventory or an explicit coverage gap', t => {
  const env = gitEnv();
  const head = spawnSync('git', ['rev-parse', '--verify', 'HEAD^{commit}'], { cwd: root, env, encoding: 'utf8' });
  assert.equal(head.status, 0, head.stderr);
  const commit = head.stdout.trim();
  const registry = loadGateRegistry(root);
  let local = 0;
  let attested = 0;
  const complete = [];
  for (const project of registry.values()) {
    const { kind, recipe } = project.run;
    if (kind === 'attested') { attested++; continue; }
    assert.ok(['just', 'root-just'].includes(kind) && recipe, project.name + ' needs a declared recipe reader');
    local++;
    const file = kind === 'just' ? join(project.dir, 'justfile') : 'justfile';
    const options = { project, file, env };
    const inventory = recipeProgramInventoryAt(root, commit, recipe, options);
    if (!inventory.digest) {
      assert.ok(inventory.unresolved.some(reason => typeof reason === 'string' && reason.length), project.name);
      continue;
    }
    assert.deepEqual(inventory.unresolved, [], project.name);
    // A resolved recipe can support equality only when the complete shared runner is readable here.
    const machinery = gateMachineryInventoryAt(root, commit, recipe, options);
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
const COVERED_FLOOR = ['doorway', 'elohim-storage', 'eprfs', 'eprfs-live-corpus', 'reach-drift', 'schema-dna', 'steward-node'];

/** A carried gate's checks as the carrier makes them: held-tool-watch's carry_watch_env over this
 * process's environment and a real private bytecode prefix, then _carry_gate_env with the grant and
 * claim; for each floor gate, the watcher's own expectation call (_EXEC_ROOT_PROGRAM, with the
 * child environment exec_root_start builds). `inventoryEnv` is what that program hands the
 * inventory: the same environment without EPR_BIN and HELD_TOOL_CARRY_*. Not gitEnv(): that drops
 * the homes, the carried settings and the prefix, so it could pass while the watcher refuses. */
function watcherRun(t, commit) {
  const program = [
    'import json, os, runpy, sys',
    'from unittest import mock',
    'W = runpy.run_path(sys.argv[1])',
    'root, commit, projects = sys.argv[2], sys.argv[3], json.loads(sys.argv[4])',
    'pycache = W["_private_pycache"]()',
    'with mock.patch.dict(os.environ, W["carry_watch_env"](os.environ, pycache), clear=True):',
    '    env = W["_carry_gate_env"](os.path.join(root, ".no-device-head-epr"))',
    'env.update({"GATE_CARRY_GRANT": "bafyreigrant", "GATE_CARRY_COMMITMENT": "bafyreicommitment"})',
    'answers = {}',
    'for project in projects:',
    '    child = dict(env)',
    '    child.update({"HELD_TOOL_CARRY_PROJECT": project, "HELD_TOOL_CARRY_TRUSTED_ROOT": root,',
    '                  "HELD_TOOL_CARRY_CANDIDATE_COMMIT": commit, "HELD_TOOL_CARRY_EXEC_ROOT": commit})',
    '    try:',
    '        answers[project] = W["_json_call"](W["run_command"], W["_node_eval_argv"](W["_EXEC_ROOT_PROGRAM"]),',
    '                                           timeout=600, cwd=root, env=child)',
    '    except RuntimeError as error:',
    '        answers[project] = {"ok": False, "why": str(error)}',
    'print(json.dumps({"env": env, "pycache": pycache, "answers": answers, "left": sorted(os.listdir(pycache))}))',
  ].join('\n');
  const r = spawnSync('python3', ['-I', '-c', program, join(root, 'genesis/agentic/bin/held-tool-watch'), root, commit,
    JSON.stringify(COVERED_FLOOR)], { encoding: 'utf8', env: process.env, maxBuffer: 1 << 26 });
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
  const { execRootExpectation } = await import('./gate-evidence.mjs');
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
  for (const [label, env] of [['the watcher\'s carried environment', watcher.env], ['gitEnv()', gitEnv()]]) {
    for (const name of COVERED_FLOOR) {
      const project = registry.get(name);
      assert.ok(project, `${name} is registered`);
      const file = project.run.kind === 'just' ? join(project.dir, 'justfile') : 'justfile';
      const machinery = gateMachineryInventoryAt(root, commit, project.run.recipe, { project, file, env, fresh: true });
      assert.match(machinery.digest || '', /^[0-9a-f]{64}$/, `${label}, ${name}: ${machinery.unavailable || machinery.unresolved.join('; ')}`);
      const answer = execRootExpectation({ root, execRoot: commit, commit, project: name, env });
      assert.equal(answer.ok, true, `${label}, ${name}: ${answer.why}`);
    }
  }
});
