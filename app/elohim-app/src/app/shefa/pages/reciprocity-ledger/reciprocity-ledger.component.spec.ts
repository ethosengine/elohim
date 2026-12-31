import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { describe, it, expect, beforeEach, afterEach } from 'vitest';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { environment } from '../../../../environments/environment';

import { ReciprocityLedgerComponent } from './reciprocity-ledger.component';

const flushAsync = () => new Promise<void>(resolve => setTimeout(resolve, 0));

describe('ReciprocityLedgerComponent', () => {
  let fixture: ComponentFixture<ReciprocityLedgerComponent>;
  let http: HttpTestingController;

  beforeEach(async () => {
    // Pin REST transport for component rendering tests — service-level specs
    // (reciprocity.service.spec.ts) cover GraphQL transport separately.
    environment.features = { useGraphqlTopology: false };
    await TestBed.configureTestingModule({
      imports: [ReciprocityLedgerComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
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
    fixture = TestBed.createComponent(ReciprocityLedgerComponent);
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => {
    fixture.destroy();
    http.verify();
    TestBed.resetTestingModule();
  });

  it('renders inflow and outflow rows', async () => {
    fixture.detectChanges();
    http.expectOne('/api/v1/reciprocity').flush({
      agentCid: 'agent_M',
      inflow: [
        {
          counterpartyHouseholdId: 'adam',
          displayName: 'Adam',
          committedBytes: 5_000_000_000,
          deliveredBytes: 4_500_000_000,
          honoredFraction: 0.9,
        },
      ],
      outflow: [
        {
          counterpartyHouseholdId: 'pete',
          displayName: 'Pete',
          committedBytes: 3_000_000_000,
          deliveredBytes: 3_100_000_000,
          honoredFraction: 1.03,
        },
      ],
      netHostedBytes: 1_400_000_000,
      capacityAvailableBytes: 50_000_000_000,
    });
    await flushAsync();
    fixture.detectChanges();
    expect(
      fixture.nativeElement.querySelectorAll('[data-testid="reciprocity-inflow-row"]').length
    ).toBe(1);
    expect(
      fixture.nativeElement.querySelectorAll('[data-testid="reciprocity-outflow-row"]').length
    ).toBe(1);
  });

  it('renders capacity available', async () => {
    fixture.detectChanges();
    http.expectOne('/api/v1/reciprocity').flush({
      agentCid: 'agent_M',
      inflow: [],
      outflow: [],
      netHostedBytes: 0,
      capacityAvailableBytes: 100_000_000_000,
    });
    await flushAsync();
    fixture.detectChanges();
    const cap = fixture.nativeElement.querySelector('[data-testid="reciprocity-capacity"]');
    expect(cap?.textContent).toContain('GB');
  });

  it('says who keeps more for whom from the amounts on the page', async () => {
    fixture.detectChanges();
    const row = { counterpartyHouseholdId: 'adam', displayName: 'Adam', honoredPercent: 1 };
    http.expectOne('/api/v1/reciprocity').flush({
      agentCid: 'agent_M',
      inflow: [{ ...row, committedBytes: 5_000_000_000, deliveredBytes: 4_500_000_000 }],
      outflow: [{ ...row, committedBytes: 3_000_000_000, deliveredBytes: 3_000_000_000 }],
      // The node leaves these at 0 until it has done the sums.
      netHostedBytes: 0,
      capacityAvailableBytes: 0,
    });
    await flushAsync();
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="reciprocity-net"]')?.textContent).toContain(
      'Others keep 1.5 GB more for you than you keep for them.'
    );
    expect(el.querySelector('[data-testid="reciprocity-capacity"]')?.textContent).toContain(
      'has not been measured yet'
    );
  });

  it('does not report amounts nobody added up as zero', async () => {
    fixture.detectChanges();
    http.expectOne('/api/v1/reciprocity').flush({
      agentCid: 'agent_M',
      inflow: [
        {
          counterpartyHouseholdId: 'adam',
          displayName: 'Adam',
          committedBytes: 0,
          deliveredBytes: 0,
          honoredPercent: 0,
        },
      ],
      outflow: [],
      netHostedBytes: 0,
      capacityAvailableBytes: 0,
    });
    await flushAsync();
    fixture.detectChanges();
    const text = fixture.nativeElement.querySelector(
      '[data-testid="reciprocity-inflow-row"]'
    ).textContent;
    expect(text).toContain('Amounts not measured yet');
    expect(text).not.toContain('0%');
  });
});
