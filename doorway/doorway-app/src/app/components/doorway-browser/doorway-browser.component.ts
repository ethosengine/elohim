/**
 * The doorways this one knows, for a person choosing where to sign in, or where to have
 * an account (`?for=register`).
 *
 * What brought them is in the address, read by the same checks as on the sign-in
 * page. A card leads to that doorway's own page, with the name to fill in. The page
 * to go back to is a page of this doorway, so only this one's sign-in gets it.
 *
 * An app's request is for this doorway alone: the app takes the answer back to the
 * doorway it asked. So while an app waits, the other cards lead nowhere and the page
 * says to choose in the app, which starts a request of its own.
 */

import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, RouterLink } from '@angular/router';

import { gatewayDomain } from '../../core/gateway-domain';
import { Read, settle } from '../../core/read/read';
import type { DoorwayStatus } from '../../models/doorway.model';
import { AuthStateService } from '../../services/auth-state.service';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import {
  DoorwayFederationService,
  doorwayGateway,
  type FederationDoorwaysResponse,
} from '../../services/doorway-federation.service';
import { ReadNoticeComponent } from '../shared/read-notice.component';
import {
  TO_REGISTER,
  appName,
  portalRequestParams,
  readPortalRequest,
} from '../login/portal-request';
import { DoorwayStandingComponent } from './doorway-standing.component';
import { knownDoorways, type KnownDoorway } from './known-doorway';

/** Fewer cards than this are quicker to read than to search. */
const WORTH_SEARCHING = 5;

@Component({
  selector: 'app-doorway-browser',
  imports: [DoorwayStandingComponent, FormsModule, ReadNoticeComponent, RouterLink],
  changeDetection: ChangeDetectionStrategy.OnPush,
  templateUrl: './doorway-browser.component.html',
  styleUrls: ['./doorway-browser.component.css', '../shared/field-marks.css'],
})
export class DoorwayBrowserComponent {
  private readonly federation = inject(DoorwayFederationService);
  private readonly admin = inject(DoorwayAdminService);
  private readonly authState = inject(AuthStateService);

  private readonly params = inject(ActivatedRoute).snapshot.queryParams;
  /** What brought this person here to choose a doorway. */
  private readonly request = readPortalRequest(this.params);
  /** They have no account yet and want one. */
  readonly creating = this.params['for'] === TO_REGISTER.for;
  /** What a card does, and the page of a doorway that does it. */
  readonly act = this.creating ? 'Create an account' : 'Sign in';
  readonly page = this.creating ? 'register' : 'login';
  /** The app that is waiting, or null when none is. */
  readonly waitingApp = this.request.app && (appName(this.request.app) ?? 'the app');
  /** All of it, for this doorway's own page. */
  readonly pageParams = portalRequestParams(this.request);
  /** The person came to do one thing, whether or not someone is signed in here. */
  private readonly awaited =
    this.creating || this.request.app !== null || this.request.returnUrl !== null;

  readonly list = new Read<FederationDoorwaysResponse>(() =>
    settle(() => this.federation.loadDoorways())
  );
  /** Holds what this doorway found when it asked the others. */
  private readonly status = new Read<DoorwayStatus>(() => this.admin.getStatus());

  /** Its findings arrived. Without them nobody knows whether it asked. */
  readonly askedOthers = computed(() => this.status.state().kind === 'ok');

  readonly search = signal('');
  readonly region = signal('');

  readonly doorways = computed(() => {
    const list = this.list.value();
    return list ? knownDoorways(list, this.status.state()) : [];
  });

  readonly regions = computed(() =>
    [...new Set(this.doorways().flatMap(d => d.region ?? []))].sort((a, b) => a.localeCompare(b))
  );

  readonly shown = computed(() => {
    const search = this.search().trim().toLowerCase();
    const region = this.region();
    return this.doorways().filter(
      d =>
        (!region || d.region === region) &&
        `${d.name} ${d.listed.url} ${d.region ?? ''}`.toLowerCase().includes(search)
    );
  });

  readonly searchable = computed(() => this.doorways().length >= WORTH_SEARCHING);

  /** Already signed in at this doorway, and nothing is waiting for an answer. */
  readonly signedIn = computed(() => !this.awaited && this.authState.isAuthenticated());
  readonly deciding = computed(() => !this.awaited && this.authState.isLoading());

  readonly hereName = computed(
    () =>
      this.doorways().find(d => d.standing === 'here')?.name ??
      gatewayDomain(globalThis.location.host)
  );

  constructor() {
    void this.list.load();
    void this.status.load();
  }

  /** Where a card for another doorway leads. Never carries `returnUrl`: that page is here. */
  pageAddress({ listed }: KnownDoorway): string {
    const { loginHint } = this.request;
    const page = `${doorwayGateway(listed)}/threshold/${this.page}`;
    return loginHint ? `${page}?${new URLSearchParams({ login_hint: loginHint })}` : page;
  }
}
