/**
 * Threshold Login Component
 *
 * Handles OAuth authorization at the doorway.
 * When elohim-app redirects a user here, this component:
 * 1. Reads OAuth params from URL (?client_id, ?redirect_uri, ?response_type, ?state)
 * 2. Shows login form for the user to authenticate — or, when this portal
 *    already holds a hosted human's session, offers one click to continue as
 *    them (the click is the consent; nothing is handed over without it). With
 *    no app asking, someone already signed in is offered their account instead
 * 3. On success, generates authorization code and redirects back to elohim-app
 *    (at another host only after a button that names that host has been pressed),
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
  afterNextRender,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';
import { Location } from '@angular/common';
import { FormsModule } from '@angular/forms';
import { Title } from '@angular/platform-browser';
import { ActivatedRoute, Router } from '@angular/router';
import { HttpClient } from '@angular/common/http';
import { firstValueFrom, from, timeout } from 'rxjs';

// Wire shapes (/auth/login, /auth/session-token) are the schema-contract-
// pinned generated contracts (auth-wire plan Task 4 — the drifted local
// duplicates, e.g. `expiresAt: string`, were retired).
import type { AuthResponse } from '../../generated/auth-response';
import type { SessionTokenResponse } from '../../generated/session-token-response';
import { gatewayDomain } from '../../core/gateway-domain';
import { settle } from '../../core/read/read';
import { AuthStateService } from '../../services/auth-state.service';
import { takeAccountReady } from '../account/account-ready';
import { AddressComponent } from '../shared/address.component';
import {
  DoorwayFederationService,
  doorwayGateway,
  type FederationDoorway,
  type OAuthParams,
} from '../../services/doorway-federation.service';
import { IDENTITY_ELEMENTS } from '../../elements/identity-elements';
import { type WitnessStep, withStepState } from 'elohim-imagodei/witness-step';
import { DEVICE_CONSENT_PATH } from '../consent/device-consent-path';

import {
  doorwayHost,
  livesHere,
  readTypedAccount,
  servesAccountsAt,
  tidyAccount,
  type TypedAccount,
} from './account-name';
import { requestAppCode } from './app-code';
import {
  appHome,
  appName,
  chooseInApp,
  otherHost,
  portalLink,
  readPortalRequest,
  whyNotApp,
  type PortalRequest,
} from './portal-request';
import {
  ACCOUNT_GONE,
  APP_REFUSED,
  CANNOT_GO_ON,
  CONTINUE_UNREACHABLE,
  NOT_KEPT,
  SESSION_ENDED,
  SIGNED_IN_CHANGED,
  SIGNED_OUT_ELSEWHERE,
  signInProblem,
  type PortalProblem,
} from './portal-words';
import { WaitingAppComponent } from './waiting-app.component';

/** The one thing that is true while sign-in is in flight: the doorway checks the password. */
const DOORWAY_CHECK = 'doorway-check';

/** The control that takes a person on: the main button of an offer, or the first field. */
const NEXT_STEP = '.portal-choice .btn-primary, .portal-choice .btn-secondary, #identifier';

/** What is known about an account address that is not this doorway's. */
interface Elsewhere {
  /** The part after the @. */
  host: string;
  /**
   * The one listed doorway that keeps accounts there. No link while an app waits: its request
   * is for this doorway, and only the app can start one with another.
   */
  doorway: { address: string; link: string | null } | null;
  /** More than one listed doorway says it does, and the address does not settle it. */
  contested?: boolean;
  /** The doorways could not be read, so nobody knows. */
  unread?: boolean;
}

/** How long the list of doorways may take before the page says it could not look. */
const LOOKUP_WAIT_MS = 8000;

/** Login form state */
interface LoginForm {
  identifier: string;
  password: string;
}

/** State machine for login flow */
type LoginState = 'form' | 'authenticating' | 'authorizing';

type LoginView =
  | 'unknown-app'
  | 'checking'
  | 'unread'
  | 'continue'
  | 'signed-in'
  | 'form'
  | 'authorizing';

