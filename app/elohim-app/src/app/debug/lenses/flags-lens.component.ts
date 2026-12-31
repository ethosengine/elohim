import { Component } from '@angular/core';

import { environment } from '../../../environments/environment';

/** Read-only view of build-time FeatureFlags. chrome://flags-style transparency,
 *  not a runtime override framework (YAGNI). */
@Component({
  selector: 'app-flags-lens',
  standalone: true,
  template: `
    <dl class="debug-kv">
      @for (f of flags; track f.key) {
        <dt>{{ f.key }}</dt>
        <dd>{{ f.value }}</dd>
      }
    </dl>
    <p class="flags-note">Set when the app was built; they can't be changed here.</p>
  `,
  styles: `
    .debug-kv {
      display: grid;
      grid-template-columns: max-content 1fr;
      gap: var(--el-space-xs) var(--el-space-md);
    }
    dt {
      color: var(--el-text-muted);
    }
    dd {
      min-width: 0;
      overflow-wrap: anywhere;
      color: var(--el-text-strong);
    }
    @media (width < 48rem) {
      .debug-kv {
        grid-template-columns: 1fr;
        gap: 0;
      }
      dd {
        margin-block-end: var(--el-space-xs);
      }
    }
    .flags-note {
      margin-block-start: var(--el-space-md);
      color: var(--el-text-muted);
    }
  `,
})
export class FlagsLensComponent {
  readonly flags = Object.entries(environment.features ?? {}).map(([key, value]) => ({
    key,
    value: String(value),
  }));
}
