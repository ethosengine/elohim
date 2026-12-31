import 'elohim-core/register';

import { Component, computed, CUSTOM_ELEMENTS_SCHEMA, inject, resource } from '@angular/core';
import { RouterLink } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { AvodahApiService } from '../../services/avodah-api.service';
import { StoryCardComponent } from '../story-card/story-card.component';

/**
 * AvodahHomeComponent: what Avodah is for and, for a person who is signed in,
 * the work that has been given to them.
 */
@Component({
  selector: 'app-avodah-home',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, StoryCardComponent],
  template: `
    <elohim-page-header>
      <h1 slot="heading">Avodah</h1>
      <p slot="purpose">
        In Hebrew, avodah means work, service and worship: one word for all three. Here you plan
        shared work and see who has taken what on.
      </p>
      <a slot="actions" data-primary routerLink="/avodah/projects">See projects</a>
    </elohim-page-header>

    @if (person()) {
      <h2>Your work</h2>
      @if (panel(); as state) {
        <elohim-state-panel [attr.state]="state" compact (retry)="mine.reload()">
          @switch (state) {
            @case ('loading') {
              <h3 slot="heading">Looking for your work</h3>
            }
            @case ('could-not-load') {
              <h3 slot="heading">We couldn't load your work</h3>
            }
            @case ('empty') {
              <h3 slot="heading">Nothing has been given to you</h3>
              <p>A story in a project will show here when it is yours to do.</p>
            }
          }
        </elohim-state-panel>
      } @else {
        <elohim-card-grid role="list">
          @for (story of mine.value(); track story.id) {
            <app-story-card role="listitem" [story]="story" />
          }
        </elohim-card-grid>
      }
    }

    <h2>How work is shared here</h2>
    <dl>
      <div>
        <dt>A project</dt>
        <dd>
          Something people do together, such as looking after a garden. The people in it see it when
          they are signed in.
        </dd>
      </div>
      <div>
        <dt>A story</dt>
        <dd>One piece of that work, small enough for someone to take on.</dd>
      </div>
      <div>
        <dt>Finished work</dt>
        <dd>When you finish a story, Avodah records that the work was yours.</dd>
      </div>
    </dl>
  `,
  host: { class: 'page el-page' },
  styleUrl: '../../avodah.css',
  styles: `
    h2 {
      margin-block: var(--el-space-lg) var(--el-space-sm);
      font-size: 1.375rem;
    }

    dl {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(15rem, 100%), 1fr));
      gap: var(--el-space-md);
      margin: 0;
    }

    dt {
      color: var(--el-text-strong);
      font-weight: 500;
    }

    dd {
      margin: var(--el-space-2xs) 0 0;
    }
  `,
})
export class AvodahHomeComponent {
  private readonly api = inject(AvodahApiService);
  readonly person = inject(SignedInPersonService).person;

  readonly mine = resource({
    params: () => this.person() ?? undefined,
    loader: async ({ params }) => this.api.getStoriesAssignedTo(params),
  });

  readonly panel = computed(() => {
    if (this.mine.error()) return 'could-not-load';
    if (!this.mine.hasValue()) return 'loading';
    return this.mine.value().length === 0 ? 'empty' : null;
  });
}
