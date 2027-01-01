import { HttpErrorResponse, provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';
import { Subject, of, throwError } from 'rxjs';

import { ConfirmDialogService } from '../../../core/notifications/confirm-dialog.service';
import type { AccountResponse } from '../../../models/doorway.model';
import { AuthStateService } from '../../../services/auth-state.service';
import { DoorwayAdminService } from '../../../services/doorway-admin.service';
import { AUTH_TOKEN_KEY } from '../../../services/doorway-session-token.store';
import { UsersTabComponent, useLines } from './users-tab.component';

const flushAsync = () => new Promise<void>(resolve => setTimeout(resolve, 0));

/** One account as the list and the panel receive it. Nobody has measured what it uses. */
const ana = {
  id: 'a1',
  identifier: 'ana',
  identifierType: 'username',
  permissionLevel: 'AUTHENTICATED',
  isActive: true,
  createdAt: '2026-10-15 3:04:05.123 +00:00:00',
};
const summary = { storageUsedMb: 0, storageLimitMb: 100, storagePercent: 0, isOverQuota: false };
const usage = { storageMb: 0, projectionQueries: 0, bandwidthMb: 0 };
const quota = { storageLimitMb: 100, dailyQueryLimit: 1000, dailyBandwidthLimitMb: 0 };

describe('useLines', () => {
  type Account = Parameters<typeof useLines>[0];
  const texts = (lastUpdated: Date | null) =>
    useLines({ usage: { ...usage, lastUpdated }, quota } as Account).map(line => line.text);

  it('gives the limits alone until something has been measured, and 0 as no limit', () => {
    expect(texts(null)).toEqual(['100 MB', '1,000', 'No limit']);
  });

  it('gives a measured zero as a zero', () => {
    expect(texts(new Date())[0]).toBe('0 MB. Limit: 100 MB');
  });
});

describe('UsersTabComponent', () => {
  let fixture: ComponentFixture<UsersTabComponent>;
  let http: HttpTestingController;

  const element = <T extends HTMLElement>(testid: string) =>
    (fixture.nativeElement as HTMLElement).querySelector<T>(`[data-testid="${testid}"]`);
  const answerList = () =>
    http
      .expectOne(request => request.url.startsWith('/admin/users?'))
      .flush({ users: [{ ...ana, ...summary }], total: 1, page: 1, limit: 20, totalPages: 1 });
  const settle = async () => {
    await flushAsync();
    fixture.detectChanges();
  };
  /** Sign in as `identifier`, or find that the account cannot be read when it is a status. */
  const signInAs = async (identifier: string | number) => {
    TestBed.inject(DoorwayAdminService).getAccount = () =>
      typeof identifier === 'string'
        ? of({ identifier } as AccountResponse)
        : throwError(() => new HttpErrorResponse({ status: identifier }));
    await TestBed.inject(AuthStateService).refresh();
  };
  const openAna = async () => {
    fixture.componentInstance.viewUser('a1');
    http.expectOne('/admin/users/a1').flush({ ...ana, usage, quota });
    await settle();
  };
  /** Another tab signs someone in. Who that is stays unknown until `answer` says. */
  const signInElsewhere = () => {
    const answer = new Subject<AccountResponse>();
    TestBed.inject(DoorwayAdminService).getAccount = () => answer;
    localStorage.setItem(AUTH_TOKEN_KEY, 'newer');
    globalThis.dispatchEvent(new StorageEvent('storage', { key: AUTH_TOKEN_KEY }));
    return answer;
  };
  let confirm: () => Promise<boolean>;
  const CHANGES = ['permission', 'change-permission', 'toggle-status', 'delete'];
  const offered = () => CHANGES.filter(control => element(`user-detail-${control}`));

  beforeEach(async () => {
    confirm = async () => true;
    // jsdom draws no modal: open and close it the way a browser reports them.
    HTMLDialogElement.prototype.showModal = function () {
      this.open = true;
    };
    HTMLDialogElement.prototype.close = function () {
      this.open = false;
      this.dispatchEvent(new Event('close'));
    };
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([]),
        { provide: ConfirmDialogService, useValue: { confirm: () => confirm() } },
      ],
    });
    localStorage.setItem(AUTH_TOKEN_KEY, 'token');
    await signInAs('root');
    fixture = TestBed.createComponent(UsersTabComponent);
    http = TestBed.inject(HttpTestingController);
    fixture.detectChanges();
    void fixture.componentInstance.refresh();
    answerList();
    await settle();
  });

  afterEach(() => {
    fixture.destroy();
    http.verify();
    vi.useRealTimers();
    localStorage.clear();
  });

  it('asks once for a name that was typed letter by letter', () => {
    vi.useFakeTimers();
    const field = element<HTMLInputElement>('users-search')!;
    for (const typed of ['a', 'an', 'ana']) {
      field.value = typed;
      field.dispatchEvent(new Event('input'));
      vi.advanceTimersByTime(100);
    }
    vi.advanceTimersByTime(1000);
    http.expectOne(request => request.url.includes('search=ana'));
  });

  it('opens a person, and asks for a permission only when its button is pressed', async () => {
    (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>('tbody button')!.click();
    http.expectOne('/admin/users/a1').flush({ ...ana, usage, quota });
    await settle();
    const panel = element<HTMLDialogElement>('user-detail-overlay')!;
    expect(panel.open).toBe(true);
    // Nothing records a sign-in, so a missing one is not "never".
    expect(panel.textContent).not.toContain('ever signed in');

    const menu = element<HTMLSelectElement>('user-detail-permission')!;
    menu.value = 'ADMIN';
    menu.dispatchEvent(new Event('change'));
    await settle();
    http.expectNone('/admin/users/a1/permission');
    element('user-detail-change-permission')!.click();
    await settle();
    http
      .expectOne('/admin/users/a1/permission')
      .flush({ error: 'Database error' }, { status: 500, statusText: 'Error' });
    await settle();
    expect(panel.querySelector('dd')!.textContent).toContain('Member');
    expect(panel.textContent).toContain("We couldn't change what ana");
  });

  it('stops offering changes once the doorway refuses one', async () => {
    fixture.componentInstance.viewUser('a1');
    http.expectOne('/admin/users/a1').flush({ ...ana, usage, quota });
    await settle();
    element('user-detail-toggle-status')!.click();
    await settle();
    http
      .expectOne('/admin/users/a1/status')
      .flush({ error: 'Admin permission required' }, { status: 403, statusText: 'Forbidden' });
    await settle();
    expect(element('user-detail-toggle-status')).toBeNull();
    expect(element('user-detail-permission')).toBeNull();
  });

  it('does not give an unanswered filter the count of the list before it', async () => {
    fixture.componentInstance.setPermissionFilter('ADMIN');
    http
      .expectOne(request => request.url.includes('permissionLevel=ADMIN'))
      .flush(null, { status: 503, statusText: 'Unavailable' });
    await settle();
    const count = (fixture.nativeElement as HTMLElement).querySelector('.count')!;
    expect(count.textContent).toBe('1 account, before this search or filter');
  });

  it('does not offer an administrator a change to their own account', async () => {
    await signInAs('ana');
    await openAna();
    expect(element('user-detail-own')).not.toBeNull();
    expect(offered()).toEqual([]);
  });

  it('offers no change from the moment another tab signs someone in, until it knows who', async () => {
    await openAna();
    expect(offered()).toEqual(CHANGES);

    const answer = signInElsewhere();
    await settle();
    expect(offered()).toEqual([]);
    expect(element('user-detail-own-unknown')).not.toBeNull();

    answer.next({ identifier: 'ana' } as AccountResponse);
    answer.complete();
    await settle();
    expect(offered()).toEqual([]);
    expect(element('user-detail-own')).not.toBeNull();
  });

  it('changes nothing when someone else was signed in before the person agreed', async () => {
    await openAna();
    confirm = async () => {
      signInElsewhere();
      return true;
    };
    element('user-detail-delete')!.click();
    await settle();
    http.expectNone('/admin/users/a1');
    expect(element('user-detail-overlay')!.textContent).toContain('Nothing was changed');
  });

  it('says that a change does not end a sign-in that is already open, and no more', async () => {
    await openAna();
    expect(element('user-detail-logout')!.textContent!.trim()).toBe(
      'A change here does not end a sign-in that is already open.'
    );
  });

  it('offers no change while it does not know whose account is whose, until it does', async () => {
    localStorage.setItem(AUTH_TOKEN_KEY, 'newer');
    await signInAs(503);
    await openAna();
    expect(offered()).toEqual([]);
    expect(element('user-detail-own-unknown')!.textContent!.trim()).toBe(
      "We couldn't load your own account, so nothing can be changed here yet."
    );
    const retry = element('user-detail-own-retry')!;
    const again = "We tried again just now, and it still didn't load.";
    const panel = element('user-detail-overlay')!;
    expect(panel.textContent).not.toContain(again);
    retry.focus();
    retry.click();
    await settle();
    expect(panel.querySelector('[role="status"]')!.textContent!.trim()).toBe(again);
    expect(document.activeElement).toBe(retry);

    TestBed.inject(DoorwayAdminService).getAccount = () =>
      of({ identifier: 'root' } as AccountResponse);
    retry.click();
    await settle();
    expect(offered()).toEqual(CHANGES);
    expect(element('user-detail-own-unknown')).toBeNull();
    expect(panel.textContent).not.toContain(again);
    expect(document.activeElement?.textContent).toBe('Change this account');
  });

  it('goes to the sign-in page when asking whose account it is finds nobody signed in', async () => {
    localStorage.setItem(AUTH_TOKEN_KEY, 'newer');
    await signInAs(503);
    await openAna();
    const goTo = vi.spyOn(TestBed.inject(Router), 'navigateByUrl').mockResolvedValue(true);
    TestBed.inject(DoorwayAdminService).getAccount = () =>
      throwError(() => new HttpErrorResponse({ status: 401 }));
    element('user-detail-own-retry')!.click();
    await settle();
    expect(String(goTo.mock.calls[0]?.[0])).toContain('/login');
  });

  it('does not take a person away from the page they went to while it was asking', async () => {
    localStorage.setItem(AUTH_TOKEN_KEY, 'newer');
    await signInAs(503);
    await openAna();
    const goTo = vi.spyOn(TestBed.inject(Router), 'navigateByUrl').mockResolvedValue(true);
    const answer = new Subject<AccountResponse>();
    TestBed.inject(DoorwayAdminService).getAccount = () => answer;
    element('user-detail-own-retry')!.click();
    fixture.destroy();
    answer.error(new HttpErrorResponse({ status: 401 }));
    await flushAsync();
    expect(goTo).not.toHaveBeenCalled();
  });
});
