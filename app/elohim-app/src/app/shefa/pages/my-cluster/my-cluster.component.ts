import {
  ChangeDetectionStrategy,
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  inject,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import 'elohim-core/register';

import { DeviceTileComponent } from '@app/elohim/components/device-tile/device-tile.component';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { AmountBarComponent } from '../../components/shared/amount-bar.component';
import { ShefaAnswerComponent } from '../../components/shared/shefa-answer.component';
import { ClusterService } from '../../services/cluster.service';
import { SHEFA_PAGE_STYLES } from '../../utils/page-styles';
import { count, formatBytes } from '../../utils/plain-words';
import { answerFor, readAgain, readForPerson } from '../../utils/signed-in-view';

import type { MyClusterView } from '@app/generated/my-cluster-view';

/** How well the whole list could be checked, in words. */
const CHECKED: Record<MyClusterView['freshness']['state'], string> = {
  live: 'Every device answered just now.',
  stale: 'Some of this is from earlier: not every device answered just now.',
  offline: 'None of your devices answered just now.',
  all_offline: 'None of your devices answered just now.',
  cached_offline_until_reconnect: 'This is what was last known. Your devices could not be reached.',
  unverifiable: 'We cannot tell yet which of your devices are on.',
};

/** The devices that keep the signed-in person's things. */
@Component({
  selector: 'app-shefa-my-cluster',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, DeviceTileComponent, AmountBarComponent, ShefaAnswerComponent],
  templateUrl: './my-cluster.component.html',
  styleUrls: ['./my-cluster.component.scss'],
  styles: [SHEFA_PAGE_STYLES],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class MyClusterComponent {
  protected readonly cluster = inject(ClusterService);
  protected readonly me = inject(SignedInPersonService);
  protected readonly formatBytes = formatBytes;

  protected readonly view = this.cluster.cluster;
  protected readonly answer = computed(() => answerFor(this.me, this.cluster, this.view()));

  /** "3 devices, 1 online": how many there are, and how many are on. */
  protected readonly summary = computed(() => {
    const devices = this.view()?.devices ?? [];
    return `${count(devices.length, 'device')}, ${devices.filter(d => d.online).length} online`;
  });

  protected readonly checked = computed(() => {
    const view = this.view();
    // A device that is off did not answer, however fresh the rest of the view is.
    if (!view || (view.freshness.state === 'live' && view.devices.some(d => !d.online))) return '';
    return CHECKED[view.freshness.state];
  });

  constructor() {
    readForPerson(
      () => this.cluster.getMyCluster(),
      () => this.view.set(null)
    );
  }

  refresh(): void {
    readAgain(() => this.cluster.getMyCluster());
  }

  usedPercent({ storageUsedBytes, storageTotalBytes }: MyClusterView['totals']): number {
    return storageTotalBytes > 0 ? (storageUsedBytes / storageTotalBytes) * 100 : 0;
  }
}
