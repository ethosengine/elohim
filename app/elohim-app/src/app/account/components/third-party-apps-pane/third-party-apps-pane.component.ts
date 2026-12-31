import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component } from '@angular/core';
import { RouterLink } from '@angular/router';

@Component({
  selector: 'app-third-party-apps-pane',
  standalone: true,
  imports: [RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <elohim-page-header>
      <h1 slot="heading" data-testid="pane-title-third-party-apps">Third-party apps</h1>
      <p slot="purpose">The apps made by others that you let use your account.</p>
    </elohim-page-header>
    <elohim-state-panel state="not-built">
      <h2 slot="heading">This page is not built yet</h2>
      <p>
        It will list each app and let you take its access away. We can't read that list yet, so we
        can't tell you here whether any app has access.
      </p>
      <a slot="action" routerLink="/account/security">Back to security and sign-in</a>
    </elohim-state-panel>
  `,
})
export class ThirdPartyAppsPaneComponent {}
