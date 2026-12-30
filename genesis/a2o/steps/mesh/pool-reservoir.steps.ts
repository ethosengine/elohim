/** Isolated TCP peers. Supply the blob integration executable produced by
 * cargo test --locked --test blob --no-run in the storage cargo pool.
 */
import { strict as assert } from 'node:assert';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';

import { Given, Then, When } from '@cucumber/cucumber';

import type { E2EWorld } from '../../src/framework/world.js';

interface Evidence {
  beforeMissing: number;
  missing: number;
  receivedBytes: number;
  storedBytes: number;
  verified: boolean;
  remainingBytes: number;
  reserveBytes: number;
  outcome: string;
}

const trials = new WeakMap<E2EWorld, Evidence>();

function result(world: E2EWorld): Evidence {
  const facts = trials.get(world);
  assert.ok(facts, 'Missing native peer measurement');
  return facts;
}

async function run(world: E2EWorld, name: string) {
  const binary = process.env['ELOHIM_BLOB_TEST_BIN'];
  assert.ok(binary, 'Set ELOHIM_BLOB_TEST_BIN to the compiled storage blob integration executable');
  const { stdout } = await promisify(execFile)(
    binary,
    ['--exact', 'shard_frame_budget::' + name, '--nocapture'],
    { timeout: 120_000 }
  );
  assert.match(stdout, /test result: ok\. 1 passed/);
  const line = stdout.split('\n').find(row => row.startsWith('pool-evidence '));
  assert.ok(line);
  const payload = line.slice('pool-evidence '.length);
  const evidence = JSON.parse(payload) as Evidence;
  assert.equal(evidence.beforeMissing, 1);
  trials.set(world, evidence);
  world.attach(payload, 'application/json');
}

Given(
  'the workshop permits one library repair if enough space remains for its members',
  function (this: E2EWorld) {
    assert.ok(
      process.env['ELOHIM_BLOB_TEST_BIN'],
      'The isolated native peer drill requires ELOHIM_BLOB_TEST_BIN'
    );
  }
);

When(
  'a library peer disappears and the surviving peer sends the release to the workshop',
  { timeout: 130_000 },
  async function (this: E2EWorld) {
    await run(this, 'pool_restores_lost_copy');
  }
);

When(
  'the repair would take the workshop below its reserve',
  { timeout: 130_000 },
  async function (this: E2EWorld) {
    await run(this, 'pool_preserves_supplier_floor');
  }
);

Then(
  'the workshop reads the stored copy back and verifies its content address',
  function (this: E2EWorld) {
    const facts = result(this);
    assert.equal(facts.outcome, 'Restored');
    assert.equal(facts.verified, true);
    assert.ok(facts.storedBytes > 0);
  }
);

Then(
  'the library has two verified copies and the workshop keeps its reserve',
  function (this: E2EWorld) {
    const facts = result(this);
    assert.equal(facts.missing, 0);
    assert.ok(facts.remainingBytes >= facts.reserveBytes);
  }
);

Then(
  'the workshop recognizes the completed repair and spends no further capacity',
  function (this: E2EWorld) {
    const facts = result(this);
    assert.equal(facts.receivedBytes, facts.storedBytes);
  }
);

Then(
  'the library still needs a copy and the workshop receives no bytes',
  function (this: E2EWorld) {
    const facts = result(this);
    assert.equal(facts.outcome, 'Intent');
    assert.equal(facts.missing, 1);
    assert.equal(facts.receivedBytes, 0);
    assert.equal(facts.storedBytes, 0);
    assert.ok(facts.remainingBytes >= facts.reserveBytes);
  }
);
