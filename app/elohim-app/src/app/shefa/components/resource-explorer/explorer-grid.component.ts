import 'elohim-core/register';

import {
  Component,
  computed,
  CUSTOM_ELEMENTS_SCHEMA,
  input,
  linkedSignal,
  signal,
} from '@angular/core';
import { RouterLink } from '@angular/router';

import { eprToUniversalHref } from '@elohim/service';

import type { ExplorerNode } from '@app/shefa/models';

/** Cards drawn at first, and added by each "Show more". */
const PAGE = 24;

/** From this many on, a person needs a way to find one of them. */
const WORTH_SEARCHING = 9;

/** The folders and items of one place in the explorer, as links. */
@Component({
  selector: 'app-explorer-grid',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink],
  template: `
    @if (folders().length > 0) {
      <elohim-card-grid surface>
        @for (folder of folders(); track folder.id) {
          <a [routerLink]="['/shefa/resources', lens(), folder.id]" data-testid="explorer-folder">
            <span class="card-head">
              <elohim-icon [attr.name]="folder.icon"></elohim-icon>
              <span class="count">{{ counted(folder.itemCount) }}</span>
            </span>
            <h2>{{ folder.title }}</h2>
            @if (folder.description) {
              <p>{{ folder.description }}</p>
            }
          </a>
        }
      </elohim-card-grid>
    }

    @if (files().length > 0) {
      <div class="find">
        @if (worthSearching()) {
          <label for="explorer-find">Find by title or words</label>
          <input
            id="explorer-find"
            type="search"
            autocomplete="off"
            [value]="words()"
            (input)="search($event)"
            data-testid="explorer-find"
          />
        }
        <p role="status">{{ showing() }}</p>
      </div>
      @if (found().length > 0) {
        <elohim-card-grid surface>
          @for (file of shown(); track file.id) {
            <a [routerLink]="hrefOf(file)" data-testid="explorer-item">
              <h2>{{ file.title }}</h2>
              @if (file.description) {
                <p class="about">{{ file.description }}</p>
              }
            </a>
          }
        </elohim-card-grid>
      }
      @if (shown().length < found().length) {
        <button type="button" class="more" (click)="limit.set(limit() + page)">Show more</button>
      }
    }
  `,
  styles: `
    :host {
      display: block;
    }

    elohim-card-grid {
      --elohim-card-grid-min: 14rem;
    }

    .card-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: var(--el-space-xs);
      margin-block-end: var(--el-space-xs);
      color: var(--el-action);

      --elohim-icon-size: 1.75rem;
    }

    .count,
    .find {
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }

    h2 {
      font-size: 1.125rem;
      overflow-wrap: anywhere;
    }

    .card-head + h2 + p,
    .about {
      margin-block-start: var(--el-space-2xs);
      font-size: 0.9375rem;
    }

    .about {
      display: -webkit-box;
      overflow: hidden;
      -webkit-box-orient: vertical;
      -webkit-line-clamp: 3;
    }

    .find {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--el-space-xs) var(--el-space-sm);
      margin-block-end: var(--el-space-md);
    }

    input {
      flex: 1 1 14rem;
      max-inline-size: 24rem;
      min-block-size: 44px;
      padding-inline: var(--el-space-sm);
      border: 1px solid var(--el-border-control);
      border-radius: var(--el-radius-sm);
      background: var(--el-surface);
      color: var(--el-text-strong);
      font: inherit;
      font-size: 1rem;
    }

    .more {
      display: block;
      min-block-size: 44px;
      margin: var(--el-space-md) auto 0;
      padding-inline: var(--el-space-md);
      border: 1px solid var(--el-border-control);
      border-radius: var(--el-radius-md);
      background: var(--el-surface);
      font: inherit;
      font-weight: 500;
      cursor: pointer;
    }

    .more:hover {
      background: var(--el-surface-hover);
    }
  `,
})
export class ExplorerGridComponent {
  readonly nodes = input.required<ExplorerNode[]>();
  readonly lens = input.required<string>();

  readonly page = PAGE;
  readonly words = signal('');

  readonly folders = computed(() => this.nodes().filter(n => n.nodeType === 'folder'));
  readonly files = computed(() => this.nodes().filter(n => n.nodeType === 'file'));
  readonly worthSearching = computed(() => this.files().length >= WORTH_SEARCHING);

  readonly found = computed(() => {
    const words = this.words().trim().toLowerCase();
    if (!words) return this.files();
    return this.files().filter(f =>
      `${f.title} ${f.description ?? ''}`.toLowerCase().includes(words)
    );
  });

  /** Starts over at one page whenever the search changes what is listed. */
  readonly limit = linkedSignal({ source: this.found, computation: () => PAGE });
  readonly shown = computed(() => this.found().slice(0, this.limit()));

  readonly showing = computed(() => {
    const found = this.found().length;
    if (found === 0) return 'Nothing here matches those words.';
    const shown = this.shown().length;
    return shown < found ? `Showing ${shown} of ${found}` : this.counted(found);
  });

  counted(count: number): string {
    return count === 1 ? '1 item' : `${count} items`;
  }

  search(event: Event): void {
    this.words.set((event.target as HTMLInputElement).value);
  }

  hrefOf(file: ExplorerNode): string {
    return eprToUniversalHref({ id: file.resourceId ?? '', tier: 'head' });
  }
}
