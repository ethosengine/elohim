/**
 * FederationTabPage — page object for the "Other doorways" tab on the doorway dashboard.
 *
 * Drives the list of doorways this one looks up, from
 * doorway-app/src/app/components/dashboard/tabs/federation-tab.component.ts.
 */

import { BasePage } from './base.page.js';
import { CONFIRM_DIALOG, FEDERATION } from './selectors.js';

export class FederationTabPage extends BasePage {
  /**
   * Wait for the tab itself. Its form is drawn only for someone who may change the list, so the
   * form's buttons cannot be the signal.
   */
  async waitForReady(): Promise<void> {
    await this.locate('app-federation-tab').waitFor({ state: 'visible', timeout: 15_000 });
  }

  /** Add a doorway by its address, and answer yes to the question that follows. */
  async addPeer(url: string): Promise<void> {
    await this.testId(FEDERATION.PEER_URL).fill(url);
    await this.testId(FEDERATION.ADD_PEER).click();
    await this.testId(CONFIRM_DIALOG.CONFIRM).click();
  }

  /** Have this doorway look the others up again. */
  async refresh(): Promise<void> {
    await this.testId(FEDERATION.REFRESH).click();
  }

  /** How many doorways this one looks up. The tab's only table lists them. */
  async getPeerCount(): Promise<number> {
    return this.locate('app-federation-tab tbody tr').count();
  }
}
