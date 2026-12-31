import { Component, inject } from '@angular/core';
import { ActivatedRoute, RouterOutlet } from '@angular/router';

import { ElohimNavigatorComponent, type ContextApp } from './elohim-navigator.component';

/**
 * The shared frame for pages whose place has no layout of its own: the front
 * page, a record at its own address, the map, the identity pages, diagnostics.
 * The route says which place in `data.place`, or nothing when it is in none.
 */
@Component({
  selector: 'app-place-layout',
  standalone: true,
  imports: [RouterOutlet, ElohimNavigatorComponent],
  template: `
    <app-elohim-navigator [context]="place">
      <router-outlet></router-outlet>
    </app-elohim-navigator>
  `,
})
export class PlaceLayoutComponent {
  readonly place = (inject(ActivatedRoute).snapshot.data['place'] ?? '') as ContextApp | '';
}
