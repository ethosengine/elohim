import type { Location } from '@angular/common';

/** Handed to the account page in the navigation when the account has only just been made. */
export const ACCOUNT_READY = { accountReady: true };

/**
 * Whether the account has only just been made. True once: the browser keeps what it was handed
 * for Back and for a reload, so it is taken out here, and what the router keeps there stays.
 */
export function takeAccountReady(location: Location): boolean {
  const { accountReady, ...kept } = (location.getState() ?? {}) as Record<string, unknown>;
  if (accountReady !== true) return false;
  location.replaceState(location.path(true), '', kept);
  return true;
}

/**
 * The main app's own sign-in, told to use the doorway at this address. That doorway then offers
 * one click to go on as the person already signed in here (elohim-app, `LoginComponent`).
 *
 * `person` is who that is: the main app keeps its own sign-in, which may be someone else's.
 */
export function mainAppAddress(person: string | undefined, returnUrl?: string): string {
  const params = new URLSearchParams({
    doorway: 'here',
    ...(person && { login_hint: person }),
    ...(returnUrl && { returnUrl }),
  });
  return `/identity/login?${params}`;
}
