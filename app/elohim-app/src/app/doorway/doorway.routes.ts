import { Routes } from '@angular/router';

import { pageTitle } from '@app/elohim/utils/page-title';

/**
 * Doorway routing - Web hosting configuration for always-on nodes
 *
 * Routes:
 * - /doorway - Web hosting dashboard
 * - /doorway/config - SSL, domain, and proxy configuration
 *
 * Future routes:
 * - /doorway/ssl - SSL certificate management
 * - /doorway/domains - Custom domain configuration
 * - /doorway/logs - Access logs and diagnostics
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
            description:
              'Configure web hosting, SSL, and domain settings for your always-on Holochain nodes.',
          },
        }),
      },
      {
        path: 'elohim',
        loadComponent: async () =>
          import('../elohim/components/elohim-config/elohim-config.component').then(
            m => m.ElohimConfigComponent
          ),
        ...pageTitle('Doorway: Elohim'),
      },
      {
        path: 'config',
        loadComponent: async () =>
          import('./components/doorway-dashboard/doorway-dashboard.component').then(
            m => m.DoorwayDashboardComponent
          ),
        ...pageTitle('Doorway: Configuration', {
          seo: {
            description: 'SSL certificates, custom domains, and reverse proxy settings.',
          },
        }),
      },
    ],
  },
];
