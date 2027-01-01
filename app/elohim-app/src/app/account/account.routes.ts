/**
 * Account Routes — lazy-loaded under /account.
 *
 * accountGuard protects the account's own pages: it settles a sign-in carried in
 * the link, confirms that someone is signed in, and starts loading the account.
 * Only /account/sign-in-link is open, for someone whose link did not sign them in.
 */

import { Routes } from '@angular/router';

import { pageTitle } from '@app/elohim/utils/page-title';

import { accountGuard } from './guards/account-guard';

export const ACCOUNT_ROUTES: Routes = [
  // Before the guarded frame, whose empty path would match it too.
  {
    path: 'sign-in-link',
    loadComponent: async () =>
      import('@app/elohim/components/elohim-navigator/place-layout.component').then(
        m => m.PlaceLayoutComponent
      ),
    data: { place: 'account' },
    children: [
      {
        path: '',
        loadComponent: async () =>
          import('./components/sign-in-link/sign-in-link.component').then(
            m => m.SignInLinkComponent
          ),
        ...pageTitle('Account: Sign in'),
      },
    ],
  },
  {
    path: '',
    canActivate: [accountGuard],
    loadComponent: async () =>
      import('./components/account-shell/account-shell.component').then(
        m => m.AccountShellComponent
      ),
    children: [
      { path: '', redirectTo: 'security', pathMatch: 'full' },
      {
        path: 'security',
        loadComponent: async () =>
          import('./components/security-signin-pane/security-signin-pane.component').then(
            m => m.SecuritySigninPaneComponent
          ),
        ...pageTitle('Account: Security and sign-in'),
      },
      {
        path: 'personal-info',
        loadComponent: async () =>
          import('./components/personal-info-pane/personal-info-pane.component').then(
            m => m.PersonalInfoPaneComponent
          ),
        ...pageTitle('Account: Personal info'),
      },
      {
        path: 'data-privacy',
        loadComponent: async () =>
          import('./components/data-privacy-pane/data-privacy-pane.component').then(
            m => m.DataPrivacyPaneComponent
          ),
        ...pageTitle('Account: Data and privacy'),
      },
      {
        path: 'people-sharing',
        loadComponent: async () =>
          import('./components/people-sharing-pane/people-sharing-pane.component').then(
            m => m.PeopleSharingPaneComponent
          ),
        ...pageTitle('Account: People and sharing'),
      },
      {
        path: 'third-party-apps',
        loadComponent: async () =>
          import('./components/third-party-apps-pane/third-party-apps-pane.component').then(
            m => m.ThirdPartyAppsPaneComponent
          ),
        ...pageTitle('Account: Third-party apps'),
      },
    ],
  },
];
