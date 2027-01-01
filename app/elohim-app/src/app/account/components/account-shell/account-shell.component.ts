import { Component, DestroyRef, computed, inject } from '@angular/core';
import { RouterOutlet } from '@angular/router';

import { ElohimNavigatorComponent } from '@app/elohim/components/elohim-navigator/elohim-navigator.component';
import { EprNavService } from '@app/elohim/services/epr-nav.service';
import { AuthService, IdentityService } from '@app/imagodei';

import { AccountService } from '../../services/account.service';
import { HandoffService } from '../../services/handoff.service';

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
      <div class="pane-content">
        @if (auth.isAuthenticated() && handoff.notice(); as notice) {
          <div class="notice link-notice">
            @if (notice === 'kept') {
              <p role="status" data-testid="kept-sign-in">
                You are still signed in{{ asWhom() }}. To use a different account, sign out first,
                then sign in again.
              </p>
            } @else {
              <p role="status" data-testid="link-sign-in">
                You are now signed in{{ asWhom() }}. If that is not you, sign out.
              </p>
              <button type="button" class="button" data-testid="link-sign-out" (click)="signOut()">
                Sign out
              </button>
            }
          </div>
        }
        <router-outlet></router-outlet>
      </div>
    </app-elohim-navigator>
  `,
  styleUrl: '../../../imagodei/components/identity-page.css',
  styles: [
    `
      .link-notice {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--el-space-xs) var(--el-space-sm);
        margin-block-end: var(--el-space-md);
      }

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
  readonly auth = inject(AuthService);
  readonly handoff = inject(HandoffService);
  readonly sections = ACCOUNT_SECTIONS;
  private readonly identity = inject(IdentityService);
  private readonly nav = inject(EprNavService);

  readonly asWhom = computed(() => {
    const name = this.auth.identifier();
    return name ? ` as ${name}` : '';
  });

  constructor() {
    inject(DestroyRef).onDestroy(() => this.handoff.forgetNotice());
  }

  async signOut(): Promise<void> {
    await this.identity.logout();
    this.nav.navigate('/');
  }
}