@Component({
  selector: 'app-threshold-login',
  standalone: true,
  imports: [AddressComponent, FormsModule, WaitingAppComponent],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  host: { '(window:pageshow)': 'onPageShow($event)' },
  template: `
    <div class="portal-page">
      <section class="portal-card" aria-labelledby="threshold-login-title">
        <span class="portal-mark" role="img" aria-label="Elohim"></span>
        <div class="portal-heading">
          <h1 id="threshold-login-title">
            @if (goingOn()) {
              Continue to
              <app-waiting-app [app]="oauthParams()" />
            } @else {
              {{ heading() }}
            }
          </h1>
          @if (view() === 'form' && !endedText()) {
            <p>Welcome back.</p>
          }
        </div>

        @if (view() === 'form' && oauthParams()) {
          <p class="portal-context oauth-info">
            Sign in to continue to
            <strong class="app-name"><app-waiting-app [app]="oauthParams()" end="." /></strong>
          </p>
        } @else if (view() === 'form' && returningToDeviceConsent()) {
          <p class="portal-context" data-testid="threshold-device-consent-context">
            Sign in to review a device that is asking to act for you.
          </p>
        }

        @if (error()) {
          <div class="error-banner" role="alert" data-testid="threshold-error">
            <span id="threshold-error-text">{{ error() }}</span>
            <button
              class="dismiss"
              type="button"
              aria-label="Dismiss this message"
              (click)="clearError()"
              data-testid="threshold-error-dismiss"
            >
              <elohim-icon name="close" />
            </button>
          </div>
        } @else if (view() === 'form' && endedText()) {
          <p class="portal-context" role="alert" data-testid="threshold-session-ended">
            {{ endedText() }}
          </p>
        }

        @switch (view()) {
          @case ('unknown-app') {
            <div class="portal-choice" data-testid="threshold-unknown-app">
              <p role="alert">{{ appRefused() ? appRefusedText : appProblem() }}</p>
              <a class="btn-secondary" href="/threshold/login">Go to this doorway’s own sign-in</a>
            </div>
          }
          @case ('checking') {
            <div class="loading-state" role="status">
              <p>Checking whether you’re signed in…</p>
            </div>
          }
          @case ('unread') {
            <div class="portal-choice" data-testid="threshold-account-unread">
              <p role="alert">
                You are signed in, but we couldn’t load your account.
                {{ triedAgain() ? 'We tried again just now, and it still didn’t load.' : '' }}
              </p>
              <button
                type="button"
                class="btn-primary"
                data-testid="threshold-retry"
                [attr.aria-disabled]="rereading() ? 'true' : null"
                (click)="readAccountAgain()"
              >
                {{ rereading() ? 'Trying again…' : 'Try again' }}
              </button>
              <button
                type="button"
                class="portal-link choice-other"
                data-testid="threshold-use-another-account"
                (click)="useAnotherAccount()"
              >
                Use a different account
              </button>
            </div>
          }
          @case ('continue') {
            <div class="portal-choice" data-testid="threshold-continue">
              @if (justMade()) {
                <p id="threshold-account-ready">Your account is ready.</p>
              }
              <p>
                Signed in as
                <strong data-testid="threshold-continue-identifier">
                  <app-address [address]="signedInAs()" />
                </strong>
              </p>
              <button
                type="button"
                class="btn-primary"
                data-testid="threshold-continue-submit"
                [attr.aria-describedby]="justMade() ? 'threshold-account-ready' : null"
                (click)="onContinue()"
              >
                <span>
                  Continue to
                  <app-waiting-app [app]="oauthParams()" />
                </span>
              </button>
              <button
                type="button"
                class="portal-link choice-other"
                data-testid="threshold-use-another-account"
                (click)="useAnotherAccount()"
              >
                Use a different account
              </button>
            </div>
          }
          @case ('signed-in') {
            <div class="portal-choice" data-testid="threshold-signed-in">
              <p>
                You are signed in as
                <strong><app-address [address]="signedInAs()" /></strong>
              </p>
              <button
                type="button"
                class="btn-primary"
                data-testid="threshold-go-on"
                (click)="goOn()"
              >
                {{ request().returnUrl ? 'Continue' : 'Go to your account' }}
              </button>
              <button
                type="button"
                class="portal-link choice-other"
                data-testid="threshold-use-another-account"
                (click)="useAnotherAccount()"
              >
                Use a different account
              </button>
            </div>
          }
          @case ('form') {
            <form class="portal-form" (ngSubmit)="onSubmit()" [attr.aria-busy]="busy() || null">
              <div class="portal-field">
                <label for="identifier">Username</label>
                <div class="identifier-wrapper" [class.is-invalid]="identifierError()">
                  <input
                    type="text"
                    id="identifier"
                    name="identifier"
                    data-testid="threshold-identifier"
                    [ngModel]="form.identifier"
                    (ngModelChange)="onIdentifierChange($event)"
                    (blur)="tidyIdentifier()"
                    required
                    autocomplete="username"
                    autocapitalize="none"
                    spellcheck="false"
                    inputmode="text"
                    class="identifier-input"
                    [readonly]="busy()"
                    [attr.aria-invalid]="identifierError() ? 'true' : null"
                    [attr.aria-describedby]="identifierHelp()"
                  />
                  <!-- Out of the way while the field holds a whole address of its own. -->
                  <span
                    class="domain-suffix"
                    data-testid="threshold-domain-suffix"
                    aria-hidden="true"
                    [style.display]="form.identifier.includes('@') ? 'none' : null"
                  >
                    &#64;{{ gatewayDomain() }}
                  </span>
                </div>
                @if (identifierError(); as message) {
                  <p class="field-error" id="identifier-error">
                    {{ message }}
                    @if (elsewhere()?.doorway; as there) {
                      @if (there.link) {
                        <a
                          class="portal-link"
                          [href]="there.link"
                          data-testid="threshold-other-doorway"
                        >
                          Sign in at {{ there.address }}
                        </a>
                      }
                    }
                  </p>
                }
                @if (!elsewhere()?.doorway) {
                  <!-- prettier-ignore -->
                  <p class="input-hint" id="identifier-hint">
                    This doorway keeps accounts at <strong>{{ gatewayDomain() }}</strong>.
                    Account somewhere else?
                    @if (oauthParams(); as app) {
                      {{ chooseDoorway(app) }}
                    } @else {
                      <a class="portal-link" [href]="federatedLoginUrl()" data-testid="threshold-different-doorway-hint">Use a different doorway</a>
                    }
                  </p>
                }
              </div>

              <div class="portal-field">
                <label for="password">Password</label>
                <input
                  type="password"
                  id="password"
                  name="password"
                  data-testid="threshold-password"
                  [(ngModel)]="form.password"
                  required
                  autocomplete="current-password"
                  [readonly]="busy()"
                  [attr.aria-invalid]="passwordError() ? 'true' : null"
                  [attr.aria-describedby]="passwordError() ? 'password-error' : null"
                />
                @if (passwordError(); as message) {
                  <p class="field-error" id="password-error">{{ message }}</p>
                }
              </div>

              <button
                type="submit"
                class="btn-primary"
                data-testid="threshold-submit"
                [attr.aria-disabled]="busy() || lookingFor() ? 'true' : null"
              >
                {{ busy() ? 'Signing in…' : lookingFor() ? lookingText : 'Sign in' }}
              </button>
              <!-- Always here, so that a change of its words is read out. -->
              <span class="sr-only" role="status">{{ lookingFor() ? lookingText : '' }}</span>

              <!-- Only after a submit, and only once the element has loaded while
                   the request is still in flight. It never delays navigation. -->
              @if (trailSteps(); as steps) {
                @if (trailElementReady()) {
                  <elohim-imagodei-witness-trail
                    class="portal-trail"
                    data-testid="threshold-witness-trail"
                    layout="list"
                    [steps]="steps"
                    [attr.reveal-after-ms]="trailRevealAfterMs()"
                  ></elohim-imagodei-witness-trail>
                }
              }

              <details class="portal-help" data-testid="threshold-cannot-get-in">
                <summary>Can’t get into your account?</summary>
                <p>
                  This doorway can’t reset a password or give an account back yet. Ask the people
                  who run {{ gatewayDomain() }} for help.
                </p>
              </details>
            </form>
          }
          @case ('authorizing') {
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
        }

        @if (view() === 'form' || (view() !== 'unknown-app' && appHome())) {
          <div class="portal-footer">
            @if (view() === 'form') {
              <p>
                New here?
                <a class="portal-link" [href]="registerUrl()" data-testid="threshold-register-link">
                  Create an account
                </a>
              </p>
            }
            @if (appHome(); as home) {
              <p>
                <a class="portal-link" [href]="home" data-testid="threshold-back-to-app">
                  Back to {{ clientDisplayName() }}
                </a>
              </p>
            }
          </div>
        }
      </section>
    </div>
  `,
  styleUrls: ['./portal-choice.css', './threshold-login.component.css'],
})
export class ThresholdLoginComponent implements OnInit {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly http = inject(HttpClient);
  private readonly federation = inject(DoorwayFederationService);
  private readonly loadElements = inject(IDENTITY_ELEMENTS);
  private readonly changes = inject(ChangeDetectorRef);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  readonly authState = inject(AuthStateService);

