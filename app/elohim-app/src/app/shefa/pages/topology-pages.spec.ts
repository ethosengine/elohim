/**
 * What the three pages about devices and households do when there is nothing to
 * show. They read from the same kind of service, so one table covers them.
 */
import { signal, type Type } from '@angular/core';
import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { environment } from '../../../environments/environment';

import { MyClusterComponent } from './my-cluster/my-cluster.component';
import { PeerTopologyComponent } from './peer-topology/peer-topology.component';
import { ReciprocityLedgerComponent } from './reciprocity-ledger/reciprocity-ledger.component';

const live = { state: 'live' };

const PAGES: {
  name: string;
  page: Type<unknown>;
  url: string;
  nothing: object;
  emptyWords: string;
}[] = [
  {
    name: 'your devices',
    page: MyClusterComponent,
    url: '/api/v1/cluster',
    nothing: {
      agentCid: 'human-ada',
      devices: [],
      totals: {
        storageUsedBytes: 0,
        storageTotalBytes: 0,
        externalCommittedBytes: 0,
        reciprocityNetBytes: 0,
      },
      freshness: live,
    },
    emptyWords: 'No devices yet',
  },
  {
    name: 'peer households',
    page: PeerTopologyComponent,
    url: '/api/v1/peer-topology',
    nothing: {
      agentCid: 'human-ada',
      edges: [],
      reciprocationCount: 0,
      resilienceCliffs: [],
      freshness: live,
    },
    emptyWords: 'No peer households yet',
  },
  {
    name: 'reciprocity',
    page: ReciprocityLedgerComponent,
    url: '/api/v1/reciprocity',
    nothing: {
      agentCid: 'human-ada',
      inflow: [],
      outflow: [],
      netHostedBytes: 0,
      capacityAvailableBytes: 0,
    },
    emptyWords: 'No other household has promised to keep your things yet.',
  },
];

describe.each(PAGES)('the page about $name', ({ page, url, nothing, emptyWords }) => {
  let fixture: ComponentFixture<unknown>;
  let http: HttpTestingController;
  const humanId = signal<string | null>('human-ada');

  const el = () => fixture.nativeElement as HTMLElement;
  const state = () => el().querySelector('elohim-state-panel')?.getAttribute('state');

  async function settle(): Promise<void> {
    fixture.detectChanges();
    await new Promise(resolve => setTimeout(resolve));
    fixture.detectChanges();
  }

  beforeEach(async () => {
    environment.features = { useGraphqlTopology: false };
    humanId.set('human-ada');
    await TestBed.configureTestingModule({
      imports: [page],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([]),
        {
          provide: SignedInPersonService,
          useValue: {
            humanId,
            isSignedIn: () => humanId() !== null,
            require: () => ({ humanId: humanId() }),
          },
        },
      ],
    }).compileComponents();
    fixture = TestBed.createComponent(page);
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    fixture.destroy();
    http.verify();
  });

  it('is loading until the answer comes, then says there is nothing yet', async () => {
    await settle();
    expect(state()).toBe('loading');
    http.expectOne(url).flush(nothing);
    await settle();
    expect(state()).toBe('empty');
    expect(el().textContent).toContain(emptyWords);
  });

  it.each([
    [500, 'could-not-load', "We couldn't load"],
    [403, 'not-permitted', 'This is not open to you yet'],
  ])('answers a %i in words, and leaves nothing uncaught', async (status, panel, words) => {
    // Vitest fails the run on an unhandled rejection, which is what the pages used to leave.
    await settle();
    http.expectOne(url).flush('no', { status, statusText: 'No' });
    await settle();
    expect(state()).toBe(panel);
    expect(el().textContent).toContain(words);
    expect(el().textContent).not.toMatch(/unknown|Http failure|\/api\//i);
  });

  it('leads a person who may not see it to where their account lives', async () => {
    await settle();
    http.expectOne(url).flush('no', { status: 403, statusText: 'No' });
    await settle();
    expect(el().querySelector('a[slot="action"]')?.getAttribute('href')).toBe(
      '/identity/profile#network'
    );
  });

  it('asks again when the person tries again', async () => {
    await settle();
    http.expectOne(url).flush('no', { status: 500, statusText: 'No' });
    await settle();
    el().querySelector('elohim-state-panel')!.dispatchEvent(new CustomEvent('retry'));
    http.expectOne(url).flush(nothing);
    await settle();
    expect(state()).toBe('empty');
  });

  it('keeps the last answer on screen when a refresh fails, and says so', async () => {
    await settle();
    http.expectOne(url).flush(nothing);
    await settle();
    el().querySelector<HTMLButtonElement>('button[slot="actions"]')!.click();
    http.expectOne(url).flush('no', { status: 500, statusText: 'No' });
    await settle();
    expect(state()).toBe('could-not-load');
    expect(el().textContent).toContain('You are looking at the last answer');
    expect(el().textContent).toContain(emptyWords);
  });

  it('asks a visitor to sign in, sends nothing, and reads once somebody has', async () => {
    humanId.set(null);
    await settle();
    http.expectNone(url);
    expect(el().textContent).toContain('Sign in to see');
    expect(el().querySelector('a[slot="action"]')!.getAttribute('href')).toContain(
      '/identity/login'
    );

    humanId.set('human-ada');
    await settle();
    http.expectOne(url).flush(nothing);
    await settle();
    expect(state()).toBe('empty');
  });

  it('has one h1', async () => {
    await settle();
    http.expectOne(url).flush(nothing);
    await settle();
    expect(el().querySelectorAll('h1')).toHaveLength(1);
  });
});
