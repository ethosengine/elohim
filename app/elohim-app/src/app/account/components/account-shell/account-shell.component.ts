import { Component, inject } from '@angular/core';
import { RouterOutlet } from '@angular/router';

import { ElohimNavigatorComponent } from '@app/elohim/components/elohim-navigator/elohim-navigator.component';

import { AccountService } from '../../services/account.service';

import type { PageSection } from '@app/elohim/components/elohim-navigator/section.model';

export const ACCOUNT_SECTIONS: readonly PageSection[] = [
  { label: 'Security & sign-in', route: '/account/security', testid: 'nav-security' },
  {
    label: 'Personal info',
    route: '/account/personal-info',
    testid: 'nav-personal-info',
    planned: true,
  },
  {
    label: 'Data & privacy',
    route: '/account/data-privacy',
    testid: 'nav-data-privacy',
    planned: true,
  },
  {
    label: 'People & sharing',
    route: '/account/people-sharing',
    testid: 'nav-people-sharing',
    planned: true,
  },
  {
    label: 'Third-party apps',
    route: '/account/third-party-apps',
    testid: 'nav-third-party-apps',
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
        padding: var(--el-space-md);
      }
    `,
  ],
})
export class AccountShellComponent {
  readonly account = inject(AccountService);
  readonly sections = ACCOUNT_SECTIONS;
}
