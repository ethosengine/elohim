import { CommonModule } from '@angular/common';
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
  imports: [CommonModule],
  template: `
    <button
      class="focused-view-btn"
      [class.active]="isActive"
      (click)="toggle()"
      [attr.aria-label]="isActive ? 'Exit focused view' : 'Enter focused view'"
      [attr.aria-pressed]="isActive"
      type="button"
      data-testid="focused-view-toggle"
    >
      <span class="icon">
        <elohim-icon [attr.name]="isActive ? 'close_fullscreen' : 'open_in_full'"></elohim-icon>
      </span>
      <span class="label">{{ isActive ? 'Exit' : 'Focus' }}</span>
    </button>
  `,
  styles: [
    `
      .focused-view-btn {
        display: none; /* Hidden on mobile by default */
        align-items: center;
        gap: 0.5rem;
        padding: 0.5rem 1rem;
        background: var(--el-surface);
        border: 1px solid var(--el-border);
        border-radius: 8px;
        color: var(--el-text);
        font-size: 0.875rem;
        font-weight: 500;
        cursor: pointer;
        transition: all 0.2s ease;
        backdrop-filter: blur(8px);
        box-shadow: var(--el-shadow-soft);
      }

      .focused-view-btn:hover {
        background: var(--el-surface-hover);
        border-color: var(--el-action);
        color: var(--el-action);
        transform: scale(1.02);
      }

      .focused-view-btn:active {
        transform: scale(0.98);
      }

      .focused-view-btn.active {
        background: var(--el-action);
        border-color: var(--el-action);
        color: var(--el-on-action);
      }

      .focused-view-btn.active:hover {
        background: var(--el-action-hover);
        border-color: var(--el-action-hover);
        color: var(--el-on-action);
      }

      .icon {
        font-size: 1.1rem;
        line-height: 1;
      }

      .label {
        font-size: 0.8rem;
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
