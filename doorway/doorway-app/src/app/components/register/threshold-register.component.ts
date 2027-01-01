/**
 * Threshold Register Component
 *
 * Handles new user registration at the doorway.
 * When elohim-app redirects a user here, this component:
 * 1. Reads OAuth params from URL (?client_id, ?redirect_uri, ?response_type, ?state)
 * 2. Shows registration form for the user to create an account
 * 3. Registers auth credentials with doorway (which creates the Holochain
 *    identity — human entry in imagodei zome — server-side)
 * 4. On success, generates authorization code and redirects back to elohim-app
 *    (at another host by way of the sign-in page, which names that host first),
 *    or without an app goes to the page that was asked for, or to /account
 *
 * This enables the thin-federated architecture where any doorway
 * can be an identity provider for elohim-app.
 */

import {
  CUSTOM_ELEMENTS_SCHEMA,
  ChangeDetectorRef,
  Component,
  ElementRef,
  OnInit,
  computed,
  inject,
  signal,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router } from '@angular/router';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom } from 'rxjs';

// Wire shape (/auth/register) is the schema-contract-pinned generated
// contract (auth-wire plan Task 4 — the drifted local duplicate, e.g.
// `expiresAt: string`, was retired).
import type { AuthResponse } from '../../generated/auth-response';
import { gatewayDomain } from '../../core/gateway-domain';
import { AuthStateService } from '../../services/auth-state.service';
import type { OAuthParams } from '../../services/doorway-federation.service';
import { AddressComponent } from '../shared/address.component';
import { ACCOUNT_READY } from '../account/account-ready';
import { livesHere, readTypedAccount, tidyAccount } from '../login/account-name';
import { requestAppCode } from '../login/app-code';
import {
  appHome,
  appName,
  chooseInApp,
  otherHost,
  portalLink,
  portalRequestParams,
  readPortalRequest,
  registerElsewhereLink,
  whyNotApp,
  type PortalRequest,
} from '../login/portal-request';
import {
  MADE_CANNOT_GO_ON,
  MADE_NOT_KEPT,
  registerProblem,
  type PortalProblem,
} from '../login/portal-words';
import { WaitingAppComponent } from '../login/waiting-app.component';

/** Registration form state */
interface RegisterForm {
  displayName: string;
  email: string;
  password: string;
  confirmPassword: string;
}

/** State machine for registration flow */
type RegisterState = 'form' | 'registering' | 'authorizing';

type RegisterView = 'unknown-app' | 'checking' | 'signed-in' | 'form' | 'authorizing';

