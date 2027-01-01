import 'elohim-core/register';

import { CUSTOM_ELEMENTS_SCHEMA, Component, inject } from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';

import { safeReturnUrl } from '@app/imagodei/services/return-address';

/**
 * Where someone lands when their link named a doorway this app does not trust.
 * The sign-in page cannot say it: it sends people on to their doorway at once.
 */
@Component({
  selector: 'app-sign-in-link',
  standalone: true,
  imports: [RouterLink],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    <div class="page el-page el-page--reading">
      <elohim-page-header>
        <h1 slot="heading">Sign in to your account</h1>
      </elohim-page-header>
      <elohim-state-panel state="not-permitted" data-testid="sign-in-link-refused">
        <h2 slot="heading">That link could not sign you in</h2>
        <p>
          We could not confirm that the link came from your doorway, so please sign in yourself.
        </p>
        <a slot="action" routerLink="/identity/login" [queryParams]="{ returnUrl }">Sign in</a>
      </elohim-state-panel>
    </div>
  `,
  styleUrl: '../../../imagodei/components/identity-page.css',
})
export class SignInLinkComponent {
  /** The page they were on their way to. */
  readonly returnUrl =
    safeReturnUrl(inject(ActivatedRoute).snapshot.queryParamMap.get('returnUrl')) ?? '/account';
}
