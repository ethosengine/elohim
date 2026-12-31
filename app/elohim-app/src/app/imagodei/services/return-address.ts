/**
 * Where sign-in may bring a person back to.
 *
 * The address travels in links and in browser storage, so anyone can write it.
 * One rule decides for every entry (sign-in, account creation, the callback,
 * the account guard): a page of this origin, without a token, or nothing.
 */

/** Any origin will do: it only has to survive parsing unchanged. */
const BASE = 'https://app.invalid';

/** Parameters that carry, or lead to, a credential. They never travel onward. */
const CREDENTIAL_PARAMS = [
  'session_token',
  'doorway_url',
  'token',
  'access_token',
  'id_token',
  'refresh_token',
];

/** Pages that exist to sign someone in. Coming back to one would loop. */
const SIGN_IN_PAGES = new Set(['/identity/login', '/identity/register', '/auth/callback']);

/** Browsers drop these while reading an address, which can turn a path into a host. */
function hasHiddenCharacters(value: string): boolean {
  return [...value].some(c => c === '\\' || (c.codePointAt(0) ?? 0) <= 0x20);
}

/**
 * The address if it is a page of this app's origin, with its query and
 * fragment, otherwise null. Credentials are taken out.
 */
export function safeReturnUrl(value: unknown): string | null {
  if (typeof value !== 'string' || !value.startsWith('/') || hasHiddenCharacters(value)) {
    return null;
  }

  let url: URL;
  try {
    url = new URL(value, BASE);
  } catch {
    return null;
  }
  // `/x/..//host` stays on this origin while it is parsed, but its path alone
  // reads as another host.
  if (url.origin !== BASE || url.pathname.startsWith('//') || SIGN_IN_PAGES.has(url.pathname)) {
    return null;
  }

  const fragment = new URLSearchParams(url.hash.slice(1));
  const inQuery = CREDENTIAL_PARAMS.filter(name => url.searchParams.has(name));
  const inFragment = CREDENTIAL_PARAMS.some(name => fragment.has(name));
  if (inQuery.length === 0 && !inFragment) return value;

  for (const name of inQuery) url.searchParams.delete(name);
  if (inFragment) url.hash = '';
  return `${url.pathname}${url.search}${url.hash}`;
}
