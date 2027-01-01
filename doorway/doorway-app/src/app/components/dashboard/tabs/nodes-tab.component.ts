import { Component, computed, inject } from '@angular/core';

import { Read, anyAnswered, type ReadOptions } from '../../../core/read/read';
import type {
  NodeDetails,
  P2PStatusView,
  StabilityStatusView,
} from '../../../models/doorway.model';
import { DoorwayAdminService } from '../../../services/doorway-admin.service';
import { FigureComponent } from '../../shared/figure.component';
import { ReadNoticeComponent } from '../../shared/read-notice.component';
import type { DashboardTab } from './dashboard-tab';
import { differingRecords, nodeConnections } from './doorway-readings';

/**
 * What this doorway is connected to, from the connections it and its storage node keep. Its
 * orchestrator's own list is not that: it holds the doorway alone, marked online at start-up and
 * never looked at again, so it stays under Technical details.
 */
@Component({
  selector: 'app-nodes-tab',
  imports: [FigureComponent, ReadNoticeComponent],
  templateUrl: './nodes-tab.component.html',
  styleUrl: './nodes-tab.component.scss',
})
export class NodesTabComponent implements DashboardTab {
  private readonly admin = inject(DoorwayAdminService);

  readonly orchestratorOff = this.admin.orchestratorOff;
  readonly health = new Read<StabilityStatusView>(() => this.admin.getSelfHealing());
  readonly storageNode = new Read<P2PStatusView>(() => this.admin.getStorageNode());
  readonly machines = new Read<NodeDetails[]>(async options => {
    const result = await this.admin.getNodes(options);
    return result.kind === 'ok' ? { kind: 'ok', value: result.value.nodes } : result;
  });

  readonly connections = computed(() => {
    const health = this.health.value();
    return health ? nodeConnections(health) : [];
  });
  readonly differing = computed(() =>
    differingRecords(this.storageNode.value()?.projectionReconcile)
  );

  refresh(options?: ReadOptions): Promise<boolean> {
    return anyAnswered([
      this.health.load(options),
      this.storageNode.load(options),
      this.refreshMachines(options),
    ]);
  }

  private async refreshMachines(options?: ReadOptions): Promise<boolean> {
    await this.admin.whenCapabilitiesKnown();
    return !this.orchestratorOff() && this.machines.load(options);
  }
}
