import { ComponentFixture, TestBed } from '@angular/core/testing';
import { signal } from '@angular/core';
import { provideRouter } from '@angular/router';

import { PresenceListComponent } from './presence-list.component';
import { PRESENCE_LIFECYCLE } from '../../interfaces/presence.interface';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import type { ContributorPresenceView } from '../../models/presence.model';
import { vi } from 'vitest';

describe('PresenceListComponent', () => {
  let component: PresenceListComponent;
  let fixture: ComponentFixture<PresenceListComponent>;
  let mockPresenceService: any;

  const mockPresences: ContributorPresenceView[] = [
    {
      id: 'presence-1',
      displayName: 'Test User',
      presenceState: 'unclaimed',
      externalIdentifiers: [],
      establishingContentIds: [],
      establishedAt: '2024-01-01T00:00:00Z',
      affinityTotal: 0,
      uniqueEngagers: 0,
      citationCount: 0,
      recognitionScore: 0,
      accumulatingSince: '2024-01-01T00:00:00Z',
      lastRecognitionAt: '2024-01-01T00:00:00Z',
      stewardId: null,
      stewardshipStartedAt: null,
      stewardshipQualityScore: null,
      claimInitiatedAt: null,
      claimVerifiedAt: null,
      claimVerificationMethod: null,
      claimedAgentId: null,
      note: null,
      image: null,
      createdAt: '2024-01-01T00:00:00Z',
      updatedAt: '2024-01-01T00:00:00Z',
    },
    {
      id: 'presence-2',
      displayName: 'Stewarded User',
      presenceState: 'stewarded',
      externalIdentifiers: [],
      establishingContentIds: [],
      establishedAt: '2024-01-02T00:00:00Z',
      affinityTotal: 0,
      uniqueEngagers: 0,
      citationCount: 0,
      recognitionScore: 0,
      accumulatingSince: '2024-01-02T00:00:00Z',
      lastRecognitionAt: '2024-01-02T00:00:00Z',
      stewardId: 'steward-123',
      stewardshipStartedAt: '2024-01-02T00:00:00Z',
      stewardshipQualityScore: 95,
      claimInitiatedAt: null,
      claimVerifiedAt: null,
      claimVerificationMethod: null,
      claimedAgentId: null,
      note: null,
      image: null,
      createdAt: '2024-01-02T00:00:00Z',
      updatedAt: '2024-01-02T00:00:00Z',
    },
  ];

  /** Let the answers arrive and the page show them. */
  const settle = async () => {
    fixture.detectChanges();
    await new Promise(resolve => setTimeout(resolve));
    fixture.detectChanges();
  };

  beforeEach(async () => {
    mockPresenceService = {
      getPresencesByState: vi.fn(),
      getMyStewardedPresences: vi.fn(),
      createPresence: vi.fn(),
      beginStewardship: vi.fn(),
      isLoading: signal(false),
      myStewardedPresences: signal([]),
    };

    mockPresenceService.getPresencesByState.mockReturnValue(Promise.resolve([]));
    mockPresenceService.getMyStewardedPresences.mockReturnValue(Promise.resolve([]));

    await TestBed.configureTestingModule({
      imports: [PresenceListComponent],
      providers: [
        { provide: PRESENCE_LIFECYCLE, useValue: mockPresenceService },
        {
          provide: SignedInPersonService,
          useValue: { isSignedIn: signal(true), humanId: signal('human-me') },
        },
        provideRouter([]),
        provideHttpClient(),
        provideHttpClientTesting(),
      ],
    }).compileComponents();

    fixture = TestBed.createComponent(PresenceListComponent);
    component = fixture.componentInstance;
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  describe('Filtering', () => {
    it('should change filter state', () => {
      component.setFilter('unclaimed');

      expect(component.filter()).toBe('unclaimed');
    });
  });

  describe('The list', () => {
    const many = (count: number): ContributorPresenceView[] =>
      Array.from({ length: count }, (_, i) => ({
        ...mockPresences[0],
        id: `presence-${i}`,
        displayName: i === 57 ? 'Lynn Foster' : `Contributor ${i}`,
      }));

    it('shows one card for a record that answers more than one of its questions', async () => {
      mockPresenceService.getPresencesByState.mockResolvedValue(many(5));
      await component.loadPresences();

      expect(component.filteredPresences().length).toBe(5);
    });

    it('starts short, grows when asked, and finds a person by name', async () => {
      mockPresenceService.getPresencesByState.mockResolvedValue(many(60));
      await component.loadPresences();
      expect(component.shownPresences().length).toBe(24);

      component.showMore();
      expect(component.shownPresences().length).toBe(48);

      component.setSearch(' lynn ');
      expect(component.shownPresences().map(p => p.displayName)).toEqual(['Lynn Foster']);
    });
  });

  describe('Formatters', () => {
    it('should format date', () => {
      const formatted = component.formatDate('2024-06-15T12:00:00Z');

      expect(formatted).toContain('2024');
    });

    it('should handle invalid date', () => {
      const formatted = component.formatDate('invalid');

      expect(formatted).toBe('Invalid Date');
    });
  });

  describe('Looking after someone', () => {
    const page = () => fixture.nativeElement as HTMLElement;
    const card = (name: string) =>
      [...page().querySelectorAll('article')].find(a => a.textContent?.includes(name))!;
    const press = async (name: string) => {
      card(name).querySelector('button')!.click();
      await settle();
    };

    beforeEach(async () => {
      const [ada, ben] = ['Ada', 'Ben'].map(name => ({
        ...mockPresences[0],
        id: name,
        displayName: name,
      }));
      mockPresenceService.getPresencesByState.mockImplementation(async (state: string) =>
        state === 'unclaimed' ? [ada, ben] : []
      );
      await settle();
    });

    it('says on the card that was pressed that it did not work, and lets the person try again', async () => {
      mockPresenceService.beginStewardship.mockRejectedValue({ status: 500 });
      await press('Ben');

      const alerts = [...page().querySelectorAll('[role=alert]')];
      expect(alerts).toHaveLength(1);
      expect(card('Ben').contains(alerts[0])).toBe(true);
      expect(alerts[0].textContent).toContain('could not record that you look after Ben');
      expect(card('Ben').querySelector('button')).not.toBeNull();
    });

    it('keeps the person at the card when it worked, even while they show only the unclaimed', async () => {
      mockPresenceService.beginStewardship.mockResolvedValue({
        ...mockPresences[1],
        id: 'Ben',
        displayName: 'Ben',
        stewardId: 'human-me',
      });
      component.setFilter('unclaimed');
      fixture.detectChanges();
      await press('Ben');

      expect(card('Ben').textContent).toContain('You look after this');
      expect(card('Ben').contains(document.activeElement)).toBe(true);
      expect(document.activeElement?.textContent).toContain('You now look after Ben.');
    });
  });

  describe('When there is no list to show', () => {
    const show = async () => {
      await settle();
      return (fixture.nativeElement as HTMLElement)
        .querySelector('elohim-state-panel')
        ?.getAttribute('state');
    };

    it('calls a read that failed a failure, and only a real answer of nobody empty', async () => {
      mockPresenceService.getPresencesByState.mockRejectedValue({ status: 500 });
      expect(await show()).toBe('could-not-load');

      mockPresenceService.getPresencesByState.mockResolvedValue([]);
      component.load();
      expect(await show()).toBe('empty');
    });
  });
});
