import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component } from '@angular/core';
import { RouterLink } from '@angular/router';

@Component({
  selector: 'app-data-privacy-pane',
  standalone: true,
  imports: [RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <elohim-page-header>
      <h1 slot="heading" data-testid="pane-title-data-privacy">Data &amp; privacy</h1>
      <p slot="purpose">What is kept about you, and how to take a copy with you.</p>
    </elohim-page-header>
    <elohim-state-panel state="not-built">
      <h2 slot="heading">This page is not built yet</h2>
      <p>You can already download a copy of your record. It is on your profile, under Your data.</p>
      <a slot="action" routerLink="/identity/profile" fragment="data">Open Your data</a>
    </elohim-state-panel>
  `,
})
export class DataPrivacyPaneComponent {}
