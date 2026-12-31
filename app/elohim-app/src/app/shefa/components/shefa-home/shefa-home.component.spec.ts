import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { of, Subject, throwError } from 'rxjs';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { StorageApiService } from '@app/elohim/services/storage-api.service';
import { RequestFailure } from '@app/elohim/utils';
import type { EconomicEventView } from '@elohim/storage-client/generated';

import { ShefaHomeComponent } from './shefa-home.component';

const ME = 'human-ada';

const event = (over: Partial<EconomicEventView>): EconomicEventView =>
  ({
    id: 'e1',
    action: 'use',
    provider: ME,
    receiver: 'a-content',
    contentId: 'a-content',
    resourceQuantityValue: null,
    resourceQuantityUnit: null,
    hasPointInTime: new Date(Date.now() - 2 * 3_600_000).toISOString(),
    note: null,
    ...over,
  }) as EconomicEventView;

describe('ShefaHomeComponent', () => {
  let fixture: ComponentFixture<ShefaHomeComponent>;
  const humanId = signal<string | null>(ME);
  const storage = { getEconomicEvents: vi.fn(), getContent: vi.fn() };

  const text = () => (fixture.nativeElement as HTMLElement).textContent!.replace(/\s+/g, ' ');
  const panel = () => fixture.nativeElement.querySelector('elohim-state-panel') as HTMLElement;

  async function open(): Promise<void> {
    await TestBed.configureTestingModule({
      imports: [ShefaHomeComponent],
      providers: [
        provideRouter([]),
        { provide: StorageApiService, useValue: storage },
        {
          provide: SignedInPersonService,
          useValue: { humanId, isSignedIn: () => humanId() !== null },
        },
      ],
    }).compileComponents();
    fixture = TestBed.createComponent(ShefaHomeComponent);
    await settle();
  }

  async function settle(): Promise<void> {
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
  }

  beforeEach(() => {
    vi.clearAllMocks();
    humanId.set(ME);
    storage.getEconomicEvents.mockReturnValue(of([]));
    storage.getContent.mockReturnValue(of(null));
  });

  it('says nothing is recorded when the node holds no records, and shows no totals', async () => {
    await open();
    expect(panel().getAttribute('state')).toBe('empty');
    expect(text()).toContain('Nothing is recorded for you yet');
    expect(fixture.nativeElement.querySelector('.stat-value')).toBeNull();
    expect(fixture.nativeElement.querySelector('.moment')).toBeNull();
  });

  it('says it could not load when the request fails, and tries again when asked', async () => {
    storage.getEconomicEvents.mockReturnValue(throwError(() => new RequestFailure('down', 503)));
    await open();
    expect(panel().getAttribute('state')).toBe('could-not-load');
    expect(text()).not.toContain('Nothing is recorded');
    expect(fixture.nativeElement.querySelector('.moment')).toBeNull();

    storage.getEconomicEvents.mockReturnValue(of([event({})]));
    panel().dispatchEvent(new CustomEvent('retry'));
    await settle();
    expect(panel()).toBeNull();
    expect(fixture.nativeElement.querySelectorAll('.moment')).toHaveLength(1);
  });

  it('asks a visitor to sign in and requests nothing', async () => {
    humanId.set(null);
    await open();
    expect(storage.getEconomicEvents).not.toHaveBeenCalled();
    expect(text()).toContain('Sign in to see what you gave and received');
    expect(fixture.nativeElement.querySelector('a[slot="action"]').getAttribute('href')).toContain(
      '/identity/login'
    );
  });

  it('asks for the signed-in person, and asks again when another person signs in', async () => {
    await open();
    expect(storage.getEconomicEvents.mock.calls[0][0]).toMatchObject({ agentId: ME });
    humanId.set('human-ben');
    await settle();
    expect(storage.getEconomicEvents.mock.lastCall![0]).toMatchObject({ agentId: 'human-ben' });
  });

  it('shows what is waited for until the answer comes', async () => {
    const answer = new Subject<EconomicEventView[]>();
    storage.getEconomicEvents.mockReturnValue(answer);
    await open();
    expect(panel().getAttribute('state')).toBe('loading');
    answer.next([]);
    answer.complete();
    await settle();
    expect(panel().getAttribute('state')).toBe('empty');
  });

  it('writes each record as a sentence, by title and never by id', async () => {
    storage.getContent.mockImplementation((id: string) =>
      of(id === 'a-content' ? { id, title: 'Tending a garden' } : null)
    );
    storage.getEconomicEvents.mockReturnValue(
      of([
        event({}),
        event({
          id: 'e2',
          action: 'appreciate',
          provider: 'human-ben',
          receiver: ME,
          contentId: null,
          resourceQuantityValue: 5,
          resourceQuantityUnit: 'recognition-points',
          note: 'Thank you',
        }),
        event({ id: 'e3', contentId: 'gone-content', note: 'Signal harness: x' }),
      ])
    );
    await open();
    expect(text()).toContain('You used “Tending a garden”');
    expect(text()).toContain('Someone appreciated something of yours');
    expect(text()).toContain('5 recognition points · 2 hours ago');
    expect(text()).toContain('Thank you');
    for (const raw of ['a-content', 'gone-content', 'human-', 'Signal harness']) {
      expect(text()).not.toContain(raw);
    }
  });

  it('counts only what the records say', async () => {
    storage.getEconomicEvents.mockReturnValue(
      of([
        event({}),
        event({ id: 'e2', action: 'appreciate', provider: 'human-ben', receiver: ME }),
        event({ id: 'e3', action: 'appreciate', receiver: 'human-ben' }),
      ])
    );
    await open();
    expect(fixture.componentInstance.stats().map(s => s.value)).toEqual(['3', '1', '1', '2']);
  });

  it('calls a full page of records "or more", because older ones were not read', async () => {
    storage.getEconomicEvents.mockReturnValue(
      of(Array.from({ length: 100 }, (_, i) => event({ id: `e${i}` })))
    );
    await open();
    expect(fixture.componentInstance.stats()[0].value).toBe('100 or more');
  });

  it('keeps the records on screen when a refresh fails, and says so', async () => {
    storage.getEconomicEvents.mockReturnValue(of([event({})]));
    await open();
    storage.getEconomicEvents.mockReturnValue(throwError(() => new RequestFailure('down', 503)));
    fixture.nativeElement.querySelector('button[slot="actions"]').click();
    await settle();
    expect(fixture.nativeElement.querySelectorAll('.moment')).toHaveLength(1);
    expect(text()).toContain("We couldn't refresh this");
  });

  it('says what was done in plain words, also for a kind of record it does not know', async () => {
    storage.getEconomicEvents.mockReturnValue(
      of([
        event({ id: 'e1', action: 'produce' }),
        event({ id: 'e2', action: 'deliver-service' }),
        event({ id: 'e3', action: 'brand-new-kind' }),
      ])
    );
    await open();
    const said = Array.from<Element>(fixture.nativeElement.querySelectorAll('.moment-words'));
    expect(said.map(line => line.textContent)).toEqual([
      'You made something',
      'You helped with something',
      'You recorded something',
    ]);
  });

  it('says so when a record has no readable time', async () => {
    storage.getEconomicEvents.mockReturnValue(of([event({ hasPointInTime: 'not a time' })]));
    await open();
    expect(text()).toContain('time not recorded');
    expect(text()).not.toContain('NaN');
  });
});
