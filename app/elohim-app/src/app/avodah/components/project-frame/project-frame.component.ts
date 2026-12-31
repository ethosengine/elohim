import 'elohim-core/register';

import { Component, computed, CUSTOM_ELEMENTS_SCHEMA, inject, input } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ActivatedRoute, RouterLink, RouterLinkActive } from '@angular/router';

import { ProjectWorkStore } from '../../services/project-work.store';

/**
 * What the Board, Backlog and Tasks pages of a project have in common: its name,
 * the way between the three, and what to say while there is nothing to show.
 *
 * The page provides the ProjectWorkStore; this opens it for the project in the address.
 */
@Component({
  selector: 'app-project-frame',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, RouterLinkActive],
  template: `
    <elohim-page-header>
      <a slot="back" routerLink="/avodah/projects" data-testid="nav-projects">All projects</a>
      <h1 slot="heading">{{ heading() }}</h1>
      <p slot="purpose">{{ purpose() }}</p>
    </elohim-page-header>

    @if (store.state() === 'ready') {
      <elohim-subnav label="This project">
        @for (page of pages; track page.path) {
          <a
            [routerLink]="'../' + page.path"
            routerLinkActive
            ariaCurrentWhenActive="page"
            [attr.data-testid]="'nav-' + page.path"
          >
            {{ page.name }}
          </a>
        }
      </elohim-subnav>
      <p class="notice" role="status" data-testid="work-notice">{{ store.notice() }}</p>
      <ng-content />
    } @else {
      <elohim-state-panel [attr.state]="panel()" (retry)="store.reload()">
        @switch (store.state()) {
          @case ('loading') {
            <h2 slot="heading">Opening the project</h2>
          }
          @case ('not-found') {
            <h2 slot="heading">There is no project here for you to open</h2>
            <p>It may have been removed, or it may not be shared with you.</p>
          }
          @case ('could-not-load') {
            <h2 slot="heading">We couldn't load the project</h2>
            <p>We could not reach it just now. Try again in a moment.</p>
          }
        }
      </elohim-state-panel>
    }
  `,
  styles: `
    :host {
      display: block;
    }

    .notice {
      margin-block: var(--el-space-sm);
      color: var(--el-text);
    }

    .notice:empty {
      margin-block: 0 var(--el-space-md);
    }
  `,
})
export class ProjectFrameComponent {
  readonly purpose = input.required<string>();

  readonly store = inject(ProjectWorkStore);
  readonly pages = [
    { path: 'board', name: 'Board' },
    { path: 'backlog', name: 'Backlog' },
    { path: 'tasks', name: 'Tasks' },
  ];

  readonly heading = computed(() => this.store.project()?.title ?? 'Project');
  readonly panel = computed(() => {
    const state = this.store.state();
    return state === 'not-found' ? 'empty' : state;
  });

  constructor() {
    inject(ActivatedRoute)
      .paramMap.pipe(takeUntilDestroyed())
      .subscribe(params => void this.store.open(params.get('id') ?? ''));
  }
}