  // State
  readonly state = signal<LoginState>('form');
  readonly error = signal<string>('');
  /** What brought the person here, read once from the address. */
  readonly request = signal<PortalRequest>({ app: null, returnUrl: null, loginHint: null });
  readonly oauthParams = computed(() => this.request().app);
  /** True once the person has tried to submit — field messages show from then on. */
  readonly attempted = signal(false);
  /** The request is in flight: the button says so and the form holds still. */
  readonly busy = computed(() => this.state() === 'authenticating');
  /** What the witness trail shows; null until the person submits. */
  readonly trailSteps = signal<WitnessStep[] | null>(null);
  /** The trail element registered while a request was in flight. */
  readonly trailElementReady = signal(false);
  /** How long the live trail waits before showing (the dev preview pins it to 0). */
  readonly trailRevealAfterMs = signal(400);
  /** The person asked to sign in as someone other than whoever is signed in here. */
  readonly choseAnotherAccount = signal(false);
  /** The sign-in that the password given on this page made. */
  private readonly passwordSignIn = signal<string | null>(null);
  /** The person comes from making this account. Said once. */
  readonly justMade = signal(takeAccountReady(inject(Location)));
  /** The address in the name field belongs to another doorway, or to none this one knows. */
  readonly elsewhere = signal<Elsewhere | null>(null);
  /** The address whose doorway is being looked up since the button was pressed. */
  readonly lookingFor = signal<string | null>(null);
  /** The doorway itself refused the app or its return address. */
  readonly appRefused = signal(false);
  /** The account is being asked for again, after it could not be read. */
  readonly rereading = signal(false);
  readonly triedAgain = signal(false);

