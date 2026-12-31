import { Component, inject } from '@angular/core';
import { RouterOutlet } from '@angular/router';

import { ElohimNavigatorComponent } from '@app/elohim/components/elohim-navigator/elohim-navigator.component';

import { AccountService } from '../../services/account.service';

import type { PageSection } from '@app/elohim/components/elohim-navigator/section.model';

/** Pages that work. Personal info is not built, and stays because the household tests open it. */
export const ACCOUNT_SECTIONS: readonly PageSection[] = [
  { label: 'Security & sign-in', route: '/account/security', testid: 'nav-security' },
  {
    label: 'Personal info',
    route: '/account/personal-info',
    testid: 'nav-personal-info',
    planned: true,
  },
];

/** Account: the shared frame, with its pages in a column beside the content. */
@Component({
  selector: 'app-account-shell',
  standalone: true,
  imports: [RouterOutlet, ElohimNavigatorComponent],
  template: `
    <app-elohim-navigator
      context="account"
      [sections]="sections"
      sectionsLabel="Account"
      sectionsLayout="column"
      sectionsTestid="account-pane-nav"
    >
      <div class="pane-content"><router-outlet></router-outlet></div>
    </app-elohim-navigator>
  `,
  styles: [
    `
      .pane-content {
        box-sizing: border-box;
        max-inline-size: var(--el-page-width);
        padding: var(--el-space-lg) var(--el-page-gutter) var(--el-space-2xl);
      }
    `,
  ],
})
export class AccountShellComponent {
  readonly account = inject(AccountService);
  readonly sections = ACCOUNT_SECTIONS;
}
