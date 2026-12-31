import type { PageSection } from '@app/elohim/components/elohim-navigator/section.model';

/**
 * Community's own pages. Sensemaking is not here: it works on one piece of
 * content and is reached from it.
 */
export const COMMUNITY_SECTIONS: readonly PageSection[] = [
  { label: 'Overview', route: '/community', exact: true, testid: 'community-nav-overview' },
  { label: 'Directory', route: '/community/directory', testid: 'community-nav-directory' },
  {
    label: 'Challenges',
    route: '/community/governance/challenges',
    testid: 'community-nav-challenges',
  },
  {
    label: 'Votes cast for you',
    route: '/community/governance/proxy-votes',
    testid: 'community-nav-proxy-votes',
  },
  {
    label: 'Your governance profile',
    route: '/community/governance/disposition',
    testid: 'community-nav-disposition',
  },
];