  readonly appRefusedText = APP_REFUSED;
  readonly lookingText = 'Looking for your doorway…';

  /** Why nobody is signed in any more, when this doorway said so. */
  readonly endedText = computed(() => {
    if (this.authState.accountGone()) return ACCOUNT_GONE;
    return this.authState.sessionEnded() ? SESSION_ENDED : '';
  });

  /** Why the app that asked is offered nothing, seen from its request alone. */
  readonly appProblem = computed(() => {
    const app = this.oauthParams();
    return app && whyNotApp(app);
  });
  /** The app's host, when it is not on this page's own origin. */
  private readonly appHost = computed(() => {
    const app = this.oauthParams();
    return app && otherHost(app, window.location.origin);
  });

  /** The one thing this page shows. */
  readonly view = computed<LoginView>(() => {
    const app = this.oauthParams();
    if (this.appRefused() || this.appProblem()) return 'unknown-app';
    if (this.state() === 'authorizing') return 'authorizing';
    if (this.state() === 'authenticating' || this.choseAnotherAccount()) return 'form';
    // Nobody signed in means nothing to wait for: the form is there at once.
    if (this.authState.isLoading()) return this.authState.storedToken() ? 'checking' : 'form';
    if (!this.authState.isAuthenticated()) return 'form';
    if (this.authState.accountUnread()) return 'unread';
    if (app) {
      // Stewards are not offered the one click: their own portal answers for their key, and
      // the form's sign-in hands them to it. After that sign-in there is nothing more to ask for.
      const signIn = this.authState.signIn();
      const gavePassword = signIn !== null && signIn === this.passwordSignIn();
      return this.authState.isSteward() && !gavePassword ? 'form' : 'continue';
    }
    // Someone signed in comes here from a device approval only to prove it is still them.
    return this.returningToDeviceConsent() ? 'form' : 'signed-in';
  });

