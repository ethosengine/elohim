import { strict as assert } from 'node:assert';
import { after, before, test } from 'node:test';

import { chromium, type Browser, type Page } from 'playwright';

import { DoorwayDashboardPage } from '../doorway-dashboard.page.js';

import type { PWPage } from '../../devices/playwright-device.js';

let browser: Browser;

before(async () => {
  browser = await chromium.launch();
});

after(async () => {
  await browser.close();
});

/** The Overview's link and the list it leads to. `onclick` is what following the link does. */
async function dashboard(
  onclick: string
): Promise<{ page: Page; dashboard: DoorwayDashboardPage }> {
  const page = await browser.newPage();
  page.setDefaultTimeout(1_000);
  await page.setContent(`
    <button data-testid="dashboard-tab-topology" onclick="${onclick}">What it does not check</button>
    <details id="list" data-testid="operator-topology">
      <summary>What this doorway does not check yet</summary>
      <dl>
        <dt>Its security certificate</dt>
        <dd>Not checked</dd>
        <dt>How many storage nodes stand behind it</dt>
        <dd data-testid="topology-stewards-count">Not measured</dd>
      </dl>
    </details>`);
  return { page, dashboard: new DoorwayDashboardPage(page as unknown as PWPage) };
}

void test('following the link waits until the list is open', async () => {
  const { page, dashboard: slow } = await dashboard('setTimeout(() => (list.open = true), 300)');
  await slow.openTopology();
  assert.equal(await page.locator('#list[open]').count(), 1);
});

void test('what a closed list hides is not read as an answer', async () => {
  const { dashboard: closed } = await dashboard('');
  assert.deepEqual(await closed.topologyAnswers(), []);
  await assert.rejects(closed.topologyStewardsCount(), /Timeout/);
});

void test('an opened list is read as the operator sees it', async () => {
  const { dashboard: opened } = await dashboard('list.open = true');
  await opened.openTopology();
  assert.deepEqual(await opened.topologyAnswers(), ['Not checked', 'Not measured']);
  assert.equal(await opened.topologyStewardsCount(), 'Not measured');
});
