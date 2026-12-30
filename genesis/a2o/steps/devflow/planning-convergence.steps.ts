import { strict as assert } from 'node:assert';
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, resolve } from 'node:path';

import { Given, Then, When } from '@cucumber/cucumber';

import { git as fixtureGit } from './devices-share-one-berth.fixture.js';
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
  assert.equal(total, 9);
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

interface Handoffs extends Journey {
  predecessors: Record<string, string[]>;
  roadmap: FlowPage;
}

When(
  'I inspect the naming dependencies with an empty ledger',
  { timeout: 190_000 },
  function (this: Handoffs) {
    const roadmap =
      'genesis/docs/superpowers/plans/2026-08-23-doorway-federated-continuity-roadmap.md';
    const root = mkdtempSync(resolve(tmpdir(), 'naming-flow-'));
    const inspect = (...args: string[]) =>
      JSON.parse(
        execFileSync(eprBinary, ['flow', ...args, '--root', root, '--json'], {
          encoding: 'utf8',
          timeout: 90000,
        })
      );
    try {
      for (const file of [
        this.plan,
        roadmap,
        '.claude/epr-meta/recipes.yaml',
        'doorway/doorway-service/.epr-meta/doorway-failover.habit.md',
        'doorway/doorway-service/.epr-meta/doorway-failover.stations.md',
      ]) {
        const target = resolve(root, file);
        mkdirSync(dirname(target), { recursive: true });
        copyFileSync(resolve('../..', file), target);
      }
      const report = inspect('stations', '--sprint', '--on', this.plan);
      assert.deepEqual(report.scopeIssues, []);
      const name = (address: string) =>
        address.split(' ')[0].replace(/^doorway-failover\/Naming-/, '');
      this.predecessors = Object.fromEntries(
        report.stations.map((row: { address: string; waitingOn: string[] }) => [
          name(row.address),
          row.waitingOn.map(name).sort((a, b) => a.localeCompare(b)),
        ])
      );
      this.page = inspect('planning', '--on', this.plan, '--limit', '2');
      this.roadmap = inspect('planning', '--on', roadmap);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
);

Then(
  'design comes first and authority and deployment can then proceed in parallel',
  function (this: Handoffs) {
    assert.equal(this.page.stations.items[0].address, 'doorway-failover/Naming-design');
    const p = this.predecessors;
    assert.deepEqual(p.design, []);
    assert.deepEqual(p.authority, ['design']);
    assert.deepEqual(p.deployment, ['design']);
  }
);

Then(
  'authority must precede publication, resolution and the lesson continuity check',
  function (this: Handoffs) {
    const p = this.predecessors;
    assert.deepEqual(p.publication, ['authority']);
    assert.deepEqual(p.resolution, ['publication']);
    assert.deepEqual(p.continuity, ['resolution']);
  }
);

Then(
  'one deployment supports both the relay week and the fresh hub check',
  function (this: Handoffs) {
    assert.deepEqual(this.predecessors.relay, ['deployment']);
    assert.deepEqual(this.predecessors.resolvers, ['deployment']);
  }
);

Then('the final cutover requires continuity and both deployment checks', function (this: Handoffs) {
  assert.deepEqual(this.predecessors.independent, ['continuity', 'relay', 'resolvers']);
});

Then(
  'the broader continuity plan links back to naming without inheriting its stations',
  function (this: Handoffs) {
    assert.ok(this.roadmap.links.items.includes(this.plan));
    assert.equal(this.roadmap.stations.total, 0);
  }
);

interface MeaningJourney {
  sources: string[];
  reading: {
    proposalCid: string;
    authority: string;
    sourcesLocated: boolean[];
    proposal: { predicates: Record<string, string> };
    comparison: {
      leftToRight: string;
      shared: Record<string, boolean>;
      rightOnly: Record<string, boolean>;
    };
  };
  ledgerWritten: boolean;
}

Given(
  'a second device found one build job without prompting and a live session agreed to run it',
  function (this: MeaningJourney) {
    this.sources = [
      'genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md',
      'genesis/orchestrator/.epr-meta/sprint-lands-each-closure-once.habit.md',
    ].map(file => resolve('../..', file));
  }
);

When(
  'I compare that reading with execution without a live session',
  { timeout: 190_000 },
  function (this: MeaningJourney) {
    const root = mkdtempSync(resolve(tmpdir(), 'meaning-'));
    try {
      this.reading = JSON.parse(
        execFileSync(
          eprBinary,
          [
            'flow',
            'meaning',
            'explain',
            resolve(
              '../../genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md.meaning.json'
            ),
            ...this.sources,
            '--root',
            root,
            '--json',
          ],
          { encoding: 'utf8' }
        )
      );
      const legacy =
        'genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md';
      const habit = 'genesis/orchestrator/.epr-meta/sprint-lands-each-closure-once';
      for (const file of [
        legacy,
        legacy + '.meaning.json',
        habit + '.habit.md',
        habit + '.stations.md',
        '.claude/epr-meta/recipes.yaml',
        '.claude/epr-meta/measures.yaml',
      ]) {
        const dest = resolve(root, file);
        mkdirSync(dirname(dest), { recursive: true });
        copyFileSync(resolve('../..', file), dest);
      }
      const scoped = JSON.parse(
        execFileSync(
          eprBinary,
          [
            'flow',
            'planning',
            '--on',
            legacy,
            '--convergence',
            '--limit',
            '1',
            '--root',
            root,
            '--json',
          ],
          { encoding: 'utf8', timeout: 90000 }
        )
      ).convergence.meaning;
      assert.equal(scoped.proposalCid, this.reading.proposalCid);
      assert.deepEqual(scoped.sourcesLocated, this.reading.sourcesLocated);
      assert.equal(scoped.authority, 'unverified');
      assert.equal(scoped.peerHistory, null);
      assert.equal(scoped.relation, this.reading.comparison.leftToRight);
      assert.equal(scoped.rightOnly.items[0].label, 'No live session acknowledged execution');
      assert.equal(scoped.rightOnly.items[0].required, true);
      assert.equal(scoped.left.passage, undefined);
      this.ledgerWritten = existsSync(resolve(root, '.eprfs/status/flows.jsonl'));
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
);

Then(
  'I count one unprompted discovery and have no proof of execution without a live session',
  function (this: MeaningJourney) {
    const { comparison, proposal, sourcesLocated } = this.reading;
    assert.deepEqual(sourcesLocated, [true, true]);
    assert.equal(comparison.leftToRight, 'broader');
    const labels = (group: Record<string, boolean>) =>
      Object.keys(group).map(id => proposal.predicates[id]);
    assert.deepEqual(labels(comparison.shared), [
      'A sibling discovered the work without a requester cue',
    ]);
    assert.deepEqual(labels(comparison.rightOnly), ['No live session acknowledged execution']);
  }
);

Then('the comparison changes no station acceptance', function (this: MeaningJourney) {
  assert.equal(this.reading.authority, 'unverified');
  assert.equal(this.ledgerWritten, false);
});

let convergence: {
  authority: string;
  advice: string[];
  fidelity: { total: number | null };
  progress: { device: unknown; household: unknown; total: number };
  findings: { items: unknown[] };
};

When('I ask for convergence with one station per page', { timeout: 190_000 }, function () {
  const result = JSON.parse(
    execFileSync(
      eprBinary,
      [
        'flow',
        'planning',
        '--on',
        plan,
        '--convergence',
        '--limit',
        '1',
        '--root',
        resolve(process.cwd(), '../..'),
        '--json',
      ],
      { encoding: 'utf8', timeout: 180_000 }
    )
  );
  convergence = result.convergence;
  assert.equal(result.stations.items.length, 1);
  assert.equal(convergence.progress.total, result.stations.total);
});

Then(
  'I see one station and a progress summary for all nine, with no measure of how much original scope survived',
  function () {
    assert.equal(convergence.progress.total, 9);
    assert.equal(convergence.fidelity.total, null);
    assert.ok(convergence.findings.items.length <= 1);
    assert.ok(convergence.advice.includes('insufficient evidence'));
  }
);

Then(
  'the reading separates local progress from household reports and grants no acceptance',
  function () {
    assert.ok(convergence.progress.device);
    assert.ok(convergence.progress.household);
    assert.equal(convergence.authority, 'advisory');
  }
);

interface TickComparison extends Journey {
  readings: { total: number; device: { legible: number; counts: Record<string, number> } }[];
}

When(
  'I mark the design complete in a copy with no delivery evidence',
  { timeout: 190_000 },
  function (this: TickComparison) {
    const root = mkdtempSync(resolve(tmpdir(), 'naming-tick-'));
    try {
      for (const file of [
        this.plan,
        '.claude/epr-meta/recipes.yaml',
        '.claude/epr-meta/measures.yaml',
        'doorway/doorway-service/.epr-meta/doorway-failover.habit.md',
        'doorway/doorway-service/.epr-meta/doorway-failover.stations.md',
      ]) {
        const target = resolve(root, file);
        mkdirSync(dirname(target), { recursive: true });
        copyFileSync(resolve('../..', file), target);
      }
      // A draft declaration is itself illegible. Pin all nine before challenging one tick.
      for (const args of [
        ['init', '-q'],
        [
          'add',
          this.plan,
          'doorway/doorway-service/.epr-meta/doorway-failover.habit.md',
          'doorway/doorway-service/.epr-meta/doorway-failover.stations.md',
        ],
        ['commit', '-qm', 'Declare naming stations in the fixture'],
      ]) {
        const result = fixtureGit(root, args);
        assert.equal(result.status, 0, result.stderr);
      }
      const source = resolve(root, this.plan);
      const original = readFileSync(source, 'utf8');
      assert.ok(original.includes('- [ ] **Naming-design**'));
      writeFileSync(source, original.replace('- [ ] **Naming-design**', '- [x] **Naming-design**'));
      this.readings = [['--on', this.plan], ['--inventory']].map(
        args =>
          JSON.parse(
            execFileSync(
              eprBinary,
              ['flow', 'planning', ...args, '--root', root, '--convergence', '--json'],
              { encoding: 'utf8', timeout: 90000 }
            )
          ).convergence.progress
      );
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
);

Then(
  'the plan and the inventory both show eight of nine stations with a clear local status',
  function (this: TickComparison) {
    assert.equal(this.readings.length, 2);
    for (const view of this.readings) {
      assert.equal(view.total, 9);
      assert.equal(view.device.legible, 8);
    }
  }
);

Then('all nine still have no local claim', function (this: TickComparison) {
  for (const view of this.readings) assert.equal(view.device.counts['no claim'], 9);
});

interface MeaningTerms {
  total: number;
  items: { predicate: string; required: boolean; label: string }[];
}

interface CustodyView {
  convergence: {
    scopeCid: string;
    meaning: {
      authority: string;
      peerHistory: unknown;
      unavailable: string | null;
      proposalCid: string;
      sourcesLocated: boolean[];
      relation: string;
      shared: MeaningTerms;
      rightOnly: MeaningTerms;
      left: { passage?: string };
    };
  };
}

interface CustodyJourney extends MeaningJourney {
  observed: boolean[][];
}

Given(
  'the Resiliency plan identifies the chapter outside the eleven historical results',
  function (this: CustodyJourney) {
    this.sources = [
      'genesis/docs/superpowers/plans/2026-07-25-resiliency-saga-valueflow-plan.md',
      'genesis/a2o/features/dataplane/resiliency-saga/12-custody-admission-is-scoped.feature',
    ];
    this.observed = [];
  }
);

When(
  'I compare custody admission before and after each source changes',
  { timeout: 190_000 },
  function (this: CustodyJourney) {
    const root = mkdtempSync(resolve(tmpdir(), 'planning-custody-'));
    const [saga, chapter] = this.sources;
    const sidecar = saga + '.meaning.json';
    const copy = (file: string, to = file) => {
      mkdirSync(dirname(resolve(root, to)), { recursive: true });
      copyFileSync(resolve('../..', file), resolve(root, to));
    };
    const inspect = <T>(...args: string[]): T =>
      JSON.parse(
        execFileSync(eprBinary, ['flow', ...args, '--root', root, '--json'], {
          encoding: 'utf8',
          timeout: 30000,
        })
      ) as T;
    try {
      const fixture = 'elohim/eprfs/fixtures/meaning-resiliency.json';
      const predicates = {
        shared: 'bafkreiddr5sjvudcpef7jaeyjgcb7jr4tywnsocydbtpxcaqmacnsvwhue',
        rightOnly: 'bafkreigb3yzlt5xqiumr5ummpoig4ca53rbzg374og33pr3hirqu674kji',
      };
      copy(fixture);
      const pinned = inspect<{ proposalCid: string }>('meaning', 'compare', fixture);
      assert.equal(
        pinned.proposalCid,
        'bafyreiefglqj2xb3fs33m4e2h3ta2qfbwtfdxxoo5vjky7gk32suwv2wxi'
      );
      // A later reconciliation gets its own plan pin, preserving the two obligations.
      copy(existsSync(resolve('../..', sidecar)) ? sidecar : fixture, sidecar);
      copy('.claude/epr-meta/recipes.yaml');
      copy('.claude/epr-meta/measures.yaml');
      for (const habit of [
        'genesis/agentic/.epr-meta/planning-converges',
        'elohim/elohim-storage/.epr-meta/dataplane-convergence',
      ]) {
        copy(habit + '.habit.md');
        copy(habit + '.stations.md');
      }
      let original: string | undefined;
      let originalScope: string | undefined;
      for (const drift of [null, chapter, saga, null]) {
        for (const file of this.sources) copy(file);
        if (drift) writeFileSync(resolve(root, drift), '\n', { flag: 'a' });
        this.reading = inspect('meaning', 'explain', sidecar, saga, chapter);
        const { comparison, proposalCid, sourcesLocated } = this.reading;
        original ??= proposalCid;
        assert.equal(proposalCid, original);
        assert.equal(this.reading.authority, 'unverified');
        this.observed.push(sourcesLocated);
        const view = inspect<CustodyView>(
          'planning',
          '--on',
          saga,
          '--convergence',
          '--limit',
          '1'
        );
        const { meaning, scopeCid } = view.convergence;
        originalScope ??= scopeCid;
        assert.equal(meaning.authority, 'unverified');
        assert.equal(meaning.peerHistory, null);
        if (drift === saga) {
          assert.match(meaning.unavailable ?? '', /no longer matches/);
          continue;
        }
        assert.equal(scopeCid, originalScope);
        assert.equal(meaning.proposalCid, original);
        assert.deepEqual(meaning.sourcesLocated, sourcesLocated);
        assert.equal(meaning.relation, 'broader');
        assert.equal(meaning.relation, comparison.leftToRight);
        for (const key of ['shared', 'rightOnly'] as const) {
          const terms = meaning[key];
          assert.equal(terms.total, 1);
          const [{ predicate, required }] = terms.items;
          assert.equal(predicate, predicates[key]);
          assert.equal(required, true);
          assert.deepEqual(comparison[key], { [predicate]: true });
        }
        assert.match(meaning.rightOnly.items[0].label, /Trusted.*declared policy/);
        assert.equal(meaning.left.passage, undefined);
      }
      this.ledgerWritten = existsSync(resolve(root, '.eprfs/status/flows.jsonl'));
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  }
);

Then(
  'the two readers agree on the missing evidence and recover when the sources return',
  function (this: CustodyJourney) {
    assert.deepEqual(this.observed, [
      [true, true],
      [true, false],
      [false, true],
      [true, true],
    ]);
  }
);
