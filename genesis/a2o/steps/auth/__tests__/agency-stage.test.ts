import { strict as assert } from 'node:assert';
import { after, before, test } from 'node:test';

import { chromium, type Browser, type Page } from 'playwright';

import { assertCurrentStage, openAccountPart } from '../agency-stage.js';

let browser: Browser;

before(async () => {
  browser = await chromium.launch();
});

after(async () => {
  await browser.close();
});

async function show(html: string): Promise<Page> {
  const page = await browser.newPage();
  page.setDefaultTimeout(1_000);
  await page.setContent(html);
  return page;
}

/** The main app's profile: its stages are in the page only while "Your account" is open. */
const PROFILE = `
  <button role="tab" aria-selected="true">About you</button>
  <button role="tab" aria-selected="false" onclick="panel.append(stages.content)">Your account</button>
  <button role="tab" aria-selected="false">Your data</button>
  <div id="panel" role="tabpanel"></div>
  <template id="stages">
    <ol>
      <li><span>Visitor</span></li>
      <li id="hosted" aria-current="step"><span>Hosted Visitor <span>You are here</span></span></li>
      <li><span>App Steward</span></li>
      <li id="node"><span>Node Steward</span></li>
    </ol>
  </template>`;

/** The doorway's account page: a stage carries its description and state beside its name. */
const DOORWAY = `
  <ol>
    <li class="step" aria-current="step">
      <span class="step-label">Hosted</span><span>The doorway keeps your key</span><span>You are here</span>
    </li>
    <li class="step"><span class="step-label">Your own key</span></li>
  </ol>`;

void test('the profile opens at the stage the account is at', async () => {
  const page = await show(PROFILE);
  await openAccountPart(page);
  await assertCurrentStage(page, 'Hosted', 0);
  await assert.rejects(assertCurrentStage(page, 'Node Steward', 0), /marks "Hosted Visitor"/);
});

void test('the mark is waited for while the account is still being read', async () => {
  const page = await show(PROFILE);
  await openAccountPart(page);
  await page.evaluate(`setTimeout(() => {
    hosted.removeAttribute('aria-current');
    node.setAttribute('aria-current', 'step');
  }, 300)`);
  await assertCurrentStage(page, 'Node Steward');
});

void test("the doorway's account page is read by the stage's name alone", async () => {
  const page = await show(DOORWAY);
  await assertCurrentStage(page, 'Hosted', 0);
  await assert.rejects(assertCurrentStage(page, 'Your own key', 0), /marks "Hosted"/);
});
