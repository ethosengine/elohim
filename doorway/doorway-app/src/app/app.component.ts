import { ChangeDetectionStrategy, Component, OnInit, inject } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { NavigationEnd, NavigationStart, Router, RouterOutlet } from '@angular/router';

import { DoorwayToolbarComponent } from './components/toolbar/doorway-toolbar.component';
import { NotificationToastComponent } from './core/notifications/notification-toast.component';
import { AuthStateService } from './services/auth-state.service';

@Component({
  selector: 'app-root',
  imports: [RouterOutlet, DoorwayToolbarComponent, NotificationToastComponent],
  templateUrl: './app.component.html',
  styleUrl: './app.component.css',
  // OnPush-unsafe: ROOT view — an OnPush root is never marked dirty, so a global
  // ApplicationRef tick skips it and freezes change detection for the whole
  // non-signal tree. See backlog-onpush-eager-debt-inventory.
  // eslint-disable-next-line @angular-eslint/prefer-on-push-component-change-detection
  changeDetection: ChangeDetectionStrategy.Eager,
})
export class AppComponent implements OnInit {
  private readonly authState = inject(AuthStateService);
  private readonly router = inject(Router);

  constructor() {
    // A new page starts at its top. A tab (?tab=) or a place in the page (#) is not a new page,
    // and Back is left to the browser, which knows where the person was.
    let from = '';
    let back = false;
    this.router.events.pipe(takeUntilDestroyed()).subscribe(event => {
      if (event instanceof NavigationStart) back = event.navigationTrigger === 'popstate';
      if (!(event instanceof NavigationEnd)) return;
      const page = event.urlAfterRedirects.split(/[?#]/)[0];
      if (page !== from && from && !back) window.scrollTo({ top: 0, behavior: 'instant' });
      from = page;
    });
  }

  /**
   * Go to the page's content without navigating: with <base href="/threshold/"> the link's own
   * address is the landing page.
   */
  skipToContent(event: Event, main: HTMLElement): void {
    event.preventDefault();
    main.focus({ preventScroll: true });
    main.scrollIntoView();
  }

  ngOnInit(): void {
    this.authState.init();
  }
}
