/**
 * Notification Toast Component
 *
 * Renders stacked toast notifications from NotificationService.
 * Include once in the app root template.
 */

import { NgTemplateOutlet } from '@angular/common';
import {
  CUSTOM_ELEMENTS_SCHEMA,
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
} from '@angular/core';

import {
  NotificationService,
  type Notification,
  type NotificationType,
} from './notification.service';

const ICONS: Record<NotificationType, string> = {
  success: 'check_circle',
  error: 'error',
  warning: 'warning',
  info: 'info',
};

@Component({
  selector: 'app-notification-toast',
  imports: [NgTemplateOutlet],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <!-- Both regions are always here: a screen reader announces only what is added to one it
         already knows. Only a problem interrupts. -->
    <div class="toasts">
      <div class="region" role="alert">
        <ng-container
          [ngTemplateOutlet]="list"
          [ngTemplateOutletContext]="{ $implicit: problems() }"
        />
      </div>
      <div class="region" role="status">
        <ng-container [ngTemplateOutlet]="list" [ngTemplateOutletContext]="{ $implicit: news() }" />
      </div>
    </div>

    <ng-template #list let-items>
      @for (n of $any(items); track n.id) {
        <div
          class="toast"
          [class]="'toast--' + n.type"
          [attr.data-testid]="'toast-' + n.type"
          (mouseenter)="notificationService.hold(n.id)"
          (mouseleave)="leave($event, n.id)"
          (focusin)="notificationService.hold(n.id)"
          (focusout)="leave($event, n.id)"
        >
          <elohim-icon class="toast__icon" [attr.name]="icon(n)" />
          <span class="toast__message">
            {{ n.message }}
            @if (n.times > 1) {
              ({{ n.times }} times)
            }
          </span>
          <button
            type="button"
            class="toast__dismiss"
            aria-label="Dismiss"
            (click)="notificationService.dismiss(n.id)"
          >
            <elohim-icon name="close" />
          </button>
        </div>
      }
    </ng-template>
  `,
  styles: [
    `
      .toasts {
        position: fixed;
        /* Under the 56px header, so the account menu stays reachable. */
        top: calc(56px + var(--el-space-xs));
        right: var(--el-space-sm);
        z-index: 10000;
        width: min(400px, calc(100vw - 2 * var(--el-space-sm)));
        pointer-events: none;
      }

      @media (max-width: 640px) {
        .toasts {
          top: auto;
          bottom: calc(var(--el-space-sm) + env(safe-area-inset-bottom));
        }
      }

      .toast {
        --tone: var(--el-info);
        display: flex;
        align-items: flex-start;
        gap: var(--el-space-xs);
        margin-bottom: var(--el-space-xs);
        padding: var(--el-space-xs) var(--el-space-xs) var(--el-space-xs) var(--el-space-sm);
        border: 1px solid var(--el-border);
        border-inline-start: 4px solid var(--tone);
        border-radius: var(--el-radius-md);
        background: var(--el-surface);
        box-shadow: var(--el-shadow-medium);
        color: var(--el-text-strong);
        font-family: var(--el-font-ui);
        font-size: 0.9375rem;
        line-height: 1.5;
        pointer-events: auto;
        animation: toast-in 0.2s ease-out;
      }

      .toast--success {
        --tone: var(--el-success);
      }
      .toast--error {
        --tone: var(--el-error);
      }
      .toast--warning {
        --tone: var(--el-caution);
      }

      .toast__icon {
        margin-top: 12px;
        color: var(--tone);
        font-size: 1.25rem;
      }

      .toast__message {
        flex: 1;
        min-width: 0;
        padding: 10px 0;
        overflow-wrap: anywhere;
      }

      .toast__dismiss {
        flex: none;
        width: 44px;
        height: 44px;
        border: none;
        border-radius: var(--el-radius-sm);
        background: none;
        color: var(--el-text-muted);
        font-size: 1.25rem;
        cursor: pointer;
      }

      .toast__dismiss:hover {
        background: var(--el-surface-hover);
        color: var(--el-text-strong);
      }

      @keyframes toast-in {
        from {
          opacity: 0;
          transform: translateY(0.5rem);
        }
        to {
          opacity: 1;
          transform: none;
        }
      }
    `,
  ],
})
export class NotificationToastComponent {
  readonly notificationService = inject(NotificationService);

  protected readonly problems = computed(() =>
    this.notificationService.notifications().filter(n => n.type === 'error' || n.type === 'warning')
  );
  protected readonly news = computed(() =>
    this.notificationService.notifications().filter(n => n.type === 'success' || n.type === 'info')
  );

  protected icon(notification: Notification): string {
    return ICONS[notification.type];
  }

  /** The pointer left, but the person may still be on it with the keyboard, or the reverse. */
  protected leave(event: Event, id: number): void {
    const toast = event.currentTarget as HTMLElement;
    if (!toast.matches(':hover, :focus-within')) this.notificationService.release(id);
  }
}
