import {
  ChangeDetectionStrategy,
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  effect,
  inject,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import 'elohim-core/register';

import { PeerHouseholdCardComponent } from '@app/elohim/components/peer-household-card/peer-household-card.component';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { ShefaAnswerComponent } from '../../components/shared/shefa-answer.component';
import { HouseholdNamesService } from '../../services/household-names.service';
import { PeerTopologyService } from '../../services/peer-topology.service';
import { SHEFA_PAGE_STYLES } from '../../utils/page-styles';
import { count } from '../../utils/plain-words';
import { answerFor, readAgain, readForPerson } from '../../utils/signed-in-view';

/** The households that keep copies for the signed-in person, and the other way round. */
@Component({
  selector: 'app-shefa-peer-topology',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, PeerHouseholdCardComponent, ShefaAnswerComponent],
  template: `
    <section data-testid="peer-topology-page">
      <elohim-page-header>
        <h1 slot="heading">Peer households</h1>
        <p slot="purpose">
          Households that keep copies of your things, and whose things you keep in return.
        </p>
        @if (view()) {
          <button slot="actions" type="button" [disabled]="topology.loading()" (click)="refresh()">
            <elohim-icon name="refresh"></elohim-icon>
            {{ topology.loading() ? 'Refreshing' : 'Refresh' }}
          </button>
        }
      </elohim-page-header>

      @if (answer(); as why) {
        <app-shefa-answer
          subject="your peer households"
          signedOutWords="When two households keep copies for each other, neither loses its things if one house floods."
          [attr.data-testid]="why === 'loading' ? 'peer-topology-loading' : 'peer-topology-error'"
          [answer]="why"
          (retry)="refresh()"
        ></app-shefa-answer>
      } @else {
        @if (view(); as v) {
          @if (topology.failure()) {
            <elohim-state-panel compact state="could-not-load" (retry)="refresh()">
              <p slot="heading">We couldn't refresh this. You are looking at the last answer.</p>
            </elohim-state-panel>
          }

          @for (cliff of v.resilienceCliffs; track cliff.householdId) {
            <div class="cliff" data-testid="peer-topology-cliff">
              <elohim-icon name="warning"></elohim-icon>
              <p>
                <strong>
                  {{ names.nameOf(cliff.householdId) }} holds the only known copy of
                  {{ count(cliff.soleReplicaCidCount, 'thing') }} you made.
                </strong>
                If that household goes away, so
                {{ cliff.soleReplicaCidCount === 1 ? 'does it' : 'do they' }}. Ask another household
                to keep a copy too.
              </p>
            </div>
          }

          @if (v.edges.length === 0) {
            <elohim-state-panel state="empty" data-testid="peer-topology-summary">
              <h2 slot="heading">No peer households yet</h2>
              <p>No other household keeps copies for you, and you keep none for others.</p>
              <a slot="action" routerLink="/community">Find people to share with</a>
            </elohim-state-panel>
          } @else {
            <p class="summary" data-testid="peer-topology-summary">
              {{ count(v.edges.length, 'peer household') }}, {{ v.reciprocationCount }} sharing with
              you.
            </p>
            <elohim-card-grid surface role="list" style="--elohim-card-grid-min: 18rem">
              @for (edge of v.edges; track edge.householdId) {
                <app-peer-household-card
                  role="listitem"
                  [edge]="edge"
                  [name]="names.nameOf(edge.householdId, edge.displayName)"
                ></app-peer-household-card>
              }
            </elohim-card-grid>
          }
        }
      }
    </section>
  `,
  styles: [
    SHEFA_PAGE_STYLES,
    `
      .summary {
        margin: 0 0 var(--el-space-md);
        color: var(--el-text);
      }

      .cliff {
        display: flex;
        gap: var(--el-space-sm);
        margin-block-end: var(--el-space-md);
        padding: var(--el-space-sm) var(--el-space-md);
        border: 1px solid var(--el-caution-line);
        border-radius: var(--el-radius-md);
        background: var(--el-caution-soft);
        color: var(--el-text);
      }

      .cliff p {
        margin: 0;
      }

      .cliff strong {
        display: block;
        color: var(--el-text-strong);
        font-weight: 600;
      }

      .cliff elohim-icon {
        flex: none;
      }
    `,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PeerTopologyComponent {
  protected readonly topology = inject(PeerTopologyService);
  protected readonly names = inject(HouseholdNamesService);
  protected readonly me = inject(SignedInPersonService);
  protected readonly count = count;

  protected readonly view = this.topology.topology;
  protected readonly answer = computed(() => answerFor(this.me, this.topology, this.view()));

  constructor() {
    readForPerson(
      () => this.topology.getMyPeerTopology(),
      () => this.view.set(null)
    );
    effect(() => {
      const view = this.view();
      if (view) this.names.lookUpFor([...view.edges, ...view.resilienceCliffs]);
    });
  }

  refresh(): void {
    readAgain(() => this.topology.getMyPeerTopology());
  }
}
