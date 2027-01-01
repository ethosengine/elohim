/**
 * DoorwayLandingPage — page object for the doorway landing/welcome page.
 *
 * Encapsulates the landing page at `/threshold/` on the doorway app.
 * Elements are located via `data-testid` attributes defined in
 * doorway-app/src/app/components/landing/doorway-landing.component.html.
 */

import { BasePage } from './base.page.js';
import { LANDING } from './selectors.js';

export class DoorwayLandingPage extends BasePage {
  /** Wait for the sign-in button, which the page shows only to someone signed out. */
  async waitForReady(): Promise<void> {
    await this.testId(LANDING.SIGN_IN).waitFor({ state: 'visible', timeout: 15_000 });
  }

  /** Go to the sign-in form. */
  async clickSignIn(): Promise<void> {
    await this.testId(LANDING.SIGN_IN).click();
  }

  /** Go to the registration form. Offered signed out, while the doorway takes new accounts. */
  async clickCreateAccount(): Promise<void> {
    await this.testId(LANDING.CREATE_ACCOUNT).click();
  }

  /** Go to the dashboard. Offered only to someone signed in. */
  async clickDashboard(): Promise<void> {
    await this.testId(LANDING.DASHBOARD).click();
  }
}
