import { DatePipe } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  inject,
  OnDestroy,
  OnInit,
  signal,
  viewChild,
} from '@angular/core';

import 'elohim-core/register';

import { CUSTODIAN_METRICS, type CustodianAlert, type CustodianMetrics } from '@app/shefa';
import { AmountBarComponent } from '@app/shefa/components/shared/amount-bar.component';
import { SignalsCardComponent } from '@app/shefa/components/signals-card/signals-card.component';
import { SHEFA_PAGE_STYLES } from '@app/shefa/utils/page-styles';
import { count, formatBytes } from '@app/shefa/utils/plain-words';

import { NetworkHealthTabComponent } from './network-health-tab.component';

type Tab = 'network-health' | 'stewards' | 'alerts';
type SortBy = 'uptime' | 'speed' | 'reputation';
type Loaded = 'loading' | 'could-not-load' | 'loaded';

/** One thing the page can say about a steward, or about all of them. */
interface Measure {
  label: string;
  /** Null when nobody measured it. That is not the same as zero. */
  value: string | null;
}

interface StewardCard {
  id: string;
  answering: boolean;
  room: { amount: string; percent: number } | null;
  measured: Measure[];
  /** "Not measured yet: response time, bandwidth." or empty. */
  unmeasured: string;
}

const REFRESH_MS = 30_000;
/** Fewer stewards than this are not worth ranking or sorting. */
const ENOUGH_TO_RANK = 3;

/** Every number these records hold starts as 0, and 0 is what an unmeasured one stays. */
const measured = (n: number, words: (n: number) => string): string | null =>
  n > 0 ? words(n) : null;

const mean = (all: readonly number[]): number =>
  all.length === 0 ? 0 : all.reduce((a, b) => a + b, 0) / all.length;

const percent = (n: number): string => `${Math.round(n * 10) / 10}%`;

function stillUnmeasured(measures: readonly Measure[]): string {
  const names = measures.filter(m => m.value === null).map(m => m.label.toLowerCase());
  return names.length > 0 ? `Not measured yet: ${names.join(', ')}.` : '';
}

/**
 * Network health: whether the devices that keep content for each other answer,
 * where content needs more homes, and what each steward reports about itself.
 *
 * Refreshes every 30 seconds.
 */
