import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { NavigationEnd, Router, RouterLink, RouterLinkActive } from '@angular/router';
import { filter, map } from 'rxjs';

import { WAYS_IN } from '../../core/guards/auth.guard';
import { Read } from '../../core/read/read';
import { mayMoveToOwnNode } from '../../models/account-standing';
import type { DoorwayHealth } from '../../models/doorway.model';
import { AuthStateService } from '../../services/auth-state.service';
import { DoorwayAdminService } from '../../services/doorway-admin.service';
import { ThemeToggleComponent } from '../theme-toggle/theme-toggle.component';

@Component({
  selector: 'app-doorway-toolbar',
  imports: [RouterLink, RouterLinkActive, ThemeToggleComponent],
  templateUrl: './doorway-toolbar.component.html',
  styleUrl: './doorway-toolbar.component.css',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { '(document:keydown.escape)': 'onEscape()' },
})
export class DoorwayToolbarComponent {
  readonly authState = inject(AuthStateService);
  private readonly admin = inject(DoorwayAdminService);
  readonly dropdownOpen = signal(false);

  /** In the bar on a wide screen, in the account menu on a phone. */
  readonly pages = [
    { path: '/dashboard', label: "This doorway's figures" },
    { path: '/doorways', label: 'Doorways' },
  ];

  readonly name = computed(() => {
    const account = this.authState.account();
    return account ? account.displayName || account.identifier : 'signed in';
  });
  /** Only when the account page has that next step to show. */
  readonly mayMove = computed(() => {
    const account = this.authState.account();
    return !!account && mayMoveToOwnNode(account);
  });

  private readonly address = toSignal(
    inject(Router).events.pipe(
      filter(event => event instanceof NavigationEnd),
      map(event => event.urlAfterRedirects.split(/[?#]/)[0])
    )
  );
  /** Not on the sign-in and create-account pages: they lead to each other themselves. */
  readonly offersWayIn = computed(() => {
    const address = this.address();
    return address !== undefined && !WAYS_IN.has(address);
  });

  private readonly health = new Read<DoorwayHealth>(() => this.admin.getHealth());
  /** False only when the doorway said that it takes no new accounts. */
  readonly takesAccounts = computed(() => this.health.value()?.registrationOpen !== false);

  private readonly bubble = viewChild<ElementRef<HTMLButtonElement>>('bubble');

  constructor() {
    // Only someone signed out is offered an account, so only then is it asked.
    effect(() => {
      if (this.authState.isLoading() || this.authState.isAuthenticated()) return;
      untracked(() => void this.health.load());
    });
  }

  toggleDropdown(): void {
    this.dropdownOpen.update(open => !open);
  }

  closeDropdown(): void {
    this.dropdownOpen.set(false);
  }

  onEscape(): void {
    if (!this.dropdownOpen()) return;
    this.closeDropdown();
    this.bubble()?.nativeElement.focus();
  }

  /** Focus went somewhere else on the page, so the menu is done with. */
  onFocusOut(event: FocusEvent, account: HTMLElement): void {
    const next = event.relatedTarget;
    if (next instanceof Node && !account.contains(next)) this.closeDropdown();
  }

  /** The account page scrolls there by itself, unless it is already at that address. */
  goToMove(): void {
    this.closeDropdown();
    document.getElementById('graduation')?.scrollIntoView();
  }

  async onLogout(): Promise<void> {
    this.closeDropdown();
    await this.authState.logout();
  }
}
