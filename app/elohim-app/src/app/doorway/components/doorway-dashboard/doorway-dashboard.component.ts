import 'elohim-core/register';

import { DatePipe, formatDate } from '@angular/common';
import {
  Component,
  OnInit,
  OnDestroy,
  inject,
  signal,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  LOCALE_ID,
} from '@angular/core';

// @coverage: 93.7% (2026-02-24)

import { firstValueFrom } from 'rxjs';

import {
  NodeDetails,
  ClusterMetrics,
  ResourceSummary,
  CustodianNetwork,
  NodeStatus,
  ReachCoverage,
  StewardTier,
  reachLevelName,
} from '../../models/doorway.model';
import { DoorwayAdminService } from '../../services/doorway-admin.service';

type SortField = 'nodeId' | 'status' | 'combinedScore' | 'trustScore' | 'stewardTier';
type SortDirection = 'asc' | 'desc';

interface Fact {
  label: string;
  value: string;
}

const NOT_MEASURED = 'Not measured';

const STATUS_LABELS: Record<NodeStatus, string> = {
  discovered: 'Just found',
  registering: 'Joining',
  online: 'Up',
  degraded: 'Struggling',
  offline: 'Down',
  failed: 'Failed',
};

const TIER_LABELS: Record<StewardTier, string> = {
  pioneer: 'Pioneer',
  steward: 'Steward',
  guardian: 'Guardian',
  caretaker: 'Caretaker',
};

const REACH_FIELDS: readonly (keyof ReachCoverage)[] = [
  'private',
  'invited',
  'local',
  'neighborhood',
  'municipal',
  'bioregional',
  'regional',
  'commons',
];

/** How the doorway is doing, for the people who run it. Read again every 30 seconds. */
@Component({
  selector: 'app-doorway-dashboard',
  standalone: true,
  imports: [DatePipe],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './doorway-dashboard.component.html',
  styleUrl: '../../../imagodei/components/identity-page.css',
  styles: `
    .figure {
      color: var(--el-text-strong);
      font-family: var(--el-font-display);
      font-size: 2rem;
      font-variant-numeric: tabular-nums;
      line-height: 1.2;
    }

    .scroll {
      overflow-x: auto;
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
    }

    .scroll:focus-visible {
      outline: 2px solid var(--el-focus-ring);
      outline-offset: 2px;
    }

    table {
      inline-size: 100%;
      border-collapse: collapse;
    }

    th,
    td {
      padding: var(--el-space-sm);
      border-block-end: 1px solid var(--el-border);
      text-align: start;
      white-space: nowrap;
    }

    tr:last-child > * {
      border-block-end: 0;
    }

    thead th {
      color: var(--el-text-muted);
      font-weight: 500;
    }

    tbody th {
      color: var(--el-text-strong);
      font-weight: 500;
    }

    th button {
      display: inline-flex;
      align-items: center;
      gap: var(--el-space-2xs);
      min-block-size: 24px;
      padding: 0;
      border: 0;
      background: none;
      color: inherit;
      font: inherit;
      cursor: pointer;
    }

    @media (pointer: coarse) {
      th button {
        min-block-size: 44px;
      }
    }

    th button:focus-visible {
      outline: 2px solid var(--el-focus-ring);
      outline-offset: 2px;
    }
  `,
})
export class DoorwayDashboardComponent implements OnInit, OnDestroy {
  private readonly adminService = inject(DoorwayAdminService);
  private readonly locale = inject(LOCALE_ID);

  // Data state
  readonly nodes = signal<NodeDetails[]>([]);
  readonly cluster = signal<ClusterMetrics | null>(null);
  readonly resources = signal<ResourceSummary | null>(null);
  readonly custodians = signal<CustodianNetwork | null>(null);
  readonly loading = signal(true);
  readonly error = signal<string | null>(null);

  /** When the figures on the page were read, which may be before the last attempt. */
  readonly readAt = signal<Date | null>(null);
  readonly nodesUnread = signal(false);

  // UI state
  readonly sortField = signal<SortField>('combinedScore');
  readonly sortDirection = signal<SortDirection>('desc');
  readonly statusFilter = signal<NodeStatus | 'all'>('all');

