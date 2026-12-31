import { ChangeDetectionStrategy, Component } from '@angular/core';
import { RouterOutlet } from '@angular/router';

import { ElohimNavigatorComponent } from '@app/elohim/components/elohim-navigator/elohim-navigator.component';

import type { PageSection } from '@app/elohim/components/elohim-navigator/section.model';

export const DOORWAY_SECTIONS: readonly PageSection[] = [
  { label: 'Dashboard', route: '/doorway', exact: true },
  { label: 'Configuration', route: '/doorway/config' },
  { label: 'Elohim', route: '/doorway/elohim' },
];

/** Doorway: the shared frame, with its pages in a row under the bar. */
@Component({
  selector: 'app-doorway-layout',
  standalone: true,
  imports: [RouterOutlet, ElohimNavigatorComponent],
  template: `
    <app-elohim-navigator
      context="doorway"
      [sections]="sections"
      sectionsLabel="Doorway"
      sectionsTestid="doorway-sidenav"
    >
      <router-outlet></router-outlet>
    </app-elohim-navigator>
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DoorwayLayoutComponent {
  readonly sections = DOORWAY_SECTIONS;
}