  /** An app is waiting and someone is signed in, so this is not about signing in any more. */
  readonly goingOn = computed(
    () => this.view() === 'continue' || (this.view() === 'authorizing' && !!this.oauthParams())
  );
  /** What this page is for: also its name in the tab. */
  private readonly purpose = computed(() => {
    if (!this.goingOn()) return 'Sign in';
    const host = this.appHost();
    return `Continue to ${this.clientDisplayName()}${host ? ` at ${host}` : ''}`;
  });
  readonly heading = computed(() =>
    this.view() === 'signed-in' || this.view() === 'unread' ? 'Welcome back' : 'Sign in'
  );

  /** Who is signed in here. */
  readonly signedInAs = computed(() => this.authState.account()?.identifier ?? '');

  // Form model
  form: LoginForm = {
    identifier: '',
    password: '',
  };

  // Computed values
  /** doorway-alpha.elohim.host --> alpha.elohim.host */
  readonly gatewayDomain = computed(() => gatewayDomain(window.location.hostname));

  /** Coming here on the way to approving a device: say so above the form. */
  readonly returningToDeviceConsent = computed(
    () => this.request().returnUrl?.startsWith(DEVICE_CONSENT_PATH) ?? false
  );

  readonly clientDisplayName = computed(() => {
    const app = this.oauthParams();
    return (app && appName(app)) ?? 'the app';
  });

  /** The app's own first page, when it is safe to link to. */
  readonly appHome = computed(() => {
    const app = this.oauthParams();
    return app && appHome(app, window.location.origin);
  });

  readonly registerUrl = computed(() => portalLink('register', this.request()));
  readonly federatedLoginUrl = computed(() => portalLink('doorways', this.request()));

  constructor() {
    const title = inject(Title);
    effect(() => title.setTitle(`${this.purpose()} | Elohim doorway`));
    afterNextRender(() => {
      if (this.justMade()) this.focusOn(NEXT_STEP);
    });
  }

  ngOnInit(): void {
    const request = readPortalRequest(this.route.snapshot.queryParams);
    this.request.set(request);
    if (request.loginHint) {
      const handedOver = tidyAccount(request.loginHint, window.location.hostname);
      this.form.identifier = handedOver;
      void this.findElsewhere(readTypedAccount(handedOver)).then(found => {
        // The person may have typed another name while the doorways were being read, or
        // pressed the button, which looks for itself.
        if (this.form.identifier === handedOver && !this.attempted()) this.elsewhere.set(found);
      });
    }
  }

  /** Back can show this page as it was left, on the way to the app: offer the way on again. */
  async onPageShow({ persisted }: PageTransitionEvent): Promise<void> {
    if (!persisted) return;
    const wasLeaving = this.state() === 'authorizing';
    if (wasLeaving) {
      this.justMade.set(false);
      this.form.password = '';
      this.attempted.set(false);
      this.trailSteps.set(null);
      this.state.set('form');
    }
    await this.authState.init();
    if (wasLeaving) this.focusOn(NEXT_STEP);
  }

  /** How to choose a doorway in the app that waits. */
  chooseDoorway(app: OAuthParams, doorway?: string): string {
    return chooseInApp(app, window.location.origin, doorway);
  }

  /** Message for the username field: once a submit has been tried, or about another doorway. */
  identifierError(): string | null {
    const elsewhere = this.elsewhere();
    if (elsewhere) {
      const { doorway, host } = elsewhere;
      const app = this.oauthParams();
      if (doorway) {
        return app
          ? `That account lives at ${doorway.address}. ${this.chooseDoorway(app, doorway.address)}`
          : 'That account lives at a different doorway.';
      }
      if (elsewhere.unread) {
        return `We couldn’t look for a doorway at ${host} just now. Try again. To sign in here, type only your username.`;
      }
      return elsewhere.contested
        ? `More than one doorway says it keeps accounts at ${host}, so we can’t tell which is yours. ${app ? this.chooseDoorway(app) : 'Choose it under “Use a different doorway”.'}`
        : `We don’t know a doorway at ${host}. To sign in here, type only your username.`;
    }
    if (!this.attempted()) return null;
    const { name } = readTypedAccount(this.form.identifier);
    if (!name) return 'Enter your username.';
    if (/\s/.test(name)) return 'A username can’t contain spaces.';
    return null;
  }

