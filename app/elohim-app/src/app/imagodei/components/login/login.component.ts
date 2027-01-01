/**
 * LoginComponent (Lit wrapper) — the app's REDIRECTOR to its doorway's portal.
 *
 * There are exactly two sign-in portals in the protocol: the doorway portal
 * (`/threshold/*`, for hosted humans) and the p2p-native portal (for stewards
 * whose own runtime holds their key). elohim-app is neither — it is a relying
 * party. So this route (a) discovers which doorway to send the human to, and
 * (b) redirects them there through OAuth. It renders NO password field and
 * posts NO credential: the one place a hosted human's password is ever seen is
 * the doorway's own origin.
 *
 * Steps:
 *   'resolve' — which doorway? An address (user@host), or, for someone who has
 *               no account yet (`?create=1`), a doorway to have one at
 *   'login'   — the hand-off notice while the browser leaves for the portal
 *   'resume'  — they came back from the doorway without finishing
 *
 * When a doorway is ALREADY proven (a workspace origin, a configured
 * environment, a registry entry that answered for itself), there is nothing to
 * resolve and the redirect happens on init. Someone who has just turned back
 * from that doorway is asked instead of being sent out again.
 *
 * `?doorway=here` comes from the doorway's own pages (`mainAppAddress` in doorway-app): the
 * person has just used the doorway at this address, so it is the one, once it answers as one.
 */

import { Location } from '@angular/common';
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
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterModule } from '@angular/router';

import { EprNavService } from '@app/elohim/services/epr-nav.service';

import { AUTH_IDENTIFIER_KEY } from '../../models/auth.model';
import {
  BOOTSTRAP_DOORWAYS,
  parseFederatedIdentifier,
  probeDoorway,
  resolveGatewayToDoorwayUrl,
} from '../../models/doorway.model';
import { AuthService } from '../../services/auth.service';
import { DoorwayRegistryService } from '../../services/doorway-registry.service';
import { OAuthAuthProvider } from '../../services/providers/oauth-auth.provider';
import { safeReturnUrl } from '../../services/return-address';
import { titleShown } from '../../services/title-shown';

// SIDE-EFFECT import: registers <elohim-imagodei-federated-resolver> and
// <elohim-imagodei-portal-shell>. Without it this page renders the custom
// elements' fallback text and NO identifier input, so login is impossible on a
// direct navigation to /identity/login. The registration used to arrive only
// via auth-callback.component.ts, which a first-time visitor never passes
// through, and the type-only import below is erased at compile time so it
// pulls in nothing.
import 'elohim-imagodei/register';

import type { AuthorityResolution, FederatedResolveOutcome } from 'elohim-imagodei';

type Step = 'resolve' | 'login' | 'resume';

/** How long an unknown host may take to say whether it is a doorway. */
const PROBE_TIMEOUT_MS = 8000;

const HANDOFF_FAILED =
  'We could not send you to your doorway. Check that this browser allows this site to store data, then try again.';

@Component({
  selector: 'app-login',
  standalone: true,
  imports: [RouterModule],
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './login.component.html',
  styleUrls: ['./login.component.css'],
  host: { '(window:pageshow)': 'onPageShow($event)' },
})
export class LoginComponent implements OnInit, AfterViewInit {
  private readonly authService = inject(AuthService);
  private readonly oauthProvider = inject(OAuthAuthProvider);
  private readonly doorwayRegistry = inject(DoorwayRegistryService);
  private readonly nav = inject(EprNavService);
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly location = inject(Location);
  private readonly untilDestroyed = takeUntilDestroyed<Record<string, unknown>>();

  // Exposed to template for the remember-key attribute binding
  readonly authIdentifierKey = AUTH_IDENTIFIER_KEY;

  /** Which address served this page. Null until it has said so. */
  readonly authority = signal<AuthorityResolution | null>(null);

  readonly step = signal<Step>('resolve');
  readonly identifier = signal('');
  readonly errorMessage = signal('');

