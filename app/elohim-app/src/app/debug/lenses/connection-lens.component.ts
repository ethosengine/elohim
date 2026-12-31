import { Component, inject } from '@angular/core';

import { environment } from '../../../environments/environment';
import { DebugContextService } from '../../elohim/services/debug-context.service';

/** Answers "what context am I in?" — the cheapest, always-available lens. */
@Component({
  selector: 'app-connection-lens',
  standalone: true,
  template: `
    <dl class="debug-kv">
      <dt>Connection mode</dt>
      <dd>{{ ctx.mode() }}</dd>
      <dt>Desktop app</dt>
      <dd>{{ ctx.isTauri() ? 'yes' : 'no' }}</dd>
      <dt>Talks straight to storage</dt>
      <dd>{{ ctx.isDirectStorage() ? 'yes' : 'no' }}</dd>
      <dt>Storage address</dt>
      <dd>{{ ctx.storageBaseUrl() || 'same address as this page' }}</dd>
      <dt>Doorway address</dt>
      <dd>{{ doorwayUrl || 'same address as this page' }}</dd>
      <dt>Environment</dt>
      <dd>{{ ctx.environmentName }}</dd>
      <dt>Production build</dt>
      <dd>{{ production ? 'yes' : 'no' }}</dd>
      <dt>Source commit</dt>
      <dd>{{ gitHash }}</dd>
    </dl>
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
  `,
})
export class ConnectionLensComponent {
  readonly ctx = inject(DebugContextService);
  readonly doorwayUrl = environment.doorwayUrl ?? '';
  readonly production = environment.production;
  /** CI writes the commit into the build; a build made by hand still holds the marker. */
  readonly gitHash = environment.gitHash.includes('PLACEHOLDER')
    ? 'not recorded in this build'
    : environment.gitHash;
}
