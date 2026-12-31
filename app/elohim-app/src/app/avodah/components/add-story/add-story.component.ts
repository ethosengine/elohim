import {
  afterRenderEffect,
  Component,
  ElementRef,
  inject,
  input,
  signal,
  viewChild,
} from '@angular/core';

import { ProjectWorkStore } from '../../services/project-work.store';

let count = 0;

/** A button that opens a box to name a new story, in the column it is given. */
@Component({
  selector: 'app-add-story',
  standalone: true,
  template: `
    @if (open()) {
      <form (submit)="submit($event)" (keydown.escape)="open.set(false)">
        <label [for]="boxId">Name of the new story</label>
        <input
          #box
          type="text"
          required
          autocomplete="off"
          [id]="boxId"
          [attr.data-testid]="boxTestid()"
        />
        <div class="actions">
          <button type="submit" class="button primary" [disabled]="saving()">Add</button>
          <button type="button" class="button" (click)="open.set(false)">Cancel</button>
        </div>
      </form>
    } @else {
      <button
        #opener
        type="button"
        class="button"
        [attr.aria-label]="'Add a story to ' + columnName()"
        [attr.data-testid]="buttonTestid()"
        (click)="open.set(true)"
      >
        Add a story
      </button>
    }
  `,
  styleUrl: '../../avodah.css',
  styles: `
    form {
      display: grid;
      gap: var(--el-space-xs);
      max-inline-size: 28rem;
    }
  `,
})
export class AddStoryComponent {
  readonly column = input.required<string>();
  readonly columnName = input.required<string>();
  readonly buttonTestid = input('add-story-btn');
  readonly boxTestid = input('add-story-input');

  private readonly store = inject(ProjectWorkStore);
  private readonly box = viewChild<ElementRef<HTMLInputElement>>('box');
  private readonly opener = viewChild<ElementRef<HTMLButtonElement>>('opener');
  private used = false;

  readonly boxId = `new-story-${++count}`;
  readonly open = signal(false);
  readonly saving = signal(false);

  constructor() {
    // The box takes the place of the button and back, so focus goes with it.
    afterRenderEffect(() => {
      const box = this.box();
      if (box) this.used = true;
      if (this.used) (box ?? this.opener())?.nativeElement.focus();
    });
  }

  async submit(event: Event): Promise<void> {
    event.preventDefault();
    const title = this.box()?.nativeElement.value.trim();
    if (!title || this.saving()) return;
    this.saving.set(true);
    // When it is not saved the box stays open with the words still in it.
    if (await this.store.add(title, this.column())) this.open.set(false);
    this.saving.set(false);
  }
}