@Component({
  selector: 'app-threshold-register',
  standalone: true,
  imports: [AddressComponent, FormsModule, WaitingAppComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  host: { '(window:pageshow)': 'onPageShow($event)' },
  template: `
    <div class="portal-page">
      <section class="portal-card" aria-labelledby="threshold-register-title">
        <span class="portal-mark" role="img" aria-label="Elohim"></span>
        <div class="portal-heading">
          <h1 id="threshold-register-title">
            {{ view() === 'signed-in' ? 'Welcome back' : 'Create your account' }}
          </h1>
          @if (view() === 'form') {
            <p>Welcome. This takes a minute.</p>
          }
        </div>

        @if (view() === 'form' && oauthParams()) {
          <p class="portal-context oauth-info">
            Create an account to continue to
            <strong class="app-name"><app-waiting-app [app]="oauthParams()" end="." /></strong>
          </p>
        }

        @if (error()) {
          <div class="error-banner" role="alert" data-testid="threshold-register-error">
            <span>{{ error() }}</span>
            <button
              class="dismiss"
              type="button"
              aria-label="Dismiss this message"
              (click)="clearError()"
              data-testid="threshold-register-error-dismiss"
            >
              <elohim-icon name="close" />
            </button>
          </div>
        }

        @if (view() === 'unknown-app') {
          <div class="portal-choice" data-testid="threshold-register-unknown-app">
            <p role="alert">{{ appProblem() }}</p>
            <a class="btn-secondary" href="/threshold/register">Create an account here anyway</a>
          </div>
        }

        @if (view() === 'checking') {
          <div class="loading-state" role="status">
            <p>Checking whether you’re signed in…</p>
          </div>
        }

        @if (view() === 'signed-in') {
          <div class="portal-choice" data-testid="threshold-register-signed-in">
            <p>
              @if (signedInAs(); as who) {
                You are signed in as
                <strong><app-address [address]="who" /></strong>
              } @else {
                You are signed in at
                <strong>{{ gatewayDomain() }}</strong>
              }
            </p>
            <button
              type="button"
              class="btn-primary"
              data-testid="threshold-register-go-on"
              (click)="goOn()"
            >
              @if (oauthParams()) {
                <span>
                  Continue to
                  <app-waiting-app [app]="oauthParams()" />
                </span>
              } @else {
                {{ request().returnUrl ? 'Continue' : 'Go to your account' }}
              }
            </button>
            <button
              type="button"
              class="portal-link choice-other"
              data-testid="threshold-register-another-account"
              (click)="makeAnotherAccount()"
            >
              Create another account
            </button>
          </div>
        }

        @if (view() === 'form') {
          <form class="portal-form" (ngSubmit)="onSubmit()" [attr.aria-busy]="busy() || null">
            <div class="portal-field">
              <label for="displayName">Your name</label>
              <input
                type="text"
                id="displayName"
                name="displayName"
                data-testid="threshold-register-display-name"
                [(ngModel)]="form.displayName"
                required
                autocomplete="name"
                [readonly]="busy()"
                [attr.aria-invalid]="displayNameError() ? 'true' : null"
                [attr.aria-describedby]="
                  displayNameError() ? 'display-name-error display-name-hint' : 'display-name-hint'
                "
              />
              @if (displayNameError(); as message) {
                <p class="field-error" id="display-name-error">{{ message }}</p>
              }
              <p class="input-hint" id="display-name-hint">
                What people will see. You can change it later.
              </p>
            </div>

            <div class="portal-field">
              <label for="email">Username</label>
              <div class="identifier-wrapper" [class.is-invalid]="usernameError()">
                <input
                  type="text"
                  id="email"
                  name="email"
                  [ngModel]="form.email"
                  (ngModelChange)="onIdentifierChange($event)"
                  (blur)="tidyUsername()"
                  required
                  autocomplete="username"
                  [readonly]="busy()"
                  autocapitalize="none"
                  spellcheck="false"
                  inputmode="text"
                  class="identifier-input"
                  data-testid="threshold-register-email"
                  [attr.aria-invalid]="usernameError() ? 'true' : null"
                  [attr.aria-describedby]="
                    usernameError() ? 'username-error username-hint' : 'username-hint'
                  "
                />
                <!-- Out of the way while the field holds a whole address of its own. -->
                <span
                  class="domain-suffix"
                  data-testid="threshold-register-domain-suffix"
                  aria-hidden="true"
                  [style.display]="form.email.includes('@') ? 'none' : null"
                >
                  &#64;{{ gatewayDomain() }}
                </span>
              </div>
              @if (usernameError(); as message) {
                <p class="field-error" id="username-error">{{ message }}</p>
              }
              <!-- prettier-ignore -->
              <p class="input-hint" id="username-hint">
                Your account will live at <strong>{{ gatewayDomain() }}</strong>.
                Want it somewhere else?
                @if (oauthParams(); as app) {
                  {{ chooseDoorway(app) }}
                } @else {
                  <a class="portal-link" [href]="federatedRegisterUrl()" data-testid="threshold-register-federated">Use a different doorway</a>
                }
              </p>
            </div>

            <div class="portal-field">
              <label for="password">Password</label>
              <input
                type="password"
                id="password"
                name="password"
                [(ngModel)]="form.password"
                required
                minlength="8"
                autocomplete="new-password"
                [readonly]="busy()"
                data-testid="threshold-register-password"
                [attr.aria-invalid]="passwordError() ? 'true' : null"
                [attr.aria-describedby]="
                  passwordError() ? 'password-error password-hint' : 'password-hint'
                "
              />
              @if (passwordError(); as message) {
                <p class="field-error" id="password-error">{{ message }}</p>
              }
              <p class="input-hint" id="password-hint">At least 8 characters.</p>
            </div>

            <div class="portal-field">
              <label for="confirmPassword">Type the password again</label>
              <input
                type="password"
                id="confirmPassword"
                name="confirmPassword"
                [(ngModel)]="form.confirmPassword"
                required
                autocomplete="new-password"
                [readonly]="busy()"
                data-testid="threshold-register-confirm-password"
                [attr.aria-invalid]="confirmError() ? 'true' : null"
                [attr.aria-describedby]="confirmError() ? 'confirm-password-error' : null"
              />
              @if (confirmError(); as message) {
                <p class="field-error" id="confirm-password-error">{{ message }}</p>
              }
            </div>

            <button
              type="submit"
              class="btn-primary"
              data-testid="threshold-register-submit"
              [attr.aria-disabled]="busy() ? 'true' : null"
            >
              {{ busy() ? 'Creating your account…' : 'Create an account' }}
            </button>
          </form>
        }

        @if (view() === 'authorizing') {
          <div class="loading-state" role="status">
            <div class="trace" aria-hidden="true">
              <span></span>
              <span></span>
              <span></span>
            </div>
            <p>
              Taking you to
              <app-waiting-app [app]="oauthParams()" end="…" />
            </p>
          </div>
        }

        @if (view() === 'form' || (view() !== 'unknown-app' && appHome())) {
          <div class="portal-footer">
            @if (view() === 'form') {
              <p>
                Already have an account?
                <a
                  class="portal-link"
                  [href]="loginUrl()"
                  data-testid="threshold-register-login-link"
                >
                  Sign in
                </a>
              </p>
            }
            @if (appHome(); as home) {
              <p>
                <a class="portal-link" [href]="home" data-testid="threshold-register-back-to-app">
                  Back to {{ clientDisplayName() }}
                </a>
              </p>
            }
          </div>
        }
      </section>
    </div>
  `,
  styleUrls: ['../login/portal-choice.css', './threshold-register.component.css'],
})
export class ThresholdRegisterComponent implements OnInit {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly http = inject(HttpClient);
  private readonly authState = inject(AuthStateService);
  private readonly changes = inject(ChangeDetectorRef);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  // State
  readonly state = signal<RegisterState>('form');
  readonly error = signal<string>('');
  /** What brought the person here, read once from the address. */
  readonly request = signal<PortalRequest>({ app: null, returnUrl: null, loginHint: null });
  readonly oauthParams = computed(() => this.request().app);
  /** True once the person has tried to submit — field messages show from then on. */
  readonly attempted = signal(false);
  /** The request is in flight: the button says so and the form holds still. */
  readonly busy = computed(() => this.state() === 'registering');
  /** Signed in already, and asked to make one more account. */
  readonly wantsAnotherAccount = signal(false);

  /** Why the app that asked is offered nothing. */
  readonly appProblem = computed(() => {
    const app = this.oauthParams();
    return app && whyNotApp(app);
  });

  /** The one thing this page shows. */
  readonly view = computed<RegisterView>(() => {
    if (this.appProblem()) return 'unknown-app';
    if (this.state() === 'authorizing') return 'authorizing';
    if (this.state() === 'registering' || this.wantsAnotherAccount()) return 'form';
    // Nobody signed in means nothing to wait for: the form is there at once.
    if (this.authState.isLoading()) return this.authState.storedToken() ? 'checking' : 'form';
    return this.authState.isAuthenticated() ? 'signed-in' : 'form';
  });

  /** Who is signed in here; empty when the doorway could not say. */
  readonly signedInAs = computed(() => this.authState.account()?.identifier ?? '');

  // Form model
  form: RegisterForm = {
    displayName: '',
    email: '',
    password: '',
    confirmPassword: '',
  };

  // Computed values
  /** doorway-alpha.elohim.host --> alpha.elohim.host */
  readonly gatewayDomain = computed(() => gatewayDomain(window.location.hostname));

  readonly clientDisplayName = computed(() => {
    const app = this.oauthParams();
    return (app && appName(app)) ?? 'the app';
  });

  /** The app's own first page, when it is safe to link to. */
  readonly appHome = computed(() => {
    const app = this.oauthParams();
    return app && appHome(app, window.location.origin);
  });

  readonly loginUrl = computed(() => portalLink('login', this.request()));
  readonly federatedRegisterUrl = computed(() => registerElsewhereLink(this.request()));

  ngOnInit(): void {
    const request = readPortalRequest(this.route.snapshot.queryParams);
    this.request.set(request);
    this.form.email = tidyAccount(request.loginHint ?? '', window.location.hostname);
  }

  /** Back can show this page as it was left, on the way to the app: offer the way on again. */
  async onPageShow({ persisted }: PageTransitionEvent): Promise<void> {
    if (!persisted) return;
    const wasLeaving = this.state() === 'authorizing';
    if (wasLeaving) {
      this.form.password = this.form.confirmPassword = '';
      this.attempted.set(false);
      this.wantsAnotherAccount.set(false);
      this.state.set('form');
    }
    await this.authState.init();
    if (wasLeaving) this.focusOn('.portal-choice .btn-primary, #displayName');
  }

  /** How to choose a doorway in the app that waits. */
  chooseDoorway(app: OAuthParams): string {
    return chooseInApp(app, window.location.origin);
  }

  /** Message for the name field, once a submit has been tried. */
  displayNameError(): string | null {
    return this.attempted() && !this.form.displayName.trim() ? 'Tell us what to call you.' : null;
  }

  /** Message for the username field, once a submit has been tried. */
  usernameError(): string | null {
    if (!this.attempted()) return null;
    const account = readTypedAccount(this.form.email);
    if (!account.name) return 'Choose a username.';
    if (/\s/.test(account.name)) return 'A username can’t contain spaces.';
    if (!livesHere(account, window.location.hostname)) {
      return `Accounts made here end in @${this.gatewayDomain()}. Choose only the part before the @.`;
    }
    return null;
  }

  /** Message for the password field, once a submit has been tried. */
  passwordError(): string | null {
    if (!this.attempted()) return null;
    if (!this.form.password) return 'Choose a password.';
    if (this.form.password.length < 8) return 'Use at least 8 characters.';
    return null;
  }

  /** Shown as soon as both password fields are filled and differ. */
  confirmError(): string | null {
    const { password, confirmPassword } = this.form;
    if (password && confirmPassword && password !== confirmPassword) {
      return 'These passwords don’t match.';
    }
    return this.attempted() && !confirmPassword ? 'Type the password again.' : null;
  }

  /** The first field that needs another look, in the order they are read. */
  private firstFieldInError(): string | null {
    if (this.displayNameError()) return '#displayName';
    if (this.usernameError()) return '#email';
    if (this.passwordError()) return '#password';
    return this.confirmError() ? '#confirmPassword' : null;
  }

  /**
   * The button is never disabled, so an incomplete form explains itself instead of
   * looking dead: every refusal here has words beside its field, and takes the person there.
   */
  async onSubmit(): Promise<void> {
    if (this.state() !== 'form') return; // already in flight
    this.attempted.set(true);
    this.error.set('');
    this.tidyUsername();
    const wrong = this.firstFieldInError();
    if (wrong) return this.focusOn(wrong);

    // The doorway creates the Holochain identity INSIDE /auth/register
    // (call_create_human / provision_agent) — there is no client-side identity
    // step to show a spinner for.
    this.state.set('registering');
    const answer = await this.registerCredentials();
    if ('problem' in answer) {
      this.state.set('form');
      this.error.set(answer.problem.message);
      if (answer.problem.field) {
        this.focusOn(`#${answer.problem.field}`);
      } else {
        this.showMessage();
      }
      return;
    }

    await this.enter(answer.session.token).catch((error: unknown) => {
      console.error('[threshold-register] Could not go on after registering:', error);
      this.stay(MADE_CANNOT_GO_ON);
    });
  }

  /** The account is made. Take the person in. */
  private async enter(token: string): Promise<void> {
    if (!this.authState.storeToken(token)) return this.stay(MADE_NOT_KEPT);

    const app = this.oauthParams();
    // An app at another host waits for the button that names it, on the sign-in page.
    if (app && !otherHost(app, window.location.origin)) {
      this.state.set('authorizing');
      const outcome = await requestAppCode(token, app);
      if (outcome.kind === 'ok') {
        window.location.href = outcome.goTo;
        return;
      }
      // The account is made and signed in; only the way to the app failed. The sign-in page
      // offers to continue there, and says what is wrong if it fails again.
    }
    await this.authState.refresh();
    // The page that comes next says that the account is ready, unless it is one they asked for.
    this.goOn(ACCOUNT_READY);
  }

  /**
   * Go to where the person was headed. With an app waiting that is the sign-in page,
   * which asks before it hands anyone over.
   */
  goOn(state?: typeof ACCOUNT_READY): void {
    const request = this.request();
    if (request.app) {
      this.router.navigate(['/login'], { queryParams: portalRequestParams(request), state });
    } else if (request.returnUrl) {
      this.router.navigateByUrl(request.returnUrl);
    } else {
      this.router.navigate(['/account'], { state });
    }
  }

  /** Nothing is on its way any more, and the account is made: say why the person is still here. */
  private stay(why: string): void {
    this.state.set('form');
    this.error.set(why);
    this.showMessage();
  }

  makeAnotherAccount(): void {
    this.wantsAnotherAccount.set(true);
    this.focusOn('#displayName');
  }

  /**
   * Register auth credentials with doorway.
   *
   * The body is camelCase because doorway's `RegisterRequest` is
   * `#[serde(rename_all = "camelCase")]` (doorway-service/src/routes/auth_routes.rs).
   * snake_case keys deserialize into serde defaults — which is how a typed
   * Display Name used to be silently discarded and the profile named after the
   * identifier's local-part instead.
   *
   * `humanId` / `agentPubKey` are sent empty: the doorway mints the Holochain
   * identity itself when they are, so there is nothing for the browser to
   * create first.
   */
  private registerCredentials(): Promise<
    { session: AuthResponse } | { problem: PortalProblem<'email' | 'password'> }
  > {
    return firstValueFrom(
      this.http.post<AuthResponse>('/auth/register', {
        humanId: '',
        agentPubKey: '',
        identifier: readTypedAccount(this.form.email).name,
        identifierType: 'email',
        password: this.form.password,
        displayName: this.form.displayName.trim(),
      })
    ).then(
      session => ({ session }),
      (error: unknown) => ({ problem: registerProblem(error) })
    );
  }

  /** The text is left alone while it is being typed; see {@link tidyUsername}. */
  onIdentifierChange(value: string): void {
    this.form.email = value;
  }

  /**
   * "ada@this-doorway" becomes "ada", once the person has left the field or submitted.
   * An address at another doorway is not accepted here: see {@link usernameError}.
   */
  tidyUsername(): void {
    this.form.email = tidyAccount(this.form.email, window.location.hostname);
  }

  clearError(): void {
    this.error.set('');
  }

  /** On a small screen the button is far below the message: bring the message into view. */
  private showMessage(): void {
    this.changes.detectChanges();
    this.host.nativeElement.querySelector('.error-banner')?.scrollIntoView?.({ block: 'center' });
  }

  /** Draw what just changed first: the message must be there when its field is read out. */
  private focusOn(selector: string): void {
    this.changes.detectChanges();
    this.host.nativeElement.querySelector<HTMLElement>(selector)?.focus();
  }
}
