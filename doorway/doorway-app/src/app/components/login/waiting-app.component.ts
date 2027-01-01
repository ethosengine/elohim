import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

import type { OAuthParams } from '../../services/doorway-federation.service';
import { AddressComponent } from '../shared/address.component';

import { appName, otherHost } from './portal-request';

/**
 * The app a person is on the way to, and its host when that is not this page's own origin:
 * "Elohim", or "Elohim at other.example". The host moves to the next line whole, and breaks only
 * when it is wider than a line. What ends the sentence stays with it.
 */
@Component({
  selector: 'app-waiting-app',
  imports: [AddressComponent],
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `
    <span [textContent]="name()"></span>
    @if (host(); as where) {
      <span [textContent]="' at '"></span>
      <span class="where">
        <app-address [address]="where" />
        <span [textContent]="end()"></span>
      </span>
    } @else {
      <span [textContent]="end()"></span>
    }
  `,
  styles: `
    .where {
      display: inline-block;
      max-width: 100%;
    }
  `,
})
export class WaitingAppComponent {
  readonly app = input.required<OAuthParams | null>();
  /** The mark that ends the sentence, when this is its last word. */
  readonly end = input('');

  protected readonly name = computed(() => {
    const app = this.app();
    return (app && appName(app)) ?? 'the app';
  });
  protected readonly host = computed(() => {
    const app = this.app();
    return app && otherHost(app, globalThis.location.origin);
  });
}
