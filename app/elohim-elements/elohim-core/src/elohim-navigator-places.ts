/**
 * The one list of places a person can go, shared by every host that renders
 * <elohim-navigator>. The element itself still takes its places from the host
 * (`contextApps`): this module is data a host passes in, so a page never keeps
 * its own copy and two bundles never disagree about what exists.
 */

export type ElohimContextApp =
  | 'lamad'
  | 'community'
  | 'shefa'
  | 'avodah'
  | 'map'
  | 'doorway'
  | 'account'
  | 'you'
  | 'debug';

export interface ElohimContextAppConfig {
  id: ElohimContextApp;
  name: string;
  /** An <elohim-icon> name: a concept (`learning`) or a drawing (`map`). */
  icon: string;
  route: string;
  tagline: string;
  /** False lists the place, marked as not open yet, and does not link it. */
  available: boolean;
}

export interface ElohimIdentityRoutes {
  profile?: string;
  account?: string;
  learning?: string;
  login?: string;
  register?: string;
}

/** Every place that is open to everyone. A place has one name: here, in its title, on its page. */
export const ELOHIM_PLACES: readonly ElohimContextAppConfig[] = [
  {
    id: 'lamad',
    name: 'Lamad',
    icon: 'learning',
    route: '/lamad',
    tagline: 'Learning',
    available: true,
  },
  {
    id: 'community',
    name: 'Community',
    icon: 'community',
    route: '/community',
    tagline: 'People and governance',
    available: true,
  },
  {
    id: 'shefa',
    name: 'Shefa',
    icon: 'stewardship',
    route: '/shefa',
    tagline: 'Shared resources',
    available: true,
  },
  {
    id: 'avodah',
    name: 'Avodah',
    icon: 'work',
    route: '/avodah',
    tagline: 'Work together',
    available: true,
  },
  {
    id: 'map',
    name: 'Map',
    icon: 'map',
    route: '/map',
    tagline: 'Places near you',
    available: true,
  },
];

/** For a person who runs a doorway. */
export const ELOHIM_DOORWAY_PLACE: ElohimContextAppConfig = {
  id: 'doorway',
  name: 'Doorway',
  icon: 'door_front',
  route: '/doorway',
  tagline: 'Host for others',
  available: true,
};

/** For a person who has asked to see how their node is running. */
export const ELOHIM_DEBUG_PLACE: ElohimContextAppConfig = {
  id: 'debug',
  name: 'Diagnostics',
  icon: 'monitor_heart',
  route: '/debug',
  tagline: 'How this node is running',
  available: true,
};

/** The two pages about the person themselves. The identity menu leads there. */
export const ELOHIM_ACCOUNT_PLACE: ElohimContextAppConfig = {
  id: 'account',
  name: 'Account',
  icon: 'account_circle',
  route: '/account',
  tagline: 'Security and sign-in',
  available: true,
};

export const ELOHIM_YOU_PLACE: ElohimContextAppConfig = {
  id: 'you',
  name: 'You',
  icon: 'person',
  route: '/identity/profile',
  tagline: 'Your profile',
  available: true,
};

/**
 * The places to list for a person who is in `here`: the open ones, the ones
 * they have (`also`), and always the one they are in, so that the list can
 * mark where they are.
 */
export function placesFrom(
  here: string,
  also: readonly ElohimContextApp[] = []
): ElohimContextAppConfig[] {
  const own = [ELOHIM_DOORWAY_PLACE, ELOHIM_ACCOUNT_PLACE, ELOHIM_YOU_PLACE, ELOHIM_DEBUG_PLACE];
  return [...ELOHIM_PLACES, ...own.filter(({ id }) => id === here || also.includes(id))];
}

/** Where the identity menu leads, the same from every place. */
export const ELOHIM_IDENTITY_ROUTES = {
  profile: '/identity/profile',
  account: '/account',
  learning: '/lamad/me',
  login: '/identity/login',
  register: '/identity/register',
} as const satisfies ElohimIdentityRoutes;

/** Where any page sends a person who wants to look for something. Lamad answers it. */
export const ELOHIM_SEARCH_ROUTE = '/lamad/search';

/** Stand-ins the identity layer uses before it knows someone. Never a person's name. */
const PLACEHOLDER_NAMES = new Set(['', 'traveler', 'user', 'anonymous', 'unknown']);

/** A record's own id. An id never holds a space, so "Human-scale Studio" is still a name. */
const INTERNAL_ID = /^(?:(?:session-|uhC|did:|agent:|human[-:])\S*|[0-9a-f]{8}-\S*)$/i;

/**
 * The name to call a signed-in person: their display name, else the readable
 * part of what they sign in with, else nothing (the header then shows a person
 * icon). A placeholder or an internal id is never returned.
 */
export function personName(displayName?: string | null, identifier?: string | null): string {
  const name = displayName?.trim() ?? '';
  if (!INTERNAL_ID.test(name) && !name.includes('@') && !PLACEHOLDER_NAMES.has(name.toLowerCase()))
    return name;
  const signsInWith = [identifier ?? '', name].find(text => text.includes('@')) ?? identifier ?? '';
  const handle = signsInWith.split('@')[0]?.trim() ?? '';
  if (!handle || INTERNAL_ID.test(handle)) return '';
  return handle.charAt(0).toUpperCase() + handle.slice(1);
}
