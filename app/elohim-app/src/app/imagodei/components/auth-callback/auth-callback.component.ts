/**
 * AuthCallbackComponent (Lit wrapper).
 *
 * Renders <elohim-imagodei-oauth-callback> with code + state extracted from
 * the URL query params and the exchangeCode callback wired to OAuthAuthProvider.
 *
 * All visual states (exchanging skeleton, done, error) are owned by the Lit
 * element. This Angular bridge owns:
 *   - Extracting code / state / provider from ActivatedRoute snapshot
 *   - Delegating the actual code exchange to OAuthAuthProvider.handleCallback
 *   - Calling AuthService.setAuthFromResult on success
 *   - Carrying a visitor session onto the freshly authenticated profile
 *   - Navigating to the stored return URL (or /lamad) after success
 *   - Saying in plain words why someone is not signed in, with a way to try again
 *
 * The visitor→hosted upgrade lands HERE, not at a registration form: the human
 * created their account at the doorway's own portal, so the only thing left is
 * to apply what their visitor session already knew about them.
 *
 * Per design spec §1.1, this is the cleanup that achieves "ZERO third portal"
 * — the Lit element is the sole visual surface; the Angular component is a
 * thin bridge.
 */

import { CommonModule } from '@angular/common';
import {
  AfterViewInit,
  Component,
  CUSTOM_ELEMENTS_SCHEMA,
  ElementRef,
  OnInit,
  ViewChild,
  computed,
  inject,
  signal,
} from '@angular/core';
import { ActivatedRoute, RouterModule } from '@angular/router';
import 'elohim-imagodei/register';

import { EprNavService } from '@app/elohim/services/epr-nav.service';

import { type AuthFailure, type AuthResult } from '../../models/auth.model';
import { AuthService } from '../../services/auth.service';
import { OAuthAuthProvider } from '../../services/providers/oauth-auth.provider';
import { SessionMigrationService } from '../../services/session-migration.service';
import { titleShown } from '../../services/title-shown';

@Component({
  selector: 'app-auth-callback',
  standalone: true,
  imports: [CommonModule, RouterModule],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  template: `
    @if (problem(); as text) {
      <main id="main-content" tabindex="-1">
        <h1>{{ heading() }}</h1>
        <p role="alert">{{ text }}</p>
        <p class="actions">
          <a class="primary" routerLink="/identity/login" [queryParams]="retryParams()">
            Try again
          </a>
          <a routerLink="/">Go to the home page</a>
        </p>
      </main>
    } @else {
      <main id="main-content" tabindex="-1">
        <h1>{{ heading() }}</h1>
        <elohim-imagodei-oauth-callback
          #cb
          [attr.code]="code()"
          [attr.state]="state()"
          [attr.provider-label]="providerLabel()"
          (success)="onSuccess($event)"
          (error)="onError($event)"
        ></elohim-imagodei-oauth-callback>
      </main>
    }
  `,
  styles: [
    `
      main {
        display: grid;
        gap: var(--el-space-md);
        max-inline-size: 448px;
        margin-inline: auto;
        padding: clamp(4rem, 12vh, 8rem) var(--el-space-md) var(--el-space-lg);
      }

      main:focus {
        outline: none;
      }

      h1,
      p {
        margin: 0;
      }

      h1 {
        font-family: var(--el-font-display);
        font-size: 2rem;
        font-weight: 600;
        line-height: 1.15;
      }

      p {
        line-height: 1.6;
      }

      .actions {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: var(--el-space-sm) var(--el-space-md);
      }

      a {
        color: var(--el-link);
      }

      .primary {
        display: inline-flex;
        align-items: center;
        min-block-size: 2.75rem;
        padding-inline: var(--el-space-md);
        border-radius: var(--el-radius-md);
        background: var(--el-action);
        color: var(--el-on-action);
        text-decoration: none;
      }

      .primary:hover {
        background: var(--el-action-hover);
      }

      a:focus-visible {
        outline: 2px solid var(--el-focus-ring);
        outline-offset: 2px;
      }
    `,
  ],
})
export class AuthCallbackComponent implements OnInit, AfterViewInit {
  private readonly route = inject(ActivatedRoute);
  private readonly nav = inject(EprNavService);
  private readonly oauth = inject(OAuthAuthProvider);
  private readonly authService = inject(AuthService);
  private readonly migration = inject(SessionMigrationService);

