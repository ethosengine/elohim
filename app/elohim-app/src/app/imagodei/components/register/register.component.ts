/**
 * RegisterComponent — the app's REDIRECTOR to its doorway's registration page.
 *
 * Apps are relying parties, never portals. Creating an account happens at the
 * doorway's own portal (`/threshold/register`), reached by asking that
 * doorway's OAuth `authorize` endpoint with `prompt=create`; the human returns
 * here through the ordinary `/auth/callback`, already signed in.
 *
 * When no doorway has proved itself, or the person has just turned back from
 * one, `/identity/login?create=1` asks which doorway to use and carries the
 * same purpose and destination on.
 *
 * So this route renders no form, collects no password, and posts no
 * registration. It exists only so that every existing "Join Network" /
 * "create an account" link keeps working.
 *
 * Profile is not auth: bio, interests, location and reach are set on the
 * profile surface AFTER sign-in — a visitor's session is applied to the fresh
 * profile by the auth callback, not collected here.
 */

import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterModule } from '@angular/router';

import { AUTH_IDENTIFIER_KEY } from '../../models/auth.model';
import { DoorwayRegistryService } from '../../services/doorway-registry.service';
import { OAuthAuthProvider } from '../../services/providers/oauth-auth.provider';
import { safeReturnUrl } from '../../services/return-address';

@Component({
  selector: 'app-register',
  standalone: true,
  imports: [RouterModule],
  template: `
    <main id="main-content" tabindex="-1">
      <h1>Create an account</h1>
      @if (failed()) {
        <p role="alert">
          We could not send you to your doorway. Check that this browser allows this site to store
          data, then try again.
        </p>
        <p><a routerLink="/identity/login" [queryParams]="retryParams()">Choose a doorway</a></p>
      } @else {
        <p role="status" data-testid="register-handoff">
          Taking you to your doorway to create your account…
        </p>
      }
    </main>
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
        font-weight: 500;
        line-height: 1.15;
      }

      a {
        color: var(--el-link);
      }
    `,
  ],
  host: { '(window:pageshow)': 'onPageShow($event)' },
})
export class RegisterComponent implements OnInit {
  private readonly doorwayRegistry = inject(DoorwayRegistryService);
  private readonly oauthProvider = inject(OAuthAuthProvider);
  private readonly router = inject(Router);
  private readonly route = inject(ActivatedRoute);
  private readonly untilDestroyed = takeUntilDestroyed<Record<string, unknown>>();

  /** The browser would not let us leave for the doorway. */
  readonly failed = signal(false);

  /** Where to send the human back to once the doorway returns them. */
  private readonly returnUrl = signal<string | null>(null);

  /** Carries the purpose and the destination to the page that asks which doorway. */
  readonly retryParams = computed(() => {
    const returnUrl = this.returnUrl();
    return returnUrl ? { create: 1, returnUrl } : { create: 1 };
  });

  ngOnInit(): void {
    this.route.queryParams.pipe(this.untilDestroyed).subscribe(params => {
      this.returnUrl.set(safeReturnUrl(params['returnUrl']));
    });

    const doorwayUrl = this.resolveDoorwayUrl();
    if (!doorwayUrl || this.oauthProvider.hasUnfinishedFlow()) {
      this.askWhichDoorway();
      return;
    }

    this.redirectToPortalRegistration(doorwayUrl);
  }

  /** The Back button can restore this page mid-farewell; move on from it. */
  onPageShow(event: PageTransitionEvent): void {
    if (event.persisted) this.askWhichDoorway();
  }

  private askWhichDoorway(): void {
    void this.router.navigate(['/identity/login'], {
      queryParams: this.retryParams(),
      replaceUrl: true,
    });
  }

  /**
   * The doorway to register with — one that has already PROVED itself, exactly
   * as `/identity/login` resolves it (a configured origin, a registry entry, or
   * a host that answered its own `/.well-known/elohim-auth`). Never a host
   * derived from typed input: probing that is the login resolver's job, and
   * a second, weaker resolution path here is how the two would drift apart.
   */
  private resolveDoorwayUrl(): string | null {
    return this.doorwayRegistry.selectedUrl();
  }

  /** Leave for the doorway's registration page through OAuth `prompt=create`. */
  private redirectToPortalRegistration(doorwayUrl: string): void {
    const origin = this.browserOrigin();
    if (!origin) return; // SSR / non-browser render — nowhere to send anyone

    try {
      this.oauthProvider.storeReturnUrl(this.returnUrl() ?? '/');
      this.oauthProvider.initiateRegistration(
        doorwayUrl,
        `${origin}/auth/callback`,
        this.rememberedIdentifier()
      );
    } catch (err) {
      console.warn('[RegisterComponent] Hand-off to the doorway failed:', err);
      this.failed.set(true);
    }
  }

  /** A previously typed identifier, offered to the portal as `login_hint`. */
  private rememberedIdentifier(): string | undefined {
    try {
      // eslint-disable-next-line no-restricted-syntax -- SSR-safe: inside try/catch SSR fallback
      return localStorage.getItem(AUTH_IDENTIFIER_KEY) ?? undefined;
    } catch {
      return undefined;
    }
  }

  /** The page origin, or null when there is no browser (SSR, prerender). */
  private browserOrigin(): string | null {
    if (typeof window === 'undefined') return null;
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: guarded by the typeof check above
    const origin = window.location?.origin;
    return origin && origin !== 'null' ? origin : null;
  }
}