  /** Message for the password field, once a submit has been tried. */
  passwordError(): string | null {
    return this.attempted() && !this.form.password ? 'Enter your password.' : null;
  }

  /** The text is left alone while it is being typed; see {@link tidyIdentifier}. */
  onIdentifierChange(value: string): void {
    this.form.identifier = value;
    this.forgetElsewhere();
  }

  /** The name is another one now: what was found, or is being looked up, was about the last. */
  private forgetElsewhere(): void {
    this.elsewhere.set(null);
    this.lookingFor.set(null);
  }

  /** The ids of the lines about the name that are on the page. */
  identifierHelp(): string {
    if (this.elsewhere()?.doorway) return 'identifier-error';
    return this.identifierError() ? 'identifier-error identifier-hint' : 'identifier-hint';
  }

  /** "ada@this-doorway" becomes "ada", once the person has left the field or submitted. */
  tidyIdentifier(): void {
    this.form.identifier = tidyAccount(this.form.identifier, window.location.hostname);
  }

  /**
   * The button is never disabled, so an incomplete form explains itself instead of
   * looking dead: every refusal here has words beside its field, and takes the person there.
   */
  async onSubmit(): Promise<void> {
    if (this.state() !== 'form' || this.lookingFor()) return; // already in flight
    this.attempted.set(true);
    this.error.set('');
    this.tidyIdentifier();

    const submitted = this.form.identifier;
    const account = readTypedAccount(submitted);
    this.elsewhere.set(null);
    if (account.name && !livesHere(account, window.location.hostname)) {
      this.lookingFor.set(submitted);
      const elsewhere = await this.findElsewhere(account);
      if (this.lookingFor() !== submitted) return; // changed since: not what was sent
      this.lookingFor.set(null);
      this.elsewhere.set(elsewhere);
      if (!elsewhere) this.form.identifier = account.name;
    }
    if (this.identifierError()) return void this.focusOn('#identifier');
    if (this.passwordError()) return void this.focusOn('#password');

    this.state.set('authenticating');
    this.startTrail();
    const answer = await this.authenticate(account.name);
    if ('problem' in answer) {
      // The message is the one explanation; the trail only says what is being waited for.
      this.trailSteps.set(null);
      this.state.set('form');
      this.error.set(answer.problem.message);
      if (answer.problem.field) {
        // Selected, so that what is typed next takes the place of the hidden wrong one.
        this.focusOn(`#${answer.problem.field}`)?.select();
      } else {
        this.showMessage();
      }
      return;
    }
    this.trailSteps.update(steps => steps && withStepState(steps, DOORWAY_CHECK, 'done'));
    await this.enter(answer.session).catch((error: unknown) => {
      console.error('[threshold-login] Could not go on after signing in:', error);
      this.backToForm(CANNOT_GO_ON);
    });
  }

