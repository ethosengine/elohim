import 'elohim-core/register';

import { Component, computed, CUSTOM_ELEMENTS_SCHEMA, inject, resource } from '@angular/core';
import { Router, RouterLink } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';
import { ContentNode } from '@app/lamad/models/content-node.model';

import { parseWorkProjectMeta } from '../../models/work-project.model';
import { AvodahApiService } from '../../services/avodah-api.service';

/** The projects this person can open. */
@Component({
  selector: 'app-project-list',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink],
  template: `
    <elohim-page-header>
      <h1 slot="heading">Projects</h1>
      <p slot="purpose">
        Work you share with others, broken into stories that someone can take on.
      </p>
    </elohim-page-header>

    @if (panel(); as state) {
      <elohim-state-panel [attr.state]="state" (retry)="projects.reload()">
        @switch (state) {
          @case ('loading') {
            <h2 slot="heading">Looking for projects</h2>
          }
          @case ('could-not-load') {
            <h2 slot="heading">We couldn't load the projects</h2>
            <p>We could not reach them just now. Try again in a moment.</p>
          }
          @case ('empty') {
            <h2 slot="heading">No projects yet</h2>
            <p>
              When someone shares a project with you, it will be here. Starting one from this page
              is not built yet.
            </p>
          }
          @case ('not-permitted') {
            <h2 slot="heading">Sign in to see your projects</h2>
            <p>
              A project is shown to the people it is shared with. None is shared with everyone just
              now.
            </p>
            <a slot="action" routerLink="/identity/login" [queryParams]="{ returnUrl: here }">
              Sign in
            </a>
          }
        }
      </elohim-state-panel>
    } @else {
      <elohim-card-grid surface role="list">
        @for (project of projects.value(); track project.id) {
          <div role="listitem" data-testid="project-card">
            <h2>{{ project.title }}</h2>
            @if (project.description) {
              <p>{{ project.description }}</p>
            }
            <p class="quiet">{{ facts(project) }}</p>
            <div class="actions">
              @for (page of pages; track page.path) {
                <a
                  class="button"
                  [routerLink]="['/avodah/projects', project.id, page.path]"
                  [attr.aria-label]="page.name + ': ' + project.title"
                  [attr.data-testid]="'btn-' + page.path"
                >
                  {{ page.name }}
                </a>
              }
            </div>
          </div>
        }
      </elohim-card-grid>
    }
  `,
  host: { class: 'page el-page' },
  styleUrl: '../../avodah.css',
  styles: `
    .actions {
      margin-block-start: var(--el-space-sm);
    }
  `,
})
export class ProjectListComponent {
  private readonly api = inject(AvodahApiService);
  private readonly me = inject(SignedInPersonService);

  readonly here = inject(Router).url;
  readonly pages = [
    { path: 'board', name: 'Board' },
    { path: 'backlog', name: 'Backlog' },
    { path: 'tasks', name: 'Tasks' },
  ];

  /** Read again when a different person signs in: what they can open differs. */
  readonly projects = resource({
    params: () => ({ person: this.me.humanId() }),
    loader: async () => this.api.getProjects(),
  });

  readonly panel = computed(() => {
    if (this.projects.error()) return 'could-not-load';
    if (!this.projects.hasValue()) return 'loading';
    if (this.projects.value().length > 0) return null;
    // A visitor can open a project shared with everyone. When there is none, theirs may still be waiting.
    return this.me.isSignedIn() ? 'empty' : 'not-permitted';
  });

  facts(project: ContentNode): string {
    const { visibility } = parseWorkProjectMeta(project.metadata);
    return [
      visibility === 'community' ? 'Meant for the community' : 'Meant for its members',
      ...project.tags.map(tag => `#${tag}`),
    ].join(' · ');
  }
}
