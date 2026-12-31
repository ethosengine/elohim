import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component, computed, inject, input } from '@angular/core';
import { RouterLink } from '@angular/router';

import {
  CommunityRecordsService,
  type CollectiveEntry,
} from '../../services/community-records.service';
import { layerLabel, shownDescription } from '../../utils/plain-words';

/** Names a card has room for. */
const NAMES_SHOWN = 3;

/**
 * One household or group: its name, which leads to its page, what it is, and who is in it.
 *
 * It draws the inside of a card; the `elohim-card-grid surface` around it draws the card.
 */
@Component({
  selector: 'app-collective-card',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink],
  template: `
    <h2>
      <a [routerLink]="['/community', 'collective', collective().id]">{{ collective().name }}</a>
    </h2>
    <p class="kind">{{ kind() }}</p>
    @if (description(); as words) {
      <p>{{ words }}</p>
    }
    <p class="members">{{ members() }}</p>
  `,
  styles: `
    :host {
      display: grid;
      align-content: start;
      gap: var(--el-space-2xs);
      min-inline-size: 0;
      overflow-wrap: anywhere;
    }

    h2,
    p {
      margin: 0;
    }

    h2 {
      font-size: 1.125rem;
    }

    a {
      display: inline-block;
      min-block-size: 1.5rem;
    }

    .kind,
    .members {
      color: var(--el-text-muted);
      font-size: 0.875rem;
    }
  `,
})
export class CollectiveCardComponent {
  private readonly records = inject(CommunityRecordsService);

  readonly collective = input.required<CollectiveEntry>();

  readonly kind = computed(() => layerLabel(this.collective().governanceLayer));
  readonly description = computed(() => shownDescription(this.collective().description));

  /** Who is in it, in a sentence. A list that did not arrive is not an empty one. */
  readonly members = computed(() => {
    const collective = this.collective();
    const people = this.records.membersOf(collective);
    const names = people
      .map(({ humanId }) => this.records.nameOf(humanId))
      .filter(name => name !== null);

    if (!this.records.participantsByCollective().has(collective.id)) {
      if (this.records.participantsLoading()) return 'Looking for its members';
      if (people.length === 0) return "We couldn't load its members";
    }
    if (people.length === 0) return 'No members listed yet';

    const count = people.length === 1 ? '1 member' : `${people.length} members`;
    if (names.length === 0) return count;
    const shown = names.slice(0, NAMES_SHOWN);
    const others = people.length > shown.length ? ' and others' : '';
    return `${count}: ${shown.join(', ')}${others}`;
  });
}
