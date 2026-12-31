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
      <div class="community-main el-page">
        <router-outlet></router-outlet>
      </div>
    </app-elohim-navigator>
  `,
  styles: [
    `
      .community-main {
        flex: 1;
        padding-block: var(--el-space-lg) var(--el-space-2xl);
      }

      @media (max-width: 48rem) {
        .community-main {
          padding-block: var(--el-space-md) var(--el-space-xl);
        }
      }
    `,
  ],
})
export class CommunityLayoutComponent {
  readonly sections = COMMUNITY_SECTIONS;
}
