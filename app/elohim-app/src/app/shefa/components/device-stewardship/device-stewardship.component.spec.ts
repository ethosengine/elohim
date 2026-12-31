import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { of, Subject, throwError } from 'rxjs';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { RequestFailure } from '@app/elohim/utils';
import { MasteryService } from '@app/lamad/services/mastery.service';
import type { ContentMasteryView } from '@elohim/storage-client/generated';

import { DeviceStewardshipComponent } from './device-stewardship.component';

const record = (contentId: string, masteryLevel: string, needsRefresh = false) =>
  ({ id: contentId, contentId, masteryLevel, needsRefresh }) as ContentMasteryView;

describe('DeviceStewardshipComponent', () => {
  let fixture: ComponentFixture<DeviceStewardshipComponent>;
  const humanId = signal<string | null>('human-ada');
  const mastery = { getMasteryForHuman: vi.fn() };

  const text = () => (fixture.nativeElement as HTMLElement).textContent!.replace(/\s+/g, ' ');
  const panel = () => fixture.nativeElement.querySelector('elohim-state-panel') as HTMLElement;

  async function settle(): Promise<void> {
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
  }

  async function open(): Promise<void> {
    await TestBed.configureTestingModule({
      imports: [DeviceStewardshipComponent],
      providers: [
        provideRouter([]),
        { provide: MasteryService, useValue: mastery },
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
    fixture = TestBed.createComponent(DeviceStewardshipComponent);
    await settle();
  }

  beforeEach(() => {
    vi.clearAllMocks();
    humanId.set('human-ada');
    mastery.getMasteryForHuman.mockReturnValue(of([]));
  });

  it('counts opening something apart from knowing it', async () => {
    mastery.getMasteryForHuman.mockReturnValue(
      of([
        record('a', 'seen'),
        record('b', 'seen'),
        record('c', 'understand', true),
        record('d', 'apply'),
        record('e', 'not_started'),
      ])
    );
    await open();
    expect(mastery.getMasteryForHuman).toHaveBeenCalledWith('human-ada');
    expect(fixture.componentInstance.stats()).toEqual([
      { label: 'opened', value: 4 },
      { label: 'remembered or understood', value: 1 },
      { label: 'that you can put to use', value: 1 },
      { label: 'worth another look', value: 1 },
    ]);
  });

  it('leads to learning when nothing was opened, without a row of zeros', async () => {
    await open();
    expect(panel().getAttribute('state')).toBe('empty');
    expect(fixture.nativeElement.querySelector('.stat')).toBeNull();
    expect(fixture.nativeElement.querySelector('a[slot="action"]').getAttribute('href')).toBe(
      '/lamad'
    );
  });

  it('says it could not load when the request fails, and tries again when asked', async () => {
    mastery.getMasteryForHuman.mockReturnValue(throwError(() => new RequestFailure('no', 500)));
    await open();
    expect(panel().getAttribute('state')).toBe('could-not-load');

    mastery.getMasteryForHuman.mockReturnValue(of([record('a', 'seen')]));
    panel().dispatchEvent(new CustomEvent('retry'));
    await settle();
    expect(panel()).toBeNull();
    expect(text()).toContain('opened');
  });

  it('asks a visitor to sign in and requests nothing', async () => {
    humanId.set(null);
    await open();
    expect(mastery.getMasteryForHuman).not.toHaveBeenCalled();
    expect(text()).toContain('Sign in to see your stewardship');
  });

  it('has one h1 and no main landmark of its own', async () => {
    await open();
    expect(fixture.nativeElement.querySelectorAll('h1')).toHaveLength(1);
    expect(fixture.nativeElement.querySelector('main')).toBeNull();
  });

  it('promises no points, and offers no control that does nothing', async () => {
    await open();
    expect(text().toLowerCase()).not.toContain('points');
    expect(fixture.nativeElement.querySelector('button[disabled]')).toBeNull();
  });

  it('keeps the last answer when a refresh fails, says so, and waits for one at a time', async () => {
    mastery.getMasteryForHuman.mockReturnValue(of([record('a', 'seen')]));
    await open();
    const refresh = fixture.nativeElement.querySelector('[data-testid="refresh-btn"]');
    const answer = new Subject<ContentMasteryView[]>();
    mastery.getMasteryForHuman.mockReturnValue(answer);
    refresh.click();
    fixture.detectChanges();
    expect(refresh.disabled).toBe(true);

    answer.error(new RequestFailure('down', 503));
    await settle();
    expect(refresh.disabled).toBe(false);
    expect(text()).toContain('You are looking at the last answer');
    expect(fixture.nativeElement.querySelector('.stat-value').textContent).toBe('1');
  });

  it('leads to the devices and to where the account lives', async () => {
    await open();
    const links = Array.from<Element>(fixture.nativeElement.querySelectorAll('.next a'));
    expect(links.map(link => link.getAttribute('href'))).toEqual(
      expect.arrayContaining(['/shefa/cluster', '/identity/profile#network'])
    );
  });
});
