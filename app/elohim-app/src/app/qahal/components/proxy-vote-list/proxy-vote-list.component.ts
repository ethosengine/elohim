import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component, inject } from '@angular/core';
import { RouterLink } from '@angular/router';

import { SignedInPersonService } from '@app/elohim/services/signed-in-person.service';

import { SignInStepComponent } from '../sign-in-step/sign-in-step.component';

/**
 * Votes an agent cast in your name.
 *
 * The node can list the votes on one proposal and has no list for one person, so there
 * is nothing true to show here yet. The page says that and asks the node nothing.
 */
@Component({
  selector: 'app-proxy-vote-list',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  imports: [RouterLink, SignInStepComponent],
  template: `
    <elohim-page-header>
      <h1 slot="heading">Votes cast for you</h1>
      <p slot="purpose">
        This page will show any vote an agent casts in your name, and why it voted that way.
      </p>
    </elohim-page-header>

    @if (me.isSignedIn()) {
      <elohim-state-panel state="not-built">
        <h2 slot="heading">This page is not built yet</h2>
        <p>
          We cannot look up the votes cast in your name, so we cannot tell you whether there are
          any.
        </p>
        <a slot="action" routerLink="/community">Go to Community</a>
      </elohim-state-panel>
    } @else {
      <app-sign-in-step
        heading="Sign in to see votes cast for you"
        reason="They are yours, so we need to know who you are. The list itself is not built yet."
      />
    }
  `,
})
export class ProxyVoteListComponent {
  protected readonly me = inject(SignedInPersonService);
}
