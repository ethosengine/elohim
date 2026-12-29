import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';

import { Given, Then, When } from '@cucumber/cucumber';

interface Reading {
  both_observed: boolean;
  approvals: Record<string, string>;
  responses: Record<string, string>;
  query: { proposal: string; collectives: string[]; action: string };
  unresolved: number;
  closed: boolean;
  observed_at_us: number;
}
interface Walk {
  trial: string;
  transport: boolean;
  proposalCid: string;
  first: string;
  second: string;
  dissent: string;
  disputed: Reading;
  before: Reading;
  after: Reading;
  comparison: {
    shared: Record<string, boolean>;
    rightOnly: Record<string, boolean>;
    review: { type: string };
  };
  predicates: Record<string, string>;
}

Given(
  'the growers and kitchen meet over libp2p and iroh without a doorway',
  { timeout: 1_200_000 },
  function (this: Walk) {
    if (!process.env.MEANING_TRANSPORT_TEST) return 'skipped';
    const out = execFileSync(resolve('scripts/meaning-fixture.sh'), [], {
      encoding: 'utf8',
      timeout: 1_190_000,
      maxBuffer: 4194304,
    });
    const row = out.split('\n').find(line => line.startsWith('{"trial":"meaning@1"'));
    assert.ok(row, 'No completed trial');
    Object.assign(this, JSON.parse(row));
    assert.equal(this.transport, true);
    assert.equal(new Set(this.before.query.collectives).size, 2);
  }
);
Given('the kitchen disputes one reported delivery', function (this: Walk) {
  assert.equal(this.disputed.responses[this.dissent], 'reject');
  assert.equal(this.disputed.both_observed, false);
});
When('both stewards approve counting reports for the same reconciliation', function (this: Walk) {
  assert.equal(this.before.query.proposal, this.proposalCid);
  assert.equal(this.before.both_observed, true);
});
Then(
  'the third peer can trace the count of one report to the two definitions and votes',
  function (this: Walk) {
    const byId = (a: string, b: string) => a.localeCompare(b);
    assert.deepEqual(
      Object.values(this.before.approvals).sort(byId),
      [this.first, this.second].sort(byId)
    );
    assert.deepEqual(
      Object.keys(this.comparison.shared).map(id => this.predicates[id]),
      ['A delivery was reported']
    );
  }
);
Then(
  'a reported delivery alone earns no acceptance or right to draw supplies',
  function (this: Walk) {
    assert.deepEqual(
      Object.keys(this.comparison.rightOnly).map(id => this.predicates[id]),
      ['The kitchen accepted the delivery']
    );
    assert.equal(this.comparison.review.type, 'refer');
  }
);
When('a steward withdraws while the third peer is offline', function (this: Walk) {
  assert.deepEqual(this.before.query, this.after.query);
  assert.ok(this.after.observed_at_us > this.before.observed_at_us);
});
Then(
  'the returning peer can explain the earlier count and cannot use the withdrawn agreement to count a new report',
  function (this: Walk) {
    assert.equal(this.after.both_observed, false);
    assert.equal(this.after.closed, false);
    assert.equal(this.after.unresolved, 0);
    assert.deepEqual(Object.values(this.after.approvals), [this.first]);
  }
);
