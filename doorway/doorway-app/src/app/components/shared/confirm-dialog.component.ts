import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  input,
  output,
  viewChild,
} from '@angular/core';

/** What to ask before a change to another person's account or to the network. */
export interface ConfirmQuestion {
  /** The question: "Remove elohim.host?" */
  title: string;
  /** What will happen, in plain words. */
  text: string;
  /** The button that does it, named for the act: "Remove". */
  action: string;
  /** The change cannot be undone, or takes something away from someone. */
  danger?: boolean;
}

/**
 * The one "are you sure" dialog. Ask through ConfirmDialogService; do not place it in a page.
 *
 * A native modal: the browser keeps focus inside, closes it on Escape and gives focus back to
 * the button that opened it.
 */
@Component({
  selector: 'app-confirm-dialog',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @let ask = question();
    <dialog
      #dialog
      aria-labelledby="confirm-dialog-title"
      aria-describedby="confirm-dialog-text"
      data-testid="confirm-dialog"
      (close)="answered.emit(dialog.returnValue === 'yes')"
    >
      <h2 id="confirm-dialog-title">{{ ask.title }}</h2>
      <p id="confirm-dialog-text">{{ ask.text }}</p>
      <div class="actions">
        <!-- First, so that focus starts on the answer that changes nothing. -->
        <button type="button" data-testid="confirm-dialog-cancel" (click)="dialog.close()">
          Cancel
        </button>
        <button
          type="button"
          class="do"
          [class.do--danger]="ask.danger"
          data-testid="confirm-dialog-confirm"
          (click)="dialog.close('yes')"
        >
          {{ ask.action }}
        </button>
      </div>
    </dialog>
  `,
  styles: `
    dialog {
      box-sizing: border-box;
      width: min(28rem, calc(100vw - 2 * var(--el-space-sm)));
      padding: var(--el-space-md);
      border: 1px solid var(--el-border);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
      box-shadow: var(--el-shadow-medium);
      color: var(--el-text);
      font-family: var(--el-font-ui);
    }

    dialog::backdrop {
      background: var(--el-scrim);
    }

    h2 {
      margin: 0 0 var(--el-space-xs);
      color: var(--el-text-strong);
      font-size: 1.25rem;
      line-height: 1.3;
      overflow-wrap: anywhere;
    }

    p {
      margin: 0 0 var(--el-space-md);
      line-height: 1.5;
      overflow-wrap: anywhere;
    }

    .actions {
      display: flex;
      flex-wrap: wrap;
      justify-content: flex-end;
      gap: var(--el-space-xs);
    }

    button {
      min-height: 44px;
      padding: 0 var(--el-space-sm);
      border: 1px solid var(--el-border-control);
      border-radius: var(--el-radius-md);
      background: transparent;
      color: var(--el-text-strong);
      font: inherit;
      font-size: 1rem;
      font-weight: 600;
      cursor: pointer;
    }

    button:hover {
      background: var(--el-surface-hover);
    }

    .do {
      border-color: transparent;
      background: var(--el-action);
      color: var(--el-on-action);
    }

    .do:hover {
      background: var(--el-action-hover);
    }

    .do--danger,
    .do--danger:hover {
      background: var(--el-error);
    }
  `,
})
export class ConfirmDialogComponent {
  readonly question = input.required<ConfirmQuestion>();
  /** True only when the person pressed the act's own button. */
  readonly answered = output<boolean>();

  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('dialog');

  open(): void {
    this.dialog().nativeElement.showModal();
  }
}
