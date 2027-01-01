import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { AccountShellComponent } from './account-shell.component';
import { EprNavService } from '@app/elohim/services/epr-nav.service';
import { AuthService } from '@app/imagodei';
import { AccountService } from '../../services/account.service';
import { HandoffService, type HandoffNotice } from '../../services/handoff.service';

describe('AccountShellComponent', () => {
  const mockAccountService = {
    account: signal(null),
    loading: signal(false),
    error: signal(null),
  };

  const notice = signal<HandoffNotice | null>(null);
  const handoff = { notice, forgetNotice: () => notice.set(null) };
  const navigate = vi.fn();

  beforeEach(async () => {
    notice.set(null);
    navigate.mockClear();
    localStorage.clear();
    await TestBed.configureTestingModule({
      imports: [AccountShellComponent],
      providers: [
        provideRouter([]),
        { provide: AccountService, useValue: mockAccountService },
        { provide: HandoffService, useValue: handoff },
        { provide: EprNavService, useValue: { navigate } },
      ],
    }).compileComponents();
  });

  it('should create', () => {
    const fixture = TestBed.createComponent(AccountShellComponent);
    expect(fixture.componentInstance).toBeTruthy();
  });

  it('should render the pane nav with data-testid', () => {
    const fixture = TestBed.createComponent(AccountShellComponent);
    fixture.detectChanges();
    const nav = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="account-pane-nav"]'
    );
    expect(nav).toBeTruthy();
  });

  it('sets the pages that are not built apart, under a name that says so', () => {
    const fixture = TestBed.createComponent(AccountShellComponent);
    fixture.detectChanges();
    const nav = (fixture.nativeElement as HTMLElement).querySelector('elohim-subnav')!;
    const names = Array.from(nav.children, el => el.getAttribute('data-testid') ?? el.textContent);
    expect(names).toEqual(['nav-security', 'Not built yet', 'nav-personal-info']);
  });

  it('should render a router-outlet', () => {
    const fixture = TestBed.createComponent(AccountShellComponent);
    fixture.detectChanges();
    const outlet = (fixture.nativeElement as HTMLElement).querySelector('router-outlet');
    expect(outlet).toBeTruthy();
  });

  describe('after a link that carried a sign-in', () => {
    const part = (el: HTMLElement, testid: string) =>
      el.querySelector<HTMLElement>(`[data-testid="${testid}"]`);
    const show = () => {
      TestBed.inject(AuthService).setAuthFromResult({
        success: true,
        token: 'token',
        humanId: 'human-adam',
        agentPubKey: 'key',
        identifier: 'adam',
        expiresAt: Date.now() + 3600_000,
      });
      const fixture = TestBed.createComponent(AccountShellComponent);
      fixture.detectChanges();
      return { fixture, page: fixture.nativeElement as HTMLElement };
    };

    it('says who is still signed in, once', () => {
      const { fixture, page } = show();
      expect(part(page, 'kept-sign-in')).toBeNull();

      notice.set('kept');
      fixture.detectChanges();
      expect(part(page, 'kept-sign-in')?.textContent).toContain('still signed in as adam.');
      expect(part(page, 'kept-sign-in')?.textContent).toContain('sign out first');

      fixture.destroy();
      expect(notice()).toBeNull();
    });

    it('says who the link signed in, and signs them out if that is someone else', async () => {
      const { fixture, page } = show();
      expect(part(page, 'link-sign-in')).toBeNull();

      notice.set('signed-in');
      fixture.detectChanges();
      expect(part(page, 'link-sign-in')?.textContent).toContain(
        'You are now signed in as adam. If that is not you, sign out.'
      );

      part(page, 'link-sign-out')!.click();
      await vi.waitFor(() => expect(navigate).toHaveBeenCalledWith('/'));
      expect(TestBed.inject(AuthService).stillSignedIn()).toBe(false);
      fixture.detectChanges();
      expect(part(page, 'link-sign-in')).toBeNull();
    });
  });
});