  /** The person has no account yet and came to make one. */
  readonly creating = signal(false);

  /** The doorway's own pages at this address sent the person. */
  private fromThisDoorway = false;
  /** Whose account the page that sent them was showing. */
  private sentAs: unknown;

  /** Where to go after sign-in, or null for the front page. */
  readonly returnUrl = signal<string | null>(null);

  readonly heading = computed(() => (this.creating() ? 'Create an account' : 'Sign in'));

  /** Carries the destination along the links between the sign-in pages. */
  readonly returnParams = computed(() => {
    const returnUrl = this.returnUrl();
    return returnUrl ? { returnUrl } : {};
  });

  /** The doorway this app is already set to use, as a person would name it. */
  readonly provenDoorway = computed(() => {
    const url = this.doorwayRegistry.selectedUrl();
    return url ? { url, name: hostOf(url) } : null;
  });

  /** Doorways to choose from. Whether one takes new people in is for it to say, on its own page. */
  readonly knownDoorways = BOOTSTRAP_DOORWAYS.map(d => ({
    url: d.url,
    name: d.gatewayDomain ?? hostOf(d.url),
    operator: d.operator,
  }));

  private resolver?: ElementRef<HTMLElement>;

  /** Wired whenever the field appears: it comes and goes with the step. */
  @ViewChild('resolver') set resolverRef(ref: ElementRef<HTMLElement> | undefined) {
    this.resolver = ref;
    this.wireResolverCallback();
  }

  constructor() {
    titleShown(this.heading);
  }

  ngOnInit(): void {
    this.route.queryParams.pipe(this.untilDestroyed).subscribe(params => {
      this.returnUrl.set(safeReturnUrl(params['returnUrl']));
      this.creating.set(!!params['create']);
      this.fromThisDoorway = params['doorway'] === 'here';
      this.sentAs = params['login_hint'];
    });

    // Already authenticated: go where they were going. That page may live in
    // the other bundle, which only this seam can reach. Unless the doorway's page
    // was showing someone else's account: then that is who wants to come in.
    const sameSignIn = !this.fromThisDoorway || this.sentAs === this.authService.identifier();
    if (this.authService.stillSignedIn() && sameSignIn) {
      this.nav.navigate(this.returnUrl() ?? '/');
      return;
    }

    // Pre-fill identifier if one was remembered
    try {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: inside try/catch SSR fallback
      const stored = localStorage.getItem(AUTH_IDENTIFIER_KEY);
      if (stored) this.identifier.set(stored);
    } catch {
      // localStorage unavailable — degrade silently
    }

    if (this.fromThisDoorway) {
      this.goBackThroughThisDoorway();
      return;
    }
    this.findTheDoorway();
  }

  /**
   * Ask this address whether it is a doorway, and if so sign in there: someone signed in on its
   * pages only has to agree. The question leaves the address bar first, so that Back does not
   * send them out again.
   */
  private goBackThroughThisDoorway(): void {
    this.step.set('login');
    const asked = this.router.parseUrl(this.router.url);
    delete asked.queryParams['doorway'];
    delete asked.queryParams['login_hint'];
    this.location.replaceState(this.router.serializeUrl(asked));

    const goOn = (): void => {
      const origin = this.browserOrigin();
      if (origin && this.authority()) {
        // No name goes along: that doorway knows better than this app who is signed in there.
        // Nor is it chosen yet. Someone may still be signed in here through another doorway, and
        // that is where their sign-in is renewed. Signing in at this one chooses it
        // (OAuthAuthProvider.handleCallback).
        this.redirectToPortal(origin);
        return;
      }
      this.step.set('resolve');
      this.findTheDoorway();
    };
    this._prefetchAuthority().then(goOn, goOn);
  }

