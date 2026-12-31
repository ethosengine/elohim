/**
 * Imagodei Routes - Identity and presence management routes.
 *
 * Routes:
 * - /identity/login - Hosted human login
 * - /identity/register - New user registration
 * - /identity/profile - View/edit user profile (requires auth)
 * - /identity/presences - Contributor presence list (requires auth)
 * - /identity/presences/create - Create new contributor presence (requires auth)
 * - /identity/stewardship - Stewardship dashboard (requires auth)
 * - /identity/stewardship/capabilities - My capabilities view (requires auth)
 * - /identity/stewardship/policy/:subjectId - Policy console for subject (requires auth)
 * - /identity/stewardship/appeal/:grantId - Appeal a stewardship grant (requires auth)
 * - /identity/stewardship/intervention - Community intervention (requires auth)
 * - /identity/stewardship/intervention/initiate/:subjectId - Initiate intervention (requires auth)
 */

import { Routes } from '@angular/router';

import { pageTitle } from '@app/elohim/utils/page-title';

import { identityDefaultRedirectGuard } from './guards/identity-redirect.guard';
import { identityGuard } from './guards/identity.guard';

export const IMAGODEI_ROUTES: Routes = [
  {
    path: 'login',
    loadComponent: async () =>
      import('./components/login/login.component').then(m => m.LoginComponent),
    ...pageTitle('Sign in'),
  },
  {
    path: 'register',
    loadComponent: async () =>
      import('./components/register/register.component').then(m => m.RegisterComponent),
    ...pageTitle('Create an account'),
  },
  // Everything past sign-in sits in the shared frame, like every other place.
  {
    path: '',
    loadComponent: async () =>
      import('@app/elohim/components/elohim-navigator/place-layout.component').then(
        m => m.PlaceLayoutComponent
      ),
    data: { place: 'you' },
    children: [
      {
        path: 'profile',
        canActivate: [identityGuard],
        loadComponent: async () =>
          import('./components/profile/profile.component').then(m => m.ProfileComponent),
        ...pageTitle('Your profile'),
      },
      {
        path: 'presences',
        canActivate: [identityGuard],
        loadComponent: async () =>
          import('./components/presence-list/presence-list.component').then(
            m => m.PresenceListComponent
          ),
        ...pageTitle('Contributor presences'),
      },
      {
        path: 'presences/create',
        canActivate: [identityGuard],
        loadComponent: async () =>
          import('./components/create-presence/create-presence.component').then(
            m => m.CreatePresenceComponent
          ),
        ...pageTitle('Create a contributor presence'),
      },
      {
        path: 'stewardship',
        canActivate: [identityGuard],
        children: [
          {
            path: '',
            loadComponent: async () =>
              import('./components/stewardship-dashboard/stewardship-dashboard.component').then(
                m => m.StewardshipDashboardComponent
              ),
            ...pageTitle('Stewardship'),
          },
          {
            path: 'capabilities',
            loadComponent: async () =>
              import('./components/capabilities-dashboard/capabilities-dashboard.component').then(
                m => m.CapabilitiesDashboardComponent
              ),
            ...pageTitle('Stewardship: What you can do'),
          },
          {
            path: 'policy/:subjectId',
            loadComponent: async () =>
              import('./components/policy-console/policy-console.component').then(
                m => m.PolicyConsoleComponent
              ),
            ...pageTitle('Stewardship: Limits for a person'),
          },
          {
            path: 'appeal/:grantId',
            loadComponent: async () =>
              import('./components/appeal-wizard/appeal-wizard.component').then(
                m => m.AppealWizardComponent
              ),
            ...pageTitle('Stewardship: Appeal'),
          },
          {
            path: 'intervention',
            loadComponent: async () =>
              import('./components/community-intervention/community-intervention.component').then(
                m => m.CommunityInterventionComponent
              ),
            ...pageTitle('Stewardship: Community intervention'),
          },
          {
            path: 'intervention/view/:interventionId',
            loadComponent: async () =>
              import('./components/community-intervention/community-intervention.component').then(
                m => m.CommunityInterventionComponent
              ),
            ...pageTitle('Stewardship: An intervention'),
          },
          {
            path: 'intervention/initiate/:subjectId',
            loadComponent: async () =>
              import('./components/community-intervention/community-intervention.component').then(
                m => m.CommunityInterventionComponent
              ),
            ...pageTitle('Stewardship: Start an intervention'),
          },
        ],
      },
    ],
  },
  {
    path: '',
    pathMatch: 'full',
    canActivate: [identityDefaultRedirectGuard],
    children: [],
  },
];
