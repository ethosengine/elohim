import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { of } from 'rxjs';
import { describe, it, expect, beforeEach, afterEach } from 'vitest';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { CollectiveService } from '@app/qahal/services/collective.service';

import { environment } from '../../../../environments/environment';

import { PeerTopologyComponent } from './peer-topology.component';

const flushAsync = () => new Promise<void>(resolve => setTimeout(resolve, 0));

describe('PeerTopologyComponent', () => {
  let fixture: ComponentFixture<PeerTopologyComponent>;
  let http: HttpTestingController;
  const listCollectives = () => of([{ id: 'adam', name: "Adam's household" }]);

  beforeEach(async () => {
    // Pin REST transport — service-level specs cover GraphQL separately.
    environment.features = { useGraphqlTopology: false };
    await TestBed.configureTestingModule({
      imports: [PeerTopologyComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: CollectiveService, useValue: { listCollectives } },
        provideRouter([]),
        {
          provide: SignedInPersonService,
          useValue: {
            humanId: () => 'agent_M',
            isSignedIn: () => true,
            require: () => ({ humanId: 'agent_M' }),
          },
        },
      ],
    }).compileComponents();
    fixture = TestBed.createComponent(PeerTopologyComponent);
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    fixture.destroy();
    http.verify();
    TestBed.resetTestingModule();
  });

  it('renders one card per peer household edge', async () => {
    fixture.detectChanges();
    http.expectOne('/api/v1/peer-topology').flush({
      agentCid: 'agent_M',
      edges: [
        {
          householdId: 'adam',
          online: true,
          myCidsHostedByThem: 7,
          theirCidsHostedByMe: 12,
          netDiff: 5,
        },
        {
          householdId: 'pete',
          online: true,
          myCidsHostedByThem: 4,
          theirCidsHostedByMe: 8,
          netDiff: 4,
        },
      ],
      reciprocationCount: 2,
      resilienceCliffs: [],
      freshness: { state: 'live' },
    });
    await flushAsync();
    fixture.detectChanges();
    const cards = fixture.nativeElement.querySelectorAll('[data-testid="peer-household-card"]');
    expect(cards.length).toBe(2);
  });

  it('names each household from the records it has, and never by its id', async () => {
    fixture.detectChanges();
    const edge = { online: true, myCidsHostedByThem: 1, theirCidsHostedByMe: 1, netDiff: 0 };
    http.expectOne('/api/v1/peer-topology').flush({
      agentCid: 'agent_M',
      edges: [
        { ...edge, householdId: 'adam' },
        { ...edge, householdId: 'pete', displayName: 'The Petersens' },
        { ...edge, householdId: 'zed' },
      ],
      reciprocationCount: 3,
      resilienceCliffs: [],
      freshness: { state: 'live' },
    });
    await flushAsync();
    fixture.detectChanges();
    const names = Array.from<HTMLElement>(fixture.nativeElement.querySelectorAll('h2')).map(h =>
      h.textContent!.trim()
    );
    expect(names).toEqual(["Adam's household", 'The Petersens', 'A household']);
  });

  it('shows the resilience cliff warning when cliffs are present', async () => {
    fixture.detectChanges();
    http.expectOne('/api/v1/peer-topology').flush({
      agentCid: 'agent_M',
      edges: [],
      reciprocationCount: 0,
      resilienceCliffs: [{ householdId: 'adam', soleReplicaCidCount: 3 }],
      freshness: { state: 'live' },
    });
    await flushAsync();
    fixture.detectChanges();
    const cliff = fixture.nativeElement.querySelector('[data-testid="peer-topology-cliff"]');
    expect(cliff?.textContent.replace(/\s+/g, ' ')).toContain(
      "Adam's household holds the only known copy of 3 things you made."
    );
  });
});