  readonly code = signal('');
  readonly state = signal('');
  readonly providerLabel = signal('');

  /** Why the person is not signed in, in their words, or null while there is no problem. */
  readonly problem = signal<string | null>(null);

  readonly heading = computed(() =>
    this.problem() ? 'Sign-in was not finished' : 'Signing you in'
  );

  /** Takes the person back to sign-in with their destination intact. */
  readonly retryParams = signal<Record<string, string>>({});

  /** The account the doorway issued, used to spot a defaulted display name. */
  private readonly identifier = signal('');

  /** Why the exchange failed, for choosing the words. */
  private failure: AuthFailure['code'];

  @ViewChild('cb') cbRef?: ElementRef<HTMLElement>;

  constructor() {
    titleShown(this.heading);
  }

  ngOnInit(): void {
    const qp = this.route.snapshot.queryParamMap;
    this.code.set(qp.get('code') ?? '');
    this.state.set(qp.get('state') ?? '');
    this.providerLabel.set(qp.get('provider') ?? '');

    // Without both there is nothing to exchange: they cancelled at the doorway,
    // or opened this address by itself. The element would wait for ever.
    if (qp.get('error')) {
      this.fail('You came back from your doorway without signing in. Nothing was changed.');
    } else if (!this.code() || !this.state()) {
      this.fail('This page finishes a sign-in, and there is none under way.');
    }
  }

  ngAfterViewInit(): void {
    if (!this.cbRef) return;

    // Wire the Lit element's imperative exchangeCode callback. The element calls
    // this with (code, state) and expects Promise<{ session: unknown }>.
    (this.cbRef.nativeElement as unknown as Record<string, unknown>)['exchangeCode'] = async (
      code: string,
      state: string
    ): Promise<{ session: AuthResult }> => {
      const result = await this.oauth.handleCallback(code, state);

      if (!result.success) {
        // Clear URL params before surfacing the error through the element's
        // error state (the element catches the rejection).
        this.oauth.clearCallbackParams();
        this.failure = result.code;
        throw new Error(result.error);
      }

      // Persist auth state before the success event fires so the rest of the
      // app is already authenticated when we navigate.
      this.authService.setAuthFromResult(result);
      this.identifier.set(result.identifier ?? '');
      this.oauth.clearCallbackParams();

      return { session: result };
    };
  }

  async onSuccess(_e: Event): Promise<void> {
    // A visitor who just made an account at their doorway keeps what they did
    // as a visitor: display name, bio, interests, and their learning progress.
    // `canMigrate()` is exactly "is there a visitor session"; a failure here is
    // never a reason to strand the human on the callback page.
    if (this.migration.canMigrate()) {
      const result = await this.migration.applySessionToProfile(this.identifier());
      if (!result.success) {
        console.warn('[AuthCallback] Session could not be carried over:', result.error);
      }
    }

    const returnUrl = this.oauth.consumeReturnUrl() ?? '/lamad'; // route-literal-ok: default post-auth return mount (bundle nav target), not a minted content link
    // Lamad is a separately served bundle: the shared seam performs its load.
    this.nav.navigate(returnUrl);
  }

  onError(e: Event): void {
    const detail = (e as CustomEvent<{ reason: string; recoverable: boolean }>).detail;

    console.error('OAuth callback error:', detail.reason);
    this.fail(problemWords(this.failure));
  }

  private fail(text: string): void {
    const returnUrl = this.oauth.peekReturnUrl();
    this.retryParams.set(returnUrl ? { returnUrl } : {});
    this.problem.set(text);
  }
}

/** Why the sign-in was not finished. The doorway's own words are never shown. */
function problemWords(failure: AuthFailure['code']): string {
  switch (failure) {
    // The code went unanswered, or the doorway had trouble of its own.
    case 'NETWORK_ERROR':
      return 'Your doorway could not finish signing you in just now. Check your connection, then try again.';
    // Found here, before the doorway was asked anything.
    case 'VALIDATION_ERROR':
      return 'This sign-in was not started in this tab, or it is already finished. Try again to start a fresh one.';
    case 'TOKEN_EXPIRED':
      return 'This sign-in took too long. Try again to start a fresh one.';
    default:
      return 'Your doorway did not accept this sign-in. It may have taken too long, or the page was opened twice. Try again to start a fresh one.';
  }
}
