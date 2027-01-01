import { TestBed } from '@angular/core/testing';
import { Router, provideRouter } from '@angular/router';

import { ConfirmDialogService } from './confirm-dialog.service';
import { NotificationService } from './notification.service';

describe('NotificationService', () => {
  let service: NotificationService;

  beforeEach(() => {
    vi.useFakeTimers();
    service = TestBed.inject(NotificationService);
  });
  afterEach(() => vi.useRealTimers());

  it('counts a repeated message instead of stacking it', () => {
    service.error('No');
    service.error('No');
    expect(service.notifications()).toMatchObject([{ message: 'No', times: 2 }]);
  });

  it('puts how the next try of an act ended in place of the last', () => {
    service.outcome({ kind: 'failed', status: 500, message: null }, 'add it', 'Added.');
    service.error('Something else');
    service.outcome({ kind: 'done', message: null }, 'add it', 'Added.');
    expect(service.notifications().map(n => n.message)).toEqual(['Something else', 'Added.']);
  });

  it('keeps a problem until it is dismissed, and a success while someone is on it', () => {
    service.error('Problem');
    service.success('Read me');
    const [, success] = service.notifications();
    service.hold(success.id);
    vi.advanceTimersByTime(60_000);
    expect(service.notifications()).toHaveLength(2);
    service.release(success.id);
    vi.advanceTimersByTime(60_000);
    expect(service.notifications().map(n => n.message)).toEqual(['Problem']);
  });
});

describe('ConfirmDialogService', () => {
  // jsdom draws no modal: open and close it the way a browser reports them.
  beforeEach(() => {
    HTMLDialogElement.prototype.showModal = function () {
      this.open = true;
    };
    HTMLDialogElement.prototype.close = function (value?: string) {
      if (value !== undefined) this.returnValue = value;
      this.open = false;
      this.dispatchEvent(new Event('close'));
    };
  });

  const ask = () =>
    TestBed.inject(ConfirmDialogService).confirm({ title: 'Remove?', text: '', action: 'Remove' });
  const press = (testid: string) =>
    document.querySelector<HTMLElement>(`[data-testid="${testid}"]`)!.click();

  it('agrees only to its own button, and leaves nothing behind', async () => {
    const agreed = ask();
    press('confirm-dialog-confirm');
    expect(await agreed).toBe(true);

    const cancelled = ask();
    press('confirm-dialog-cancel');
    expect(await cancelled).toBe(false);

    const escaped = ask();
    document.querySelector('dialog')!.close();
    expect(await escaped).toBe(false);
    expect(document.querySelector('dialog')).toBeNull();
  });

  it('is answered no when the person leaves the page it asked about', async () => {
    TestBed.configureTestingModule({
      providers: [provideRouter([{ path: 'login', children: [] }])],
    });
    const answer = ask();
    await TestBed.inject(Router).navigateByUrl('/login');
    expect(await answer).toBe(false);
    expect(document.querySelector('dialog')).toBeNull();
  });
});