  readonly filterStates: readonly NodeStatus[] = ['online', 'degraded', 'offline', 'failed'];
  readonly columns: readonly { field: SortField; label: string }[] = [
    { field: 'nodeId', label: 'Machine' },
    { field: 'status', label: 'State' },
    { field: 'stewardTier', label: 'Looked after by' },
    { field: 'trustScore', label: 'Trust' },
    { field: 'combinedScore', label: 'Overall' },
  ];

  // Computed values
  readonly sortedNodes = computed(() => {
    let filtered = this.nodes();

    // Apply status filter
    const filter = this.statusFilter();
    if (filter !== 'all') {
      filtered = filtered.filter(n => n.status === filter);
    }

    // Sort
    const field = this.sortField();
    const dir = this.sortDirection();
    return [...filtered].sort((a, b) => {
      let cmp = 0;
      switch (field) {
        case 'nodeId':
          cmp = a.nodeId.localeCompare(b.nodeId);
          break;
        case 'status':
          cmp = a.status.localeCompare(b.status);
          break;
        case 'combinedScore':
          cmp = a.combinedScore - b.combinedScore;
          break;
        case 'trustScore':
          cmp = (a.trustScore ?? 0) - (b.trustScore ?? 0);
          break;
        case 'stewardTier':
          cmp = (a.stewardTier ?? '').localeCompare(b.stewardTier ?? '');
          break;
      }
      return dir === 'asc' ? cmp : -cmp;
    });
  });

  /** A device that reports none of something sends 0, so 0 here means nobody told us. */
  readonly capacity = computed<Fact[]>(() => {
    const c = this.cluster();
    if (!c) return [];
    const told = (value: number, unit: string): string =>
      value > 0 ? `${this.formatNumber(value)} ${unit}` : 'Not reported';
    return [
      { label: 'Processor', value: told(c.totalCpuCores, 'cores') },
      { label: 'Memory', value: told(c.totalMemoryGb, 'GB') },
      { label: 'Room for content', value: told(c.totalStorageTb, 'TB') },
      { label: 'Network', value: told(c.totalBandwidthMbps, 'Mbps') },
    ];
  });

  /**
   * The cluster's averages are 0 both when things are bad and when no device measured
   * them. Only the devices tell those apart, so a figure counts once one of them has it.
   */
  private readonly care = computed(() => {
    const c = this.cluster();
    if (!c) return [];
    const some = (field: keyof NodeDetails): boolean =>
      this.nodes().some(node => node[field] !== null);
    return [
      {
        label: 'Trust',
        known: some('trustScore'),
        value: this.formatPercent(c.avgTrustScore),
      },
      {
        label: 'Difference made',
        known: some('impactScore'),
        value: this.formatPercent(c.avgImpactScore),
      },
      {
        label: 'Content that arrived',
        known: some('deliverySuccessRate'),
        value: this.formatPercent(c.clusterDeliverySuccessRate),
      },
      {
        label: 'People served',
        known: some('humansServed'),
        value: this.formatNumber(c.totalHumansServed),
      },
      {
        label: 'Content looked after',
        known: some('contentCustodied'),
        value: this.formatNumber(c.totalContentCustodied),
      },
    ];
  });

  readonly measured = computed<Fact[]>(() => this.care().filter(fact => fact.known));
  readonly unmeasured = computed(() =>
    this.care()
      .filter(fact => !fact.known)
      .map(fact => fact.label.toLowerCase())
  );

  readonly reached = computed(() => {
    const coverage = this.cluster()?.reachCoverage;
    if (!coverage) return [];
    return REACH_FIELDS.map((field, level) => ({
      name: reachLevelName(level),
      count: coverage[field],
    })).filter(level => level.count > 0);
  });

