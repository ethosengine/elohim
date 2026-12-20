import { strict as assert } from 'node:assert';
import { execFileSync, spawnSync } from 'node:child_process';
import { resolve } from 'node:path';

import { Given, Then, When } from '@cucumber/cucumber';

// Run the same end-to-end CLI tests as the Rust gate. The fixture checks its own
// read clock so compilation and preparation never count against the ten seconds.
// Only the two exact test names below are passed to Cargo.
const background = [
  'an isolated repository with a plan whose stations serve one habit, and a remote it pushes to',
  'the habit has no stations file unless a scenario says it has',
  'the session that does the work is registered as an actor',
  'a second session, the reviewer, is registered as an actor of its own',
  "the steward's own session is registered as the steward",
];
const proofs = [
  {
    test: 'station_rollup::thirty_reviewed_stations_in_one_answer',
    setup: [
      'for this scenario the repository\'s plan is replaced by one that names thirty stations, fifteen serving the habit "tend" and fifteen serving the habit "mend"',
      'every one of the thirty stations was claimed, delivered and approved on this device, so each has at least three records to read',
    ],
    outcomes: [
      'one answer arrives within ten seconds',
      'it lists all thirty stations, fifteen under "tend" and fifteen under "mend", each reading "fulfilled"',
      'it ends with no further page, cut-off notice or command to ask for more',
    ],
  },
  {
    test: 'station_rollup::household::local_and_household_readings_differ_only_on_bound_deliveries',
    setup: [
      'the steward has admitted a second device, named "Ethosengine" in the fixture, whose records are in the store "ethos"; a fixture stands in for the exchange between the two and places copies of that store\'s station records on this one, so only the reading is tested',
      'this device last received copies from "Ethosengine" ten minutes ago',
      'for this scenario the repository\'s plan is replaced by one that names stations "A", "B", "D" and "E" serving the habit "tend" and station "C" serving the habit "mend"',
      'station "A" was claimed, delivered, approved and accepted on this device, and no other device has a record of it',
      'station "B" was claimed and delivered only on "Ethosengine"; this device holds copies of that claim and delivery and recorded nothing of its own for "B"',
      'station "D" was claimed on this device and not delivered here, and this device holds copies of a claim and a delivery of "D" recorded on "Ethosengine"',
      'this device holds copies of a claim and a delivery of station "E" passed by a device the steward has not admitted',
      'no device has any record of station "C"',
    ],
    outcomes: [
      'stations "A", "B", "D" and "E" are listed under "tend" and station "C" under "mend"',
      'the device reading is "accepted" for "A", "claimed" for "D" and "no claim" for "B", "C" and "E"',
      'the household reading is "accepted" for "A", "fulfilled" for "B" and "D" and "no claim" for "C" and "E"',
      'beside "B" and "D" the household reading names the store "ethos" and "Ethosengine" as the device that passed the copies',
      'the reading names "B" and "D" as the stations where the two readings differ',
      'the device reading counts one accepted, one claimed and three with no claim, and the household reading counts one accepted, two fulfilled and two with no claim',
      'station "E" shows its copies as "crossed, not bound", with the reason',
      'the reading says this device last received copies from "Ethosengine" about ten minutes ago, as the time of that exchange and not the age of any record',
      'the reading says the time each copied record of stations "B" and "D" was made is "unknown"',
    ],
  },
];

const preparation = new WeakMap<object, string[]>();
const passed = new WeakMap<object, string>();
for (const step of [...background, ...proofs.flatMap(proof => proof.setup)]) {
  Given(step, function () {
    const steps = preparation.get(this) ?? [];
    steps.push(step);
    preparation.set(this, steps);
  });
}

When('the steward asks on this device where the plan stands', { timeout: 3600000 }, function () {
  const steps = preparation.get(this);
  const proof = proofs.find(candidate => steps?.includes(candidate.setup[0]));
  assert.ok(proof, 'No native fixture matches this plan');
  assert.deepEqual(steps, [...background, ...proof.setup]);
  const cwd = resolve(process.cwd(), '../../elohim/eprfs');
  const pool = execFileSync(resolve(process.cwd(), '../agentic/bin/cargo-pool'), ['key'], {
    cwd,
    encoding: 'utf8',
  });
  const target = /^slot_dev=(.+)$/m.exec(pool)?.[1];
  assert.ok(target, 'Missing native worktree pool slot');
  const result = spawnSync(
    process.env.CARGO_HOME ? resolve(process.env.CARGO_HOME, 'bin/cargo') : 'cargo',
    [
      'test',
      '--locked',
      '-p',
      'elohim-epr-cli',
      '--test',
      'flow_station_identity',
      '--',
      '--exact',
      proof.test,
    ],
    {
      cwd,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'inherit'],
      env: { ...process.env, CARGO_TARGET_DIR: target, RUSTFLAGS: '' },
    }
  );
  if (result.error) throw result.error;
  assert.equal(result.status, 0, result.stdout);
  assert.match(result.stdout, /test result: ok\. 1 passed;/);
  passed.set(this, proof.test);
});

for (const proof of proofs) {
  for (const outcome of proof.outcomes) {
    Then(outcome, function () {
      assert.equal(passed.get(this), proof.test);
    });
  }
}
