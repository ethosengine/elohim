/**
 * Network Health Tab Component
 *
 * How many peers answer, from GET /api/v1/network/posture, and which households
 * they belong to, built from:
 *   - GET /api/v1/collectives (the households and their names)
 *   - GET /api/v1/households/{id}/devices  (the devices each one registered)
 *   - GET /api/v1/commitments?state=active (what their devices promised to keep)
 */

import { DatePipe } from '@angular/common';
import { HttpClient } from '@angular/common/http';
import {
  ChangeDetectionStrategy,
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  DestroyRef,
  inject,
  OnInit,
  signal,
} from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';

import { catchError, map, switchMap } from 'rxjs/operators';

import { combineLatest, forkJoin, Observable, of } from 'rxjs';

import 'elohim-core/register';

import { CollectiveService } from '@app/qahal/services/collective.service';
import { AmountBarComponent } from '@app/shefa/components/shared/amount-bar.component';
import { HouseholdDevicesService } from '@app/shefa/services/household-devices.service';
import { count } from '@app/shefa/utils/plain-words';

import {
  NetworkPostureService,
  type NetworkPostureView,
} from '../../services/network-posture.service';

import type { HouseholdDevicesView } from '@app/generated/household-devices-view';
import type { CollectiveView } from '@elohim/storage-client/generated';

type Device = HouseholdDevicesView['devices'][number];

export interface HouseholdDeviceRow {
  key: string;
  /** What kind of device it is, or plain words when the record does not say. */
  kind: string;
  hostname: string;
  /** "Online", "Offline", … or "Not seen yet" for a device that only registered. */
  status: string;
  seen: boolean;
}

export interface HouseholdGroup {
  householdId: string;
  name: string;
  devices: HouseholdDeviceRow[];
  activeCommitments: number;
  /** The household's devices could not be read, so none being listed says nothing. */
  unread: boolean;
}

/** The part of an REA commitment that is counted here. */
interface ReaCommitmentSummary {
  provider: string;
  state: string;
}

const KIND: Record<string, string> = {
  'home-nuc': 'Small home server',
  'raspberry-pi': 'Raspberry Pi',
  blade: 'Server',
  desktop: 'Desktop computer',
  laptop: 'Laptop',
  mobile: 'Phone',
  'cloud-vps': 'Rented server',
  'family-node-base': 'Home server',
};

const STATUS: Record<NonNullable<Device['peer']>['status'], string> = {
  online: 'Online',
  degraded: 'Online, with trouble',
  leaving: 'Leaving',
  offline: 'Offline',
};

const isHousehold = (c: CollectiveView): boolean =>
  c.id.startsWith('household-') || c.governanceLayer === 'household';