  private findTheDoorway(): void {
    // A doorway that has already PROVED itself (workspace origin, configured
    // environment, registry entry that answered for itself) leaves nothing to
    // resolve — send the human straight to its portal.
    const proven = this.provenDoorway();
    if (proven && !this.oauthProvider.hasUnfinishedFlow()) {
      this.redirectToPortal(proven.url, this.identifier());
      return;
    }
    if (proven) this.step.set('resume');

    // Pre-fetch authority from doorway so the page can say whose it is.
    // Failure is non-fatal — the shell renders without the name and emits
    // authority-needed. The `.catch` is attached synchronously (not via an
    // `await` in an async wrapper) so a rejection is claimed before zone.js's
    // unhandled-rejection check runs — an `await`'s thenable-job attaches too
    // late and the rejection false-flags.
    this._prefetchAuthority().catch((err: unknown) => {
      console.warn('[LoginComponent] Authority pre-fetch failed:', err);
    });
  }

  /**
   * Ask the doorway serving this page who it is, from its own anonymous
   * discovery document (doorway-service/src/routes/auth_discovery.rs). The
   * session endpoint is not asked: nobody reading a sign-in page has a session,
   * so it can only refuse.
   */
  private async _prefetchAuthority(): Promise<void> {
    // Skip in non-browser environments (Vitest/Node, SSR). Node's native
    // fetch cannot resolve relative URLs and jsdom's default `about:blank`
    // origin is `'null'` — both surface as ERR_INVALID_URL.
    const origin = this.browserOrigin();
    if (!origin?.startsWith('http')) return;
    // Read before the await: this is fire-and-forget, so `window` can be gone
    // by the time the answer arrives (a test's jsdom teardown, SSR).
    const hostname = hostOf(origin);

    try {
      const resp = await fetch(`${origin}/.well-known/elohim-auth`);
      if (!resp.ok) return;
      const { doorwayId } = (await resp.json()) as { doorwayId?: string };
      // Some doorways declare an internal name. Only an address means anything
      // to a person, so otherwise use the one in their address bar.
      const label = doorwayId?.includes('.') ? doorwayId : hostname;
      if (!label) return;
      this.authority.set({ trustMode: 'doorway-host', authority: { label, id: doorwayId } });
    } catch {
      // Network error — leave authority null; shell will emit authority-needed.
    }
  }

  ngAfterViewInit(): void {
    this.wireResolverCallback();
  }

  // ==========================================================================
  // Lit element event handlers
  // ==========================================================================

  onResolved(e: Event): void {
    const detail = (e as CustomEvent<{ identifier: string; doorwayUrl: string }>).detail;
    this.identifier.set(detail.identifier);
    this.errorMessage.set('');

    const parsed = parseFederatedIdentifier(detail.identifier);
    // `resolveGatewayToDoorwayUrl` is a LOOKUP now and returns null for a host
    // no doorway has declared — there is nothing to select in that case, and
    // inventing one is the defect this whole path was fixed for.
    const doorwayUrl = parsed
      ? detail.doorwayUrl || resolveGatewayToDoorwayUrl(parsed.gatewayDomain)
      : null;

    if (!doorwayUrl) {
      this.errorMessage.set(notFoundReason(parsed?.gatewayDomain ?? 'that address'));
      return;
    }

    this.leaveFor(doorwayUrl, detail.identifier);
  }

  /**
   * The field shows the reason beside what was typed and keeps it for another
   * try; saying it a second time here would only add noise.
   */
  onResolveError(_e: Event): void {
    this.errorMessage.set('');
  }

  /** Create the account at one of the doorways offered here. */
  chooseDoorway(doorwayUrl: string): void {
    this.leaveFor(doorwayUrl);
  }

  /** Go back to the doorway they turned away from. */
  resumeHandoff(): void {
    const proven = this.provenDoorway();
    if (proven) this.redirectToPortal(proven.url, this.identifier());
  }

  useAnotherDoorway(): void {
    this.step.set('resolve');
  }

