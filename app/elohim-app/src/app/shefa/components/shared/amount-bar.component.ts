import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

/** A labelled bar: what it measures, the amount in words, and how full it is. */
@Component({
  selector: 'app-amount-bar',
  standalone: true,
  template: `
    <div class="words">
      <span>{{ label() }}</span>
      <span class="amount">{{ amount() }}</span>
    </div>
    <div
      class="track"
      role="meter"
      aria-valuemin="0"
      aria-valuemax="100"
      [attr.aria-label]="label()"
      [attr.aria-valuenow]="shown()"
      [attr.aria-valuetext]="amount()"
    >
      <div class="fill" [attr.data-tone]="tone()" [style.width.%]="shown()"></div>
    </div>
  `,
  styles: `
    :host {
      display: block;
    }

    .words {
      display: flex;
      flex-wrap: wrap;
      justify-content: space-between;
      gap: 0 var(--el-space-sm);
      color: var(--el-text);
      font-size: 0.875rem;
    }

    .amount {
      color: var(--el-text-strong);
      font-variant-numeric: tabular-nums;
    }

    .track {
      overflow: hidden;
      block-size: 8px;
      margin-block-start: var(--el-space-2xs);
      border: 1px solid var(--el-border-control);
      border-radius: var(--el-radius-pill);
      background: var(--el-surface-2);
    }

    .fill {
      block-size: 100%;
      background: var(--el-accent);
    }

    .fill[data-tone='caution'] {
      background: var(--el-caution);
    }

    .fill[data-tone='error'] {
      background: var(--el-error);
    }
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AmountBarComponent {
  readonly label = input.required<string>();
  /** The amount in words, e.g. "294 MB of 3.9 TB used". */
  readonly amount = input.required<string>();
  readonly percent = input.required<number>();
  readonly tone = input<'plain' | 'caution' | 'error'>('plain');

  protected readonly shown = computed(() => {
    const percent = this.percent();
    return Number.isFinite(percent) ? Math.round(Math.min(100, Math.max(0, percent)) * 10) / 10 : 0;
  });
}
