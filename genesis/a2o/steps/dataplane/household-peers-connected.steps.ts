// Reads only, and imports no more than the household fixture: a carrier runs this file in a private
// view that holds it, that fixture reader and cucumber (genesis/orchestrator/gate-typescript.mjs).
// There the fixture file holds the peers' names and loopback addresses alone.
import { strict as assert } from 'node:assert';

import { Given, Then, When } from '@cucumber/cucumber';

import { loadHouseholdMeshFixture } from '../../src/framework/fixtures/household-mesh.js';

interface Device {
  name: string;
  url: string;
  id: string;
  found: Set<string>;
  connected: number;
}
interface HouseholdWorld {
  devices: Device[];
}

// The check before the run waits 8 s for a peer (household-check.mjs), so a peer that is only slow gets
// longer than that here, and the two steps that ask get room for two such answers.
const ANSWER_MS = 12_000;
const ASKING = { timeout: 30_000 };

/** `gave no answer on` is read by the launcher: a device that does not answer is no result, and a wrong answer is a failure. */
async function read<T>(device: Device, path: string): Promise<T> {
  let response: Response;
  let body: string;
  try {
    response = await fetch(`${device.url}${path}`, { signal: AbortSignal.timeout(ANSWER_MS) });
    body = await response.text();
  } catch (error) {
    throw new Error(`${device.name} gave no answer on ${path}: ${String(error)}`, { cause: error });
  }
  assert.ok(response.ok, `${device.name} answered ${response.status} on ${path}`);
  return JSON.parse(body) as T;
}

Given('the household record lists at least two devices', function (this: HouseholdWorld) {
  this.devices = Object.entries(loadHouseholdMeshFixture().storagePeers ?? {})
    .filter((entry): entry is [string, { url: string }] => Boolean(entry[1].url))
    .map(([name, { url }]) => ({ name, url, id: '', found: new Set(), connected: 0 }));
  assert.ok(this.devices.length >= 2, `it lists ${this.devices.length} device(s) with an address`);
});

Given(
  'each listed device answers and states an ID that no other listed device states',
  ASKING,
  async function (this: HouseholdWorld) {
    await Promise.all(
      this.devices.map(async device => {
        const { peerId } = await read<{ peerId?: string }>(device, '/p2p/status');
        assert.ok(peerId, `${device.name} states no ID`);
        device.id = peerId;
      })
    );
    const shared = this.devices.filter((device, at) =>
      this.devices.some((other, index) => index !== at && other.id === device.id)
    );
    const names = shared.map(device => device.name).join(', ');
    assert.equal(names, '', `these devices state the same ID: ${names}`);
  }
);

When(
  'each device is asked which devices it has found and how many it is connected to',
  ASKING,
  async function (this: HouseholdWorld) {
    await Promise.all(
      this.devices.map(async device => {
        const found = await read<{ peerId: string }[]>(device, '/api/v1/peers/delivery');
        device.found = new Set(found.map(peer => peer.peerId));
        device.connected = (
          await read<{ connectedPeers: number }>(device, '/p2p/status')
        ).connectedPeers;
      })
    );
  }
);

Then(
  'each device has found every other device in the household record',
  function (this: HouseholdWorld) {
    for (const device of this.devices) {
      const missed = this.devices.filter(other => other !== device && !device.found.has(other.id));
      const names = missed.map(other => other.name).join(', ');
      assert.equal(names, '', `${device.name} has not found: ${names}`);
    }
  }
);

Then(
  'each device is connected to at least as many devices as there are others in the household record',
  function (this: HouseholdWorld) {
    const others = this.devices.length - 1;
    for (const device of this.devices) {
      assert.ok(
        device.connected >= others,
        `${device.name} is connected to ${device.connected}, and there are ${others} others`
      );
    }
  }
);
