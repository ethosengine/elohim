/**
 * EprResolveRedirectComponent — Handle web+epr: protocol redirects.
 *
 * When the browser receives a web+epr: link (from email, another app, etc.),
 * registerProtocolHandler redirects to /resolve?uri={the whole link}. People write
 * that link as web+epr:{id}, web+epr://{id} or web+epr:epr:{id}; all three name {id}.
 * This component takes the prefix off and navigates to the appropriate route.
 *
 * This is the only part of EPR resolution that uses an actual browser primitive.
 * Everything else (context-aware resolution, popover inspection) is our polyfill.
 */

import { Component, CUSTOM_ELEMENTS_SCHEMA, OnInit, inject, signal } from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import 'elohim-core/register';

import { ELOHIM_SEARCH_ROUTE } from 'elohim-core';

import { parseEpr, eprToRoute, BUNDLE_ROUTE_CONTEXT } from '@elohim/service';

/** Every way a link may open before it names anything: `web+epr:` and `epr:`, `//` or not. */
const SCHEMES = /^(?:(?:web\+)?epr:(?:\/\/)?)+/i;

@Component({
  selector: 'app-epr-resolve-redirect',
  standalone: true,
  imports: [RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <main id="main-content" tabindex="-1">
      @if (unreadable()) {
        <elohim-state-panel state="empty" data-testid="resolve-unreadable">
          <h1 slot="heading">This link doesn't say where it goes</h1>
          <p>The address in it is missing or incomplete. Ask whoever sent it for the whole link.</p>
          <a slot="action" routerLink="/">Home</a>
          <a slot="action" [href]="searchHref">Search</a>
        </elohim-state-panel>
      } @else {
        <elohim-state-panel state="loading">
          <h1 slot="heading">Opening your link</h1>
        </elohim-state-panel>
      }
    </main>
  `,
  styles: `
    main {
      display: grid;
      place-items: center;
      min-height: 100vh;
      padding: var(--el-space-sm);
    }
  `,
})
export class EprResolveRedirectComponent implements OnInit {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly routeCtx = inject(BUNDLE_ROUTE_CONTEXT);

  readonly searchHref = ELOHIM_SEARCH_ROUTE;
  /** The link named nothing, or named something no page can open. */
  readonly unreadable = signal(false);

  ngOnInit(): void {
    void this.open(this.route.snapshot.queryParamMap.get('uri') ?? '');
  }

  private async open(uri: string): Promise<void> {
    const ref = parseEpr(uri.trim().replace(SCHEMES, ''));
    if (!ref.id) {
      this.unreadable.set(true);
      return;
    }
    const res = eprToRoute(ref, this.routeCtx);
    try {
      // Replaced, so Back leaves the page they came to instead of opening the link again.
      const opened = await this.router.navigate(res?.commands ?? ['/epr', ref.id], {
        replaceUrl: true,
      });
      if (!opened) this.unreadable.set(true);
    } catch {
      this.unreadable.set(true);
    }
  }
}
