import { Routes } from '@angular/router';

import { pageTitle } from '@app/elohim/utils/page-title';
import { identityGuard } from '@app/imagodei/guards/identity.guard';

const loadPlaceholder = async () =>
  import('./components/shared/shefa-placeholder.component').then(m => m.ShefaPlaceholderComponent);

/** Working pages that several plans lead to. */
const TO_HOME = { label: 'See what you gave and received', route: '/shefa' };
const TO_RESOURCES = { label: 'Browse your resources', route: '/shefa/resources' };

/**
 * Shefa's pages. A route with `data.placeholder` is only a plan: its page says it
 * is not built, and it stays out of SHEFA_SECTIONS until it is.
 */
export const SHEFA_ROUTES: Routes = [
  {
    path: '',
    loadComponent: async () =>
      import('./components/shefa-layout/shefa-layout.component').then(m => m.ShefaLayoutComponent),
    children: [
      {
        path: '',
        loadComponent: async () =>
          import('./components/shefa-home/shefa-home.component').then(m => m.ShefaHomeComponent),
        ...pageTitle('Shefa', {
          seo: {
            description:
              'What you have given and received, what you look after, and the households you share with.',
          },
        }),
      },
      {
        path: 'accounts',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Accounts', {
          placeholder: {
            title: 'Accounts',
            intent:
              'It is meant to bring the accounts you hold elsewhere, such as a bank account, next to what you hold here.',
            instead: TO_HOME,
          },
        }),
      },
      {
        path: 'transactions',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Transactions', {
          placeholder: {
            title: 'Transactions',
            intent:
              'It is meant to list every exchange you take part in, one line each, with a way to look closer.',
            instead: TO_HOME,
          },
        }),
      },
      {
        path: 'devices',
        loadComponent: async () =>
          import('./components/device-stewardship/device-stewardship.component').then(
            m => m.DeviceStewardshipComponent
          ),
        ...pageTitle('Shefa: Your stewardship'),
      },
      {
        path: 'cluster',
        loadComponent: async () =>
          import('./pages/my-cluster/my-cluster.component').then(m => m.MyClusterComponent),
        ...pageTitle('Shefa: Your devices', {
          seo: {
            description:
              'The devices that keep your things: whether each one is on, and how much room is left.',
          },
        }),
      },
      {
        path: 'peers',
        loadComponent: async () =>
          import('./pages/peer-topology/peer-topology.component').then(
            m => m.PeerTopologyComponent
          ),
        ...pageTitle('Shefa: Peer households', {
          seo: {
            description:
              'The households that keep copies for you, and the ones you keep copies for.',
          },
        }),
      },
      {
        path: 'reciprocity',
        loadComponent: async () =>
          import('./pages/reciprocity-ledger/reciprocity-ledger.component').then(
            m => m.ReciprocityLedgerComponent
          ),
        ...pageTitle('Shefa: Reciprocity', {
          seo: {
            description:
              'What you and other households promised to keep for each other, and what is kept.',
          },
        }),
      },
      {
        // components/journal-page is the unfinished editor. Nothing in the app makes a
        // journal, its assistant answers with set phrases, and it hides a refused save.
        path: 'journal/:id',
        canActivate: [identityGuard],
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Journal', {
          placeholder: {
            title: 'Journal',
            intent:
              'It is meant for writing for yourself first, and then choosing what, if anything, to share.',
            instead: TO_HOME,
          },
        }),
      },
      {
        path: 'dashboard',
        loadComponent: async () =>
          import('../elohim/components/shefa-dashboard/shefa-dashboard.component').then(
            m => m.ShefaDashboardComponent
          ),
        ...pageTitle('Shefa: Network health', {
          seo: {
            description: 'How the households that keep content for each other are doing.',
          },
        }),
      },
      {
        path: 'resources',
        loadComponent: async () =>
          import('./components/resource-explorer/resource-explorer.component').then(
            m => m.ResourceExplorerComponent
          ),
        ...pageTitle('Shefa: Resources', {
          seo: {
            description: 'Browse and manage your stewarded resources across all categories.',
          },
        }),
      },
      {
        path: 'resources/property',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Property', {
          placeholder: {
            title: 'Property',
            intent:
              'It is meant for land, buildings and tools: who looks after them, and what has been agreed.',
            instead: TO_RESOURCES,
          },
        }),
      },
      {
        path: 'resources/energy',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Energy', {
          placeholder: {
            title: 'Energy',
            intent:
              'It is meant to show the energy a household or a neighbourhood makes, uses and shares.',
            instead: TO_RESOURCES,
          },
        }),
      },
      {
        path: 'resources/knowledge',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Knowledge', {
          placeholder: {
            title: 'Knowledge',
            intent:
              'It is meant to show what you have written, taught or curated, and who has built on it.',
            instead: TO_RESOURCES,
          },
        }),
      },
      {
        path: 'resources/:lensType',
        loadComponent: async () =>
          import('./components/resource-explorer/resource-explorer.component').then(
            m => m.ResourceExplorerComponent
          ),
        ...pageTitle('Shefa: Resources by kind'),
      },
      {
        path: 'resources/:lensType/:folderId',
        loadComponent: async () =>
          import('./components/resource-explorer/resource-explorer.component').then(
            m => m.ResourceExplorerComponent
          ),
        ...pageTitle('Shefa: Resource folder'),
      },
      {
        path: 'exchange',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Exchange', {
          placeholder: {
            title: 'Exchange',
            intent:
              'It is meant for asking for what you need and offering what you can spare, among people you know.',
            instead: {
              label: 'See what you and others keep for each other',
              route: '/shefa/reciprocity',
            },
          },
        }),
      },
      {
        path: 'insurance',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Mutual insurance', {
          placeholder: {
            title: 'Mutual insurance',
            intent: "It is meant for groups that agree to carry each other's losses.",
            instead: { label: 'See your peer households', route: '/shefa/peers' },
          },
        }),
      },
      {
        path: 'constitutional',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Constitutional limits', {
          placeholder: {
            title: 'Constitutional limits',
            intent:
              'It is meant to show the floor nobody should fall below and the ceiling nobody should pass, as a community has agreed them.',
            instead: TO_HOME,
          },
        }),
      },
      {
        path: 'planning',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Flow planning', {
          placeholder: {
            title: 'Flow planning',
            intent:
              'It is meant for planning ahead: what is coming in, what is going out, and what is left for later.',
            instead: TO_HOME,
          },
        }),
      },
      {
        path: 'settings',
        loadComponent: loadPlaceholder,
        ...pageTitle('Shefa: Settings', {
          placeholder: {
            title: 'Settings',
            intent: 'It is meant for choosing how Shefa counts and what it tells you.',
            instead: { label: 'Open your account settings', route: '/account' },
          },
        }),
      },
    ],
  },
];
