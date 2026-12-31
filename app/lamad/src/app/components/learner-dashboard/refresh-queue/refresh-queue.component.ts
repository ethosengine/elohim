import {
  ChangeDetectionStrategy,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  computed,
  inject,
} from '@angular/core';
import { toObservable, toSignal } from '@angular/core/rxjs-interop';

// @coverage: 38.5% (2026-03-03)

import { eprToUniversalHref } from '@elohim/service';
import { switchMap } from 'rxjs';

import { ContentMasteryService } from '../../../services/content-mastery.service';
import { ContentNamesService } from '../../../services/content-names.service';

import type { ContentMastery } from '../../../models';

const MOST_SHOWN = 5;

/** What has faded longest since this person last worked with it, faintest first. */
@Component({
  selector: 'app-refresh-queue',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    @if (items().length > 0) {
      <ul>
        @for (item of items(); track item.id) {
          <li>
            <span class="words">
              <span class="name">{{ item.name }}</span>
              <span class="why">{{ item.why }}</span>
            </span>
            <a
              [attr.href]="item.href"
              [attr.aria-label]="'Practice ' + item.name"
              data-testid="practice-link"
            >
              Practice
            </a>
          </li>
        }
      </ul>
    } @else {
      <p>Nothing is due yet.</p>
    }
  `,
  styles: [
    `
      ul {
        margin: 0;
        padding: 0;
        list-style: none;
      }

      li {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--el-space-md);
        border-block-end: 1px solid var(--el-border);
      }

      p {
        margin: 0;
      }

      .words {
        display: flex;
        flex-wrap: wrap;
        gap: 0 var(--el-space-md);
        min-inline-size: 0;
        padding-block: var(--el-space-sm);
      }

      .name {
        color: var(--el-text-strong);
        overflow-wrap: anywhere;
      }

      .why {
        color: var(--el-text-muted);
      }

      a {
        display: inline-flex;
        flex-shrink: 0;
        align-items: center;
        min-block-size: 44px;
        color: var(--el-link);
        font-weight: 500;
      }

      a:hover {
        color: var(--el-link-hover);
      }
    `,
  ],
})
export class RefreshQueueComponent {
  private readonly names = inject(ContentNamesService);

  private readonly due = toSignal(inject(ContentMasteryService).getContentNeedingRefresh(), {
    initialValue: [] as ContentMastery[],
  });
  private readonly shown = computed(() =>
    [...this.due()].sort((a, b) => a.freshness - b.freshness).slice(0, MOST_SHOWN)
  );
  private readonly nameOf = toSignal(
    toObservable(this.shown).pipe(
      switchMap(items => this.names.namesOf(items.map(item => item.contentId)))
    ),
    { initialValue: new Map<string, string>() as ReadonlyMap<string, string> }
  );

  readonly items = computed(() =>
    this.shown().map(item => ({
      id: item.contentId,
      name: this.nameOf().get(item.contentId) ?? 'A lesson whose name has not arrived',
      why: reasonFor(item.refreshType),
      href: eprToUniversalHref({ id: item.contentId, tier: 'head' }),
    }))
  );
}

function reasonFor(refreshType: ContentMastery['refreshType']): string {
  if (refreshType === 'relearn') return 'It has been a long time';
  if (refreshType === 'retest') return 'It has been a while';
  return 'Worth a quick review';
}
