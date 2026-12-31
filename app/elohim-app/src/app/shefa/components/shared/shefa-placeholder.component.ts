import { ChangeDetectionStrategy, Component, CUSTOM_ELEMENTS_SCHEMA, inject } from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';

import 'elohim-core/register';

import { SHEFA_PAGE_STYLES } from '../../utils/page-styles';

/** What a route says about a page that is only a plan (`data.placeholder`). */
export interface PlaceholderData {
  /** The page's name, as its title and the menus have it. */
  title: string;
  /** One plain sentence on what it is meant for, in the future tense. */
  intent: string;
  /** A page that works today and comes closest. */
  instead: { label: string; route: string };
}

/** A Shefa page that is not built yet. It says so, and leads somewhere that works. */
@Component({
  selector: 'app-shefa-placeholder',
  standalone: true,
  imports: [RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <elohim-page-header>
      <h1 slot="heading">{{ data.title }}</h1>
      <p slot="purpose">{{ data.intent }}</p>
    </elohim-page-header>
    <elohim-state-panel state="not-built" data-testid="shefa-not-built">
      <h2 slot="heading">This page is not built yet</h2>
      <a slot="action" [routerLink]="data.instead.route">{{ data.instead.label }}</a>
    </elohim-state-panel>
  `,
  styles: [SHEFA_PAGE_STYLES],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ShefaPlaceholderComponent {
  readonly data = inject(ActivatedRoute).snapshot.data['placeholder'] as PlaceholderData;
}
