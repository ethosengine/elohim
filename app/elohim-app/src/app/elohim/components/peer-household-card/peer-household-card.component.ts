import {
  ChangeDetectionStrategy,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  Input,
  signal,
} from '@angular/core';

import 'elohim-core/register';

import { ago, count } from '@app/shefa/utils/plain-words';

import type { PeerHouseholdEdge } from '@app/generated/peer-household-edge';

let made = 0;

/** One household this person shares with: what each keeps for the other. */
@Component({
  selector: 'app-peer-household-card',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <article class="peer-card" [class.dark]="!edge.online" data-testid="peer-household-card">
      <h2>
        <elohim-icon name="household"></elohim-icon>
        <span>{{ name }}</span>
      </h2>
      <p class="status" data-testid="peer-card-status">
        <span class="dot" aria-hidden="true"></span>
        {{ status() }}
      </p>

      <dl>
        <dt>Keeps for you</dt>
        <dd data-testid="peer-detail-hosted-by-them">
          {{ kept(edge.myCidsHostedByThem) }}
        </dd>
        <dt>You keep for them</dt>
        <dd data-testid="peer-detail-hosted-by-me">
          {{ kept(edge.theirCidsHostedByMe) }}
        </dd>
      </dl>

      @if (balance(); as words) {
        <p data-testid="peer-card-net-diff">{{ words }}</p>
      }
      @if (edge.isCriticalForMe) {
        <p class="matters" data-testid="peer-card-critical-for-me">
          <elohim-icon name="warning"></elohim-icon>
          <span>Holds the only other copy of something of yours.</span>
        </p>
      }
      @if (edge.iAmCriticalForThem) {
        <p class="matters" data-testid="peer-card-critical-for-them">
          <elohim-icon name="care"></elohim-icon>
          <span>You hold the only other copy of something of theirs.</span>
        </p>
      }

      <button
        type="button"
        class="more"
        data-testid="peer-household-expand"
        [attr.aria-expanded]="expanded()"
        [attr.aria-controls]="expanded() ? detailsId : null"
        (click)="toggle()"
      >
        {{ expanded() ? 'Hide details' : 'Details' }}
      </button>
      @if (expanded()) {
        <dl data-testid="peer-household-detail-panel" [id]="detailsId">
          <dt>Last in step with you</dt>
          <dd data-testid="peer-detail-last-sync">{{ lastSync() }}</dd>
          <dt>Holds your only other copy</dt>
          <dd data-testid="peer-detail-critical-for-me">{{ yesNo(edge.isCriticalForMe) }}</dd>
          <dt>You hold their only other copy</dt>
          <dd data-testid="peer-detail-critical-for-them">{{ yesNo(edge.iAmCriticalForThem) }}</dd>
        </dl>
      }
    </article>
  `,
  styles: `
    :host {
      display: block;
    }

    .peer-card {
      display: flex;
      flex-direction: column;
      gap: var(--el-space-sm);
      block-size: 100%;
      color: var(--el-text);
    }

    h2,
    p,
    dl,
    dd {
      margin: 0;
    }

    h2,
    .matters {
      display: flex;
      align-items: flex-start;
      gap: var(--el-space-xs);
    }

    h2 {
      font-size: 1.125rem;
    }

    h2 span {
      min-inline-size: 0;
      overflow-wrap: anywhere;
    }

    .status {
      display: flex;
      align-items: baseline;
      gap: var(--el-space-xs);
    }

    .dot {
      flex: none;
      inline-size: 10px;
      block-size: 10px;
      border: 2px solid var(--el-success);
      border-radius: 50%;
      background: var(--el-success);
    }

    .dark .dot {
      border-color: var(--el-border-control);
      background: none;
    }

    dl {
      display: grid;
      grid-template-columns: minmax(0, 1fr) max-content;
      gap: var(--el-space-2xs) var(--el-space-sm);
    }

    dd {
      color: var(--el-text-strong);
      font-variant-numeric: tabular-nums;
      text-align: end;
    }

    .matters elohim-icon {
      flex: none;
      color: var(--el-accent-text);
    }

    .more {
      align-self: flex-start;
      min-block-size: 44px;
      margin-block-start: auto;
      padding: 0;
      border: 0;
      background: none;
      color: var(--el-link);
      font: inherit;
      text-decoration: underline;
      cursor: pointer;
    }

    .more:focus-visible {
      outline: 2px solid var(--el-focus-ring);
      outline-offset: 2px;
    }
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PeerHouseholdCardComponent {
  @Input({ required: true }) edge!: PeerHouseholdEdge;
  /** What the household is called. The page looks it up; the card never shows an id. */
  @Input() name = 'A household';

  protected readonly expanded = signal(false);
  protected readonly detailsId = `household-details-${made++}`;

  toggle(): void {
    this.expanded.update(v => !v);
  }

  /**
   * The node fills in 0 and "offline" for a household it has not looked at yet, and
   * then leaves the difference out. Those are not measurements.
   */
  private get measured(): boolean {
    const { netDiff, myCidsHostedByThem, theirCidsHostedByMe } = this.edge;
    return netDiff !== undefined || myCidsHostedByThem + theirCidsHostedByMe > 0;
  }

  status(): string {
    if (this.edge.online) return 'Online';
    return this.measured ? 'Offline' : 'We cannot tell if it is online';
  }

  kept(pieces: number): string {
    return this.measured ? count(pieces, 'piece') : 'not measured yet';
  }

  /** Who keeps more for whom, or null when the node has not worked it out. */
  balance(): string | null {
    const diff = this.edge.netDiff;
    if (diff === undefined) return null;
    if (diff === 0) return 'You keep as much for each other.';
    return diff > 0
      ? `You keep ${count(diff, 'more piece')} for them than they keep for you.`
      : `They keep ${count(-diff, 'more piece')} for you than you keep for them.`;
  }

  lastSync(): string {
    // The node writes 0 until it starts to record this, so 0 is "not recorded".
    const seconds = this.edge.lastSyncSec;
    return seconds ? ago(seconds * 1000) : 'not recorded';
  }

  /** The node leaves this out until it has worked it out. */
  yesNo(value: boolean | undefined): string {
    if (value === undefined) return 'not known yet';
    return value ? 'yes' : 'no';
  }
}
