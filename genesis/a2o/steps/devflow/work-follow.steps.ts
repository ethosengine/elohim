import assert from 'node:assert/strict';
import { createInterface } from 'node:readline';

import { After, Given, Then } from '@cucumber/cucumber';

import {
  EPR,
  epr,
  eprJson,
  must,
  env,
  scenarioHouseholds,
  spawnTracked,
  waitFor,
} from './devices-share-one-berth.fixture.js';

interface Report {
  historyGap: boolean;
  baseline: boolean;
  rows: {
    device: string;
    subject: string;
    relation: string;
    currentView: boolean;
    evidence: string;
  }[];
  heads: Record<string, { seq: number; fresh: boolean; disclosure: boolean }>;
  changes?: string[];
}

const hookArgs = (id: string) => ['flow', 'presence', '--brief', '--session', id, '--json'];
const sessions = ['reader-A', 'reader-B'];

const readers = new WeakMap<
  object,
  {
    process: ReturnType<typeof spawnTracked>;
    latest?: Report;
    baselineSeen?: boolean;
    observedRemoval?: boolean;
    offerSeq?: number;
  }
>();

After({ tags: '@work-follow' }, async function () {
  const proc = readers.get(this)?.process;
  if (proc) {
    proc.child.kill();
    await proc.outcome;
  }
});

Given(
  'B is following dev-integration from a missing cursor',
  { timeout: 30_000 },
  async function () {
    const b = scenarioHouseholds.get(this)!.devices.B;
    const proc = spawnTracked(
      [
        EPR,
        'flow',
        'presence',
        '--brief',
        '--follow',
        '--on',
        'lane:dev-integration',
        '--since',
        'missing',
        '--json',
      ],
      { cwd: b.repo, env: env(b) }
    );
    readers.set(this, { process: proc });
    const reader = readers.get(this)!;
    const output = createInterface({ input: proc.child.stdout! });
    output.on('line', line => {
      const report = JSON.parse(line) as Report;
      reader.latest = report;
      if (report.baseline && report.historyGap) reader.baselineSeen = true;
      if (
        report.changes?.some(
          c => c.includes('no longer observed') && c.includes('lane:dev-integration')
        )
      )
        reader.observedRemoval = true;
    });
    await waitFor('comparable baseline after cursor gap', 20_000, () =>
      Boolean(reader.baselineSeen)
    );
  }
);

Then("B's running report shows the current offer from A", { timeout: 120_000 }, async function () {
  const { did } = scenarioHouseholds.get(this)!.devices.A;
  const reader = readers.get(this)!;
  await waitFor('current offer in stream', 90_000, () => {
    const report = reader.latest;
    if (!report?.heads[did]?.fresh || !report.heads[did].disclosure) return false;
    const offer = report.rows.find(
      r => r.device === did && r.relation === 'intends' && r.currentView
    );
    if (offer?.subject !== 'lane:dev-integration') return false;
    reader.offerSeq = report.heads[did].seq;
    return true;
  });
  const { B } = scenarioHouseholds.get(this)!.devices;
  for (const id of sessions) {
    const args = hookArgs(id);
    assert.equal(eprJson(B, args).baseline, true);
    assert.equal(must(epr(B, [...args, '--updates']), 'unchanged brief').stdout, '');
  }
});

Then(
  "B's report loses the offer on a newer verified binding without claiming completion",
  { timeout: 120_000 },
  async function () {
    const { did } = scenarioHouseholds.get(this)!.devices.A;
    const reader = readers.get(this)!;
    const seq = reader.offerSeq;
    assert.ok(seq !== undefined);
    await waitFor('replacement signed binding with no disclosure', 90_000, () => {
      const report = reader.latest;
      const head = report?.heads[did];
      return Boolean(
        report &&
        head?.fresh &&
        head.seq > seq &&
        !head.disclosure &&
        !report.rows.some(r => r.device === did && r.relation === 'intends') &&
        reader.observedRemoval
      );
    });
    const { B } = scenarioHouseholds.get(this)!.devices;
    for (const id of sessions) {
      const after = eprJson(B, [...hookArgs(id), '--updates']);
      assert.equal(after.baseline, false);
      assert.ok(
        (after.changes as string[]).includes(`no longer observed ${did} lane:dev-integration`)
      );
    }
  }
);
