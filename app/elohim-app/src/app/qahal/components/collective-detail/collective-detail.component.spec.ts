import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { Component, input } from '@angular/core';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { ActivatedRoute, Router, convertToParamMap, provideRouter } from '@angular/router';
import { RouterTestingHarness } from '@angular/router/testing';

import { BehaviorSubject, of } from 'rxjs';

import { pageTitle } from '@app/elohim/utils/page-title';
import { GovernanceApiService } from '@elohim/service';
import { vi } from 'vitest';

import { FeedbackMechanismGatewayComponent } from '../feedback-mechanism-gateway/feedback-mechanism-gateway.component';

import { CollectiveDetailComponent } from './collective-detail.component';

@Component({ selector: 'app-feedback-mechanism-gateway', template: '' })
class GatewayStub {
  readonly entityType = input<string>();
  readonly entityId = input<string>();
}

const ADDRESS = '/api/v1/collectives/household-dowell';

describe('CollectiveDetailComponent', () => {
  let component: CollectiveDetailComponent;
  let fixture: ComponentFixture<CollectiveDetailComponent>;
  let http: HttpTestingController;
  let query: BehaviorSubject<ReturnType<typeof convertToParamMap>>;

  beforeEach(async () => {
    query = new BehaviorSubject(convertToParamMap({}));
    await TestBed.configureTestingModule({
      imports: [CollectiveDetailComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([]),
        {
          provide: GovernanceApiService,
          useValue: {
            queryProposals: vi.fn().mockRejectedValue(new Error('unavailable')),
            queryDiscussions: vi.fn().mockResolvedValue([]),
          },
        },
        {
          provide: ActivatedRoute,
          useValue: {
            paramMap: of(convertToParamMap({ id: 'household-dowell' })),
            queryParamMap: query,
          },
        },
      ],
    })
      .overrideComponent(CollectiveDetailComponent, {
        remove: { imports: [FeedbackMechanismGatewayComponent] },
        add: { imports: [GatewayStub] },
      })
      .compileComponents();

    http = TestBed.inject(HttpTestingController);
    fixture = TestBed.createComponent(CollectiveDetailComponent);
    component = fixture.componentInstance;
  });

  async function words(): Promise<string> {
    await fixture.whenStable();
    fixture.detectChanges();
    return fixture.nativeElement.textContent.replace(/\s+/g, ' ');
  }

  function answerGroup(): void {
    fixture.detectChanges();
    http
      .expectOne(ADDRESS)
      .flush({ id: 'household-dowell', name: 'Dowell Household', governanceLayer: 'family' });
  }

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  it('should default to members tab', () => {
    expect(component.activeTab()).toBe('members');
  });

  it('should switch tabs', () => {
    const navigate = vi.spyOn(TestBed.inject(Router), 'navigate').mockResolvedValue(true);
    component.setTab('proposals');
    const asked = navigate.mock.calls[0][1]?.queryParams;
    query.next(convertToParamMap(asked!));
    expect(component.activeTab()).toBe('proposals');
  });

  it('names a member in plain words when no record holds their name', async () => {
    answerGroup();
    http
      .expectOne(`${ADDRESS}/participants`)
      .flush({ items: [{ id: 'p-1', humanId: 'human-frank-farmer', roleContext: 'steward' }] });
    http.expectOne('/db/humans').flush({ items: [] });

    expect(await words()).toContain('A member whose name has not arrived');
    expect(await words()).not.toContain('human-frank-farmer');
  });

  it('says the proposals did not load rather than that there are none', async () => {
    query.next(convertToParamMap({ view: 'proposals' }));
    answerGroup();

    await words();
    const panel = fixture.nativeElement.querySelector('elohim-state-panel');
    expect(panel?.getAttribute('state')).toBe('could-not-load');
    expect(await words()).not.toContain('Nothing is being proposed yet');
  });

  it('says a group was not found, and leads back to the directory', async () => {
    fixture.detectChanges();
    http.expectOne(ADDRESS).flush('', { status: 404, statusText: 'Not Found' });

    expect(await words()).toContain("We couldn't find this group");
    expect(fixture.nativeElement.querySelector('[role="tab"]')).toBeNull();
    const links = [...fixture.nativeElement.querySelectorAll('elohim-state-panel a')];
    expect(links.map((link: any) => link.getAttribute('href'))).toEqual(['/community/directory']);
  });

  it('leads to where people agree about this group', async () => {
    answerGroup();
    await words();

    const link = fixture.nativeElement.querySelector('[data-testid="sensemaking-link"]');
    expect(link?.textContent.trim()).toBe('Where people agree');
    expect(link?.getAttribute('href')).toBe(
      '/community/governance/sensemaking?entityType=collective&entityId=household-dowell'
    );
  });

  it('does not call a failed request a missing group', async () => {
    fixture.detectChanges();
    http.expectOne(ADDRESS).flush('', { status: 503, statusText: 'Unavailable' });

    expect(await words()).toContain("We couldn't load this group");
    expect(await words()).not.toContain("couldn't find");
  });
});

describe('the browser tab of a household or group', () => {
  it('carries its name, through a change of view and on to the next group', async () => {
    TestBed.configureTestingModule({
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        provideRouter([
          {
            path: 'collective/:id',
            component: CollectiveDetailComponent,
            ...pageTitle('Community: Household or group'),
          },
        ]),
        {
          provide: GovernanceApiService,
          useValue: {
            queryProposals: vi.fn().mockResolvedValue([]),
            queryDiscussions: vi.fn().mockResolvedValue([]),
          },
        },
      ],
    }).overrideComponent(CollectiveDetailComponent, {
      remove: { imports: [FeedbackMechanismGatewayComponent] },
      add: { imports: [GatewayStub] },
    });
    const http = TestBed.inject(HttpTestingController);
    const harness = await RouterTestingHarness.create();
    const arrive = (id: string, name: string): void => {
      http.expectOne(`/api/v1/collectives/${id}`).flush({ id, name, governanceLayer: 'family' });
      harness.detectChanges();
    };

    await harness.navigateByUrl('/collective/garden');
    expect(document.title).toBe('Community: Household or group | Elohim Protocol');
    arrive('garden', 'Garden Club');
    expect(document.title).toBe('Community: Garden Club | Elohim Protocol');

    await harness.navigateByUrl('/collective/garden?view=proposals');
    harness.detectChanges();
    expect(document.title).toBe('Community: Garden Club | Elohim Protocol');

    await harness.navigateByUrl('/collective/dowell');
    harness.detectChanges();
    expect(document.title).toBe('Community: Household or group | Elohim Protocol');
    arrive('dowell', 'Dowell Household');
    expect(document.title).toBe('Community: Dowell Household | Elohim Protocol');
  });
});