@Component({
  selector: 'app-network-health-tab',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [DatePipe, AmountBarComponent],
  templateUrl: './network-health-tab.component.html',
  styleUrl: './network-health-tab.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class NetworkHealthTabComponent implements OnInit {
  private readonly networkPosture = inject(NetworkPostureService);
  private readonly householdDevices = inject(HouseholdDevicesService);
  private readonly collectiveService = inject(CollectiveService);
  private readonly http = inject(HttpClient);
  private readonly destroyRef = inject(DestroyRef);

  protected readonly count = count;

  readonly posture = signal<NetworkPostureView | null>(null);
  readonly loading = signal(true);

  /** Every household, or null until they are read. */
  readonly householdGroups = signal<HouseholdGroup[] | null>(null);
  readonly groupsState = signal<'loading' | 'could-not-load' | 'loaded'>('loading');

  /** The households there is something to say about. The rest share one line. */
  readonly withDevices = computed(() =>
    (this.householdGroups() ?? []).filter(h => h.devices.length > 0)
  );

  /** "15 households have no device yet." and how many could not be read. */
  readonly theRest = computed(() => {
    const rest = (this.householdGroups() ?? []).filter(h => h.devices.length === 0);
    const unread = rest.filter(h => h.unread).length;
    const none = rest.length - unread;
    const parts: string[] = [];
    if (none > 0) {
      parts.push(`${count(none, 'household')} ${none === 1 ? 'has' : 'have'} no device yet.`);
    }
    if (unread > 0) parts.push(`We couldn't load the devices of ${count(unread, 'household')}.`);
    return parts.join(' ');
  });

  ngOnInit(): void {
    this.load();
  }

  load(): void {
    this.networkPosture
      .get()
      .pipe(takeUntilDestroyed(this.destroyRef))
      .subscribe(data => {
        this.posture.set(data);
        this.loading.set(false);
      });
    this.loadHouseholds();
  }

  private loadHouseholds(): void {
    const households$ = this.collectiveService
      .listCollectives({ activeOnly: true })
      .pipe(map(collectives => collectives.filter(isHousehold)));

    combineLatest([households$, this.commitmentsByProvider()])
      .pipe(
        switchMap(([households, promised]) =>
          households.length === 0
            ? of([])
            : forkJoin(households.map(h => this.readHousehold(h, promised)))
        ),
        takeUntilDestroyed(this.destroyRef)
      )
      .subscribe({
        next: groups => {
          this.householdGroups.set(groups);
          this.groupsState.set('loaded');
        },
        error: () => {
          if (this.groupsState() !== 'loaded') this.groupsState.set('could-not-load');
        },
      });
  }

  private readHousehold(
    { id, name }: CollectiveView,
    promised: ReadonlyMap<string, number>
  ): Observable<HouseholdGroup> {
    return this.householdDevices.list(id).pipe(
      map(({ devices }) => ({
        householdId: id,
        name: name || 'A household',
        devices: devices.map(asRow),
        activeCommitments: devices.reduce(
          (sum, d) => sum + (d.peer ? (promised.get(d.peer.peerId) ?? 0) : 0),
          0
        ),
        unread: false,
      })),
      catchError(() =>
        of({
          householdId: id,
          name: name || 'A household',
          devices: [],
          activeCommitments: 0,
          unread: true,
        })
      )
    );
  }

  /**
   * How many active commitments each peer made. The node answers with a bare list;
   * older ones wrapped it in `items`. Without an answer the count is left out.
   */
  private commitmentsByProvider(): Observable<ReadonlyMap<string, number>> {
    return this.http
      .get<
        ReaCommitmentSummary[] | { items?: ReaCommitmentSummary[] }
      >('/api/v1/commitments?state=active')
      .pipe(
        map(answer => (Array.isArray(answer) ? answer : (answer.items ?? []))),
        catchError(() => of([])),
        map(list => {
          const promised = new Map<string, number>();
          for (const { provider, state } of list) {
            if (state === 'active') promised.set(provider, (promised.get(provider) ?? 0) + 1);
          }
          return promised;
        })
      );
  }

  // -------------------------------------------------------------------------
  // Template helpers
  // -------------------------------------------------------------------------

  get householdCount(): number {
    return this.householdGroups()?.length ?? 0;
  }

  /** Format storagePressure (0..1) as a percentage string */
  formatPressure(pressure: number): string {
    return `${Math.round(pressure * 100)}%`;
  }

  /** How worried to be about how full the peers are. */
  pressureTone(pressure: number): 'plain' | 'caution' | 'error' {
    if (pressure < 0.6) return 'plain';
    return pressure < 0.85 ? 'caution' : 'error';
  }
}

function asRow({ shape, peer }: Device): HouseholdDeviceRow {
  return {
    key: peer?.peerId ?? shape.nodeId,
    kind: KIND[peer?.archetypeClass ?? shape.deviceArchetypeId] ?? 'Device',
    hostname: shape.hostname,
    status: peer ? STATUS[peer.status] : 'Not seen yet',
    seen: peer?.status === 'online' || peer?.status === 'degraded',
  };
}
