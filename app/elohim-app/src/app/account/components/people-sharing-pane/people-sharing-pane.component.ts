import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component } from '@angular/core';
import { RouterLink } from '@angular/router';

@Component({
  selector: 'app-people-sharing-pane',
  standalone: true,
  imports: [RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <elohim-page-header>
      <h1 slot="heading" data-testid="pane-title-people-sharing">People &amp; sharing</h1>
      <p slot="purpose">Who can see what you share, in one place.</p>
    </elohim-page-header>
    <elohim-state-panel state="not-built">
      <h2 slot="heading">This page is not built yet</h2>
      <p>Until it is, you choose who can see something when you share it.</p>
      <a slot="action" routerLink="/account/security">Back to security and sign-in</a>
    </elohim-state-panel>
  `,
})
export class PeopleSharingPaneComponent {}
