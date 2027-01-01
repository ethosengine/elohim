import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import type { DoorwayStanding } from './known-doorway';

const WORDS: Record<DoorwayStanding, string> = {
  here: 'You are here',
  checking: 'Checking…',
  answering: 'Answering',
  troubled: 'Having trouble',
  silent: 'Not answering',
  unchecked: 'Not checked',
};

/** How a doorway stands, in words. The dot only repeats them. */
@Component({
  selector: 'app-doorway-standing',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { '[class]': 'standing()' },
  template: `
    <span class="dot" aria-hidden="true"></span>
    {{ words() }}
  `,
  styles: `
    :host {
      --dot: transparent;
      --ring: var(--el-border-control);

      display: inline-flex;
      align-items: center;
      gap: var(--el-space-xs);
      color: var(--el-text-muted);
      font-size: 0.875rem;
      white-space: nowrap;
    }

    :host(.here),
    :host(.answering) {
      --dot: var(--el-success);
      --ring: var(--el-success);
    }

    :host(.troubled) {
      --dot: var(--el-caution);
      --ring: var(--el-caution);
    }

    :host(.silent) {
      --dot: var(--el-error);
      --ring: var(--el-error);
    }

    .dot {
      flex: none;
      width: 10px;
      height: 10px;
      border: 2px solid var(--ring);
      border-radius: 50%;
      background: var(--dot);
    }
  `,
})
export class DoorwayStandingComponent {
  readonly standing = input.required<DoorwayStanding>();
  protected readonly words = computed(() => WORDS[this.standing()]);
}
