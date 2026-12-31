import { NgTemplateOutlet } from '@angular/common';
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

import { CommitmentBarComponent } from '@app/elohim/components/commitment-bar/commitment-bar.component';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { ShefaAnswerComponent } from '../../components/shared/shefa-answer.component';
import { HouseholdNamesService } from '../../services/household-names.service';
import { ReciprocityService } from '../../services/reciprocity.service';
import { SHEFA_PAGE_STYLES } from '../../utils/page-styles';
import { formatBytes } from '../../utils/plain-words';
import { answerFor, readAgain, readForPerson } from '../../utils/signed-in-view';

import type { ReciprocityRow } from '@app/generated/reciprocity-view';

const kept = (rows: readonly ReciprocityRow[]): number =>
  rows.reduce((sum, row) => sum + row.deliveredBytes, 0);

/** What this person and other households promised to keep for each other, and what is kept. */
@Component({
  selector: 'app-shefa-reciprocity-ledger',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [NgTemplateOutlet, RouterLink, CommitmentBarComponent, ShefaAnswerComponent],
  template: `
    <section data-testid="reciprocity-page">
      <elohim-page-header>
        <h1 slot="heading">Reciprocity</h1>
        <p slot="purpose">
          What you and other households promised to keep for each other, and what is kept.
        </p>
        @if (view()) {
          <button slot="actions" type="button" [disabled]="recip.loading()" (click)="refresh()">
            <elohim-icon name="refresh"></elohim-icon>
            {{ recip.loading() ? 'Refreshing' : 'Refresh' }}
          </button>
        }
      </elohim-page-header>

      @if (answer(); as why) {
        <app-shefa-answer
          subject="what is kept for you"
          signedOutWords="Households keep copies of each other's things. Here you see who keeps yours, and whose you keep."
          [attr.data-testid]="why === 'loading' ? 'reciprocity-loading' : 'reciprocity-error'"
          [answer]="why"
          (retry)="refresh()"
        ></app-shefa-answer>
      } @else {
        @if (view(); as v) {
          @if (recip.failure()) {
            <elohim-state-panel compact state="could-not-load" (retry)="refresh()">
              <p slot="heading">We couldn't refresh this. You are looking at the last answer.</p>
            </elohim-state-panel>
          }

          @if (balance(); as words) {
            <p class="balance" data-testid="reciprocity-net">{{ words }}</p>
          }

          <elohim-page-header variant="section">
            <h2 slot="heading">Kept for you</h2>
          </elohim-page-header>
          @if (v.inflow.length === 0) {
            <elohim-state-panel compact state="empty" data-testid="reciprocity-inflow-empty">
              <p slot="heading">No other household has promised to keep your things yet.</p>
              <a slot="action" routerLink="/shefa/peers">See your peer households</a>
            </elohim-state-panel>
          } @else {
            <ul class="rows">
              @for (row of v.inflow; track row.counterpartyHouseholdId) {
                <li data-testid="reciprocity-inflow-row">
                  <ng-container *ngTemplateOutlet="entry; context: { $implicit: row }" />
                </li>
              }
            </ul>
          }

          <elohim-page-header variant="section" class="next">
            <h2 slot="heading">Kept by you for others</h2>
          </elohim-page-header>
          @if (v.outflow.length === 0) {
            <elohim-state-panel compact state="empty" data-testid="reciprocity-outflow-empty">
              <p slot="heading">
                You have not promised to keep anything for another household yet.
              </p>
            </elohim-state-panel>
          } @else {
            <ul class="rows">
              @for (row of v.outflow; track row.counterpartyHouseholdId) {
                <li data-testid="reciprocity-outflow-row">
                  <ng-container *ngTemplateOutlet="entry; context: { $implicit: row }" />
                </li>
              }
            </ul>
          }

          <p class="room" data-testid="reciprocity-capacity">
            @if (v.capacityAvailableBytes > 0) {
              You have {{ formatBytes(v.capacityAvailableBytes) }} free to offer.
            } @else {
              How much room you have left to offer has not been measured yet.
            }
          </p>
        }
      }
    </section>

    <ng-template #entry let-row>
      <strong
        data-testid="reciprocity-counterparty"
        [attr.data-household-id]="row.counterpartyHouseholdId"
      >
        {{ names.nameOf(row.counterpartyHouseholdId, row.displayName) }}
      </strong>
      <span class="amounts">
        <!-- The node fills in 0 until it has added the amounts up. -->
        @if (row.committedBytes === 0 && row.deliveredBytes === 0) {
          <span data-testid="reciprocity-committed" data-bytes="0">Amounts not measured yet</span>
          <span data-testid="reciprocity-delivered" data-bytes="0"></span>
        } @else {
          <span data-testid="reciprocity-delivered" [attr.data-bytes]="row.deliveredBytes">
            {{ formatBytes(row.deliveredBytes) }} kept
          </span>
          of
          <span data-testid="reciprocity-committed" [attr.data-bytes]="row.committedBytes">
            {{ formatBytes(row.committedBytes) }} promised
          </span>
        }
      </span>
      @if (row.committedBytes > 0) {
        <app-commitment-bar
          [committedBytes]="row.committedBytes"
          [deliveredBytes]="row.deliveredBytes"
        ></app-commitment-bar>
      }
    </ng-template>
  `,
  styles: [
    SHEFA_PAGE_STYLES,
    `
      .balance {
        margin: 0 0 var(--el-space-lg);
        color: var(--el-text-strong);
        font-size: 1.125rem;
      }

      .next {
        margin-block-start: var(--el-space-lg);
      }

      .rows {
        margin: 0;
        padding: 0;
        border: 1px solid var(--el-border);
        border-radius: var(--el-radius-md);
        background: var(--el-surface);
        list-style: none;
      }

      .rows li {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(min(100%, 14rem), 1fr));
        gap: var(--el-space-2xs) var(--el-space-md);
        align-items: center;
        padding: var(--el-space-sm) var(--el-space-md);
        color: var(--el-text);
      }

      .rows li + li {
        border-block-start: 1px solid var(--el-border);
      }

      strong {
        color: var(--el-text-strong);
        font-weight: 600;
        overflow-wrap: anywhere;
      }

      .amounts {
        font-variant-numeric: tabular-nums;
      }

      .room {
        margin: var(--el-space-lg) 0 0;
        color: var(--el-text);
      }
    `,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ReciprocityLedgerComponent {
  protected readonly recip = inject(ReciprocityService);
  protected readonly names = inject(HouseholdNamesService);
  protected readonly me = inject(SignedInPersonService);
  protected readonly formatBytes = formatBytes;

  protected readonly view = this.recip.reciprocity;
  protected readonly answer = computed(() => answerFor(this.me, this.recip, this.view()));

  /**
   * Who keeps more for whom. Added up from the rows on this page: the node's own
   * net is 0 until it has done the sum.
   */
  protected readonly balance = computed(() => {
    const view = this.view();
    if (!view) return null;
    const forMe = kept(view.inflow);
    const byMe = kept(view.outflow);
    if (forMe + byMe === 0) return null;
    if (forMe === byMe) return 'You and others keep the same amount for each other.';
    return forMe > byMe
      ? `Others keep ${formatBytes(forMe - byMe)} more for you than you keep for them.`
      : `You keep ${formatBytes(byMe - forMe)} more for others than they keep for you.`;
  });

  constructor() {
    readForPerson(
      () => this.recip.getReciprocity(),
      () => this.view.set(null)
    );
    effect(() => {
      const view = this.view();
      if (view) this.names.lookUpFor([...view.inflow, ...view.outflow]);
    });
  }

  refresh(): void {
    readAgain(() => this.recip.getReciprocity());
  }
}
