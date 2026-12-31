import 'elohim-core/register';

import { Component, computed, CUSTOM_ELEMENTS_SCHEMA, inject, signal } from '@angular/core';
import { toObservable, toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink, RouterLinkActive } from '@angular/router';

import { catchError, map, startWith, switchMap } from 'rxjs/operators';

import { combineLatest, Observable, of } from 'rxjs';

import { LensRegistryService } from '@app/elohim/services/lens-registry.service';
import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { failureKind } from '@app/elohim/utils/request-failure';
import {
  RESOURCE_CATEGORIES_NOT_HERE_YET,
  ResourceExplorerService,
} from '@app/shefa/services/resource-explorer.service';

import { ExplorerGridComponent } from './explorer-grid.component';
import { HouseholdCareComponent } from './household-care.component';

import type { ExplorerBreadcrumb, ExplorerNode, LensProvider } from '@app/shefa/models';

type PageState =
  | 'loading'
  | 'ready'
  | 'empty'
  | 'could-not-load'
  | 'not-permitted'
  | 'not-built'
  | 'no-such-folder';

interface View {
  state: PageState;
  lens: string;
  trail: ExplorerBreadcrumb[];
  nodes: ExplorerNode[];
}

/** The address of what the reader's household looks after. */
const CARE = 'stewarded';

const PURPOSE = 'Everything in the commons that you can open and read, sorted by kind.';
const CARE_PURPOSE = 'What your household has agreed to keep safe for the commons.';

/**
 * Resources: the commons as folders, and one folder at a time.
 *
 * The address says where a person is, so Back, Forward and a shared link all
 * lead to the same place. An address that names a lens this app does not have
 * opens the first level.
 */
@Component({
  selector: 'app-resource-explorer',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, RouterLinkActive, ExplorerGridComponent, HouseholdCareComponent],
  template: `
    <elohim-page-header>
      @if (inFolder()) {
        <a slot="back" routerLink="/shefa/resources">All resources</a>
      }
      <h1 slot="heading">{{ title() }}</h1>
      @if (!inFolder()) {
        <p slot="purpose">{{ purpose() }}</p>
      }
    </elohim-page-header>

    @if (signedIn() && !inFolder()) {
      <elohim-subnav class="views" label="Resources">
        <a
          routerLink="/shefa/resources"
          routerLinkActive
          ariaCurrentWhenActive="page"
          [routerLinkActiveOptions]="{ exact: true }"
        >
          In the commons
        </a>
        <a
          routerLink="/shefa/resources/stewarded"
          routerLinkActive
          ariaCurrentWhenActive="page"
          data-testid="stewarded-tab"
        >
          In your household’s care
        </a>
      </elohim-subnav>
    }

    @if (view().lens === care) {
      <app-household-care />
    } @else if (panel(); as state) {
      <elohim-state-panel [attr.state]="state" (retry)="reload()">
        @switch (view().state) {
          @case ('loading') {
            <h2 slot="heading">Opening the commons</h2>
          }
          @case ('empty') {
            <h2 slot="heading">Nothing is shared here yet</h2>
            <p>When somebody adds something to the commons, you will find it on this page.</p>
          }
          @case ('could-not-load') {
            <h2 slot="heading">We couldn't load the commons</h2>
            <p>We could not reach it just now. Try again in a moment.</p>
          }
          @case ('not-built') {
            <h2 slot="heading">This part is not built yet</h2>
            <p>Only things to read and learn from are kept here today.</p>
          }
          @case ('no-such-folder') {
            <h2 slot="heading">There is no folder at this address</h2>
            <p>It may have been renamed. Everything is listed under all resources.</p>
          }
        }
        @if (offersWayBack()) {
          <a slot="action" routerLink="/shefa/resources">See all resources</a>
        }
      </elohim-state-panel>
    } @else {
      <app-explorer-grid [nodes]="view().nodes" [lens]="view().lens" />
      @if (!inFolder()) {
        <p class="not-yet">Not kept here yet: {{ notHereYet }}.</p>
      }
    }
  `,
  styleUrl: './resource-explorer.component.css',
})
export class ResourceExplorerComponent {
  private readonly lensRegistry = inject(LensRegistryService);
  private readonly folders = inject(ResourceExplorerService);
  private readonly tries = signal(0);

  readonly care = CARE;
  readonly signedIn = inject(SignedInPersonService).isSignedIn;
  readonly notHereYet = new Intl.ListFormat('en', { type: 'conjunction' }).format(
    RESOURCE_CATEGORIES_NOT_HERE_YET.map(c => c.title.toLowerCase())
  );

  readonly view = toSignal(
    combineLatest([inject(ActivatedRoute).paramMap, toObservable(this.tries)]).pipe(
      switchMap(([params]) => this.open(params.get('lensType'), params.get('folderId')))
    ),
    { initialValue: { state: 'loading', lens: '', trail: [], nodes: [] } as View }
  );

  readonly inFolder = computed(() => this.view().trail.length > 1);
  readonly purpose = computed(() => (this.view().lens === CARE ? CARE_PURPOSE : PURPOSE));
  readonly title = computed(() => this.view().trail.at(-1)?.title ?? 'Resources');

  /** The panel to show in place of the folders, or null when there is something to list. */
  readonly panel = computed(() => {
    const { state } = this.view();
    if (state === 'ready') return null;
    return state === 'no-such-folder' ? 'empty' : state;
  });

  /** An address that leads nowhere has only the root in its trail, and still needs the way back. */
  readonly offersWayBack = computed(() => {
    const { state, trail } = this.view();
    return trail.length > 0 && state !== 'loading';
  });

  reload(): void {
    this.tries.update(n => n + 1);
  }

  private open(lensType: string | null, folderId: string | null): Observable<View> {
    if (lensType === CARE) return of({ state: 'ready', lens: CARE, trail: [], nodes: [] });

    const named = lensType ? this.lensRegistry.getProvider(lensType) : undefined;
    const provider: LensProvider = named ?? this.folders;
    const lens = provider.type;
    if (!named || !folderId) return this.read(provider.getTree(), lens, []);

    const unbuilt = RESOURCE_CATEGORIES_NOT_HERE_YET.find(
      c => folderId === `category:${c.category}`
    );
    if (unbuilt) {
      const trail = [
        { id: null, title: 'Resources' },
        { id: folderId, title: unbuilt.title },
      ];
      return of({ state: 'not-built', lens, trail, nodes: [] });
    }

    return provider
      .getBreadcrumbs(folderId)
      .pipe(switchMap(trail => this.read(provider.getChildren(folderId), lens, trail)));
  }

  private read(
    nodes$: Observable<ExplorerNode[]>,
    lens: string,
    trail: ExplorerBreadcrumb[]
  ): Observable<View> {
    const at = (state: PageState, nodes: ExplorerNode[] = []): View => ({
      state,
      lens,
      trail,
      nodes,
    });
    // A folder the lens does not know has only the root in its trail.
    const nothing: PageState = trail.length === 1 ? 'no-such-folder' : 'empty';
    return nodes$.pipe(
      map(nodes => at(nodes.length > 0 ? 'ready' : nothing, nodes)),
      startWith(at('loading')),
      catchError((error: unknown) => {
        const kind = failureKind(error);
        return of(at(kind === 'not-permitted' ? kind : 'could-not-load'));
      })
    );
  }
}
