import { Component } from '@angular/core';
import { RouterOutlet } from '@angular/router';

import { ElohimNavigatorComponent } from '@app/elohim/components/elohim-navigator/elohim-navigator.component';

import { SHEFA_SECTIONS } from './shefa-sections';

// @coverage: 60.0% (2026-02-24)

/** Shefa: the shared frame, with its pages in a column beside the content. */
@Component({
  selector: 'app-shefa-layout',
  standalone: true,
  imports: [RouterOutlet, ElohimNavigatorComponent],
  template: `
    <app-elohim-navigator
      context="shefa"
      [sections]="sections"
      sectionsLabel="Shefa"
      sectionsLayout="column"
    >
      <router-outlet></router-outlet>
    </app-elohim-navigator>
  `,
})
export class ShefaLayoutComponent {
  readonly sections = SHEFA_SECTIONS;
}
