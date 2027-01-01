/**
 * The first page of a doorway, for everyone who arrives: what a doorway is, how to come in,
 * and how this one is doing. It is the same page signed in or not; only the way in differs.
 */

import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  ElementRef,
  afterRenderEffect,
  computed,
  inject,
  viewChild,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { gatewayDomain } from '../../core/gateway-domain';
import { Read, settle } from '../../core/read/read';
import type { DoorwayHealth, DoorwayStatus } from '../../models/doorway.model';
import { AuthStateService } from '../../services/auth-state.service';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import {
  DoorwayFederationService,
  type FederationDoorwaysResponse,
} from '../../services/doorway-federation.service';
import { mainAppAddress } from '../account/account-ready';
import { DoorwayStandingComponent } from '../doorway-browser/doorway-standing.component';
import { knownDoorways } from '../doorway-browser/known-doorway';
import { figureText } from '../shared/figure.component';
import { ReadNoticeComponent } from '../shared/read-notice.component';
import { doorwayCondition } from './doorway-condition';

/** The rest are on the page of doorways. */
const DOORWAYS_SHOWN = 4;

@Component({
  selector: 'app-doorway-landing',
  imports: [DoorwayStandingComponent, ReadNoticeComponent, RouterLink],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './doorway-landing.component.html',
  styleUrl: './doorway-landing.component.css',
})
export class DoorwayLandingComponent {
  private readonly admin = inject(DoorwayAdminService);
  private readonly federation = inject(DoorwayFederationService);
  protected readonly authState = inject(AuthStateService);

  protected readonly figureText = figureText;

  readonly health = new Read<DoorwayHealth>(() => this.admin.getHealth());
  readonly status = new Read<DoorwayStatus>(() => this.admin.getStatus());
  readonly list = new Read<FederationDoorwaysResponse>(() =>
    settle(() => this.federation.loadDoorways())
  );
  private readonly reads = [this.health, this.status, this.list];

  readonly mainApp = computed(() => mainAppAddress(this.authState.account()?.identifier));

  /** The address accounts here end in. */
  readonly address = gatewayDomain(globalThis.location.host);

  /** Nothing answered, now or before. One missing part is said where that part belongs. */
  readonly unreachable = computed(() =>
    this.reads.every(read => read.state().kind === 'failed' && read.reading() === null)
  );
  readonly busy = computed(() => this.reads.some(read => read.busy()));

  /** Null until both answers are in, so that it does not say one thing and then another. */
  readonly condition = computed(() =>
    [this.health, this.status].some(read => read.state().kind === 'loading')
      ? null
      : doorwayCondition(this.health.value(), this.status.value())
  );

  /** False only when the doorway said that it takes no new accounts. */
  readonly takesAccounts = computed(() => this.health.value()?.registrationOpen !== false);

  readonly others = computed(() => {
    const list = this.list.value();
    if (!list) return [];
    return knownDoorways(list, this.status.state()).filter(d => d.standing !== 'here');
  });
  readonly othersShown = computed(() => this.others().slice(0, DOORWAYS_SHOWN));

  private readonly left = viewChild<ElementRef<HTMLElement>>('left');

  constructor() {
    this.load();
    // The menu they signed out from is gone, so the words take the focus.
    afterRenderEffect(() => this.left()?.nativeElement.focus());
    inject(DestroyRef).onDestroy(() => this.authState.justLeft.set(false));
  }

  load(asked = false): void {
    for (const read of this.reads) void read.load({ asked });
  }
}
