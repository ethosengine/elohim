import { Component, Input, Output, EventEmitter, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

// @coverage: 100.0% (2026-02-24)

/**
 * Gives the lesson the whole window, and gives it back. Shown at every width: a window
 * can narrow while Focus is on, and this is the way out. On a phone the
 * words can be for screen readers only.
 */
@Component({
  selector: 'app-focused-view-toggle',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <button
      class="focused-view-btn"
      [class.active]="isActive"
      (click)="toggle()"
      type="button"
      data-testid="focused-view-toggle"
    >
      <span class="icon">
        <elohim-icon [attr.name]="isActive ? 'close_fullscreen' : 'open_in_full'"></elohim-icon>
      </span>
      <span class="label">{{ isActive ? 'Leave focus' : 'Focus' }}</span>
    </button>
  `,
  styles: [
    `
      .focused-view-btn {
        display: inline-flex;
        align-items: center;
        justify-content: center;
        gap: 0.5rem;
        min-width: 44px;
        min-height: 44px;
        padding: 0 var(--el-space-sm);
        color: var(--el-text);
        background: var(--el-surface);
        border: 1px solid var(--el-border-control);
        border-radius: var(--el-radius-md);
        cursor: pointer;
        font: 500 1rem / 1.2 var(--el-font-ui);
      }

      .focused-view-btn:hover {
        color: var(--el-text-strong);
        background: var(--el-surface-hover);
      }

      .icon {
        font-size: 1.1rem;
        line-height: 1;
      }

      /* In Focus the doorway's pill floats at the top centre; the words would sit under it. */
      @media (width < 540px) {
        .active .label {
          position: absolute;
          width: 1px;
          height: 1px;
          overflow: hidden;
          clip-path: inset(50%);
          white-space: nowrap;
        }
      }

      @media (width < 390px) {
        .focused-view-btn {
          padding: 0;
        }

        .label {
          position: absolute;
          width: 1px;
          height: 1px;
          overflow: hidden;
          clip-path: inset(50%);
          white-space: nowrap;
        }
      }
    `,
  ],
})
export class FocusedViewToggleComponent {
  @Input() isActive = false;
  @Output() toggled = new EventEmitter<boolean>();

  toggle(): void {
    this.toggled.emit(!this.isActive);
  }
}
