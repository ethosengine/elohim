import 'elohim-core/register';

import {
  Component,
  computed,
  inject,
  input,
  output,
  signal,
  CUSTOM_ELEMENTS_SCHEMA,
} from '@angular/core';

// @coverage: 2.9% (2026-02-24)

import { type DoorwayWithHealth } from '../../../../models/doorway.model';
import { type IdentityMode } from '../../../../models/identity.model';
import { AuthService } from '../../../../services';

export interface DoorwayRegistrationContext {
  identifier: string | null;
  registeredSince: string | null;
  credentialStorage: 'browser' | 'device' | null;
}

/** What came back when an address was asked whether it is a doorway. */
export interface DoorwayCheck {
  state: 'idle' | 'checking' | 'found' | 'not-found' | 'added';
  url?: string;
}

@Component({
  selector: 'app-profile-doorways-section',
  standalone: true,
  schemas: [CUSTOM_ELEMENTS_SCHEMA],
  templateUrl: './profile-doorways-section.component.html',
  styleUrl: '../../../identity-page.css',
})
export class ProfileDoorwaysSectionComponent {
  private readonly authService = inject(AuthService);

  readonly doorways = input.required<DoorwayWithHealth[]>();
  readonly activeDoorwayId = input<string | null>(null);
  readonly identityMode = input<IdentityMode>('hosted');
  readonly registrationContext = input<DoorwayRegistrationContext | null>(null);

  readonly showRecoveryContext = computed(() => {
    const mode = this.identityMode();
    return mode === 'steward' || mode === 'migrating';
  });

  readonly onlineDoorwayCount = computed(() => {
    return this.doorways().filter(d => d.isReachable).length;
  });

  /** Until every doorway has been asked, a count would call the others down. */
  readonly allAsked = computed(() => {
    const doorways = this.doorways();
    return doorways.length > 0 && doorways.every(d => d.isReachable !== null);
  });

  readonly setAsPrimary = output<string>();
  readonly validateDoorway = output<string>();
  readonly addDoorway = output<string>();

  readonly dismissCheck = output<void>();

  /** The page does the asking, and hands the answer back here. */
  readonly check = input<DoorwayCheck>({ state: 'idle' });

  readonly showAddDoorway = signal(false);
  readonly newDoorwayUrl = signal('');

  onDoorwayUrlInput(event: Event): void {
    const input = event.target as HTMLInputElement;
    this.newDoorwayUrl.set(input.value);
    if (this.check().state !== 'idle') this.dismissCheck.emit();
  }

  toggleAddDoorway(): void {
    this.showAddDoorway.update(v => !v);
    this.newDoorwayUrl.set('');
    this.dismissCheck.emit();
  }

  onValidate(event: Event): void {
    event.preventDefault();
    const url = this.newDoorwayUrl().trim();
    if (url) {
      this.validateDoorway.emit(url);
    }
  }

  onAdd(): void {
    const { url } = this.check();
    if (url) this.addDoorway.emit(url);
  }

  /**
   * Navigate to doorway-app with a session transfer token so the person
   * doesn't have to log in again. Only the doorway that issued the sign-in is
   * asked for one: no other can use it, and it must not learn it. Any other
   * doorway, or a failed fetch, opens as a plain page.
   */
  async visitDoorway(doorwayUrl: string): Promise<void> {
    const token = this.authService.token();
    if (token && this.authService.wasIssuedBy(doorwayUrl)) {
      try {
        const res = await fetch(`${doorwayUrl}/auth/session-token`, {
          headers: { Authorization: `Bearer ${token}` },
        });
        if (res.ok) {
          const data = (await res.json()) as { sessionToken?: string };
          if (data.sessionToken) {
            // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only profile-doorway-visit surface, never SSR-rendered (visitDoorway is only invoked from a template click handler on the authenticated profile page)
            window.open(
              `${doorwayUrl}/threshold?session_token=${encodeURIComponent(data.sessionToken)}`,
              '_blank',
              'noopener'
            );
            return;
          }
        }
      } catch {
        // Fall through to plain navigation
      }
    }
    // Fallback: open without token (user will need to log in)
    // eslint-disable-next-line no-restricted-syntax -- SSR-safe: browser-only profile-doorway-visit surface, never SSR-rendered
    window.open(`${doorwayUrl}/threshold`, '_blank', 'noopener');
  }

  reachText({ isReachable }: DoorwayWithHealth): string {
    if (isReachable === null) return 'Not checked yet';
    return isReachable ? 'Can be reached now' : 'Could not be reached';
  }

  formatDate(iso: string | null): string | null {
    const date = new Date(iso ?? '');
    return Number.isNaN(date.getTime())
      ? null
      : date.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
  }
}
