/**
 * UsersTabPage — page object for the Users tab on the doorway dashboard.
 *
 * Encapsulates account search, the panel about one account, and changes to it,
 * from doorway-app/src/app/components/dashboard/tabs/users-tab.component.html.
 */

import { BasePage } from './base.page.js';
import { CONFIRM_DIALOG, DOORWAY_DASHBOARD } from './selectors.js';

export class UsersTabPage extends BasePage {
  /** Wait for the users search input to become visible. */
  async waitForReady(): Promise<void> {
    await this.testId(DOORWAY_DASHBOARD.USERS_SEARCH).waitFor({
      state: 'visible',
      timeout: 15_000,
    });
  }

  /** Type a search query into the users search input. */
  async searchUser(query: string): Promise<void> {
    await this.testId(DOORWAY_DASHBOARD.USERS_SEARCH).fill(query);
  }

  /** Open the panel about one account by pressing its name in the table. */
  async openUserDetail(identifier: string): Promise<void> {
    await this.page.locator(`tr`).getByText(identifier).first().click();
    await this.testId(DOORWAY_DASHBOARD.USER_DETAIL_OVERLAY).waitFor({
      state: 'visible',
      timeout: 10_000,
    });
  }

  /** Deactivate or activate the open account, and answer yes to the question that follows. */
  async toggleUserStatus(): Promise<void> {
    await this.testId(DOORWAY_DASHBOARD.USER_DETAIL_TOGGLE_STATUS).click();
    await this.testId(CONFIRM_DIALOG.CONFIRM).click();
  }

  /** Delete the open account, and answer yes to the question that follows. */
  async deleteUser(): Promise<void> {
    await this.testId(DOORWAY_DASHBOARD.USER_DETAIL_DELETE).click();
    await this.testId(CONFIRM_DIALOG.CONFIRM).click();
  }

  /** Close the user detail overlay. */
  async closeDetail(): Promise<void> {
    await this.testId(DOORWAY_DASHBOARD.USER_DETAIL_CLOSE).click();
  }
}
