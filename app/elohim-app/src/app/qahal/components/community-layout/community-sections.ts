import type { PageSection } from '@app/elohim/components/elohim-navigator/section.model';

/**
 * Community's own pages. Sensemaking is not here: it works on one piece of
 * content and is reached from it. Votes cast for you and Your governance profile join
 * the list when the node answers for them; until then their addresses say so.
 */
export const COMMUNITY_SECTIONS: readonly PageSection[] = [
  { label: 'Overview', route: '/community', exact: true, testid: 'community-nav-overview' },
  { label: 'Directory', route: '/community/directory', testid: 'community-nav-directory' },
  {
    label: 'Challenges',
    route: '/community/governance/challenges',
    testid: 'community-nav-challenges',
  },
];
