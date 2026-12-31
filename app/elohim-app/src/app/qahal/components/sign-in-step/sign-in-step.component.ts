import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component, inject, input } from '@angular/core';
import { Router, RouterLink } from '@angular/router';

/**
 * Stands where a control would be when nobody is signed in: what the person can
 * do once they are, and the way there and back.
 */
@Component({
  selector: 'app-sign-in-step',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink],
  template: `
    <elohim-state-panel state="not-permitted" [attr.compact]="compact() ? '' : null">
      <h2 slot="heading">{{ heading() }}</h2>
      <p>{{ reason() }}</p>
      <a
        slot="action"
        routerLink="/identity/login"
        [queryParams]="{ returnUrl: router.url }"
        data-testid="sign-in-step"
      >
        Sign in
      </a>
    </elohim-state-panel>
  `,
})
export class SignInStepComponent {
  protected readonly router = inject(Router);

  readonly heading = input.required<string>();
  readonly reason = input('What you say here is kept under your own name.');
  readonly compact = input(false);
}