  readonly stewardDistribution = computed(() => {
    const c = this.cluster();
    if (!c) return [];
    const counts = c.stewardCounts;
    const total = counts.pioneers + counts.stewards + counts.guardians + counts.caretakers;
    if (total === 0) return [];
    return [
      { tier: 'Pioneer', count: counts.pioneers, pct: counts.pioneers / total },
      { tier: 'Steward', count: counts.stewards, pct: counts.stewards / total },
      { tier: 'Guardian', count: counts.guardians, pct: counts.guardians / total },
      { tier: 'Caretaker', count: counts.caretakers, pct: counts.caretakers / total },
    ].filter(d => d.count > 0);
  });

  private refreshInterval: ReturnType<typeof setInterval> | null = null;

  ngOnInit(): void {
    void this.loadData();
    this.startRefresh();
  }

  ngOnDestroy(): void {
    this.stopRefresh();
  }

  setSort(field: SortField): void {
    if (this.sortField() === field) {
      this.sortDirection.update(d => (d === 'asc' ? 'desc' : 'asc'));
    } else {
      this.sortField.set(field);
      this.sortDirection.set('desc');
    }
  }

  setStatusFilter(status: NodeStatus | 'all'): void {
    this.statusFilter.set(status);
  }

  onStatusFilterChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as NodeStatus | 'all';
    this.statusFilter.set(value);
  }

  async refresh(): Promise<void> {
    await this.loadData();
  }

  private async loadData(): Promise<void> {
    this.loading.set(true);

    try {
      const [nodesRes, cluster, resources, custodians] = await Promise.all([
        firstValueFrom(this.adminService.getNodes()),
        firstValueFrom(this.adminService.getClusterMetrics()),
        firstValueFrom(this.adminService.getResources()),
        firstValueFrom(this.adminService.getCustodians()),
      ]);
      if (!cluster) throw new Error('no cluster figures');

      this.cluster.set(cluster);
      this.nodesUnread.set(!nodesRes);
      this.nodes.set(nodesRes?.nodes ?? []);
      this.resources.set(resources ?? null);
      this.custodians.set(custodians ?? null);
      this.readAt.set(new Date());
      this.error.set(null);
    } catch {
      // Keep the last figures, and say how old they are.
      const last = this.readAt();
      this.error.set(
        last
          ? `We couldn't refresh this. These figures are from ${formatDate(last, 'shortTime', this.locale)}.`
          : "We couldn't load how the doorway is doing."
      );
    } finally {
      this.loading.set(false);
    }
  }

  private startRefresh(): void {
    // Refresh every 30 seconds
    this.refreshInterval = setInterval(() => {
      void this.loadData();
    }, 30000);
  }

  private stopRefresh(): void {
    if (this.refreshInterval) {
      clearInterval(this.refreshInterval);
      this.refreshInterval = null;
    }
  }

  statusLabel(status: NodeStatus): string {
    return STATUS_LABELS[status] ?? 'Not known';
  }

  tierLabel(tier: StewardTier | null): string {
    return tier ? TIER_LABELS[tier] : 'Not set';
  }

  /** With neither part of it measured, the server fills in a middle score of its own. */
  overall(node: NodeDetails): number | null {
    return node.trustScore === null && node.impactScore === null ? null : node.combinedScore;
  }

  ariaSort(field: SortField): 'ascending' | 'descending' | null {
    if (this.sortField() !== field) return null;
    return this.sortDirection() === 'asc' ? 'ascending' : 'descending';
  }

  /** Takes a fraction: 0.75 is 75%. */
  formatPercent(value: number | null): string {
    if (value === null) return NOT_MEASURED;
    return `${(value * 100).toFixed(1)}%`;
  }

  /**
   * The share worked out from the two counts. The server also sends rates, some as
   * fractions and some already times a hundred, so they are not used.
   */
  formatShare(yes: number, no: number): string {
    return yes + no > 0 ? this.formatPercent(yes / (yes + no)) : NOT_MEASURED;
  }

  formatNumber(value: number): string {
    return value.toLocaleString();
  }

  formatTime(secs: number | null): string {
    if (secs === null) return 'Not reported';
    if (secs < 60) return 'Under a minute ago';
    if (secs < 3600) return `${Math.floor(secs / 60)} min ago`;
    return `${Math.floor(secs / 3600)} h ago`;
  }
}
