import { Component } from '@angular/core';
import { RouterOutlet } from '@angular/router';

import { ElohimNavigatorComponent } from '@app/elohim/components/elohim-navigator/elohim-navigator.component';

import { COMMUNITY_SECTIONS } from './community-sections';

/** Community: the shared frame, with its pages in a row under the bar. */
@Component({
  selector: 'app-community-layout',
  standalone: true,
  imports: [RouterOutlet, ElohimNavigatorComponent],
  template: `
    <app-elohim-navigator context="community" [sections]="sections" sectionsLabel="Community">
      <div class="community-main">
        <router-outlet></router-outlet>
      </div>
    </app-elohim-navigator>
  `,
  styles: [
    `
      .community-main {
        display: flex;
        flex: 1;
        flex-direction: column;
        inline-size: 100%;
        max-inline-size: 1400px;
        margin-inline: auto;
      }
    `,
  ],
})
export class CommunityLayoutComponent {
  readonly sections = COMMUNITY_SECTIONS;
}
