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

import { ResourceSummary } from '../../models/doorway.model';
import { DoorwayAdminService } from '../../services/doorway-admin.service';

import {
  NOT_READ,
  type Problem,
  type Reading,
  connectedText,
  nextReading,
} from './doorway-readings';

import type { StabilityStatusView } from '../../../generated/stability-status-view';

const NOT_MEASURED = 'Not measured';

const PROBLEM_WORDS: Record<Problem, string> = {
  refused: 'Only the people who run this doorway may see this. Asking again will not help.',
  off: 'This doorway has no orchestrator set up, so it does not send this.',
  failed: "We couldn't load this one.",
};

/**
 * How the doorway is doing. Read again every 30 seconds. Every figure is one the doorway
 * measures: its lists of machines and of people who keep copies are filled by nothing, so they
 * are not read.
 */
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
  `,
})
export class DoorwayDashboardComponent implements OnInit, OnDestroy {
  private readonly adminService = inject(DoorwayAdminService);
  private readonly locale = inject(LOCALE_ID);

  readonly health = signal<Reading<StabilityStatusView>>(NOT_READ);
  readonly machine = signal<Reading<ResourceSummary>>(NOT_READ);
  readonly loading = signal(true);

  readonly hasFigures = computed(() => !!this.health().value || !!this.machine().value);
  /** Both were refused: asking again would change nothing. */
  readonly refused = computed(
    () => this.health().problem === 'refused' && this.machine().problem === 'refused'
  );

  /** When a read last went well. A card whose own read did not says how old its figures are. */
  readonly readAt = computed(() => {
    const good = [this.health(), this.machine()].find(reading => !reading.problem);
    return good?.readAt ?? null;
  });

  readonly connected = computed(() => {
    const health = this.health().value;
    return health && connectedText(health.peers);
  });

  private refreshInterval: ReturnType<typeof setInterval> | null = null;

  ngOnInit(): void {
    void this.refresh();
    this.refreshInterval = setInterval(() => {
      void this.refresh();
    }, 30000);
  }

  ngOnDestroy(): void {
    if (this.refreshInterval) clearInterval(this.refreshInterval);
  }

  async refresh(): Promise<void> {
    this.loading.set(true);
    const [health, machine] = await Promise.allSettled([
      firstValueFrom(this.adminService.getSelfHealing()),
      firstValueFrom(this.adminService.getResources()),
    ]);
    this.health.update(before => nextReading(before, health));
    this.machine.update(before => nextReading(before, machine));
    this.loading.set(false);
  }

  /** What a card says about its own read, or null when that went well. */
  problemText({ value, readAt, problem }: Reading<unknown>): string | null {
    if (!problem) return null;
    return value && readAt
      ? `We couldn't refresh this. It is from ${formatDate(readAt, 'shortTime', this.locale)}.`
      : PROBLEM_WORDS[problem];
  }

  /** The doorway sends 0 for a machine it could not look at. */
  measured(value: number, unit: string): string {
    return value > 0 ? `${this.formatNumber(value)} ${unit}` : NOT_MEASURED;
  }

  /** Worked out from the two counts: the rate that is sent beside them is 0 before any look-up. */
  formatShare(yes: number, no: number): string {
    return yes + no > 0 ? `${((yes / (yes + no)) * 100).toFixed(1)}%` : NOT_MEASURED;
  }

  formatNumber(value: number): string {
    return value.toLocaleString();
  }
}
