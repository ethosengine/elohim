import { Component, Input, Output, EventEmitter, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

// @coverage: 100.0% (2026-02-24)

/**
 * Toggle button for focused/fullscreen content view.
 * Displays a floating button to expand content for immersive viewing.
 * Hidden on mobile viewports (< 768px).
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
        display: none; /* Hidden on mobile by default */
        align-items: center;
        gap: 0.5rem;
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

      /* Show on tablet and desktop (>= 768px) */
      @media (min-width: 768px) {
        .focused-view-btn {
          display: flex;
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
