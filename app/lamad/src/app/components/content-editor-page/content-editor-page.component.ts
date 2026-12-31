import { Component, CUSTOM_ELEMENTS_SCHEMA, inject } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink } from '@angular/router';

import { map } from 'rxjs/operators';

import { eprToUniversalHref } from '@elohim/service';

/**
 * /lamad/resource/:id/edit. Nothing behind this address can store a change yet, so it says that
 * and leads back to the record. It has no field to type in and nothing to save.
 */
@Component({
  selector: 'app-content-editor-page',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink],
  template: `
    <main class="editor-page el-page" id="main-content" tabindex="-1">
      <elohim-page-header>
        <a slot="back" [attr.href]="recordHref()">Back to the record</a>
        <h1 slot="heading">Edit content</h1>
        <p slot="purpose">Change the words of something you have shared.</p>
      </elohim-page-header>
      <elohim-state-panel state="not-built" data-testid="editor-not-built">
        <h2 slot="heading">Editing is not built yet</h2>
        <p>Nothing can be changed from here. The record stays as it is.</p>
        <a slot="action" [attr.href]="recordHref()" data-testid="editor-back-to-record">
          Open the record
        </a>
        <a slot="action" routerLink="/">All learning paths</a>
      </elohim-state-panel>
    </main>
  `,
  styles: `
    .editor-page {
      padding-block: var(--el-space-lg) var(--el-space-2xl);
    }

    .editor-page:focus {
      outline: none;
    }
  `,
})
export class ContentEditorPageComponent {
  readonly recordHref = toSignal(
    inject(ActivatedRoute).params.pipe(
      map(params => eprToUniversalHref({ id: params['resourceId'] as string, tier: 'head' }))
    )
  );
}
