import {
  ChangeDetectionStrategy,
  Component,
  NgZone,
  provideZoneChangeDetection,
} from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { provideRouter, Router } from '@angular/router';
import { Subject } from 'rxjs';
import { vi } from 'vitest';

import { AppComponent } from './app.component';
import { AuthStateService } from './services/auth-state.service';

@Component({
  selector: 'app-root-cd-probe',
  standalone: true,
  template: `
    <span data-testid="probe">{{ value }}</span>
  `,
  // Keep the child Eager so this regression isolates the bundle ROOT strategy.
  // eslint-disable-next-line @angular-eslint/prefer-on-push-component-change-detection
  changeDetection: ChangeDetectionStrategy.Eager,
})
class RootCdProbeComponent {
  value = 'stale';
}

describe('AppComponent (doorway bundle root)', () => {
  async function openAt(path: string) {
    await TestBed.configureTestingModule({
      imports: [AppComponent, RootCdProbeComponent],
      providers: [
        // Mirror app.config.ts; zoneless TestBed would mask the regression below.
        provideZoneChangeDetection(),
        provideRouter([{ path: '**', component: RootCdProbeComponent }]),
        {
          provide: AuthStateService,
          useValue: {
            init: () => undefined,
            logout: () => Promise.resolve(),
            isLoading: () => false,
            isAuthenticated: () => signedInAs() !== null,
            account: signedInAs,
            initials: () => 'A',
            modeLabel: () => null,
          },
        },
      ],
    }).compileComponents();

    const fixture = TestBed.createComponent(AppComponent);
    fixture.autoDetectChanges(true);
    await TestBed.inject(Router).navigateByUrl(path);
    await fixture.whenStable();
    return { fixture, host: fixture.nativeElement as HTMLElement };
  }

  let signedInAs: () => { identifier: string; displayName: string } | null;

  beforeEach(() => {
    signedInAs = () => null;
    window.scrollTo = vi.fn();
    Element.prototype.scrollIntoView = vi.fn();
  });

  it('skips to the content of the page a person is on, and stays there', async () => {
    const { fixture, host } = await openAt('/login?returnUrl=%2Faccount');
    document.body.append(host);
    const links = host.querySelectorAll<HTMLAnchorElement>('.skip-link');
    expect(links).toHaveLength(1);

    const press = new MouseEvent('click', { bubbles: true, cancelable: true });
    links[0].dispatchEvent(press);

    // Followed, the link would open the landing page: <base href> resolves it there.
    expect(press.defaultPrevented).toBe(true);
    expect(document.activeElement?.id).toBe('main-content');
    expect(TestBed.inject(Router).url).toBe('/login?returnUrl=%2Faccount');
    fixture.destroy();
  });

  it('closes the account menu on Escape and gives focus back to its button', async () => {
    signedInAs = () => ({ identifier: 'ada@example.org', displayName: 'Ada' });
    const { fixture, host } = await openAt('/account');
    document.body.append(host);
    const button = host.querySelector<HTMLButtonElement>('[data-testid="toolbar-profile-bubble"]');
    expect(button?.getAttribute('aria-label')).toBe('Account menu, Ada');

    button?.click();
    await fixture.whenStable();
    const signOut = host.querySelector<HTMLButtonElement>('[data-testid="toolbar-logout"]');
    signOut?.focus();
    signOut?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    await fixture.whenStable();

    expect(host.querySelector('[data-testid="toolbar-logout"]')).toBeNull();
    expect(document.activeElement).toBe(button);
    fixture.destroy();
  });

  it('propagates an out-of-band child update on a zone-driven tick', async () => {
    const pulse$ = new Subject<string>();

    const { fixture, host } = await openAt('/probe');
    const probe = fixture.debugElement.query(By.directive(RootCdProbeComponent))
      .componentInstance as RootCdProbeComponent;
    expect(host.querySelector('[data-testid="probe"]')?.textContent).toContain('stale');

    TestBed.inject(NgZone).run(() => {
      pulse$.subscribe(value => (probe.value = value));
      pulse$.next('fresh');
    });
    await fixture.whenStable();

    expect(host.querySelector('[data-testid="probe"]')?.textContent).toContain('fresh');
  });
});