  /** The doorway accepted the password. Take the person in. */
  private async enter({ token, portalHostUrl }: AuthResponse): Promise<void> {
    // Steward handoff — doorway never owns a steward's login portal.
    // When the auth response carries a reachable portalHostUrl, the human
    // is a graduated steward and their peer-native portal is the
    // authoritative identity provider. Doorway becomes the relying party
    // here: hand the session to the portal host, which will complete the
    // OAuth code dance back at the original client_id.
    //
    // The redirect carries a single-use transfer code minted from the
    // existing GET /auth/session-token endpoint — the doorway JWT must
    // NEVER ride a URL (history/referrer/log leakage). The portal's
    // storage redeems the code server-to-server via
    // GET {doorway_url}/auth/exchange-session, so doorway_url rides along.
    // If the mint fails, login falls through to the local path below
    // rather than blocking the human.
    if (portalHostUrl) {
      this.state.set('authorizing');
      const minted = await this.mintSessionToken(token);
      if (minted) {
        const params = this.oauthParams();
        const handoff = new URL(portalHostUrl);
        handoff.searchParams.set('session_token', minted);
        handoff.searchParams.set('doorway_url', window.location.origin);
        if (params) {
          handoff.searchParams.set('client_id', params.clientId);
          handoff.searchParams.set('redirect_uri', params.redirectUri);
          handoff.searchParams.set('response_type', params.responseType);
          handoff.searchParams.set('state', params.state);
          if (params.scope) handoff.searchParams.set('scope', params.scope);
        }
        window.location.href = handoff.toString();
        return;
      }
      console.warn('[threshold-login] session-token mint failed; continuing with local auth');
    }

    if (!this.authState.storeToken(token)) return this.backToForm(NOT_KEPT);
    // Whoever this is now, they are the account to offer from here on.
    this.choseAnotherAccount.set(false);
    this.passwordSignIn.set(token);

    const app = this.oauthParams();
    // An app at another host waits for the button that names it.
    if (app && !this.appHost()) {
      await this.continueToApp(token, app);
      return;
    }
    await this.authState.refresh();
    await this.landOrExplain();
  }

  /**
   * The one click: hand the session this portal already holds to the app that
   * asked, through the same authorize call a fresh sign-in makes.
   */
  async onContinue(): Promise<void> {
    const app = this.oauthParams();
    if (this.view() !== 'continue' || !app) {
      this.useAnotherAccount();
      return;
    }
    this.error.set('');
    // Only the person named on this page goes to the app.
    const token = this.authState.shownToken();
    if (!token) return this.offerAgain();
    await this.continueToApp(token, app);
  }

  /** Another tab changed who is signed in: say so, and ask as whoever it is now. */
  private async offerAgain(): Promise<void> {
    await this.authState.refresh();
    if (this.view() === 'continue') this.error.set(SIGNED_IN_CHANGED);
    this.focusOn(NEXT_STEP);
  }

  private async continueToApp(token: string, app: OAuthParams): Promise<void> {
    this.state.set('authorizing');
    const outcome = await requestAppCode(token, app);
    if (outcome.kind === 'ok') {
      window.location.href = outcome.goTo;
      return;
    }

    if (outcome.kind === 'app-refused') {
      this.appRefused.set(true);
    } else if (outcome.kind === 'signed-out') {
      await this.authState.endSession(token);
    } else {
      // Still signed in, so the offer to continue comes back with the reason above it.
      await this.authState.refresh();
      const explained = this.endedText() || this.authState.accountUnread();
      if (!explained) this.error.set(CONTINUE_UNREACHABLE);
    }
    this.trailSteps.set(null);
    this.state.set('form');
    // Refused, yet someone is signed in: another tab did that meanwhile.
    if (outcome.kind === 'signed-out' && this.view() === 'continue') {
      this.error.set(SIGNED_IN_CHANGED);
    }
    this.focusOn(NEXT_STEP);
  }

  /** Go to the page that was asked for, or to the person's account. */
  async goOn(): Promise<void> {
    const { returnUrl } = this.request();
    await (returnUrl ? this.router.navigateByUrl(returnUrl) : this.router.navigate(['/account']));
    // That page may have led back here, to this same component: it is not waiting any more.
    this.state.set('form');
  }

  async readAccountAgain(): Promise<void> {
    if (this.rereading()) return;
    this.rereading.set(true);
    this.triedAgain.set(false);
    await this.authState.refresh();
    this.rereading.set(false);
    this.triedAgain.set(this.authState.accountUnread());
    await this.landOrExplain();
  }

  /** Move on when the account is known; otherwise this page says what is wrong. */
  private async landOrExplain(): Promise<void> {
    if (!this.authState.isAuthenticated()) {
      // An ended sign-in has its own message. Otherwise another tab signed out meanwhile.
      this.backToForm(this.endedText() ? '' : SIGNED_OUT_ELSEWHERE);
    } else if (this.authState.accountUnread() || this.oauthParams()) {
      // With an app waiting, the person still has to choose to go on to it.
      this.backToForm('');
    } else {
      await this.goOn();
    }
  }

