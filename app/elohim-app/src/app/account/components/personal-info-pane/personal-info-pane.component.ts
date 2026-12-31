import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component } from '@angular/core';
import { RouterLink } from '@angular/router';

@Component({
  selector: 'app-personal-info-pane',
  standalone: true,
  imports: [RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <elohim-page-header>
      <h1 slot="heading" data-testid="pane-title-personal-info">Personal info</h1>
      <p slot="purpose">Your name, and what others can read about you.</p>
    </elohim-page-header>
    <elohim-state-panel state="not-built">
      <h2 slot="heading">These settings are kept on your profile for now</h2>
      <p>
        You can read and change your name and what you say about yourself there. A page for the rest
        is not built yet.
      </p>
      <a slot="action" routerLink="/identity/profile">Open your profile</a>
    </elohim-state-panel>
  `,
})
export class PersonalInfoPaneComponent {}
