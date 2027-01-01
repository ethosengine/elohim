import { Component, computed, inject } from '@angular/core';

import { Read, anyAnswered, type ReadOptions } from '../../../core/read/read';
import {
  formatBytes,
  type DoorwayStatus,
  type ResourceSummary,
  type RouteRegistryResponse,
  type StabilityStatusView,
} from '../../../models/doorway.model';
import { DoorwayAdminService } from '../../../services/doorway-admin.service';
import { FigureComponent, figureText, percentText } from '../../shared/figure.component';
import { ReadNoticeComponent } from '../../shared/read-notice.component';
import { RecordedPipe } from '../../shared/recorded.pipe';
import type { DashboardTab } from './dashboard-tab';
import { connectedText, nodeConnections, storageReading } from './doorway-readings';

/**
 * What a person needs to know first, then the machine this doorway runs on and the work it has
 * done. Every figure here is one the doorway measures: it knows how much machine there is and
 * not how much is in use, so there is nothing to draw a gauge from.
 */
@Component({
  selector: 'app-overview-tab',
  imports: [FigureComponent, ReadNoticeComponent, RecordedPipe],
  templateUrl: './overview-tab.component.html',
  styleUrl: './overview-tab.component.scss',
})
export class OverviewTabComponent implements DashboardTab {
  private readonly admin = inject(DoorwayAdminService);

  readonly orchestratorOff = this.admin.orchestratorOff;
  readonly status = new Read<DoorwayStatus>(() => this.admin.getStatus());
  readonly health = new Read<StabilityStatusView>(() => this.admin.getSelfHealing());
  readonly routes = new Read<RouteRegistryResponse>(() => this.admin.getRouteRegistry());
  readonly machine = new Read<ResourceSummary>(options => this.admin.getResources(options));

  readonly storage = computed(() => {
    const status = this.status.value();
    return status && storageReading(status.storage);
  });

  readonly nodesConnected = computed(() => {
    const health = this.health.value();
    return health && connectedText(nodeConnections(health));
  });

  /** The doorway sends a size of 0 when it could not take one, so 0 is not said. */
  readonly contentNote = computed(() => {
    const bytes = this.status.value()?.managedStorageBytes;
    return `${bytes ? `${formatBytes(bytes)} of ` : ''}copies from the network, not only lessons`;
  });

  /**
   * The share of the hours since the doorway's first record. An hour without a record counts as
   * down, and one it ran without its node connections as not fully working.
   */
  readonly uptimeNote = computed(() => {
    const percent = this.status.value()?.federation.selfUptimePercent7d ?? null;
    return percent === null
      ? ''
      : `fully working in ${figureText(percent, 1)}% of the hours since its records began, at most seven days`;
  });

  readonly lookupsNote = computed(() => {
    const cache = this.status.value()?.cache;
    const lookups = cache ? cache.hits + cache.misses : 0;
    return lookups > 0 ? `of ${figureText(lookups)} look-ups` : 'nothing has been looked up yet';
  });

  /** The answer counts every try, and tells apart only those that stalled or timed out. */
  readonly unfinishedNote = computed(() => {
    const render = this.health.value()?.render;
    if (!render || render.total === 0) return '';
    const stalled =
      render.degenerateRate > 0 ? percentText(render.degenerateRate, 1) : 'none of them';
    return `${stalled} stalled or timed out; pages that failed or came out empty are not told apart`;
  });

  protected readonly figureText = figureText;

  refresh(options?: ReadOptions): Promise<boolean> {
    return anyAnswered([
      this.status.load(options),
      this.health.load(options),
      this.routes.load(options),
      this.refreshMachine(options),
    ]);
  }

  /** The machine does not change while the page is open, so the timer does not ask again. */
  private async refreshMachine(options?: ReadOptions): Promise<boolean> {
    await this.admin.whenCapabilitiesKnown();
    if (this.orchestratorOff() || (this.machine.value() && !options?.asked)) return false;
    return this.machine.load(options);
  }
}
