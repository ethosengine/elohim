/**
 * Account Guard — protects all /account/* routes.
 *
 * 1. A doorway hand-off (?session_token=xxx) is exchanged first, and then the
 *    page is opened again without it, so the token stays out of the address
 *    bar, the browser history and any link copied from the page.
 * 2. Someone who is not signed in goes to sign in, carrying the page they
 *    asked for. The token never goes with them.
 * 3. The account starts loading and the page opens at once. Waiting for it here
 *    held a blank screen for as long as the server took; the page reads
 *    AccountService.status() and says what is happening.
 */

import { inject } from '@angular/core';
import { type CanActivateFn, RedirectCommand, Router, type UrlTree } from '@angular/router';

import { AuthService } from '@app/imagodei';
import { safeReturnUrl } from '@app/imagodei/services/return-address';

import { AccountService } from '../services/account.service';
import { HandoffService } from '../services/handoff.service';

export const accountGuard: CanActivateFn = async (route, state) => {
  const auth = inject(AuthService);
  const handoff = inject(HandoffService);
  const account = inject(AccountService);
  const router = inject(Router);

  const page = safeReturnUrl(state.url) ?? '/account';
  const signIn = (): UrlTree =>
    router.createUrlTree(['/identity/login'], { queryParams: { returnUrl: page } });

  const sessionToken = route.queryParamMap.get('session_token');
  if (sessionToken) {
    // doorway_url is appended by the doorway redirect so the exchange call goes
    // to the correct host. Without it the exchange is asked of this origin.
    const doorwayUrl = route.queryParamMap.get('doorway_url') ?? '';
    const exchanged = await handoff.consumeHandoffToken(sessionToken, doorwayUrl);
    return new RedirectCommand(exchanged ? router.parseUrl(page) : signIn(), { replaceUrl: true });
  }

  if (!auth.stillSignedIn()) return signIn();

  void account.refresh();
  return true;
};
