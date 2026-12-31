import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { GovernanceApiService } from '@elohim/service';
import { vi } from 'vitest';

import { GovernanceDispositionComponent } from './governance-disposition.component';

const PROFILE = {
  id: 'd-1',
  humanId: 'human-42',
  riskTolerance: 0.2,
  changeOpenness: 0.5,
  consensusPreference: 0.9,
  priorityValues: null,
  votingPatternSummary: null,
  totalVotesCast: 1,
  totalChallengesFiled: 0,
  totalSignalsRecorded: 3,
};

describe('GovernanceDispositionComponent', () => {
  let fixture: ComponentFixture<GovernanceDispositionComponent>;
  let governanceApi: Record<string, ReturnType<typeof vi.fn>>;
  const humanId = signal<string | null>(null);

  /** Create the component with no bound input — exactly how the route loads it. */
  async function mount(): Promise<void> {
    fixture = TestBed.createComponent(GovernanceDispositionComponent);
    await settle();
  }

  async function settle(): Promise<void> {
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
  }

  const words = (): string => fixture.nativeElement.textContent.replace(/\s+/g, ' ');
  const control = (testid: string): any =>
    fixture.nativeElement.querySelector(`[data-testid="${testid}"]`);

  beforeEach(async () => {
    humanId.set('human-42');
    governanceApi = {
      getDisposition: vi.fn().mockResolvedValue(null),
      updateDisposition: vi.fn(),
      computeDisposition: vi.fn(),
    };

    await TestBed.configureTestingModule({
      imports: [GovernanceDispositionComponent],
      providers: [
        provideRouter([]),
        { provide: GovernanceApiService, useValue: governanceApi },
        {
          provide: SignedInPersonService,
          useValue: { humanId, isSignedIn: () => humanId() !== null },
        },
      ],
    }).compileComponents();
  });

  // The route (community.routes.ts) loads this component without binding humanId, so the
  // signed-in human is the subject; a required input would throw NG0950 there.
  it('should load the signed-in human when no input is bound', async () => {
    await mount();

    expect(governanceApi['getDisposition']).toHaveBeenCalledWith('human-42');
    // The node does not serve profiles, so its answer is not a finding that there is none.
    expect(words()).toContain('we cannot tell you whether you have one');
  });

  it('asks a signed-out person to sign in, and asks the node nothing', async () => {
    humanId.set(null);
    await mount();

    expect(governanceApi['getDisposition']).not.toHaveBeenCalled();
    expect(control('sign-in-step')).not.toBeNull();
  });

  it('says a failed load failed, not that there is no profile', async () => {
    governanceApi['getDisposition'].mockRejectedValue(new Error('disposition unavailable'));
    await mount();

    expect(words()).toContain("We couldn't load your profile");
    expect(words()).not.toContain('We cannot show you a profile yet');
  });

  it('says so when a correction was not saved, and keeps it to try again', async () => {
    governanceApi['getDisposition'].mockResolvedValue(PROFILE);
    governanceApi['updateDisposition'].mockRejectedValue(new Error('refused'));
    await mount();

    control('adjust-manually-btn').click();
    await settle();
    const slider = control('risk-tolerance-slider');
    slider.value = '0.7';
    slider.dispatchEvent(new Event('input'));
    control('save-disposition-btn').click();
    await settle();

    expect(words()).toContain('Your changes were not saved');
    expect(control('risk-tolerance-slider').value).toBe('0.7');
  });
});
