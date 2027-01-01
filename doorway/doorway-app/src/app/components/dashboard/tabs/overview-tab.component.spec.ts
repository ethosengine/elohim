import { provideHttpClient } from '@angular/common/http';
import { HttpTestingController, provideHttpClientTesting } from '@angular/common/http/testing';
import { ComponentFixture, TestBed } from '@angular/core/testing';

import {
  connectedText,
  differingRecords,
  nodeConnections,
  storageReading,
} from './doorway-readings';
import { OverviewTabComponent } from './overview-tab.component';
import type { StabilityStatusView } from '../../../models/doorway.model';

const peers = (...statuses: string[]) =>
  statuses.map((status, i) => ({ peer: `conductor-${i}`, status, lastSeen: null }));

describe('OverviewTabComponent', () => {
  let fixture: ComponentFixture<OverviewTabComponent>;
  let http: HttpTestingController;
  const text = () => (fixture.nativeElement as HTMLElement).textContent ?? '';

  beforeEach(() => {
    TestBed.configureTestingModule({
      providers: [provideHttpClient(), provideHttpClientTesting()],
    });
    fixture = TestBed.createComponent(OverviewTabComponent);
    http = TestBed.inject(HttpTestingController);
  });

  afterEach(() => http.verify());

  it('shows the figures that arrived when another read fails, and says which did not', async () => {
    const refreshed = fixture.componentInstance.refresh();
    http.expectOne('/status.json').flush(null, { status: 503, statusText: 'Unavailable' });
    http.expectOne('/admin/routes').flush({ totalRoutes: 2, stewardRegistered: true });
    http.expectOne('/admin/self-healing').flush({
      peers: peers('Healthy', 'Offline', 'Healthy'),
      render: { total: 0, degenerateRate: 0 },
    });
    http.expectOne('/admin/capabilities').flush({ orchestrator: false });
    await refreshed;
    fixture.detectChanges();

    expect(text()).toContain("We couldn't load this doorway's figures");
    expect(text()).toContain('2 of 3');
    expect(text()).not.toContain('People with a current hosting promise');
  });
});

describe('what the doorway says about its connections', () => {
  it('counts only the nodes that are connected, and nothing when it listens to none', () => {
    const view = (...statuses: string[]) => ({ peers: peers(...statuses) }) as StabilityStatusView;
    expect(connectedText(nodeConnections(view('Healthy', 'Degraded', 'Offline')))).toBe('1 of 3');
    expect(connectedText(nodeConnections(view()))).toBeNull();
  });

  it('does not take records nobody has compared for records that agree', () => {
    const compared = {
      ...{ pending: 0, completed: 0, failed: 0, exhausted: 0, caughtUp: true, healedTotal: 0 },
      ...{ sweeps: 3, peersAsked: 6, divergentAnchor: 0, converged: true },
    };
    expect(differingRecords(compared).value).toBe(0);
    expect(differingRecords({ ...compared, sweeps: 0, converged: false }).value).toBeNull();
    expect(differingRecords({ ...compared, peersAsked: 0, converged: false }).value).toBeNull();
    expect(differingRecords({ ...compared, converged: false }).value).toBeNull();
    expect(differingRecords({ ...compared, divergentAnchor: 118 }).note).toContain('none of them');
  });

  it('does not call a storage it cannot reach, or that has a problem, plainly reachable', () => {
    const storage = { configured: true, reachable: true, healthy: true, url: null, error: null };
    const fine = storageReading(storage);
    expect(storageReading({ ...storage, healthy: false }).note).not.toBe(fine.note);
    expect(storageReading({ ...storage, reachable: false, healthy: null }).value).toBe(
      'Not reachable'
    );
    expect(storageReading({ ...storage, configured: false, reachable: false }).value).toBe(
      'Not set up'
    );
  });
});
