import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { resolve } from 'node:path';

import { Given, Then, When } from '@cucumber/cucumber';

import { eprBinary } from './epr-binary.js';

const plan = 'genesis/docs/superpowers/plans/2026-12-26-doorway-naming-plan.md';
interface FlowPage {
  scope: string;
  stations: { total: number; items: { address: string }[]; nextOffset: number; omitted: number };
  links: { items: string[] };
  summary: {
    device: Record<string, number>;
    household: Record<string, number>;
    observer: string | null;
  };
}

function read(offset: number): FlowPage {
  return JSON.parse(
    execFileSync(
      eprBinary,
      [
        'flow',
        'planning',
        '--on',
        plan,
        '--limit',
        '2',
        '--offset',
        String(offset),
        '--root',
        resolve(process.cwd(), '../..'),
        '--json',
      ],
      { encoding: 'utf8', timeout: 180_000 }
    )
  ) as FlowPage;
}

interface Journey {
  plan: string;
  page: FlowPage;
}

Given('I start with the doorway naming plan', function (this: Journey) {
  this.plan = plan;
});

When('I ask for two stations from that plan', { timeout: 190_000 }, function (this: Journey) {
  this.page = read(0);
  assert.equal(this.page.scope, this.plan);
});

Then('the page lists exactly two doorway naming stations', function (this: Journey) {
  assert.equal(this.page.stations.items.length, 2);
  for (const row of this.page.stations.items)
    assert.match(row.address, /^doorway-failover\/Naming-/);
});

Then('I can see how many stations remain and where to continue', function (this: Journey) {
  const { total, omitted, nextOffset } = this.page.stations;
  assert.ok(total >= 6);
  assert.equal(omitted, total - 2);
  assert.equal(nextOffset, 2);
});

Then('the view separates local evidence from household evidence', function (this: Journey) {
  const { summary, stations } = this.page;
  assert.ok('observer' in summary);
  for (const counts of [summary.device, summary.household]) {
    assert.equal(
      Object.values(counts).reduce((sum, n) => sum + n, 0),
      stations.total
    );
  }
});

Then('I can follow a link to the broader continuity plan', function (this: Journey) {
  assert.ok(
    this.page.links.items.some(link => link.endsWith('doorway-federated-continuity-roadmap.md'))
  );
});
