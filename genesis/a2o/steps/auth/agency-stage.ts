/**
 * Where an account stands, as a page shows it. Two pages do: the doorway's account page and the
 * main app's profile. Both mark the stage a person is at with `aria-current="step"`.
 */
import { strict as assert } from 'node:assert';

import type { PWPage } from '../../src/framework/devices/playwright-device.js';

/** What is used of a page, so that both playwright's own page and the framework's fit. */
type StagePage = Pick<PWPage, 'getByRole' | 'locator' | 'waitForTimeout'>;

const CURRENT_STAGE = '[aria-current="step"]';
const MARK_WORDS = 'You are here';
const POLL_MS = 100;

/** The stories say "Hosted", as the doorway does. The main app's label (agency.model.ts) is longer. */
const LONGER_NAMES = new Map([['Hosted', 'Hosted Visitor']]);

/** On the main app's profile, open the part that says where the account lives. */
export async function openAccountPart(page: StagePage): Promise<void> {
  await page.getByRole('tab', { name: 'Your account', exact: true }).click();
  await page.locator(CURRENT_STAGE).waitFor({ state: 'visible' });
}

/** The name the page gives the marked stage, without the words that say it is marked. */
async function currentStage(page: StagePage): Promise<string> {
  const current = page.locator(CURRENT_STAGE);
  await current.waitFor({ state: 'visible' });
  const label = current.locator('.step-label');
  const shown = (await label.count()) > 0 ? label : current;
  return (await shown.innerText()).replace(MARK_WORDS, '').trim();
}

/** Wait for the mark to stand at `name`: the profile shows "hosted" until the account is read. */
export async function assertCurrentStage(
  page: StagePage,
  name: string,
  timeoutMs = 15_000
): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let shown = await currentStage(page);
  while (shown !== name && shown !== LONGER_NAMES.get(name) && Date.now() < deadline) {
    await page.waitForTimeout(POLL_MS);
    shown = await currentStage(page);
  }
  assert.ok(
    shown === name || shown === LONGER_NAMES.get(name),
    `The page marks "${shown}" as the current stage, not "${name}".`
  );
}
