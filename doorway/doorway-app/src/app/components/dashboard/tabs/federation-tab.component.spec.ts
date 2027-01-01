import { HttpErrorResponse } from '@angular/common/http';
import { TestBed } from '@angular/core/testing';
import { of, throwError } from 'rxjs';

import { ConfirmDialogService } from '../../../core/notifications/confirm-dialog.service';
import type { ReadResult } from '../../../core/read/read';
import type { AccountResponse } from '../../../models/doorway.model';
import { AuthStateService } from '../../../services/auth-state.service';
import { DoorwayAdminService } from '../../../services/doorway-admin.service';
import { AUTH_TOKEN_KEY } from '../../../services/doorway-session-token.store';
import { FederationTabComponent, doorwayAddress } from './federation-tab.component';

const ok = <T>(value: T): ReadResult<T> => ({ kind: 'ok', value });

describe('doorwayAddress', () => {
  it('reads what a person types as an address', () => {
    expect(doorwayAddress(' Doorway.Example.org/threshold/ ')).toBe('https://doorway.example.org');
    expect(doorwayAddress('http://127.0.0.1:8888')).toBe('http://127.0.0.1:8888');
    expect(doorwayAddress('')).toBeNull();
    expect(doorwayAddress('my doorway')).toBeNull();
    expect(doorwayAddress('javascript://x')).toBeNull();
  });
});

describe('FederationTabComponent', () => {
  async function open(accounts: ReadResult<unknown>, changes = {}) {
    const admin = {
      listUsers: async () => accounts,
      getFederationPeers: async () =>
        ok([{ url: 'https://elohim.host', foundAtLastCheck: true, capabilities: [] }]),
      getFederationDoorways: async () => ok([]),
      addFederationPeer: vi.fn(async () => ({ kind: 'refused', status: 403 })),
      ...changes,
    };
    TestBed.configureTestingModule({
      providers: [
        { provide: DoorwayAdminService, useValue: admin },
        { provide: ConfirmDialogService, useValue: { confirm: async () => true } },
      ],
    });
    const fixture = TestBed.createComponent(FederationTabComponent);
    fixture.detectChanges();
    await fixture.componentInstance.refresh();
    fixture.detectChanges();
    const page = fixture.nativeElement as HTMLElement;
    const buttons = () => [...page.querySelectorAll('button')].map(b => b.textContent.trim());
    return { fixture, page, buttons, admin };
  }

  it('offers no change to someone the doorway refuses, and still shows the list', async () => {
    const { page, buttons } = await open({ kind: 'refused', status: 403 });
    expect(buttons()).toEqual([]);
    expect(page.querySelector('tbody')!.textContent).toContain('elohim.host');
    expect(page.textContent).toContain('You can look at this but not change it');
  });

  it('does not take a doorway without its accounts database for a refusal', async () => {
    const { buttons } = await open({ kind: 'failed', status: 503 });
    expect(buttons()).toContain('Remove');
  });

  it('stops offering changes once the doorway refuses one', async () => {
    const { fixture, page, buttons, admin } = await open(ok({ users: [] }));
    const field = page.querySelector('input')!;
    field.value = 'doorway.example.org';
    await fixture.componentInstance.addPeer(field);
    fixture.detectChanges();
    expect(admin.addFederationPeer).toHaveBeenCalledWith('https://doorway.example.org');
    expect(buttons()).toEqual([]);
  });

  describe('after a person asked about a refused sign-in', () => {
    const ENDED = 'Your sign-in has ended';
    const refused = { kind: 'refused', status: 401 } as const;
    afterEach(() => localStorage.clear());

    /** Everything here is refused. Press the first button, then let every answer arrive. */
    async function ask(getAccount: () => unknown, changes = {}) {
      localStorage.setItem(AUTH_TOKEN_KEY, 'token');
      const known = vi.fn(() => of({ identifier: 'ana' } as AccountResponse) as unknown);
      const tab = await open(refused, {
        getAccount: known,
        getFederationPeers: async () => refused,
        getFederationDoorways: async () => refused,
        ...changes,
      });
      await TestBed.inject(AuthStateService).refresh();
      tab.fixture.detectChanges();
      expect(tab.page.textContent!.split(ENDED)).toHaveLength(4);
      known.mockImplementation(getAccount);
      Object.assign(tab.admin, { listUsers: vi.fn(tab.admin.listUsers) });
      tab.page.querySelector('button')!.click();
      for (let turn = 0; turn < 5; turn++) {
        await new Promise(resolve => setTimeout(resolve));
        tab.fixture.detectChanges();
      }
      return tab;
    }

    it('says everywhere that only administrators may, when the sign-in is good', async () => {
      const { page, buttons } = await ask(() => of({ identifier: 'ana' }));
      expect(page.textContent).not.toContain(ENDED);
      expect(page.textContent).toContain('You can look at this but not change it');
      expect(page.textContent!.split("Only this doorway's administrators can see")).toHaveLength(3);
      expect(buttons()).toEqual([]);
    });

    it('says everywhere that it could not be checked, when it could not', async () => {
      const { page } = await ask(() => throwError(() => new HttpErrorResponse({ status: 503 })));
      expect(page.textContent).not.toContain(ENDED);
      expect(page.textContent!.split("couldn't check your sign-in just now")).toHaveLength(4);
    });

    it('shows and offers again whatever the good sign-in is allowed', async () => {
      let first = true;
      const { page, buttons } = await ask(() => of({ identifier: 'ana' }), {
        listUsers: async () => {
          const answer = first ? refused : ok({ users: [] });
          first = false;
          return answer;
        },
      });
      expect(page.textContent).not.toContain('You can look at this but not change it');
      expect(buttons()).toContain('Add this doorway');
    });
  });

  it('says in place how a change ended, until the next one starts', async () => {
    let answer: (result: unknown) => void = () => undefined;
    const { fixture, page } = await open(ok({ users: [] }), {
      getFederationPeers: async () =>
        ok([{ url: 'https://typo.example', foundAtLastCheck: false }]),
      addFederationPeer: async () => ({ kind: 'done', message: null }),
      refreshFederationPeers: async () => ({ kind: 'done', message: null }),
      removeFederationPeer: () => new Promise(resolve => (answer = resolve)),
    });
    const said = () => {
      fixture.detectChanges();
      return page.querySelector('[data-testid="federation-outcome"]')!.textContent.trim();
    };
    const field = page.querySelector('input')!;
    field.value = 'typo.example';
    await fixture.componentInstance.addPeer(field);
    expect(said()).toContain('typo.example is added, but not found. Check the address');

    const removed = fixture.componentInstance.removePeer('https://typo.example', field);
    await Promise.resolve();
    await Promise.resolve();
    expect(said()).toBe('');
    answer({ kind: 'done', message: null });
    await removed;
    expect(said()).toBe('typo.example is off this list.');
  });
});
