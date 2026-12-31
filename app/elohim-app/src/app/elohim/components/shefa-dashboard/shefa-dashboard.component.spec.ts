import { NO_ERRORS_SCHEMA } from '@angular/core';
import { provideHttpClient } from '@angular/common/http';
import { provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';

import { CUSTODIAN_METRICS, type CustodianMetrics } from '@app/shefa';
import { SignalsCardComponent } from '@app/shefa/components/signals-card/signals-card.component';

import { NetworkHealthTabComponent } from './network-health-tab.component';
import { ShefaDashboardComponent } from './shefa-dashboard.component';

/** A steward as the node reports it: whatever nobody measured is 0. */
function steward(custodianId: string, uptimePercent = 100, p95 = 0): CustodianMetrics {
  const zeros = <K extends string>(...keys: K[]) =>
    Object.fromEntries(keys.map(k => [k, 0])) as Record<K, number>;
  return {
    custodianId,
    health: { uptimePercent, availability: true, responseTimeP95Ms: p95 },
    storage: {
      totalCapacityBytes: 3_936_686_497_792,
      usedBytes: 294_465_660,
      freeBytes: 2_065_366_093_824,
      utilizationPercent: 0.007,
    },
    bandwidth: zeros('declaredMbps', 'currentUsageMbps'),
    computation: zeros('cpuUsagePercent', 'memoryUsagePercent'),
    reputation: zeros('reputationScore'),
    economic: zeros('activeCommitments', 'monthlyEarnings'),
  } as unknown as CustodianMetrics;
}

describe('ShefaDashboardComponent', () => {
  let fixture: ComponentFixture<ShefaDashboardComponent>;
  const metrics = {
    getAllMetrics: vi.fn(),
    getAlerts: vi.fn(),
    getRecommendations: vi.fn(),
  };

  const el = () => fixture.nativeElement as HTMLElement;
  const text = () => el().textContent!.replace(/\s+/g, ' ');

  async function settle(): Promise<void> {
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
  }

  async function open(): Promise<void> {
    await TestBed.configureTestingModule({
      imports: [ShefaDashboardComponent],
      providers: [
        provideHttpClient(),
        provideHttpClientTesting(),
        { provide: CUSTODIAN_METRICS, useValue: metrics },
      ],
      schemas: [NO_ERRORS_SCHEMA],
    })
      // They have specs of their own, and requests of their own.
      .overrideComponent(ShefaDashboardComponent, {
        remove: { imports: [NetworkHealthTabComponent, SignalsCardComponent] },
      })
      .compileComponents();
    fixture = TestBed.createComponent(ShefaDashboardComponent);
    await settle();
  }

  async function show(tab: string): Promise<void> {
    el().querySelector<HTMLButtonElement>(`[data-testid="tab-${tab}"]`)!.click();
    await settle();
  }

  beforeEach(() => {
    vi.clearAllMocks();
    metrics.getAllMetrics.mockResolvedValue([steward('uhCAkOne')]);
    metrics.getAlerts.mockResolvedValue([]);
    metrics.getRecommendations.mockResolvedValue([]);
  });

  afterEach(() => fixture.destroy());

  it('shows what was measured, and names what was not instead of showing zero', async () => {
    await open();
    expect(fixture.componentInstance.togetherMeasured()).toEqual([
      { label: 'Dependable stewards', value: '1 of 1' },
      { label: 'Average time reachable', value: '100%' },
      { label: 'Content kept', value: '294 MB' },
    ]);
    expect(text()).toContain(
      'Not measured yet: slowest answers, active promises, bandwidth offered.'
    );
    expect(text()).not.toMatch(/\b0 ?(ms|Mbps)/);
  });

  it('keeps the measurements when another request on the page fails', async () => {
    metrics.getAlerts.mockRejectedValue(new Error('404'));
    metrics.getRecommendations.mockRejectedValue(new Error('404'));
    await open();
    expect(text()).toContain('1 of 1');
    await show('alerts');
    expect(text()).toContain("We couldn't load the alerts");
    expect(text()).not.toContain('No alerts');
  });

  it('says it could not load when the measurements fail, not that the network is down', async () => {
    metrics.getAllMetrics.mockRejectedValue(new Error('503'));
    await open();
    expect(el().querySelector('elohim-state-panel')!.getAttribute('state')).toBe('could-not-load');
    expect(el().querySelector('.stat-value')).toBeNull();
    expect(text()).not.toMatch(/0 of 0|Critical|NaN/);
    // Nothing was read, so "no alerts" is not good news.
    await show('alerts');
    expect(text()).toContain('we have no report to go on');
  });

  it('has an empty state for every view when no steward has reported', async () => {
    metrics.getAllMetrics.mockResolvedValue([]);
    await open();
    expect(text()).toContain('No steward has reported yet');
    for (const tab of ['stewards', 'alerts']) {
      await show(tab);
      expect(el().querySelector('.panel elohim-state-panel')!.getAttribute('state')).toBe('empty');
    }
  });

  it('shows a steward without its key as a name, and without prices nobody set', async () => {
    await open();
    await show('stewards');
    const card = el().querySelector<HTMLElement>('[data-testid="steward-card"]')!;
    expect(card.querySelector('h2')!.textContent).toContain('An unnamed steward');
    expect(card.textContent).not.toMatch(/\$|earning/i);
    // The key is there for whoever asks for it.
    expect(card.querySelector('details .key')!.textContent).toContain('uhCAkOne');
    // One steward is not a ranking.
    expect(el().querySelector('select')).toBeNull();
  });

  it('puts a steward nobody timed last, not first, among the quickest', async () => {
    metrics.getAllMetrics.mockResolvedValue([
      steward('untimed', 100, 0),
      steward('slow', 99, 900),
      steward('quick', 98, 40),
    ]);
    await open();
    await show('stewards');
    const select = el().querySelector('select')!;
    select.value = 'speed';
    select.dispatchEvent(new Event('change'));
    await settle();
    expect(fixture.componentInstance.stewards().map(s => s.id)).toEqual([
      'quick',
      'slow',
      'untimed',
    ]);
  });

  it('marks its views as tabs and the open one as selected', async () => {
    await open();
    await show('alerts');
    const tabs = Array.from(el().querySelectorAll('[role="tab"]'));
    expect(tabs.map(t => t.getAttribute('aria-selected'))).toEqual(['false', 'false', 'true']);
    const panel = el().querySelector('[role="tabpanel"]')!;
    expect(panel.getAttribute('aria-labelledby')).toBe(tabs[2].id);
  });

  it('does not put a steward key in the words of an alert', async () => {
    metrics.getAlerts.mockResolvedValue([
      {
        custodianId: 'uhCAkOne',
        severity: 'warning',
        category: 'uptime',
        message: 'Custodian uhCAkOne uptime is 90.0% (below 95% threshold)',
      },
    ]);
    await open();
    await show('alerts');
    expect(el().querySelector('.alert-words')!.textContent).toContain('This steward uptime is 90');
    expect(el().querySelector('.alert-words')!.textContent).not.toContain('uhCAkOne');
  });
});
