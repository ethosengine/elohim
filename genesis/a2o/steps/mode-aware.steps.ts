/**
 * Mode-aware step definitions — switch between HTTP and Playwright transports.
 *
 * E2E_DEVICE_MODE=http      (default) uses BrowserDevice (undici HTTP client)
 * E2E_DEVICE_MODE=playwright         uses PlaywrightDevice (real Chromium)
 *
 * Same Cucumber scenario, different transport underneath.
 */

import { strict as assert } from 'node:assert';
import { randomUUID } from 'node:crypto';

import { Given } from '@cucumber/cucumber';

import { BrowserDevice } from '../src/framework/devices/browser-device.js';
import { PlaywrightDevice } from '../src/framework/devices/playwright-device.js';
import { resolveDoorwayUrl } from '../src/framework/fixtures/household-mesh.js';
import { Human } from '../src/framework/human.js';
import { doorwayToAppUrl } from '../src/framework/utils/url.js';
import { E2EWorld } from '../src/framework/world.js';

import { closeAccountCleanup } from './auth-lifecycle.steps.js';

import type { AuthResponse } from '../src/framework/api/doorway-client.js';

/**
 * Register a human with a device appropriate for the current mode.
 * In HTTP mode: BrowserDevice (API-only, fast).
 * In Playwright mode: PlaywrightDevice (real browser, full UI).
 */
Given(
  'human {string} is on doorway {string} with device',
  async function (this: E2EWorld, humanName: string, doorwayId: string) {
    const doorway = this.getDoorway(doorwayId);
    const runId = randomUUID().slice(0, 8);
    const creds = {
      identifier: `e2e-${humanName.toLowerCase()}-${runId}@test.elohim.host`,
      password: `E2ePass!${runId}`,
      displayName: `${humanName} (E2E ${runId})`,
    };
    const human = new Human(humanName, creds);
    let auth: AuthResponse;

    if (this.deviceMode === 'playwright') {
      const browser = await this.getBrowser();
      const appUrl = doorwayToAppUrl(doorway.url);
      const device = new PlaywrightDevice(`${humanName}-pw`, appUrl, doorway.url, browser);
      await device.init();
      human.addDevice(device);

      auth = await device.register({
        identifier: creds.identifier,
        password: creds.password,
        displayName: creds.displayName,
      });

      human.agentPubKey = auth.agentPubKey;
      human.humanId = auth.humanId;
      human.setToken(doorwayId, auth.token);

      this.onCleanup(async () => device.close());
    } else {
      const device = new BrowserDevice(`${humanName}-browser`, doorway.url);
      human.addDevice(device);

      auth = await device.register({
        identifier: creds.identifier,
        password: creds.password,
        displayName: creds.displayName,
      });

      human.agentPubKey = auth.agentPubKey;
      human.humanId = auth.humanId;
      human.setToken(doorwayId, auth.token);
    }

    this.addHuman(humanName, human);

    // Close the ephemeral account through the product path, which uninstalls
    // its hosted cell and releases the conductor slot. The admin soft-delete
    // this replaced left the cell installed, so every run pinned one slot on
    // the doorway's pool for good (alpha: 50/50 on two conductors, 2026-10-28).
    const identifier = auth.identifier || creds.identifier;
    const doorwayUrl = doorway.url;
    const humanToken = auth.token;
    this.onCleanup(async () => {
      await closeAccountCleanup(this, doorwayUrl, identifier, humanToken);
    });
  }
);

/**
 * A browser with nobody signed in. It registers no account: a hosted sign-up installs the full hApp
 * on the doorway's conductor, which a check that only opens a page does not need.
 */
Given(
  'a visitor without an account has a browser for doorway {string}',
  async function (this: E2EWorld, doorwayId: string) {
    if (this.deviceMode !== 'playwright') return 'pending';
    const doorway = this.getDoorway(doorwayId);
    const name = '_visitor';
    const visitor = new Human(name, { identifier: '', password: '', displayName: name });
    const browser = await this.getBrowser();
    const appUrl = doorwayToAppUrl(doorway.url);
    const device = new PlaywrightDevice(`${name}-pw`, appUrl, doorway.url, browser);
    await device.init();
    visitor.addDevice(device);
    this.addHuman(name, visitor);
    this.onCleanup(async () => device.close());
    return undefined;
  }
);

/**
 * Background step: set up a doorway from env var, supporting both URL formats.
 * Accepts a direct URL or env var name.
 */
Given(
  'doorway {string} at {string}',
  function (this: E2EWorld, doorwayId: string, urlOrEnv: string) {
    const isEnvironmentReference = urlOrEnv.startsWith('E2E_');
    // Order matters: what the run was GIVEN wins, and the fixture is consulted
    // only when nothing else resolved. Consulting it first let a fixture that
    // DECLARES a doorway absent throw over a literal URL that would have worked.
    const url = resolveDoorwayUrl(doorwayId, [
      process.env[urlOrEnv],
      isEnvironmentReference ? undefined : urlOrEnv,
    ]);
    assert.ok(url, `Cannot resolve doorway URL from: ${urlOrEnv}`);
    this.addDoorway(doorwayId, url);
  }
);
