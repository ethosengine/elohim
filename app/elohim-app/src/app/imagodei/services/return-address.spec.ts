/**
 * Where sign-in may bring a person back to. The address travels in a link that
 * anyone can write, so this table is the boundary: a page of this origin, or
 * nothing.
 */
import { describe, expect, it } from 'vitest';

import { safeReturnUrl } from './return-address';

describe('safeReturnUrl', () => {
  it.each([
    '/account/data-privacy',
    '/lamad/path/foundations?chapter=1#start',
    '/community/governance/challenges/new?entityType=epr&next=https%3A%2F%2Fexample.org%2F',
  ])('keeps a page of this origin exactly as it was, query and fragment too: %s', address => {
    expect(safeReturnUrl(address)).toBe(address);
  });

  it.each([
    ['an absolute address', 'https://evil.example/account'],
    ['another host', '//evil.example/account'],
    ['another host behind a backslash', String.raw`/\evil.example`],
    ['another host behind two backslashes', String.raw`\\evil.example`],
    ['another host behind a tab a browser drops', '/\t/evil.example'],
    ['a script', 'javascript:alert(1)'],
    ['data', 'data:text/html,hello'],
    ['a relative path', 'account'],
    ['a list, from a repeated parameter', ['/account', '/shefa']],
    ['nothing', undefined],
  ])('refuses %s', (_what, address) => {
    expect(safeReturnUrl(address)).toBeNull();
  });

  it('never carries a token onward', () => {
    expect(
      safeReturnUrl('/account/security?session_token=abc&doorway_url=https%3A%2F%2Fd.example&tab=2')
    ).toBe('/account/security?tab=2');
    // Rebuilding the address must not turn a same-origin path into a host.
    expect(safeReturnUrl('/x/..//evil.example?access_token=abc')).toBeNull();
    expect(safeReturnUrl('/account#access_token=abc')).toBe('/account');
  });

  it.each(['/identity/login?returnUrl=%2Faccount', '/identity/register', '/auth/callback?code=1'])(
    'does not send a signed-in person back to a sign-in page: %s',
    address => {
      expect(safeReturnUrl(address)).toBeNull();
    }
  );
});
