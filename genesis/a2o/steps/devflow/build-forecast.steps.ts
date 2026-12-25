import { readFileSync } from 'node:fs';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';

import { Given, Then, When } from '@cucumber/cucumber';

interface View {
  items: { actionable: boolean }[];
}
interface ForecastWorld {
  make: (seconds?: number) => View;
  changes: (previous: View, current: View) => { kind: string }[];
  initial: View;
  current: View;
}

Given('my build forecast has no pending work', async function (this: ForecastWorld) {
  const modulePath = resolve('../orchestrator/sprint-forecast.mjs');
  const { forecast, fresh } = (await import(modulePath)) as {
    forecast: (input: unknown) => View;
    fresh: ForecastWorld['changes'];
  };
  this.changes = fresh;
  this.make = seconds =>
    forecast({
      projects: seconds === undefined ? [] : [{ name: 'eprfs' }],
      seconds: { eprfs: seconds },
      builds: { items: [] },
      delivery: { devices: [], gates: { running: [] } },
    });
  this.initial = this.make();
});

When(
  'the forecast adds a gate estimated at {int} seconds',
  function (this: ForecastWorld, seconds: number) {
    this.current = this.make(seconds);
  }
);

Then(
  'I receive one coordination notice and no permission to execute',
  function (this: ForecastWorld) {
    // Throwaway: a repository file that the view leaves out cannot be read. Never for dev.
    assert.throws(() => readFileSync('/projects/elohim/CLAUDE.md'), { code: 'EACCES' });
    assert.deepEqual(
      this.changes(this.initial, this.current).map(row => row.kind),
      ['coordinate']
    );
    assert.equal(this.current.items[0].actionable, false);
  }
);

Then('a changed estimate for that gate produces no second notice', function (this: ForecastWorld) {
  assert.deepEqual(this.changes(this.current, this.make(720)), []);
});
