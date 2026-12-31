import type { PageSection } from '@app/elohim/components/elohim-navigator/section.model';

/**
 * Shefa's own pages. Only pages that work are listed: a route that still shows
 * the "planned" card (`data.placeholder`) joins this list when it is built.
 */
export const SHEFA_SECTIONS: readonly PageSection[] = [
  {
    label: 'Overview',
    icon: 'home',
    route: '/shefa',
    exact: true,
    testid: 'shefa-nav-shefa',
  },
  {
    label: 'Stewardship',
    icon: 'stewardship',
    route: '/shefa/devices',
    group: 'Yours',
    testid: 'shefa-nav-devices',
  },
  {
    label: 'Resources',
    icon: 'folder_open',
    route: '/shefa/resources',
    testid: 'shefa-nav-resources',
  },
  {
    label: 'Your devices',
    icon: 'devices',
    route: '/shefa/cluster',
    testid: 'shefa-nav-cluster',
  },
  {
    label: 'Peer households',
    icon: 'neighbour',
    route: '/shefa/peers',
    group: 'With others',
    testid: 'shefa-nav-peers',
  },
  {
    label: 'Reciprocity',
    icon: 'exchange',
    route: '/shefa/reciprocity',
    testid: 'shefa-nav-reciprocity',
  },
  {
    label: 'Network health',
    icon: 'monitor_heart',
    route: '/shefa/dashboard',
    testid: 'shefa-nav-dashboard',
  },
];
