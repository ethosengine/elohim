import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { AccountShellComponent } from './account-shell.component';
import { AccountService } from '../../services/account.service';

describe('AccountShellComponent', () => {
  const mockAccountService = {
    account: signal(null),
    loading: signal(false),
    error: signal(null),
  };

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [AccountShellComponent],
      providers: [provideRouter([]), { provide: AccountService, useValue: mockAccountService }],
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
    expect(names).toEqual([
      'nav-security',
      'Not built yet',
      'nav-personal-info',
      'nav-data-privacy',
      'nav-people-sharing',
      'nav-third-party-apps',
    ]);
  });

  it('should render a router-outlet', () => {
    const fixture = TestBed.createComponent(AccountShellComponent);
    fixture.detectChanges();
    const outlet = (fixture.nativeElement as HTMLElement).querySelector('router-outlet');
    expect(outlet).toBeTruthy();
  });
});
