import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { homedir } from 'node:os';
import { resolve } from 'node:path';

import { Given, Then, When } from '@cucumber/cucumber';

// The isolated operator harness owns the temporary stores. Bind only fixed,
// named tests and check the inventory, since cargo succeeds on zero matches.
type Proof =
  | 'offline_draw_and_repair'
  | 'checks_each_operation'
  | 'pressure_protects_existing_draws';
const results = new WeakMap<object, { proof: Proof; output: string }>();

Given('the isolated build graph rehearsal', function () {
  results.delete(this);
});

function rehearse(world: object, proof: Proof) {
  const cwd = resolve(process.cwd(), '../../bridges/jenkins');
  const pool = execFileSync(resolve(cwd, '../../genesis/agentic/bin/cargo-pool'), ['key'], {
    cwd,
    encoding: 'utf8',
  });
  const target = /^slot_dev=(.+)$/m.exec(pool)?.[1];
  assert.ok(target);
  const output = execFileSync(
    resolve(process.env.CARGO_HOME ?? resolve(homedir(), '.cargo'), 'bin/cargo'),
    ['test', '--locked', '--test', 'stewarded', proof, '--', '--exact', '--nocapture'],
    {
      cwd,
      encoding: 'utf8',
      timeout: 600_000,
      env: { ...process.env, CARGO_TARGET_DIR: target, CARGO_BUILD_JOBS: '2', RUSTFLAGS: '' },
    }
  );
  assert.match(output, /test result: ok\. 1 passed;/);
  results.set(world, { proof, output });
}

for (const [description, proof] of [
  ['the source goes offline before the developer requests the graph', 'offline_draw_and_repair'],
  [
    "the worker checks a missing grant, a withdrawn provider grant and a stranger's request",
    'checks_each_operation',
  ],
  [
    "the next deposit would exceed the provider's storage allowance",
    'pressure_protects_existing_draws',
  ],
  ['the rehearsal runs with separate stores for each participant', 'offline_draw_and_repair'],
] as const) {
  When(description, { timeout: 620_000 }, function () {
    rehearse(this, proof);
  });
}

Then('the worker refuses all three operations', function () {
  assert.equal(results.get(this)?.proof, 'checks_each_operation');
});
Then('storage pressure stops new deposits while the existing graph remains readable', function () {
  assert.equal(results.get(this)?.proof, 'pressure_protects_existing_draws');
});

interface Reading {
  rehearsal: boolean;
  artifact: string;
  observed: string;
  stageMs: number;
  cpuSeconds: number | null;
  memoryByteSeconds: number | null;
  energyWh: number | null;
  deliveredBytes: number;
  custodyByteSeconds: Record<string, number>;
  jenkinsFulfillments: number;
  replacementGrant: string;
  shortfall: { target: string; signal_kind: string };
  availability: { target: string; signal_kind: string };
  repairForReview: { action: string; raisedBy: string; resourceSpec: { classifiedAs: string[] } };
  verdict?: unknown;
}

function report(world: object): Reading {
  const result = results.get(world);
  assert.equal(result?.proof, 'offline_draw_and_repair');
  const line = result.output.split('\n').find(row => row.startsWith('{'));
  assert.ok(line);
  const reading = JSON.parse(line) as Reading;
  assert.equal(reading.rehearsal, true);
  return reading;
}

Then('the developer draws the exact graph from the stocked pantry alone', function () {
  assert.equal(
    report(this).artifact,
    'bafkr4igwwj3srr3lccopfx2w5ftylnmfs7puggwjactuwasj353hakuu64'
  );
});
Then("the developer's copy earns no custody and the worker earns no build verdict", function () {
  assert.equal(report(this).custodyByteSeconds['human:developer'], undefined);
  assert.equal(report(this).verdict, undefined);
});
Then('Jenkins stage time stays separate from unknown CPU and energy use', function () {
  const r = report(this);
  assert.equal(r.stageMs, 8668123);
  assert.deepEqual([r.cpuSeconds, r.memoryByteSeconds, r.energyWh], [null, null, null]);
});
Then('a partial draw and a retry leave one completed delivery to the developer', function () {
  assert.equal(report(this).deliveredBytes, 1179);
});
Then('the storage providers receive separate byte-time totals for verified custody', function () {
  assert.deepEqual(report(this).custodyByteSeconds, {
    'human:matthew': 11790,
    'human:jessica': 23580,
  });
});
Then('replaying the evidence leaves the same totals without settling a Jenkins claim', function () {
  assert.equal(report(this).observed, 'elohim-edge#1483');
  assert.equal(report(this).jenkinsFulfillments, 0);
});
Then(
  'damaged bytes are refused and Matthew sees a disk repair request for the affected promise',
  function () {
    const r = report(this);
    assert.equal(r.repairForReview.raisedBy, 'human:matthew');
    assert.deepEqual(r.repairForReview.resourceSpec.classifiedAs, ['repair:disk', r.artifact]);
  }
);
Then("the developer's temporary copy alone cannot clear the shortfall", function () {
  assert.equal(report(this).shortfall.signal_kind, 'algedonic-breach');
});
Then('Jessica restores the graph from that copy under her own grant', function () {
  const r = report(this);
  assert.notEqual(r.replacementGrant, r.shortfall.target);
  assert.ok(r.custodyByteSeconds['human:jessica'] > 0);
});
Then(
  'verified availability recovers while hardware replacement awaits steward review',
  function () {
    const r = report(this);
    assert.equal(r.availability.signal_kind, 'algedonic-recovered');
    assert.equal(r.availability.target, r.shortfall.target);
    assert.equal(r.repairForReview.action, 'work');
  }
);
