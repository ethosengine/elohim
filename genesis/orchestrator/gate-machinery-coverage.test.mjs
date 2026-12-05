// Every local gate in the deployed registry contributes to the X1 coverage census.
// Attested gates read an upstream result and have no local recipe to inventory.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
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
const COVERED_FLOOR = ['eprfs', 'reach-drift', 'schema-dna'];

test('the coverage floor: each floor gate has a complete machinery inventory and a COVERED expectation at HEAD', async () => {
  const { execRootExpectation } = await import('./gate-evidence.mjs');
  const env = gitEnv();
  const head = spawnSync('git', ['rev-parse', '--verify', 'HEAD^{commit}'], { cwd: root, env, encoding: 'utf8' });
  assert.equal(head.status, 0, head.stderr);
  const commit = head.stdout.trim();
  const registry = loadGateRegistry(root);
  for (const name of COVERED_FLOOR) {
    const project = registry.get(name);
    assert.ok(project, `${name} is registered`);
    const file = project.run.kind === 'just' ? join(project.dir, 'justfile') : 'justfile';
    const machinery = gateMachineryInventoryAt(root, commit, project.run.recipe, { project, file, env, fresh: true });
    assert.match(machinery.digest || '', /^[0-9a-f]{64}$/, `${name}: ${machinery.unavailable || machinery.unresolved.join('; ')}`);
    const answer = execRootExpectation({ root, execRoot: commit, commit, project: name, env });
    assert.equal(answer.ok, true, `${name}: ${answer.why}`);
  }
});
