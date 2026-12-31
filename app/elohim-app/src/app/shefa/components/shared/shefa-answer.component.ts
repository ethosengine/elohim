import {
  ChangeDetectionStrategy,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  computed,
  inject,
  input,
  output,
} from '@angular/core';
import { Router, RouterLink } from '@angular/router';

import 'elohim-core/register';

import type { FailureKind } from '@app/elohim/utils';

/** What a page is waiting for, or why it has nothing to show. */
export type ShefaAnswer = 'loading' | FailureKind;

/**
 * What stands in a Shefa page's place while there is nothing to show: it is on
 * its way, nobody is signed in, the person may not see it, or it did not arrive.
 *
 * `subject` completes "Sign in to see …" and "We couldn't load …", for example
 * "your devices".
 */
/** The panel to show for each answer, how its heading starts, and what it says. */
const WHY: Record<ShefaAnswer, { state: string; heading: string; body: string }> = {
  loading: { state: 'loading', heading: 'Loading', body: '' },
  'not-signed-in': { state: 'not-permitted', heading: 'Sign in to see', body: '' },
  'not-permitted': {
    state: 'not-permitted',
    heading: 'This is not open to you yet',
    body: 'The node you are connected to answered that this account may not read this.',
  },
  'not-found': {
    state: 'could-not-load',
    heading: "We couldn't find",
    body: 'The node you are connected to answered that it does not have this.',
  },
  'could-not-load': {
    state: 'could-not-load',
    heading: "We couldn't load",
    body: 'The node you are connected to did not answer. Nothing you keep has changed.',
  },
};

@Component({
  selector: 'app-shefa-answer',
  standalone: true,
  imports: [RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <elohim-state-panel [attr.state]="why().state" (retry)="retry.emit()">
      <h2 slot="heading">
        {{ why().heading }} {{ answer() === 'not-permitted' ? '' : subject() }}
      </h2>
      @if (answer() === 'not-signed-in' ? signedOutWords() : why().body; as words) {
        <p>{{ words }}</p>
      }
      @if (answer() === 'not-signed-in') {
        <a slot="action" routerLink="/identity/login" [queryParams]="{ returnUrl: router.url }">
          Sign in
        </a>
      }
      @if (answer() === 'not-permitted') {
        <a slot="action" routerLink="/identity/profile" fragment="network">
          See where your account lives
        </a>
      }
    </elohim-state-panel>
  `,
  styles: ':host { display: block; }',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ShefaAnswerComponent {
  protected readonly router = inject(Router);

  readonly answer = input.required<ShefaAnswer>();
  readonly subject = input.required<string>();
  /** One sentence on what a signed-in person finds here. */
  readonly signedOutWords = input('');

  /** The person asked to try again. */
  readonly retry = output();

  protected readonly why = computed(() => WHY[this.answer()]);
}