  /**
   * The browser's Back button can restore this page exactly as it was left, in
   * the middle of saying goodbye. Give the person something to do.
   */
  onPageShow(event: PageTransitionEvent): void {
    if (event.persisted && this.step() === 'login') {
      this.step.set(this.provenDoorway() ? 'resume' : 'resolve');
    }
  }

  // ==========================================================================
  // The hand-off
  // ==========================================================================

  /**
   * Leave for the doorway's own portal through OAuth, carrying the identifier
   * as `login_hint` so the human does not retype it.
   *
   * This is the ONLY way this route signs anyone in. There is no in-app
   * credential path to fall back to.
   */
  redirectToPortal(doorwayUrl: string, identifier = ''): void {
    const origin = this.browserOrigin();
    if (!origin) return; // SSR / non-browser render — nowhere to send anyone

    const callback = `${origin}/auth/callback`;
    const hint = identifier.trim() || undefined;
    try {
      this.errorMessage.set('');
      this.step.set('login');
      this.oauthProvider.storeReturnUrl(this.returnUrl() ?? '/');
      if (this.creating()) {
        this.oauthProvider.initiateRegistration(doorwayUrl, callback, hint);
      } else {
        this.oauthProvider.initiateLogin(doorwayUrl, callback, hint);
      }
    } catch (err) {
      console.warn('[LoginComponent] Hand-off to the doorway failed:', err);
      this.step.set('resolve');
      this.errorMessage.set(HANDOFF_FAILED);
    }
  }

  // ==========================================================================
  // Private helpers
  // ==========================================================================

  /** Remember a doorway the person chose, then hand them over to it. */
  private leaveFor(doorwayUrl: string, identifier = ''): void {
    // `selectProbedDoorwayUrl`, not `selectDoorwayByUrl`: the synchronous
    // setter only accepts a doorway the app already trusts, so a host the
    // resolver element legitimately probed would be refused by it. This
    // path adopts a new doorway only after it answers for itself.
    void this.doorwayRegistry.selectProbedDoorwayUrl(doorwayUrl, true);

    this.redirectToPortal(doorwayUrl, identifier);
  }

  /** The page origin, or null when there is no browser (SSR, prerender). */
  private browserOrigin(): string | null {
    if (typeof window === 'undefined') return null;
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: guarded by the typeof check above
    const origin = window.location?.origin;
    return origin && origin !== 'null' ? origin : null;
  }

  /**
   * Wire the Lit resolver element's `resolveIdentifier` imperative callback:
   * it hands us what was typed and shows our answer beside the field.
   */
  private wireResolverCallback(): void {
    if (!this.resolver) return;
    const el = this.resolver.nativeElement as unknown as Record<string, unknown>;
    el['resolveIdentifier'] = async (id: string) => this.findDoorway(id);
  }

  /**
   * The doorway in a typed address: one the app knows, or a host that answers
   * for itself as a doorway. Nothing is ever guessed from the name.
   */
  private async findDoorway(id: string): Promise<FederatedResolveOutcome> {
    const parsed = parseFederatedIdentifier(id);
    if (!parsed) {
      return {
        ok: false,
        reason: 'Type your name and your doorway, like name@alpha.elohim.host.',
      };
    }

    const known = resolveGatewayToDoorwayUrl(parsed.gatewayDomain);
    if (known) return { ok: true, doorwayUrl: known };

    const answered = await probeDoorway(parsed.gatewayDomain, async (input, init) =>
      fetch(input, { ...init, signal: AbortSignal.timeout(PROBE_TIMEOUT_MS) })
    );
    return answered
      ? { ok: true, doorwayUrl: answered }
      : { ok: false, reason: notFoundReason(parsed.gatewayDomain) };
  }
}

function notFoundReason(host: string): string {
  return `We could not find a doorway at ${host}. Check the part after the @, or try again in a moment.`;
}

/** The host part of an address, or the address itself when it does not parse. */
function hostOf(url: string): string {
  try {
    return new URL(url).hostname;
  } catch {
    return url;
  }
}
