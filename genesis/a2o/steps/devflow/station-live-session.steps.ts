import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { join } from 'node:path';

import { After, Given, Then, When } from '@cucumber/cucumber';

import {
  type Device,
  epr,
  eprJson,
  freePort,
  makeDevice,
  must,
  scenarioHouseholds,
  sleep,
  startDaemon,
  stopDaemon,
  waitFor,
} from './devices-share-one-berth.fixture.js';

const station = 'station:work/A';
const session = 'claude-1';

interface Row {
  relation: string;
  subject: string;
  currentView: boolean;
  evidence: string;
  session: string;
  device: string;
  activity?: string;
  writes?: string[];
  expiresInMs?: number;
}

const outsiders = new WeakMap<object, Device>();
const offers = new WeakMap<object, string>();

function read(d: Device): Row[] {
  const v = eprJson(d, ['flow', 'presence', '--brief', '--on', station, '--json']);
  assert.ok(Array.isArray(v.issues));
  assert.ok(!v.issues.includes('live session unavailable'));
  return v.rows as Row[];
}

function focus(d: Device): Row[] {
  return read(d).filter(r => r.relation === 'focus');
}

After({ tags: '@station-live-session' }, async function () {
  const outsider = outsiders.get(this);
  if (outsider) await stopDaemon(outsider);
});

Given(
  "a separately enrolled fixture device knows A's address but does not share its steward space",
  { timeout: 60_000 },
  async function () {
    const f = scenarioHouseholds.get(this)!;
    const { A, B } = f.devices;
    // Same repository and a known loopback route in BOTH directions. Only
    // the steward keys and grants differ. The label selects A as dial target.
    const c: Device = {
      ...makeDevice(f.base, 'outsider', f.origin),
      label: 'B',
      did: '',
      node: '',
      port: await freePort(),
    };
    outsiders.set(this, c);
    must(
      epr(c, [
        'actor',
        'witness',
        '--subject',
        'human:fixture-outside',
        '--as',
        'agent:fixture@claude-opus-5-5',
        '--session',
        'fixture-outside',
        '--basis',
        'the isolated live station fixture',
        '--root',
        c.repo,
      ]),
      'outside witness'
    );
    c.node = must(epr(c, ['peer', 'id']), 'outside node').stdout.trim();
    must(
      epr(c, ['actor', 'device', 'endpoint', '--node-id', c.node, '--root', c.repo]),
      'outside endpoint'
    );
    c.did = String(eprJson(c, ['peer', 'status', '--json']).device);
    assert.ok(c.did.startsWith('did:key:') && c.did !== A.did && c.did !== B.did);
    await stopDaemon(A);
    startDaemon(f, c);
    startDaemon(f, A, [c]);
    await waitFor(
      'outside reader serving its own room',
      20_000,
      () => existsSync(join(c.config, 'epr/peer/live.sock')) && c.daemon?.exitCode === null
    );
  }
);

When('a moored contributor declares station work', function () {
  const { A } = scenarioHouseholds.get(this)!.devices;
  A.extraEnv = {
    ...A.extraEnv,
    ELOHIM_SESSION_ID: session,
    ELOHIM_SESSION_OWNER_PID: String(process.pid),
  };
  const offer = eprJson(A, [
    'flow',
    'presence',
    '--intend',
    station,
    '--session',
    session,
    '--json',
  ]);
  assert.equal(typeof offer.cid, 'string');
  offers.set(this, String(offer.cid));
});

Then(
  'a signed focus reaches the other admitted device directly',
  { timeout: 60_000 },
  async function () {
    const { A, B } = scenarioHouseholds.get(this)!.devices;
    await waitFor('direct current station focus', 45_000, () => {
      const [row] = focus(B);
      return row?.device === A.did && row.session === session && row.currentView;
    });
    const [row] = focus(B);
    assert.equal(row.evidence, 'live session');
    assert.equal(row.subject, station);
    assert.equal(row.activity, 'unknown');
    assert.deepEqual(row.writes, []);
    assert.ok((row.expiresInMs ?? 0) > 0);
  }
);

Then('renewing it leaves just one current focus', { timeout: 50_000 }, async function () {
  const { B } = scenarioHouseholds.get(this)!.devices;
  const [first] = focus(B);
  const expires = Date.now() + (first.expiresInMs ?? 0);
  await waitFor('a renewal beyond the original expiry', 36_000, () =>
    focus(B).some(r => Date.now() + (r.expiresInMs ?? 0) > expires + 2_000)
  );
  assert.equal(focus(B).length, 1);
  assert.ok(read(B).some(r => r.relation === 'intends' && r.evidence === offers.get(this)));
});

Then('the device outside the space cannot receive that focus', function () {
  const outsider = outsiders.get(this)!;
  assert.equal(outsider.daemon?.exitCode, null);
  assert.equal(outsider.daemon?.signalCode, null);
  assert.ok(existsSync(join(outsider.config, 'epr/peer/live.sock')));
  assert.deepEqual(read(outsider), []);
});

When(
  'the sender goes offline without withdrawing its work',
  { timeout: 15_000 },
  async function () {
    const { A, B } = scenarioHouseholds.get(this)!.devices;
    await stopDaemon(A);
    assert.equal(focus(B).length, 1);
  }
);

Then(
  'focus expires on the receiver and the original work intent survives',
  { timeout: 60_000 },
  async function () {
    const { A, B } = scenarioHouseholds.get(this)!.devices;
    const [last] = focus(B);
    await sleep(last.expiresInMs ?? 0);
    await waitFor('retirement of passing state', 15_000, () => focus(B).length === 0);
    assert.equal(B.daemon?.exitCode, null);
    assert.ok(read(B).some(r => r.relation === 'intends' && r.evidence === offers.get(this)));
    // The stopped sender has no socket reader. Its own durable ledger still
    // answers independently, without treating a stale socket as evidence.
    const local = eprJson(A, ['flow', 'presence', '--brief', '--on', station, '--json']);
    assert.ok(
      (local.rows as Row[]).some(r => r.device === 'local' && r.evidence === offers.get(this))
    );
  }
);
