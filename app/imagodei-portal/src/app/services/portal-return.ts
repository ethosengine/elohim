/**
 * Where the portal may send a person back to after they sign in: a page of
 * this portal, on this origin. Carried as `?return_to=`; anything that could
 * leave the portal (another origin, `//host`, `/\host`, a path outside the
 * portal's base) is refused, so a crafted sign-in link cannot bounce a
 * person elsewhere.
 */

/** Query parameter carrying the page to come back to. */
export const RETURN_TO_PARAM = "return_to";

/** Any origin will do: it only has to survive parsing unchanged. */
const ORIGIN = "https://portal.invalid";

/**
 * The return target if it is a page of this portal, else null. The address is
 * read the way a browser reads it: `/auth/portal/../../admin` starts with the
 * portal's base and is not in it.
 */
export function safePortalReturn(
  value: unknown,
  portalBase: string,
): string | null {
  if (typeof value !== "string" || !value.startsWith(portalBase)) return null;
  // Browsers turn a backslash into a slash and drop tabs and line breaks.
  if (/[\\\s]/.test(value)) return null;
  try {
    const { origin, pathname } = new URL(value, ORIGIN);
    return origin === ORIGIN && pathname.startsWith(portalBase) ? value : null;
  } catch {
    return null;
  }
}

/**
 * Asks the root for its sign-in even when a session is still open — a
 * witness asked the person to sign in again, or this browser's sign-in can
 * no longer be confirmed.
 */
export const SIGN_IN_PARAM = "sign_in";

/** The portal's sign-in page, remembering `here` to come back to. */
export function signInUrl(portalBase: string, here: string): string {
  return `${portalBase}?${SIGN_IN_PARAM}=1&${RETURN_TO_PARAM}=${encodeURIComponent(here)}`;
}
