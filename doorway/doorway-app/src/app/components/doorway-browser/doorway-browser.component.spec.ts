import { signal } from '@angular/core';
import { TestBed, type ComponentFixture } from '@angular/core/testing';
import { ActivatedRoute, provideRouter } from '@angular/router';

import { AuthStateService } from '../../services/auth-state.service';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import { DoorwayFederationService } from '../../services/doorway-federation.service';
import { DoorwayBrowserComponent } from './doorway-browser.component';

const doorway = (id: string, url: string) => ({
  id,
  url,
  tier: 'Emerging',
  capabilities: [],
  // What the doorway sends for every entry, whether or not it answers.
  status: 'online',
});
const LIST = {
  doorways: [
    doorway('alpha-elohim-host', 'https://doorway-alpha.elohim.host'),
    doorway('apex-elohim-host', 'https://elohim.host'),
    doorway('b', 'https://b.example'),
    doorway('c', 'https://c.example'),
    doorway('d', 'https://d.example'),
  ],
  self_id: 'alpha-elohim-host',
  total: 5,
};
const PEERS = [
  { doorwayId: 'apex-elohim-host', answer: 'answering' },
  { doorwayId: 'b', answer: 'silent' },
];

describe('DoorwayBrowserComponent', () => {
  const isAuthenticated = signal(false);
  let queryParams: Record<string, string>;
  let list = LIST;
  let answerStatus: (result: unknown) => void;
  let fixture: ComponentFixture<DoorwayBrowserComponent>;

  const page = () => fixture.nativeElement as HTMLElement;
  const card = (name: string) =>
    [...page().querySelectorAll('li')].find(li => li.querySelector('h2')?.textContent === name);
  const link = (name: string) => card(name)?.querySelector('a')?.getAttribute('href');

  async function open(): Promise<void> {
    TestBed.configureTestingModule({
      providers: [
        provideRouter([]),
        { provide: ActivatedRoute, useValue: { snapshot: { queryParams } } },
        {
          provide: AuthStateService,
          useValue: { isLoading: signal(false), isAuthenticated },
        },
        {
          provide: DoorwayAdminService,
          useValue: { getStatus: () => new Promise(resolve => (answerStatus = resolve)) },
        },
      ],
    });
    const federation = TestBed.inject(DoorwayFederationService);
    vi.spyOn(federation, 'loadDoorways').mockResolvedValue(list);
    fixture = TestBed.createComponent(DoorwayBrowserComponent);
    await fixture.whenStable();
  }

  beforeEach(() => {
    queryParams = {};
    list = LIST;
    isAuthenticated.set(false);
  });

  it('says of each doorway what this one found, not the "online" the list says of all', async () => {
    await open();
    expect(card('elohim.host')?.textContent).toContain('Checking…');

    answerStatus({ kind: 'ok', value: { federation: { peers: PEERS } } });
    await vi.waitFor(() => expect(card('elohim.host')?.textContent).toContain('Answering'));
    expect(card('alpha.elohim.host')?.textContent).toContain('You are here');
    expect(card('b.example')?.textContent).toContain('Not answering');
    expect(card('c.example')?.textContent).toContain('Not checked');
  });

  it('narrows the list as a person types', async () => {
    await open();
    const search = page().querySelector<HTMLInputElement>('[data-testid="browser-search"]')!;
    search.value = 'EXAMPLE';
    search.dispatchEvent(new Event('input'));
    await fixture.whenStable();
    expect(page().querySelectorAll('li')).toHaveLength(3);
  });

  it("leads to the chosen doorway's own sign-in page when no app is asking", async () => {
    await open();
    expect(link('elohim.host')).toBe('https://elohim.host/threshold/login');
    expect(link('alpha.elohim.host')).toBe('/login');
  });

  it('leads someone signed in here to their account, not back to sign-in', async () => {
    isAuthenticated.set(true);
    await open();
    expect(link('alpha.elohim.host')).toBe('/account');
  });

  // The app is waiting for an answer from this doorway and can use no other's.
  it.each([
    ['sign in', {}],
    ['create an account', { for: 'register' }],
  ])("keeps an app's request here when a person came to %s", async (what, purpose) => {
    const carried = {
      client_id: 'elohim-app',
      redirect_uri: 'https://app.example/cb?x=1',
      state: 's&1',
      login_hint: 'ada+1@b.example',
    };
    queryParams = { ...carried, ...purpose };
    isAuthenticated.set(true);
    await open();

    expect(card('elohim.host')).toBeDefined();
    for (const either of page().querySelectorAll('a')) {
      const { origin } = new URL(either.getAttribute('href')!, 'https://here.example');
      expect(origin).toBe('https://here.example');
    }
    const header = page().querySelector('header')!;
    expect(header.querySelector('p')?.textContent?.replace(/\s+/g, ' ').trim()).toBe(
      `To go on to Elohim from here, ${what} at alpha.elohim.host. To use another doorway, go back to Elohim and choose it there.`
    );
    expect(header.textContent).not.toContain('Choose');
    for (const address of [
      link('alpha.elohim.host'),
      header.querySelector('a')?.getAttribute('href'),
    ]) {
      const here = new URL(address!, 'https://here.example');
      expect(here.pathname).toBe('for' in purpose ? '/register' : '/login');
      expect(Object.fromEntries(here.searchParams)).toEqual({ ...carried, response_type: 'code' });
    }
  });

  it('keeps the page to go back to for its own sign-in, and never sends it elsewhere', async () => {
    queryParams = { returnUrl: '/device?code=1', login_hint: 'ada' };
    // A device approval asks for the password again, so being signed in is not enough.
    isAuthenticated.set(true);
    await open();
    const back = page().querySelector('[data-testid="browser-back-to-login"]');
    for (const address of [link('alpha.elohim.host'), back?.getAttribute('href')]) {
      const here = new URL(address!, 'https://here.example');
      expect(here.pathname).toBe('/login');
      expect(Object.fromEntries(here.searchParams)).toEqual(queryParams);
    }
    expect(link('elohim.host')).toBe('https://elohim.host/threshold/login?login_hint=ada');
  });

  it('shows where a doorway really is when its name is not its address', async () => {
    const sameName = doorway('x', 'https://doorway-elohim.host');
    list = { ...LIST, doorways: [sameName, ...LIST.doorways] };
    await open();
    const [there, named] = [...page().querySelectorAll('li')].filter(
      li => li.querySelector('h2')?.textContent === 'elohim.host'
    );
    expect(there.textContent).toContain('Its pages are at doorway-elohim.host');
    expect(there.querySelector('a')?.textContent?.trim()).toBe('Sign in at doorway-elohim.host');
    expect(named.textContent).not.toContain('Its pages are at');
    for (const either of [there, named]) {
      expect(either.textContent).toContain('More than one doorway here uses this name');
    }
  });

  it('keeps someone who wants an account on the way to one', async () => {
    queryParams = { for: 'register', login_hint: 'ada' };
    isAuthenticated.set(true);
    await open();
    expect(page().querySelector('h1')?.textContent).toBe('Choose where to have your account');
    expect(link('elohim.host')).toBe('https://elohim.host/threshold/register?login_hint=ada');
    expect(link('alpha.elohim.host')).toBe('/register?login_hint=ada');
    expect(page().querySelector('[data-testid="browser-back-to-login"]')?.textContent?.trim()).toBe(
      'Back to creating your account'
    );
  });

  it('drops a page to go back to that is not a page of this doorway', async () => {
    queryParams = { returnUrl: '//elsewhere.example/login' };
    await open();
    expect(link('alpha.elohim.host')).toBe('/login');
  });
});