  /** Nothing is on its way any more. Say why, and put the person at the next thing to do. */
  private backToForm(why: string): void {
    this.trailSteps.set(null);
    this.state.set('form');
    this.error.set(why);
    this.focusOn(NEXT_STEP);
  }

  /** Show the form instead of the offer to go on as whoever is signed in. */
  useAnotherAccount(): void {
    this.choseAnotherAccount.set(true);
    this.justMade.set(false);
    this.form = { identifier: '', password: '' };
    this.forgetElsewhere();
    this.attempted.set(false);
    this.error.set('');
    this.focusOn('#identifier');
  }

  private authenticate(
    identifier: string
  ): Promise<{ session: AuthResponse } | { problem: PortalProblem<'password'> }> {
    const { password } = this.form;
    return firstValueFrom(
      this.http.post<AuthResponse>('/auth/login', { identifier, password })
    ).then(
      session => ({ session }),
      (error: unknown) => ({ problem: signInProblem(error) })
    );
  }

  /**
   * Which doorway an address belongs to, from the doorways this one lists. Only a listed
   * doorway becomes a link. Null when the account is this doorway's.
   *
   * A doorway at the very address wins over one that says it keeps accounts there, and between
   * several that say so this page does not choose.
   */
  private async findElsewhere(account: TypedAccount): Promise<Elsewhere | null> {
    const { name, host } = account;
    if (!host || livesHere(account, window.location.hostname)) return null;
    const list = await settle(() =>
      firstValueFrom(from(this.federation.loadDoorways()).pipe(timeout(LOOKUP_WAIT_MS)))
    );
    if (list.kind !== 'ok') return { host, doorway: null, unread: true };

    const claims = new Map<string, { listed: FederationDoorway; address: string }>();
    for (const listed of list.value.doorways) {
      const gateway = doorwayGateway(listed);
      const address = doorwayHost(gateway);
      if (!address || !servesAccountsAt(address, host)) continue;
      // This doorway under its own name, reached here by another one.
      if (listed.id === list.value.self_id) return null;
      claims.set(gateway, { listed, address });
    }
    const all = [...claims.values()];
    const exact = all.filter(claim => claim.address === host);
    const [home, ...rivals] = exact.length > 0 ? exact : all;
    if (!home || rivals.length > 0) return { host, doorway: null, contested: !!home };

    const link = this.oauthParams()
      ? null
      : `${doorwayGateway(home.listed)}/threshold/login?login_hint=${encodeURIComponent(name)}`;
    return { host, doorway: { address: home.address, link } };
  }

  /**
   * Mint a single-use session-transfer code from the doorway's existing
   * GET /auth/session-token endpoint (Bearer-authenticated, 60s TTL,
   * consumed exactly once by the portal host's back-channel redeem).
   * Null on any failure — the caller falls through to local auth
   * rather than ever putting the JWT itself in a redirect URL.
   */
  private mintSessionToken(token: string): Promise<string | null> {
    return firstValueFrom(
      this.http.get<SessionTokenResponse>('/auth/session-token', {
        headers: { Authorization: `Bearer ${token}` },
      })
    ).then(
      response => response.sessionToken || null,
      () => null
    );
  }

  /**
   * Replace the waiting indicator with the witness trail: one step, the
   * doorway checking the password. The element loads on demand; if it is not
   * registered before the request finishes, nothing is shown.
   */
  private startTrail(): void {
    this.trailSteps.set([
      {
        id: DOORWAY_CHECK,
        act: 'checked',
        relation: 'your-doorway',
        label: this.gatewayDomain(),
        state: 'working',
      },
    ]);
    if (this.trailElementReady()) return;
    void this.loadElements().then(loaded => {
      if (loaded && this.busy()) this.trailElementReady.set(true);
    });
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
  private focusOn(selector: string): HTMLInputElement | null {
    this.changes.detectChanges();
    const target = this.host.nativeElement.querySelector<HTMLInputElement>(selector);
    target?.focus();
    return target;
  }
}
