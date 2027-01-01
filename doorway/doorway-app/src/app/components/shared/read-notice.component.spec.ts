import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';

import { Read, type ReadResult } from '../../core/read/read';
import type { AccountResponse } from '../../models/doorway.model';
import { AuthStateService } from '../../services/auth-state.service';
import { ReadNoticeComponent } from './read-notice.component';

const refused: ReadResult<string> = { kind: 'refused', status: 401 };

describe('ReadNoticeComponent, when a list answers 401', () => {
  /** `reread` is what asking for the account again finds out. */
  async function open(
    answer: () => ReadResult<string>,
    reread: 'read' | 'ended' | 'failed',
    known = true
  ) {
    const ana = () => ({ identifier: 'ana' }) as AccountResponse;
    const account = signal<AccountResponse | null>(known ? ana() : null);
    const signIn = signal<string | null>('token');
    const refresh = vi.fn(async () => {
      if (reread === 'read') account.set(ana());
      if (reread === 'ended') {
        account.set(null);
        signIn.set(null);
      }
    });
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        { provide: AuthStateService, useValue: { account, signIn, refresh } },
      ],
    });
    const goTo = vi.spyOn(TestBed.inject(Router), 'navigateByUrl').mockResolvedValue(true);
    const source = vi.fn(async () => answer());
    const read = new Read(source);
    await read.load();
    const fixture = TestBed.createComponent(ReadNoticeComponent);
    fixture.componentRef.setInput('read', read);
    fixture.componentRef.setInput('what', 'the list');
    fixture.detectChanges();
    const page = fixture.nativeElement as HTMLElement;
    const signInAgain = async () => {
      page.querySelector('button')!.focus();
      page.querySelector('button')!.click();
      await new Promise(resolve => setTimeout(resolve, 0));
      fixture.detectChanges();
    };
    return { fixture, page, signInAgain, goTo, source, signIn };
  }

  it('says the account is not allowed, and stops asking, when the sign-in proves good', async () => {
    const { fixture, page, signInAgain, goTo, source, signIn } = await open(() => refused, 'read');
    expect(page.textContent).toContain('Your sign-in has ended');
    await signInAgain();
    expect(source).toHaveBeenCalledTimes(2);
    expect(page.textContent).toContain("Only this doorway's administrators can see the list");
    expect(page.textContent).toContain('You are signed in as ana');
    expect(page.textContent).not.toContain('sign-in has ended');
    expect(page.querySelector('button')).toBeNull();
    expect(page.contains(document.activeElement)).toBe(true);
    expect(goTo).not.toHaveBeenCalled();

    // What was learnt is about that sign-in alone.
    signIn.set('another');
    fixture.detectChanges();
    expect(page.textContent).toContain('Your sign-in has ended');
  });

  it('shows the answer when only the first try was refused', async () => {
    const answers: ReadResult<string>[] = [refused, { kind: 'ok', value: 'here' }];
    const { page, signInAgain, goTo } = await open(() => answers.shift()!, 'read');
    await signInAgain();
    expect(page.textContent!.trim()).toBe('');
    expect(goTo).not.toHaveBeenCalled();
  });

  it('stays, and offers to try again, when the sign-in could not be checked', async () => {
    const answers: ReadResult<string>[] = [refused, refused, { kind: 'ok', value: 'here' }];
    const { page, signInAgain, goTo } = await open(() => answers.shift()!, 'failed');
    const button = page.querySelector('button')!;
    await signInAgain();
    expect(document.activeElement).toBe(button);
    expect(goTo).not.toHaveBeenCalled();
    expect(page.textContent).toContain("We couldn't check your sign-in just now");
    expect(page.textContent).not.toContain('sign-in has ended');
    expect(page.querySelector('button')!.textContent!.trim()).toBe('Try again');

    await signInAgain();
    expect(page.textContent!.trim()).toBe('');
  });

  it.each([
    ['the sign-in has ended', 'ended', true],
    ['no account is known', 'failed', false],
  ] as const)('goes to the sign-in page when %s', async (_, reread, known) => {
    const { page, signInAgain, goTo } = await open(() => refused, reread, known);
    await signInAgain();
    expect(goTo).toHaveBeenCalledTimes(1);
    expect(String(goTo.mock.calls[0][0])).toContain('/login');
    expect(page.textContent).not.toContain('administrators');
  });

  it('keeps the place of a person who tried again, when what failed is there now', async () => {
    const answers: ReadResult<string>[] = [
      { kind: 'failed', status: 503 },
      { kind: 'ok', value: 'here' },
    ];
    const { page, signInAgain } = await open(() => answers.shift()!, 'read');
    await signInAgain();
    expect(page.querySelector('button')).toBeNull();
    expect(page.contains(document.activeElement)).toBe(true);
  });
});
