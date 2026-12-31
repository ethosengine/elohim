import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { signal } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, convertToParamMap, provideRouter } from '@angular/router';

import { of } from 'rxjs';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { GovernanceApiService } from '@elohim/service';
import { vi } from 'vitest';

import { SensemakingPageComponent } from './sensemaking-page.component';

const NOBODY = {
  clusters: [],
  bridgingStatements: [],
  divisiveStatements: [],
  statementMetrics: [],
  participantPositions: [],
  totalParticipants: 0,
  totalStatements: 0,
};

const SHARED = {
  ...NOBODY,
  clusters: [{ id: 'c-a', memberCount: 1, characteristicStatements: [] }],
  bridgingStatements: [{ id: 's1', text: 'Gates stay open' }],
  participantPositions: [{ humanId: 'human-eve', x: 1, y: 1, clusterId: 'c-a' }],
  totalParticipants: 1,
};

describe('SensemakingPageComponent', () => {
  let fixture: ComponentFixture<SensemakingPageComponent>;
  let governanceApi: Record<string, ReturnType<typeof vi.fn>>;
  const humanId = signal<string | null>(null);

  function mount(address: Record<string, string>, result: object): void {
    governanceApi = {
      getClusters: vi.fn().mockResolvedValue(result),
      getStatements: vi.fn().mockResolvedValue([]),
      getStatementVotes: vi.fn().mockResolvedValue([]),
      createProposal: vi.fn().mockRejectedValue(new Error('refused')),
    };
    TestBed.configureTestingModule({
      imports: [SensemakingPageComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([]),
        { provide: GovernanceApiService, useValue: governanceApi },
        {
          provide: SignedInPersonService,
          useValue: { humanId, isSignedIn: () => humanId() !== null },
        },
        { provide: ActivatedRoute, useValue: { queryParamMap: of(convertToParamMap(address)) } },
      ],
    });
    fixture = TestBed.createComponent(SensemakingPageComponent);
  }

  async function settle(): Promise<void> {
    for (let turn = 0; turn < 2; turn++) {
      fixture.detectChanges();
      await fixture.whenStable();
    }
    fixture.detectChanges();
  }

  const words = (): string => fixture.nativeElement.textContent.replace(/\s+/g, ' ');
  const ABOUT = { entityType: 'content', entityId: 'manifesto' };

  beforeEach(() => humanId.set(null));

  it('says where to start when the address names nothing', async () => {
    mount({}, NOBODY);
    await settle();
    expect(words()).toContain('Start from one group');
    expect(governanceApi['getClusters']).not.toHaveBeenCalled();
  });

  it('names what it is about, and draws no map of nobody', async () => {
    mount(ABOUT, NOBODY);
    fixture.detectChanges();
    TestBed.inject(HttpTestingController)
      .expectOne('/db/content/manifesto')
      .flush({ title: 'The Manifesto' });
    await settle();

    expect(words()).toContain('What people think about “The Manifesto”');
    expect(words()).toContain('Nobody has answered yet');
    expect(fixture.nativeElement.querySelector('[data-testid="opinion-map"]')).toBeNull();
  });

  it('says that a writer can be told by their account before anyone writes', async () => {
    humanId.set('human-adam');
    mount(ABOUT, NOBODY);
    await settle();
    const notice = fixture.nativeElement.querySelector('[data-testid="who-can-tell"]');
    const form = fixture.nativeElement.querySelector('[data-testid="contribute-form"]');
    expect(notice.textContent).toContain('account id');
    expect(notice.compareDocumentPosition(form)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it('keeps what people share as a proposal only for a signed-in person, promises no vote, and says when it failed', async () => {
    mount(ABOUT, SHARED);
    await settle();
    const button = (): any =>
      fixture.nativeElement.querySelector('[data-testid="synthesize-bracket"]');
    expect(words()).toContain('Gates stay open');
    expect(button()).toBeNull();

    humanId.set('human-adam');
    await settle();
    button().click();
    await settle();
    expect(governanceApi['createProposal']).toHaveBeenCalledWith(
      expect.objectContaining({ proposerPresenceId: 'human-adam' })
    );
    expect(words()).toContain('That was not saved');

    governanceApi['createProposal'].mockResolvedValue({ id: 'p1' });
    governanceApi['createProposalOptions'] = vi.fn().mockResolvedValue([]);
    button().click();
    await settle();
    expect(words()).toContain('Nobody can vote on it yet');
  });
});
