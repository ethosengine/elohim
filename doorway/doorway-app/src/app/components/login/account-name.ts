/**
 * The name a person types to say which account is theirs: "ada", or the whole
 * address "ada@alpha.elohim.host".
 *
 * The doorway takes the name alone, and the page tells an account here from one at another
 * doorway.
 */

import { gatewayDomain } from '../../core/gateway-domain';

export interface TypedAccount {
  /** The part before the first @, which is the part the doorway keeps. */
  name: string;
  /** The doorway address after it, without a port; null when only a name was typed. */
  host: string | null;
}

export function readTypedAccount(typed: string): TypedAccount {
  const [name, ...rest] = typed.trim().replace(/^@/, '').split('@');
  const host = (rest.at(-1) ?? '').trim().toLowerCase().replace(/:\d*$/, '');
  return { name: name.trim(), host: host || null };
}

/** The host of a doorway's own URL, or null when it is not a web address. */
export function doorwayHost(url: string): string | null {
  if (!URL.canParse(url)) return null;
  const { protocol, hostname } = new URL(url);
  return protocol === 'https:' || protocol === 'http:' ? hostname.toLowerCase() : null;
}

/**
 * Do accounts at `accountHost` live at the doorway answering on `doorwayHostname`?
 *
 * Yes means that such a doorway would say so. Callers show the doorway's own address and let
 * the person choose.
 */
export function servesAccountsAt(doorwayHostname: string, accountHost: string): boolean {
  return gatewayDomain(doorwayHostname.toLowerCase()) === gatewayDomain(accountHost);
}

/**
 * On a developer's own machine the page's address says nothing about which
 * accounts live here, so the page does not judge an address and the doorway does.
 */
const LOOPBACK = new Set(['localhost', '127.0.0.1', '[::1]']);

/** Is `account` one this page's own doorway keeps, as far as the page's address can tell? */
export function livesHere(account: TypedAccount, pageHostname: string): boolean {
  return (
    account.host === null ||
    LOOPBACK.has(pageHostname) ||
    servesAccountsAt(pageHostname, account.host)
  );
}

/**
 * What the field should hold once the person has left it: the name alone for an
 * account here, and what they typed for one that lives elsewhere.
 */
export function tidyAccount(typed: string, pageHostname: string): string {
  const account = readTypedAccount(typed);
  return account.name && livesHere(account, pageHostname) ? account.name : typed.trim();
}
