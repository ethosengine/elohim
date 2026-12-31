import {
  ComponentFixture,
  TestBed,
  fakeAsync,
  tick,
  discardPeriodicTasks,
} from '@angular/core/testing';

import { of } from 'rxjs';

import { DoorwayDashboardComponent } from './doorway-dashboard.component';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import {
  NodesResponse,
  NodeDetails,
  ClusterMetrics,
  ResourceSummary,
  CustodianNetwork,
} from '../../models/doorway.model';
import { vi } from 'vitest';

/** Flush pending Promise microtasks without waiting for Zone.js stability. */
const nextTick = () => new Promise<void>(resolve => resolve());

describe('DoorwayDashboardComponent', () => {
  let component: DoorwayDashboardComponent;
  let fixture: ComponentFixture<DoorwayDashboardComponent>;
  let mockAdminService: any;

  const mockNodesResponse: NodesResponse = {
    total: 3,
    byStatus: {
      online: 2,
      degraded: 1,
      offline: 0,
      failed: 0,
      discovering: 0,
      registering: 0,
    },
    nodes: [
      createMockNode('node-1', 'online', 0.9),
      createMockNode('node-2', 'online', 0.85),
      createMockNode('node-3', 'degraded', 0.7),
    ],
  };

  const mockClusterMetrics: ClusterMetrics = {
    region: 'us-west',
    totalNodes: 3,
    onlineNodes: 2,
    healthRatio: 0.67,
    totalCpuCores: 12,
    totalMemoryGb: 48,
    totalStorageTb: 3,
    totalBandwidthMbps: 300,
    avgCpuUsagePercent: 40,
    avgMemoryUsagePercent: 55,
    totalStorageUsedTb: 1.5,
    totalActiveConnections: 100,
    totalCustodiedContentGb: 500,
    avgTrustScore: 0.82,
    avgImpactScore: 0.75,
    totalHumansServed: 1000,
    totalContentCustodied: 5000,
    clusterDeliverySuccessRate: 0.98,
    stewardCounts: { pioneers: 1, stewards: 1, guardians: 1, caretakers: 0 },
    reachCoverage: {
      private: 50,
      invited: 100,
      local: 200,
      neighborhood: 300,
      municipal: 200,
      bioregional: 100,
      regional: 50,
      commons: 0,
    },
  };

  const mockResources: ResourceSummary = {
    cpu: { total: 12, used: 5, available: 7, utilizationPercent: 42 },
    memory: { total: 48, used: 26, available: 22, utilizationPercent: 55 },
    storage: {
      totalTb: 3,
      usedTb: 1.5,
      availableTb: 1.5,
      utilizationPercent: 50,
      custodiedContentGb: 500,
    },
    bandwidth: { totalMbps: 300, activeConnections: 100, avgBandwidthPerConnectionMbps: 3 },
    cache: { entries: 500, hits: 4500, misses: 500, hitRate: 90 },
  };

  const mockCustodians: CustodianNetwork = {
    registeredCustodians: 10,
    trackedBlobs: 1000,
    totalCommitments: 5000,
    totalProbes: 500,
    successfulProbes: 490,
    probeSuccessRate: 0.98,
    totalSelections: 1000,
    healthyCustodians: 9,
  };

  beforeEach(async () => {
    mockAdminService = {
      getNodes: vi.fn(),
      getClusterMetrics: vi.fn(),
      getResources: vi.fn(),
      getCustodians: vi.fn(),
    };

    mockAdminService.getNodes.mockReturnValue(of(mockNodesResponse));
    mockAdminService.getClusterMetrics.mockReturnValue(of(mockClusterMetrics));
    mockAdminService.getResources.mockReturnValue(of(mockResources));
    mockAdminService.getCustodians.mockReturnValue(of(mockCustodians));

    await TestBed.configureTestingModule({
      imports: [DoorwayDashboardComponent],
      providers: [{ provide: DoorwayAdminService, useValue: mockAdminService }],
    }).compileComponents();

    fixture = TestBed.createComponent(DoorwayDashboardComponent);
    component = fixture.componentInstance;
  });

  afterEach(() => {
    // Clean up any intervals
    fixture.destroy();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });

  describe('initialization', () => {
    it('should load data on init', fakeAsync(() => {
      fixture.detectChanges();
      tick();

      expect(mockAdminService.getNodes).toHaveBeenCalled();
      expect(mockAdminService.getClusterMetrics).toHaveBeenCalled();
      expect(mockAdminService.getResources).toHaveBeenCalled();
      expect(mockAdminService.getCustodians).toHaveBeenCalled();

      discardPeriodicTasks();
    }));

    it('should set loading to false after data loads', async () => {
      expect(component.loading()).toBe(true);

      fixture.detectChanges();
      // Flush Promise microtasks so loadData() completes
      // Allow Promise microtasks to flush (multiple rounds for Promise.all chains)
      await nextTick();
      await nextTick();
      await nextTick();

      expect(component.loading()).toBe(false);
    });

    it('should populate nodes signal with fetched data', async () => {
      fixture.detectChanges();
      // Allow Promise microtasks to flush (multiple rounds for Promise.all chains)
      await nextTick();
      await nextTick();
      await nextTick();

      expect(component.nodes().length).toBe(3);
      expect(component.nodes()[0].nodeId).toBe('node-1');
    });

    it('should populate cluster signal with fetched data', async () => {
      fixture.detectChanges();
      // Allow Promise microtasks to flush (multiple rounds for Promise.all chains)
      await nextTick();
      await nextTick();
      await nextTick();

      expect(component.cluster()?.totalNodes).toBe(3);
    });
  });

  describe('sorting', () => {
    it('should have combinedScore as default sort field', () => {
      expect(component.sortField()).toBe('combinedScore');
    });

    it('should have desc as default sort direction', () => {
      expect(component.sortDirection()).toBe('desc');
    });

    it('should change sort field', () => {
      component.setSort('nodeId');
      expect(component.sortField()).toBe('nodeId');
      expect(component.sortDirection()).toBe('desc');
    });

    it('should toggle sort direction when clicking same field', () => {
      component.setSort('combinedScore');
      expect(component.sortDirection()).toBe('asc');

      component.setSort('combinedScore');
      expect(component.sortDirection()).toBe('desc');
    });

    it('should reset direction to desc when changing field', () => {
      component.setSort('combinedScore'); // Toggle to asc
      expect(component.sortDirection()).toBe('asc');

      component.setSort('nodeId'); // Change field
      expect(component.sortDirection()).toBe('desc');
    });
  });

  describe('filtering', () => {
    it('should have all as default status filter', () => {
      expect(component.statusFilter()).toBe('all');
    });

    it('should change status filter', () => {
      component.setStatusFilter('online');
      expect(component.statusFilter()).toBe('online');

      component.setStatusFilter('degraded');
      expect(component.statusFilter()).toBe('degraded');
    });
  });

  describe('sortedNodes computed', () => {
    beforeEach(fakeAsync(() => {
      fixture.detectChanges();
      tick();
      discardPeriodicTasks();
    }));

    it('should return all nodes when filter is all', () => {
      component.setStatusFilter('all');
      expect(component.sortedNodes().length).toBe(3);
    });

    it('should filter by status', () => {
      component.setStatusFilter('online');
      const sorted = component.sortedNodes();
      expect(sorted.length).toBe(2);
      expect(sorted.every(n => n.status === 'online')).toBe(true);
    });

    it('should sort by combinedScore descending', () => {
      // Initial sort is already combinedScore desc by default
      // Verify default sorting is correct
      const sorted = component.sortedNodes();
      expect(sorted[0].combinedScore).toBeGreaterThanOrEqual(sorted[1].combinedScore);
    });

    it('should sort by nodeId ascending when selected', () => {
      component.setSort('nodeId');
      // First click on nodeId sets it to desc (default for new field)
      // Toggle to ascending
      component.setSort('nodeId');
      const sorted = component.sortedNodes();
      expect(sorted[0].nodeId.localeCompare(sorted[1].nodeId)).toBeLessThanOrEqual(0);
    });
  });

  describe('computed values', () => {
    beforeEach(fakeAsync(() => {
      fixture.detectChanges();
      tick();
      discardPeriodicTasks();
    }));

    it('should compute stewardDistribution correctly', () => {
      const dist = component.stewardDistribution();
      expect(dist.length).toBe(3); // 3 tiers with counts > 0
      expect(dist.find(d => d.tier === 'Pioneer')?.count).toBe(1);
    });

    it('should return empty stewardDistribution when no cluster', () => {
      component.cluster.set(null);
      expect(component.stewardDistribution()).toEqual([]);
    });
  });

  describe('format helpers', () => {
    it('should format percent', () => {
      expect(component.formatPercent(0.75)).toBe('75.0%');
    });

    it('says so when a figure was never measured', () => {
      expect(component.formatPercent(null)).toBe('Not measured');
      expect(component.formatShare(0, 0)).toBe('Not measured');
    });

    it('should format number with locale', () => {
      expect(component.formatNumber(1000)).toContain('1');
    });

    it('should format time in seconds', () => {
      expect(component.formatTime(30)).toBe('Under a minute ago');
    });

    it('should format time in minutes', () => {
      expect(component.formatTime(120)).toBe('2 min ago');
    });

    it('should format time in hours', () => {
      expect(component.formatTime(7200)).toBe('2 h ago');
    });

    it('should handle null time', () => {
      expect(component.formatTime(null)).toBe('Not reported');
    });
  });

  describe('refresh', () => {
    it('should reload data on refresh', fakeAsync(() => {
      fixture.detectChanges();
      tick();

      mockAdminService.getNodes.mockClear();

      component.refresh();
      tick();

      expect(mockAdminService.getNodes).toHaveBeenCalled();

      discardPeriodicTasks();
    }));
  });

  it('reads again every 30 seconds, and stops once the person leaves', fakeAsync(() => {
    fixture.detectChanges();
    tick();
    mockAdminService.getClusterMetrics.mockClear();

    tick(30_000);
    expect(mockAdminService.getClusterMetrics).toHaveBeenCalledTimes(1);

    fixture.destroy();
    tick(60_000);
    expect(mockAdminService.getClusterMetrics).toHaveBeenCalledTimes(1);
  }));

  describe('error handling', () => {
    it('should set error signal on load failure', fakeAsync(() => {
      mockAdminService.getNodes.mockReturnValue(of({ total: 0, byStatus: {} as any, nodes: [] }));
      mockAdminService.getClusterMetrics.mockImplementation(() => {
        throw 'Network error';
      });

      fixture.detectChanges();
      tick();

      expect(component.error()).toBeTruthy();

      discardPeriodicTasks();
    }));
  });

  describe('what the page says', () => {
    const page = async (): Promise<HTMLElement> => {
      fixture.detectChanges();
      for (let i = 0; i < 8; i++) await nextTick();
      fixture.detectChanges();
      return fixture.nativeElement as HTMLElement;
    };

    /** The facts under one heading, as "label: value". */
    const facts = (element: HTMLElement, heading: string): string[] =>
      Array.from(element.querySelectorAll(`[aria-labelledby="${heading}"] .facts > div`)).map(
        fact =>
          `${fact.querySelector('dt')!.textContent!.trim()}: ${fact.querySelector('dd')!.textContent!.trim()}`
      );

    it('says how many devices are up and how each one is doing, in words', async () => {
      const element = await page();

      expect(element.querySelector('.figure')?.textContent).toBe('2 of 3');
      const states = Array.from(element.querySelectorAll('tbody .tag'));
      expect(states.map(tag => tag.textContent?.trim())).toEqual(['Up', 'Up', 'Struggling']);
    });

    it('says what the devices have, and that a 0 was never reported', async () => {
      mockAdminService.getClusterMetrics.mockReturnValue(
        of({ ...mockClusterMetrics, totalBandwidthMbps: 0 })
      );

      expect(facts(await page(), 'capacity-heading')).toEqual([
        'Processor: 12 cores',
        'Memory: 48 GB',
        'Room for content: 3 TB',
        'Network: Not reported',
      ]);
    });

    it('puts each reach count beside its own name, and leaves out the empty ones', async () => {
      expect(facts(await page(), 'reach-heading')).toEqual([
        'Private: 50',
        'Invited: 100',
        'Local: 200',
        'Neighborhood: 300',
        'Municipal: 200',
        'Bioregional: 100',
        'Regional: 50',
      ]);
    });

    it('works the hit rate out from the counts, so a rate sent as 74.4 is never 7440%', async () => {
      mockAdminService.getResources.mockReturnValue(
        of({ ...mockResources, cache: { entries: 3, hits: 160, misses: 55, hitRate: 74.4186 } })
      );

      expect((await page()).querySelector('[data-testid="cache-hit-rate"]')?.textContent).toBe(
        '74.4%'
      );
    });

    it('says a figure is not measured when no device measured it, instead of showing 0', async () => {
      mockAdminService.getNodes.mockReturnValue(
        of({
          ...mockNodesResponse,
          nodes: [
            { ...createMockNode('node-1', 'online', 0.5), trustScore: null, impactScore: null },
          ],
        })
      );
      mockAdminService.getClusterMetrics.mockReturnValue(
        of({ ...mockClusterMetrics, avgTrustScore: 0 })
      );

      const element = await page();

      expect(element.querySelector('[data-testid="doorway-unmeasured"]')?.textContent).toContain(
        'trust'
      );
      const shown = Array.from(element.querySelectorAll('dt')).map(dt => dt.textContent);
      expect(shown).not.toContain('Trust');
    });

    it('says it could not read the doorway, and shows no zeros', async () => {
      mockAdminService.getClusterMetrics.mockReturnValue(of(null));

      const element = await page();

      expect(element.querySelector('elohim-state-panel')?.getAttribute('state')).toBe(
        'could-not-load'
      );
      expect(element.querySelector('elohim-card-grid')).toBeNull();
    });

    it('keeps the last figures when a later read fails, and says how old they are', async () => {
      await page();
      mockAdminService.getClusterMetrics.mockReturnValue(of(null));
      void component.refresh();

      const element = await page();

      expect(element.querySelector('.notice')?.textContent).toContain('These figures are from');
      expect(element.querySelector('elohim-card-grid')).not.toBeNull();
    });
  });
});

// =============================================================================
// Test Helpers
// =============================================================================

function createMockNode(nodeId: string, status: string, combinedScore: number): NodeDetails {
  return {
    nodeId,
    status: status as any,
    natsProvisioned: true,
    lastHeartbeatSecsAgo: 30,
    cpuCores: 4,
    memoryGb: 16,
    storageTb: 1,
    bandwidthMbps: 100,
    cpuUsagePercent: 40,
    memoryUsagePercent: 55,
    storageUsageTb: 0.5,
    activeConnections: 30,
    custodiedContentGb: 100,
    stewardTier: 'guardian',
    maxReachLevel: 5,
    activeReachLevels: [1, 2, 3],
    trustScore: combinedScore,
    humansServed: 100,
    contentCustodied: 500,
    successfulDeliveries: 1000,
    failedDeliveries: 10,
    deliverySuccessRate: 0.99,
    impactScore: combinedScore - 0.1,
    combinedScore,
    region: 'us-west',
  };
}
