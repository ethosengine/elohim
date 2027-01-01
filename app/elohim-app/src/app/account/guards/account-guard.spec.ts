/**
 * accountGuard — who may open an account page, and what survives sign-in.
 */
import { TestBed } from '@angular/core/testing';
import {
  RedirectCommand,
  Router,
  convertToParamMap,
  provideRouter,
  type ActivatedRouteSnapshot,
  type RouterStateSnapshot,
  type UrlTree,
} from '@angular/router';

import { vi } from 'vitest';

import { AuthService } from '@app/imagodei';

import { AccountService } from '../services/account.service';
import { HandoffService } from '../services/handoff.service';

import { accountGuard } from './account-guard';

describe('accountGuard', () => {
  const auth = { stillSignedIn: vi.fn() };
  const handoff = { consumeHandoffToken: vi.fn() };
  const account = { refresh: vi.fn() };

  const open = async (url: string): Promise<unknown> => {
    const query = Object.fromEntries(new URL(url, 'http://app.test').searchParams);
    const route = { queryParamMap: convertToParamMap(query) } as unknown as ActivatedRouteSnapshot;
    return TestBed.runInInjectionContext(async () =>
      accountGuard(route, { url } as RouterStateSnapshot)
    );
  };
  const address = (result: unknown): string =>
    TestBed.inject(Router).serializeUrl(
      result instanceof RedirectCommand ? result.redirectTo : (result as UrlTree)
    );

  beforeEach(() => {
    vi.resetAllMocks();
    account.refresh.mockResolvedValue(true);
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        { provide: AuthService, useValue: auth },
        { provide: HandoffService, useValue: handoff },
        { provide: AccountService, useValue: account },
      ],
    });
  });

  it('refuses a signed-out person and remembers the page they asked for', async () => {
    auth.stillSignedIn.mockReturnValue(false);

    expect(address(await open('/account/data-privacy?tab=2'))).toBe(
      `/identity/login?returnUrl=${encodeURIComponent('/account/data-privacy?tab=2')}`
    );
    expect(account.refresh).not.toHaveBeenCalled();
  });

  it('does not carry the doorway hand-off token into the return address', async () => {
    auth.stillSignedIn.mockReturnValue(false);
    handoff.consumeHandoffToken.mockResolvedValue('failed');

    const tree = address(
      await open('/account/security?session_token=secret&doorway_url=https://d')
    );

    expect(tree).toBe(`/identity/login?returnUrl=${encodeURIComponent('/account/security')}`);
  });

  it('takes a used hand-off token out of the address before the page opens', async () => {
    auth.stillSignedIn.mockReturnValue(true);
    handoff.consumeHandoffToken.mockResolvedValue('signed-in');

    const result = await open('/account/security?session_token=secret&doorway_url=');

    expect(result).toBeInstanceOf(RedirectCommand);
    expect((result as RedirectCommand).navigationBehaviorOptions?.replaceUrl).toBe(true);
    expect(address(result)).toBe('/account/security');
  });

  it('opens the page without waiting for the account to load', async () => {
    auth.stillSignedIn.mockReturnValue(true);
    account.refresh.mockReturnValue(new Promise(() => {}));

    await expect(open('/account/security')).resolves.toBe(true);
    expect(account.refresh).toHaveBeenCalled();
  });
});
