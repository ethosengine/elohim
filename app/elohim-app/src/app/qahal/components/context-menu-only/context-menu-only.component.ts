import 'elohim-core/register';

import { Component, input, output, signal, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';

/**
 * ContextMenuOnlyComponent - Level 0 Governance Surface
 *
 * For constitutional/settled content where no low-friction signals are shown.
 * Only a quiet three-dot menu leads to what a person can do. It holds the actions that
 * work: today that is filing a challenge. Flagging and open feedback have nothing behind
 * them yet, so they are not offered.
 */
@Component({
  selector: 'app-context-menu-only',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <div class="context-menu-wrapper" (keydown.escape)="closeMenu()">
      <button
        class="kebab-trigger"
        type="button"
        (click)="toggleMenu()"
        [attr.aria-expanded]="isOpen()"
        aria-haspopup="true"
        aria-label="What you can do here"
      >
        <span class="kebab-icon" aria-hidden="true">
          <elohim-icon name="more_vert"></elohim-icon>
        </span>
      </button>

      @if (isOpen()) {
        <div class="menu-backdrop" (click)="closeMenu()"></div>
        <ul class="menu-dropdown" role="menu">
          @for (action of actions; track action.id) {
            <li role="none">
              <button class="menu-item" type="button" role="menuitem" (click)="onAction(action)">
                <span class="menu-icon" aria-hidden="true">
                  <elohim-icon [attr.name]="action.icon"></elohim-icon>
                </span>
                <div class="menu-text">
                  <span class="menu-label">{{ action.label }}</span>
                  <span class="menu-description">{{ action.description }}</span>
                </div>
              </button>
            </li>
          }
        </ul>
      }
    </div>
  `,
  styles: `
    .context-menu-wrapper {
      position: relative;
      display: inline-block;
    }

    .kebab-trigger {
      display: grid;
      place-items: center;
      inline-size: 2.75rem;
      block-size: 2.75rem;
      padding: 0;
      border: 0;
      border-radius: var(--el-radius-sm);
      background: transparent;
      color: var(--el-text);
      font-size: 1.25rem;
      cursor: pointer;
    }

    .kebab-trigger:hover,
    .menu-item:hover {
      background: var(--el-surface-hover);
    }

    :focus-visible {
      outline: 2px solid var(--el-focus-ring);
      outline-offset: -2px;
    }

    .menu-backdrop {
      position: fixed;
      inset: 0;
      z-index: 9998;
    }

    .menu-dropdown {
      position: absolute;
      inset-block-start: 100%;
      inset-inline-end: 0;
      z-index: 9999;
      min-inline-size: 14rem;
      margin: 0;
      padding: var(--el-space-2xs) 0;
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
      box-shadow: var(--el-shadow-medium);
      list-style: none;
    }

    .menu-item {
      display: flex;
      align-items: flex-start;
      gap: var(--el-space-xs);
      inline-size: 100%;
      padding: var(--el-space-xs) var(--el-space-sm);
      border: 0;
      background: transparent;
      color: var(--el-text-strong);
      font: inherit;
      text-align: start;
      cursor: pointer;
    }

    .menu-text {
      display: grid;
    }

    .menu-description {
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }
  `,
})
export class ContextMenuOnlyComponent {
  /** The type of entity this menu applies to (e.g. 'content', 'path', 'proposal'). */
  entityType = input.required<string>();

  /** The unique identifier of the entity. */
  entityId = input.required<string>();

  /** Emitted when the person chooses to file a challenge. */
  challenge = output<ContextMenuAction>();

  /** Whether the dropdown menu is currently open. */
  readonly isOpen = signal(false);

  /** The menu actions available in the dropdown. */
  readonly actions: MenuAction[] = [
    {
      id: 'challenge',
      icon: 'governance',
      label: 'File a challenge',
      description: 'Say what is wrong here, and why',
    },
  ];

  toggleMenu(): void {
    this.isOpen.update(open => !open);
  }

  closeMenu(): void {
    this.isOpen.set(false);
  }

  onAction(action: MenuAction): void {
    this.challenge.emit({
      entityType: this.entityType(),
      entityId: this.entityId(),
      action: action.id,
    });
    this.closeMenu();
  }
}

// ===========================================================================
// Types
// ===========================================================================

/** Also the shape of the flag and feedback acts raised from a link's own menu. */
export interface ContextMenuAction {
  entityType: string;
  entityId: string;
  action: 'flag' | 'challenge' | 'open-feedback';
}

interface MenuAction {
  id: 'challenge';
  icon: string;
  label: string;
  description: string;
}
