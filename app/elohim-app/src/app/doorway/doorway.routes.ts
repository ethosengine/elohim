import { Routes } from '@angular/router';

import { pageTitle } from '@app/elohim/utils/page-title';

/**
 * Doorway routing - the pages for the people who run a doorway.
 *
 * - /doorway - How the doorway is doing
 * - /doorway/elohim - What answers when someone asks the elohim
 * - /doorway/config - Goes to /doorway: there is nothing to configure here yet
 */
export const DOORWAY_ROUTES: Routes = [
  {
    path: '',
    loadComponent: async () =>
      import('./components/doorway-layout/doorway-layout.component').then(
        m => m.DoorwayLayoutComponent
      ),
    children: [
      {
        path: '',
        pathMatch: 'full',
        loadComponent: async () =>
          import('./components/doorway-dashboard/doorway-dashboard.component').then(
            m => m.DoorwayDashboardComponent
          ),
        ...pageTitle('Doorway', {
          seo: {
            description: 'How this doorway is doing, for the people who run it.',
          },
        }),
      },
      {
        path: 'elohim',
        loadComponent: async () =>
          import('./components/doorway-elohim-config/doorway-elohim-config.component').then(
            m => m.DoorwayElohimConfigComponent
          ),
        ...pageTitle('Doorway: Elohim'),
      },
      { path: 'config', redirectTo: '', pathMatch: 'full' },
    ],
  },
];
