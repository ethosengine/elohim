import 'elohim-core/register';

import { Component, CUSTOM_ELEMENTS_SCHEMA, inject, input, resource, signal } from '@angular/core';
import { RouterLink } from '@angular/router';

import { ContentNode } from '@app/lamad/models/content-node.model';
import { CONTENT_TYPE_ICONS } from '@app/lamad/utils/content-icons';

import { eprToUniversalHref } from '@elohim/service';

import { AvodahApiService } from '../../services/avodah-api.service';

/** How many finds are offered at once; more words narrow them. */
const OFFERED = 8;

/** What is attached to a story, and a way to find something in the commons to attach. */
@Component({
  selector: 'app-story-attachments',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink],
  template: `
    @if (attached.error()) {
      <elohim-state-panel state="could-not-load" compact (retry)="attached.reload()">
        <h3 slot="heading">We couldn't load what is attached</h3>
      </elohim-state-panel>
    } @else if (!attached.hasValue()) {
      <p class="quiet">Looking for what is attached.</p>
    } @else {
      @if (attached.value().length > 0) {
        <ul>
          @for (item of attached.value(); track item.relationshipId) {
            <li>
              <elohim-icon [attr.name]="iconOf(item.content)"></elohim-icon>
              <a [routerLink]="hrefOf(item.content)">{{ titleOf(item.content) }}</a>
              <button
                type="button"
                class="button"
                [attr.aria-label]="'Remove ' + titleOf(item.content)"
                [disabled]="busy()"
                data-testid="remove-attachment"
                (click)="remove(item.relationshipId)"
              >
                Remove
              </button>
            </li>
          }
        </ul>
      } @else {
        <p class="quiet">Nothing is attached yet.</p>
      }

      @if (finding()) {
        <form role="search" (submit)="find($event, words)" (keydown.escape)="finding.set(false)">
          <label for="attach-words">Find something in the commons by its title</label>
          <div class="actions">
            <input #words id="attach-words" type="search" required data-testid="attach-input" />
            <button type="submit" class="button primary" [disabled]="busy()">Find</button>
            <button type="button" class="button" (click)="finding.set(false)">Close</button>
          </div>
        </form>
        @if (found().length > 0) {
          <ul>
            @for (content of found(); track content.id) {
              <li>
                <elohim-icon [attr.name]="iconOf(content)"></elohim-icon>
                <span>{{ titleOf(content) }}</span>
                <button
                  type="button"
                  class="button"
                  [attr.aria-label]="'Attach ' + titleOf(content)"
                  [disabled]="busy()"
                  (click)="attach(content)"
                >
                  Attach
                </button>
              </li>
            }
          </ul>
        }
      } @else {
        <button
          type="button"
          class="button"
          data-testid="add-attachment-btn"
          (click)="finding.set(true)"
        >
          Attach something
        </button>
      }
      <p class="quiet" role="status">{{ notice() }}</p>
    }
  `,
  styleUrl: '../../avodah.css',
  styles: `
    ul {
      margin: 0 0 var(--el-space-sm);
      padding: 0;
      list-style: none;
    }

    li {
      display: flex;
      align-items: center;
      gap: var(--el-space-xs);
      padding-block: var(--el-space-xs);
      border-block-end: 1px solid var(--el-border);
    }

    li a,
    li span {
      flex: 1;
      min-inline-size: 0;
      overflow-wrap: anywhere;
    }

    li a {
      color: var(--el-link);
    }

    form {
      display: grid;
      gap: var(--el-space-2xs);
      margin-block-end: var(--el-space-sm);
    }

    input {
      flex: 1 1 14rem;
    }
  `,
})
export class StoryAttachmentsComponent {
  readonly storyId = input.required<string>();

  private readonly api = inject(AvodahApiService);

  readonly attached = resource({
    params: () => this.storyId(),
    loader: async ({ params }) => this.api.getAttachments(params),
  });

  readonly finding = signal(false);
  readonly found = signal<ContentNode[]>([]);
  readonly busy = signal(false);
  readonly notice = signal('');

  titleOf(content: ContentNode): string {
    return content.title || 'Untitled';
  }

  iconOf(content: ContentNode): string {
    return (CONTENT_TYPE_ICONS as Record<string, string>)[content.contentType] ?? 'description';
  }

  hrefOf(content: ContentNode): string {
    return eprToUniversalHref({ id: content.id, tier: 'head' });
  }

  async find(event: Event, box: HTMLInputElement): Promise<void> {
    event.preventDefault();
    const words = box.value.trim();
    if (!words) return;
    await this.during('The commons could not be searched just now. Try again.', async () => {
      this.found.set([]);
      const held = new Set(this.attached.value()?.map(a => a.content.id));
      const found = (await this.api.findContent(words)).filter(c => !held.has(c.id));
      this.found.set(found.slice(0, OFFERED));
      if (found.length === 0) return `Nothing else was found for “${words}”.`;
      return found.length > OFFERED
        ? `Showing ${OFFERED} of ${found.length}. More words will narrow it down.`
        : `${found.length} found.`;
    });
  }

  async attach(content: ContentNode): Promise<void> {
    await this.during('It was not attached. Try again in a moment.', async () => {
      await this.api.attachContent(this.storyId(), content.id);
      this.found.update(all => all.filter(c => c.id !== content.id));
      this.attached.reload();
      return `“${this.titleOf(content)}” is attached.`;
    });
  }

  async remove(relationshipId: string): Promise<void> {
    await this.during('It was not removed. Try again in a moment.', async () => {
      await this.api.detachContent(relationshipId);
      this.attached.update(all => all?.filter(a => a.relationshipId !== relationshipId));
      return 'It is no longer attached to this story.';
    });
  }

  /** Do one thing at a time, and say how it went. */
  private async during(failed: string, act: () => Promise<string>): Promise<void> {
    this.busy.set(true);
    this.notice.set('');
    try {
      this.notice.set(await act());
    } catch {
      this.notice.set(failed);
    } finally {
      this.busy.set(false);
    }
  }
}
