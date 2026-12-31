import { Component } from '@angular/core';
import { RouterOutlet } from '@angular/router';

import { ElohimNavigatorComponent } from '@app/elohim/components/elohim-navigator/elohim-navigator.component';

import type { PageSection } from '@app/elohim/components/elohim-navigator/section.model';

export const AVODAH_SECTIONS: readonly PageSection[] = [
  { label: 'Overview', route: '/avodah', exact: true, testid: 'avodah-nav-overview' },
  { label: 'Projects', route: '/avodah/projects', testid: 'avodah-nav-projects' },
];

/** Avodah: the shared frame, with its pages in a row under the bar. */
@Component({
  selector: 'app-avodah-layout',
  standalone: true,
  imports: [RouterOutlet, ElohimNavigatorComponent],
  template: `
    <app-elohim-navigator context="avodah" [sections]="sections" sectionsLabel="Avodah">
      <router-outlet></router-outlet>
    </app-elohim-navigator>
  `,
})
export class AvodahLayoutComponent {
  readonly sections = AVODAH_SECTIONS;
}