@Component({
  selector: 'app-shefa-dashboard',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DatePipe, AmountBarComponent, NetworkHealthTabComponent, SignalsCardComponent],
  templateUrl: './shefa-dashboard.component.html',
  styleUrl: './shefa-dashboard.component.css',
  styles: [SHEFA_PAGE_STYLES],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ShefaDashboardComponent implements OnInit, OnDestroy {
  private readonly shefa = inject(CUSTODIAN_METRICS);
  private readonly signalsCard = viewChild(SignalsCardComponent);
  private readonly households = viewChild(NetworkHealthTabComponent);

  protected readonly count = count;
  protected readonly tabs: readonly { id: Tab; label: string; testid: string }[] = [
    { id: 'network-health', label: 'Households', testid: 'tab-network-health' },
    { id: 'stewards', label: 'Stewards', testid: 'tab-stewards' },
    { id: 'alerts', label: 'Alerts', testid: 'tab-alerts' },
  ];

  readonly allMetrics = signal<CustodianMetrics[]>([]);
  readonly metricsState = signal<Loaded>('loading');
  readonly alerts = signal<CustodianAlert[]>([]);
  readonly alertsState = signal<Loaded>('loading');
  readonly updatedAt = signal<Date | null>(null);
  readonly refreshing = signal(false);

  readonly activeTab = signal<Tab>('network-health');
  readonly sortBy = signal<SortBy>('uptime');

  /** What all the stewards report, taken together. */
  readonly together = computed<Measure[]>(() => {
    const all = this.allMetrics();
    const sum = (of: (m: CustodianMetrics) => number) => all.reduce((n, m) => n + of(m), 0);
    const times = all.map(m => m.health.responseTimeP95Ms).filter(ms => ms > 0);
    const dependable = all.filter(m => m.health.uptimePercent >= 95).length;
    return [
      { label: 'Dependable stewards', value: `${dependable} of ${all.length}` },
      {
        label: 'Average time reachable',
        value: measured(mean(all.map(m => m.health.uptimePercent)), percent),
      },
      {
        label: 'Content kept',
        value: measured(
          sum(m => m.storage.usedBytes),
          formatBytes
        ),
      },
      { label: 'Slowest answers', value: measured(mean(times), n => `${Math.round(n)} ms`) },
      {
        label: 'Active promises',
        value: measured(
          sum(m => m.economic.activeCommitments),
          String
        ),
      },
      {
        label: 'Bandwidth offered',
        value: measured(
          sum(m => m.bandwidth.declaredMbps),
          n => `${Math.round(n)} Mbps`
        ),
      },
    ];
  });

  readonly togetherMeasured = computed(() => this.together().filter(m => m.value !== null));
  readonly togetherUnmeasured = computed(() => stillUnmeasured(this.together()));

  readonly canRank = computed(() => this.allMetrics().length >= ENOUGH_TO_RANK);

  /** The stewards in the chosen order; those nobody measured on it come last. */
  readonly stewards = computed<StewardCard[]>(() => {
    const best: Record<SortBy, (m: CustodianMetrics) => number> = {
      uptime: m => m.health.uptimePercent,
      speed: m => (m.health.responseTimeP95Ms > 0 ? 1 / m.health.responseTimeP95Ms : 0),
      reputation: m => m.reputation.reputationScore,
    };
    const score = best[this.sortBy()];
    return [...this.allMetrics()].sort((a, b) => score(b) - score(a)).map(asCard);
  });

  private refreshInterval: ReturnType<typeof setInterval> | null = null;

  ngOnInit(): void {
    void this.loadData();
    this.refreshInterval = setInterval(() => void this.loadData(), REFRESH_MS);
  }

  ngOnDestroy(): void {
    if (this.refreshInterval) clearInterval(this.refreshInterval);
  }

  /** Read again everything on the page. */
  refreshData(): void {
    void this.loadData();
    this.signalsCard()?.load();
    this.households()?.load();
  }

  /** Read again only what the stewards report. */
  async loadData(): Promise<void> {
    this.refreshing.set(true);
    // One that fails says nothing about the other.
    const [metrics, alerts] = await Promise.allSettled([
      this.shefa.getAllMetrics(),
      this.shefa.getAlerts(),
    ]);
    if (metrics.status === 'fulfilled') {
      this.allMetrics.set(metrics.value);
      this.metricsState.set('loaded');
      this.updatedAt.set(new Date());
    } else if (this.metricsState() !== 'loaded') {
      this.metricsState.set('could-not-load');
    }
    if (alerts.status === 'fulfilled') {
      this.alerts.set(alerts.value);
      this.alertsState.set('loaded');
    } else if (this.alertsState() !== 'loaded') {
      this.alertsState.set('could-not-load');
    }
    this.refreshing.set(false);
  }

  setActiveTab(tab: Tab): void {
    this.activeTab.set(tab);
  }

  onSortByChange(event: Event): void {
    this.sortBy.set((event.target as HTMLSelectElement).value as SortBy);
  }

  /** The node writes the steward's key into its message. A person reads "This steward". */
  alertWords({ message, custodianId }: CustodianAlert): string {
    return message.replace(`Custodian ${custodianId}`, 'This steward');
  }
}

function asCard({
  custodianId,
  health,
  storage,
  bandwidth,
  computation,
  reputation,
}: CustodianMetrics): StewardCard {
  const measures: Measure[] = [
    { label: 'Time reachable', value: measured(health.uptimePercent, percent) },
    {
      label: 'Slowest answers',
      value: measured(health.responseTimeP95Ms, n => `${Math.round(n)} ms`),
    },
    {
      label: 'Bandwidth offered',
      value: measured(bandwidth.declaredMbps, n => `${Math.round(n)} Mbps`),
    },
    { label: 'Processor in use', value: measured(computation.cpuUsagePercent, percent) },
    { label: 'Memory in use', value: measured(computation.memoryUsagePercent, percent) },
    {
      label: 'Reputation',
      value: measured(reputation.reputationScore, n => `${Math.round(n)} of 100`),
    },
  ];
  return {
    id: custodianId,
    answering: health.availability,
    room:
      storage.totalCapacityBytes > 0
        ? {
            amount: `${formatBytes(storage.usedBytes)} kept, ${formatBytes(storage.freeBytes)} free`,
            percent: storage.utilizationPercent,
          }
        : null,
    measured: measures.filter(m => m.value !== null),
    unmeasured: stillUnmeasured(measures),
  };
}
