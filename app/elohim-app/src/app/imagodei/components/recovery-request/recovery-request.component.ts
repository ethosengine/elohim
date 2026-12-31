/**
 * RecoveryRequestComponent — what to do when you cannot get into your account.
 *
 * It says only what is true today. No server answers a recovery request yet:
 * the doorway's `POST /auth/recover-custody` replies 501, and only for people
 * whose own device holds their key. A hosted person's password lives with their
 * doorway, so the people who run that doorway are the ones who can help. When
 * recovery by trusted people is built, its flow starts here
 * (RecoveryCoordinatorService holds the client side).
 */

import 'elohim-core/register';

import { Component, computed, inject, CUSTOM_ELEMENTS_SCHEMA } from '@angular/core';
import { RouterModule } from '@angular/router';

import { DoorwayRegistryService } from '../../services/doorway-registry.service';

@Component({
  selector: 'app-recovery-request',
  standalone: true,
  imports: [RouterModule],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <div class="page el-page el-page--reading">
      <elohim-page-header>
        <a slot="back" routerLink="/identity/login">Sign in</a>
        <h1 slot="heading">Can't get into your account?</h1>
        <p slot="purpose">
          We can't restore an account from this page yet. Here is what you can do today, depending
          on where your account is kept.
        </p>
      </elohim-page-header>

      <section class="panel" aria-labelledby="doorway-heading">
        <h2 id="doorway-heading">Your account is kept by a doorway</h2>
        <p>
          If you sign in with a password, your doorway keeps it. We never see it, so we can't reset
          it. The people who run your doorway can help you back in.
        </p>
        @if (doorway(); as d) {
          <p data-testid="recovery-doorway">Your doorway is {{ d }}.</p>
        } @else {
          <p>Your doorway is the part of your address after the &#64;.</p>
        }
      </section>

      <section class="panel" aria-labelledby="device-heading">
        <h2 id="device-heading">Your account is kept on your own device</h2>
        <p>
          Use another device that is already signed in, if you have one. Getting back in with the
          help of people you trust is planned and not built yet.
        </p>
      </section>
    </div>
  `,
  styleUrl: '../identity-page.css',
})
export class RecoveryRequestComponent {
  private readonly registry = inject(DoorwayRegistryService);

  /** The doorway this app knows the person by, and who runs it when it says so. */
  readonly doorway = computed(() => {
    const doorway = this.registry.selected()?.doorway;
    if (!doorway) return null;
    const { hostname } = new URL(doorway.url);
    return doorway.operator ? `${hostname}, run by ${doorway.operator}` : hostname;
  });
}
