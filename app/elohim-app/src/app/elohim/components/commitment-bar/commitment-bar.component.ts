import { CommonModule } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  Input,
  computed,
  signal,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';

@Component({
  selector: 'app-commitment-bar',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [CommonModule],
  template: `
    <div class="cbar" data-testid="commitment-bar">
      <div class="bar" aria-hidden="true">
        <div class="fill" [style.width.%]="cappedPercent()"></div>
      </div>
      <span data-testid="commitment-bar-percent">{{ percent() | number: '1.0-0' }}%</span>
      @if (percent() > 100) {
        <span data-testid="commitment-bar-over-delivered">
          <elohim-icon name="star"></elohim-icon>
          more than promised
        </span>
      }
    </div>
  `,
  styles: [
    `
      .cbar {
        display: flex;
        align-items: center;
        flex-wrap: wrap;
        gap: var(--el-space-xs);
        color: var(--el-text);
      }

      .bar {
        flex: 1 1 6rem;
        max-inline-size: 12rem;
        block-size: 8px;
        overflow: hidden;
        border: 1px solid var(--el-border-control);
        border-radius: var(--el-radius-pill);
        background: var(--el-surface-2);
      }

      .fill {
        block-size: 100%;
        background: var(--el-accent);
      }
    `,
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CommitmentBarComponent {
  protected readonly committed = signal(0);
  protected readonly delivered = signal(0);

  @Input() set committedBytes(v: number) {
    this.committed.set(v);
  }

  @Input() set deliveredBytes(v: number) {
    this.delivered.set(v);
  }

  protected readonly percent = computed(() => {
    const c = this.committed();
    if (c === 0) return 0;
    return (this.delivered() / c) * 100;
  });

  protected readonly cappedPercent = computed(() => Math.min(100, this.percent()));
}
