import { inject } from '@angular/core';
import { Router, Routes } from '@angular/router';

import { legacyResourceRedirect } from './elohim/components/epr-home/legacy-resource-redirect';
import { pageTitle } from './elohim/utils/page-title';

// @coverage: 8.3% (2026-03-03)

/** The shared top bar, for pages whose place has no layout of its own. */
const placeLayout = async () =>
  import('./elohim/components/elohim-navigator/place-layout.component').then(
    m => m.PlaceLayoutComponent
  );

export const routes: Routes = [
  {
    path: '',
    pathMatch: 'full',
    loadComponent: placeLayout,
    children: [
      {
        path: '',
        loadComponent: async () =>
          import('./components/home/home.component').then(m => m.HomeComponent),
        title: 'elohim.host - Digital Infrastructure for Human Flourishing',
        data: { protocolContent: true, fallbackCid: 'elohim-host-landing' },
      },
    ],
  },
  {
    path: 'community',
    loadChildren: async () => import('./qahal/community.routes').then(m => m.COMMUNITY_ROUTES),
  },
  {
    path: 'shefa',
    loadChildren: async () => import('./shefa/shefa.routes').then(m => m.SHEFA_ROUTES),
  },
  {
    path: 'identity',
    loadChildren: async () => import('./imagodei/imagodei.routes').then(m => m.IMAGODEI_ROUTES),
  },
  {
    path: 'account',
    loadChildren: async () => import('./account/account.routes').then(m => m.ACCOUNT_ROUTES),
  },
  {
    path: 'doorway',
    loadChildren: async () => import('./doorway/doorway.routes').then(m => m.DOORWAY_ROUTES),
  },
  {
    path: 'avodah',
    loadChildren: async () => import('./avodah/avodah.routes').then(m => m.AVODAH_ROUTES),
  },
  // OAuth callback route for doorway authentication
  {
    path: 'auth/callback',
    loadComponent: async () =>
      import('./imagodei/components/auth-callback/auth-callback.component').then(
        m => m.AuthCallbackComponent
      ),
    ...pageTitle('Signing you in'),
  },
  // Full-page content delivery with protocol omnibar (no app chrome)
  {
    path: 'deliver/:slug',
    loadComponent: async () =>
      import('./elohim/components/content-delivery/content-delivery.component').then(
        m => m.ContentDeliveryComponent
      ),
    ...pageTitle('Content'),
  },
  // Legacy resource URL. Durable /resource/{id} links exist in the wild; the atom
  // home at the universal address below subsumed the resource viewer (spec
  // 2026-09-02 §11), so this redirects there — minted, query params kept, and the
  // viewer's old tab fragment mapped onto the leg that now carries it
  // (network→holds, governance→governed, trust→from). `pathMatch: 'full'` keeps
  // deeper paths (e.g. an editor under /resource/{id}/edit) from being captured.
  // SSR never sees a fragment (browsers do not send it); the hydrated client router
  // re-runs this redirect with the fragment on bootstrap, which is where it matters.
  {
    path: 'resource/:resourceId',
    pathMatch: 'full',
    redirectTo: redirect => inject(Router).parseUrl(legacyResourceRedirect(redirect)),
  },
  // Universal EPR address (§12.1) — the atom's own home, shell-owned (spec
  // 2026-09-02-epr-atom-home-shell-component-design). Reachable-but-unclaimed
  // atoms render here; the doorway serves this bundle for any /epr/* path.
  {
    path: 'epr',
    loadComponent: placeLayout,
    children: [
      {
        path: ':resourceId',
        loadComponent: async () =>
          import('./elohim/components/epr-home/epr-home.component').then(m => m.EprHomeComponent),
        ...pageTitle('Record', { protocolContent: true }),
      },
      // Raw-node inspector (§12.6 Slice 0) — shows the EPR AS AN ATOM (its own
      // fields/provenance), distinct from the rich pillar viewer above. Doorway
      // serves the shell for /epr/{id}/raw (landed separately). One segment more,
      // so it cannot cross-match the route above regardless of order; the only
      // ordering constraint is that both stay above the ** catch-all (they do).
      // Same resourceId param name.
      {
        path: ':resourceId/raw',
        loadComponent: async () =>
          import('./elohim/components/epr-raw-node/epr-raw-node.component').then(
            m => m.EprRawNodeComponent
          ),
        ...pageTitle('Raw node', { protocolContent: true }),
      },
    ],
  },
  // Hidden-but-accessible debug surface (chrome://flags model). Always resolves
  // by URL; the nav entry is gated by DebugModeService. No guard — it reads only
  // already-public endpoints, so gating the route would protect nothing.
  {
    path: 'debug',
    loadComponent: placeLayout,
    data: { place: 'debug' },
    children: [
      {
        path: '',
        loadComponent: async () =>
          import('./debug/debug-shell.component').then(m => m.DebugShellComponent),
        ...pageTitle('Diagnostics'),
      },
    ],
  },
  // Dev-only doc-sync harness — un-tree-shakes ContentDocSyncService and is the
  // look-rail render target for the Automerge content-sync browser leg.
  // /dev/doc-sync?id=<contentId>. Reads only the already-public /sync surface.
  {
    path: 'dev/doc-sync',
    loadComponent: async () =>
      import('./elohim/components/dev/doc-sync-harness.component').then(
        m => m.DocSyncHarnessComponent
      ),
    ...pageTitle('Doc-sync harness'),
  },
  // Spatial map — cross-pillar geospatial view (Places, resources, governance)
  {
    path: 'map',
    loadComponent: placeLayout,
    data: { place: 'map' },
    children: [
      {
        path: '',
        loadComponent: async () =>
          import('./elohim/components/spatial-map/spatial-map.component').then(
            m => m.SpatialMapComponent
          ),
        ...pageTitle('Map'),
      },
    ],
  },
  // EPR protocol handler redirect (web+epr:// links from outside the app)
  {
    path: 'resolve',
    loadComponent: async () =>
      import('./elohim/components/epr-resolve-redirect/epr-resolve-redirect.component').then(
        m => m.EprResolveRedirectComponent
      ),
    ...pageTitle('Opening a link'),
  },
  // 404 catch-all - must be last
  {
    path: '**',
    loadComponent: placeLayout,
    children: [
      {
        path: '',
        loadComponent: async () =>
          import('./components/not-found/not-found.component').then(m => m.NotFoundComponent),
        ...pageTitle('Page not found'),
      },
    ],
  },
];
