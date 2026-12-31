/**
 * UpgradeModalComponent - tells a visitor what an account would keep for them.
 *
 * Presentational only: it emits `createAccountRequested` rather than
 * navigating, because the account is created at the doorway's own portal and
 * the host decides how to get the visitor there.
 */

import 'elohim-core/register';

import {
  Component,
  ElementRef,
  EventEmitter,
  Input,
  Output,
  effect,
  viewChild,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';

// @coverage: 100.0% (2026-02-24)

import { SessionHuman } from '../../models/session-human.model';

@Component({
  selector: 'app-upgrade-modal',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './upgrade-modal.component.html',
  styleUrl: '../identity-page.css',
  styles: `
    dialog {
      inline-size: min(36rem, calc(100vw - 2rem));
      max-block-size: calc(100dvh - 2rem);
      margin: auto;
      padding: 0;
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
      box-shadow: var(--el-shadow-medium);
      color: var(--el-text);
    }

    dialog::backdrop {
      background: var(--el-scrim);
    }

    .sheet {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: var(--el-space-sm);
      padding: var(--el-space-md);
    }

    .top {
      flex-wrap: nowrap;
      align-items: flex-start;
    }
  `,
})
export class UpgradeModalComponent {
  @Input() session: SessionHuman | null = null;
  @Input() open = false;
  @Output() closed = new EventEmitter<void>();
  /** The visitor asked to create an account at their doorway. */
  @Output() createAccountRequested = new EventEmitter<void>();

  private readonly dialog = viewChild<ElementRef<HTMLDialogElement>>('dialog');

  constructor() {
    // Opened as a modal so the browser keeps focus inside and handles Escape.
    effect(() => {
      const element = this.dialog()?.nativeElement;
      if (!element || element.open) return;
      if (typeof element.showModal === 'function') element.showModal();
      else element.setAttribute('open', '');
    });
  }

  createAccount(): void {
    this.createAccountRequested.emit();
    this.close();
  }

  close(): void {
    // Closing it before it leaves the page is what gives focus back to where it was.
    const element = this.dialog()?.nativeElement;
    if (typeof element?.close === 'function') element.close();
    this.closed.emit();
  }

  /** Escape, or a click outside. The host owns whether the dialog is there, so ask it to go. */
  onCancel(event: Event): void {
    event.preventDefault();
    this.close();
  }
}
