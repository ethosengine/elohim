import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, resolve } from 'node:path';

import { Given, Then, When } from '@cucumber/cucumber';

import { eprBinary } from './epr-binary.js';

const plan =
  'genesis/docs/superpowers/plans/2026-06-27-plural-mishpat-lenses-service-layer-plan.md';
const wave = 'genesis/docs/superpowers/plans/2026-06-27-plural-mishpat-lenses-wave1-plan.md';
const product = 'plural-lenses-remain-visible';
const review = 'planning-converges/Lenses';

interface LensRow {
  address: string;
  deviceState: string;
  waitingOn: string[];
  unsupportedTick: boolean;
}

interface LensJourney {
  lensRows: Record<string, LensRow>;
  ballotHandoff: boolean;
}

Given('the lens service plan records a storage gate pass and eleven checked claims', function () {
  const text = readFileSync(resolve('../..', plan), 'utf8');
  assert.match(text, /^status: claimed-not-verified$/m);
  assert.match(text, /gate:elohim-storage attestation success:true at bd7b1094a60a/);
  const history = Array.from(text.matchAll(/^- `\[([ x])\]` (PR\d+|S\d+) — /gm), m => m[1] + m[2]);
  assert.deepEqual(history, [
    'xPR1',
    'xPR2',
    'xPR3',
    ' PR5',
    'xS1',
    'xS2',
    'xS3',
    'xS4',
    'xS5',
    'xS6',
    'xS7',
    'xS8',
    ' S9',
  ]);
  assert.ok(text.includes('2026-06-27-lens-version-dag-epr-policy-dependency-design.md'));
  const current = text
    .split('## Original design and implementation record')[0]
    .replace(/\s+/g, ' ');
  for (const guard of [
    'Keep all heads visible',
    'SPECCED',
    'still says Draft',
    'lens_selections',
    'lens_verdicts',
    '`lenses.cid` to `entry_hash`',
    '`dht_anchor_hash` to `action_hash`',
    'before Wave-1 T7',
  ]) {
    assert.ok(current.includes(guard), guard);
  }
});

When(
  'I read the lens handoffs on a device with no claims',
  { timeout: 100_000 },
  function (this: LensJourney) {
    const root = mkdtempSync(resolve(tmpdir(), 'lens-flow-'));
    try {
      const atoms = [
        'genesis/agentic/.epr-meta/planning-converges',
        'elohim/elohim-storage/.epr-meta/' + product,
      ];
      for (const file of [
        plan,
        wave,
        '.claude/epr-meta/recipes.yaml',
        ...atoms.flatMap(atom => [atom + '.habit.md', atom + '.stations.md']),
      ]) {
        const target = resolve(root, file);
        mkdirSync(dirname(target), { recursive: true });
        copyFileSync(resolve('../..', file), target);
      }
      const report = JSON.parse(
        execFileSync(
          eprBinary,
          ['flow', 'stations', '--sprint', '--on', plan, '--root', root, '--json'],
          { encoding: 'utf8', timeout: 90_000 }
        )
      ) as { scopeIssues: string[]; stations: LensRow[] };
      assert.deepEqual(report.scopeIssues, []);
      assert.equal(report.stations.length, 5);
      this.lensRows = Object.fromEntries(report.stations.map(row => [row.address, row]));
      const ballot = product + '/T7';
      const contention = product + '/PR5';
      this.ballotHandoff = [
        [wave, '--dependencies', ballot],
        [plan, '--impact', contention],
      ].every(([file, direction, station]) => {
        const view = JSON.parse(
          execFileSync(
            eprBinary,
            [
              'flow',
              'planning',
              '--on',
              file,
              direction,
              '--station',
              station,
              '--root',
              root,
              '--json',
            ],
            { encoding: 'utf8', timeout: 90_000 }
          )
        ) as {
          truncated: boolean;
          closureHeld: boolean;
          relations: { items: { from: string; to: string; kind: string; required: boolean }[] };
        };
        assert.equal(view.truncated, false);
        if (station === ballot) assert.equal(view.closureHeld, true);
        return view.relations.items.some(
          edge =>
            edge.from === ballot &&
            edge.to === contention &&
            edge.kind === 'dependsOn' &&
            edge.required
        );
      });
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
);

Then(
  'all four product checks still lack a local claim despite the eleven historical marks',
  function (this: LensJourney) {
    for (const row of Object.values(this.lensRows).filter(r =>
      r.address.startsWith(product + '/')
    )) {
      assert.equal(row.deviceState, 'no claim');
      assert.equal(row.unsupportedTick, false);
    }
  }
);

Then(
  'conductor and storage checks can proceed while the version policy is unsettled',
  function (this: LensJourney) {
    for (const name of ['Conductor', 'Storage', 'PR5']) {
      assert.deepEqual(this.lensRows[product + '/' + name].waitingOn, []);
    }
  }
);

Then(
  'checking both schools on screen needs both results while planning can proceed independently',
  function (this: LensJourney) {
    assert.deepEqual(this.lensRows[review].waitingOn, []);
    assert.deepEqual(
      this.lensRows[product + '/Live'].waitingOn
        .map(item => item.split(' ')[0])
        .sort((a, b) => a.localeCompare(b)),
      [product + '/Conductor', product + '/Storage']
    );
  }
);

Then(
  'the ballot waits for the within-school check and that check lists the ballot as affected',
  function (this: LensJourney) {
    assert.equal(this.ballotHandoff, true);
  }
);
