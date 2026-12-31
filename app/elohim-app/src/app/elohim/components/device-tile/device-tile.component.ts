import {
  ChangeDetectionStrategy,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  Input,
  signal,
} from '@angular/core';

import 'elohim-core/register';

import { AmountBarComponent } from '@app/shefa/components/shared/amount-bar.component';
import { ago, count, formatBytes } from '@app/shefa/utils/plain-words';

import type { MyClusterView } from '@app/generated/my-cluster-view';

/**
 * Device row consumed by the tile. After the HubComputeAggregateView landing
 * (92cad4734) `compute` is a first-class field on `MyClusterView['devices'][number]`
 * — the canonical `ComputeTriptych` (number-typed bytes). The
 * GraphQL adapter (`topology-graphql.adapter.ts`) converts gql string-typed
 * bytes to numbers before populating it, so this consumer doesn't see the
 * `ComputeTriptychGql` shape.
 */
export type DeviceSummary = MyClusterView['devices'][number];
export type DeviceArchetype = MyClusterView['devices'][number]['archetype'];

const KIND: Partial<Record<DeviceArchetype, { label: string; icon: string }>> = {
  node: { label: 'Home server', icon: 'dns' },
  desktop: { label: 'Laptop', icon: 'devices' },
  mobile: { label: 'Phone', icon: 'smartphone' },
  steward: { label: 'Shared steward device', icon: 'stewardship' },
};

/** A newer node may name a kind this page does not know. The device is still there. */
const ANOTHER_KIND = { label: 'Device', icon: 'devices' };

let made = 0;

/** One device: what it is, whether it is on, and how its room is used. */
@Component({
  selector: 'app-device-tile',
  standalone: true,
  imports: [AmountBarComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <article
      class="tile"
      [class.online]="device.online"
      [class.offline]="!device.online"
      data-testid="device-tile"
    >
      <h3>
        <elohim-icon [attr.name]="kind(device.archetype).icon"></elohim-icon>
        <span data-testid="device-tile-archetype-label">
          {{ kind(device.archetype).label }}
          @if (device.displayName) {
            <span class="called">{{ device.displayName }}</span>
          }
        </span>
      </h3>

      <p class="status" data-testid="device-tile-status">
        <span class="dot" data-testid="device-tile-dot" aria-hidden="true"></span>
        {{ status() }}
      </p>

      @if (device.hostingCount != null) {
        <p data-testid="device-tile-hosting">
          Keeps {{ count(device.hostingCount, 'piece') }} of content
        </p>
      }

      @if (device.storageTotalBytes) {
        <app-amount-bar
          label="Room"
          [amount]="
            formatBytes(device.storageUsedBytes) +
            ' of ' +
            formatBytes(device.storageTotalBytes) +
            ' used'
          "
          [percent]="((device.storageUsedBytes ?? 0) / device.storageTotalBytes) * 100"
        ></app-amount-bar>
      }

      @if (device.compute; as room) {
        <section class="compute-triptych" aria-label="How its room is used">
          <dl>
            <div>
              <dt>Free</dt>
              <dd data-testid="compute-free-bytes">{{ cell(room.free) }}</dd>
            </div>
            <div>
              <dt>Used</dt>
              <dd data-testid="compute-used-bytes">{{ cell(room.used) }}</dd>
            </div>
            <div>
              <dt>Promised to others</dt>
              <dd data-testid="compute-stewarded-bytes">{{ cell(room.stewarded) }}</dd>
            </div>
          </dl>
          @if (room.free === null || room.used === null || room.stewarded === null) {
            <p class="unmeasured">A dash means it has not been measured yet.</p>
          }
        </section>
      }

      <button
        type="button"
        class="more"
        data-testid="device-tile-details-toggle"
        [attr.aria-expanded]="expanded()"
        [attr.aria-controls]="expanded() ? detailsId : null"
        (click)="toggle()"
      >
        {{ expanded() ? 'Hide details' : 'Details' }}
      </button>

      @if (expanded()) {
        <dl class="details" data-testid="device-tile-detail-panel" [id]="detailsId">
          <dt>Last answer</dt>
          <dd data-testid="device-tile-detail-freshness">{{ lastAnswer() }}</dd>
          @if (device.hostingCount != null) {
            <dt>Keeps</dt>
            <dd data-testid="device-tile-detail-hosting">
              {{ count(device.hostingCount, 'piece') }}
            </dd>
          }
          @if (device.projectingCount != null) {
            <dt>Shows to visitors</dt>
            <dd data-testid="device-tile-detail-projecting">
              {{ count(device.projectingCount, 'piece') }}
            </dd>
          }
          <dt>Address on the network</dt>
          <dd class="address" data-testid="device-tile-detail-peer-id">{{ device.peerId }}</dd>
        </dl>
      }
    </article>
  `,
  styleUrls: ['./device-tile.component.scss'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DeviceTileComponent {
  @Input({ required: true }) device!: DeviceSummary;

  protected readonly formatBytes = formatBytes;
  protected readonly count = count;
  protected readonly expanded = signal(false);
  protected readonly detailsId = `device-details-${made++}`;

  toggle(): void {
    this.expanded.update(v => !v);
  }

  kind(a: DeviceArchetype): { label: string; icon: string } {
    return KIND[a] ?? ANOTHER_KIND;
  }

  /** Whether it is on. "We cannot tell" is not the same as off. */
  status(): string {
    if (this.device.online) return 'Online';
    const { state, staleSinceMs } = this.device.freshness;
    if (state === 'unverifiable') return 'We cannot tell if it is on';
    return staleSinceMs === undefined
      ? 'Asleep or switched off'
      : `Asleep or switched off, last seen ${ago(staleSinceMs)}`;
  }

  lastAnswer(): string {
    const { state, staleSinceMs } = this.device.freshness;
    if (staleSinceMs !== undefined) return ago(staleSinceMs);
    return state === 'live' ? 'just now' : 'not recorded';
  }

  /** A dash stands for a size nobody measured; the tile explains it once. */
  cell(value: number | null): string {
    return value === null ? '—' : formatBytes(value);
  }
}
